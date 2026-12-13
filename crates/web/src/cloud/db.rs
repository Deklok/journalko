//! The store's database, over a Durable Object's own SQLite.

use std::rc::Rc;

use journal_store::db::{Db, Row, Value};
use journal_store::{Result, StoreError};
use wasm_bindgen::prelude::*;
use worker::{SqlStorage, SqlStorageValue, Storage};

#[wasm_bindgen]
extern "C" {
    /// The storage object itself, for the one call the `worker` crate does not wrap.
    #[derive(Clone)]
    type RawStorage;

    #[wasm_bindgen(method, js_name = transactionSync, catch)]
    fn transaction_sync(
        this: &RawStorage,
        work: &mut dyn FnMut() -> std::result::Result<JsValue, JsValue>,
    ) -> std::result::Result<JsValue, JsValue>;
}

struct ObjectDb {
    sql: SqlStorage,
    raw: RawStorage,
    #[cfg(feature = "selfcheck")]
    written: Rc<std::cell::Cell<usize>>,
    #[cfg(feature = "selfcheck")]
    read: Rc<std::cell::Cell<usize>>,
}

pub fn database(storage: &Storage) -> Rc<dyn Db> {
    let raw = AsRef::<JsValue>::as_ref(storage.as_raw()).clone().unchecked_into();
    Rc::new(ObjectDb {
        sql: storage.sql(),
        raw,
        #[cfg(feature = "selfcheck")]
        written: WRITTEN.with(Rc::clone),
        #[cfg(feature = "selfcheck")]
        read: READ.with(Rc::clone),
    })
}

#[cfg(feature = "selfcheck")]
thread_local! {
    static WRITTEN: Rc<std::cell::Cell<usize>> = Rc::default();
    static READ: Rc<std::cell::Cell<usize>> = Rc::default();
}

/// Rows written to every journal of this process.
#[cfg(feature = "selfcheck")]
pub fn written() -> usize {
    WRITTEN.with(|w| w.get())
}

impl ObjectDb {
    fn rows(&self, sql: &str, params: &[Value]) -> Result<Vec<Row>> {
        let params: Vec<SqlStorageValue> = params.iter().map(param).collect();
        let cursor = self.sql.exec(sql, params).map_err(failed)?;
        let rows = cursor.raw().map(|row| row.map_err(failed)?.into_iter().map(value).collect::<Result<_>>().map(Row)).collect();
        #[cfg(feature = "selfcheck")]
        {
            self.written.set(self.written.get() + cursor.rows_written());
            self.read.set(self.read.get() + cursor.rows_read());
        }
        rows
    }
}

impl Db for ObjectDb {
    fn run(&self, sql: &str, params: &[Value]) -> Result<usize> {
        self.rows(sql, params)?;
        // The cursor's own count is of index rows too.
        let changed = self.rows("SELECT changes()", &[])?;
        changed.first().ok_or(StoreError::NoRow)?.get::<_, u64>(0).map(|n| n as usize)
    }

    fn each_row(&self, sql: &str, params: &[Value], row: &mut dyn FnMut(Row) -> Result<()>) -> Result<()> {
        self.rows(sql, params)?.into_iter().try_for_each(row)
    }

    fn run_script(&self, sql: &str) -> Result<()> {
        self.rows(sql, &[]).map(drop)
    }

    fn batch(&self, work: &mut dyn FnMut() -> Result<()>) -> Result<()> {
        // What the work failed with: thrown through JavaScript, it would come back as text.
        let mut failure = None;
        let ran = self.raw.transaction_sync(&mut || match work() {
            Ok(()) => Ok(JsValue::UNDEFINED),
            Err(e) => {
                failure = Some(e);
                Err(js_sys::Error::new("rolled back").into())
            }
        });
        match failure {
            Some(e) => Err(e),
            None => ran.map(drop).map_err(|e| StoreError::Db(format!("{e:?}"))),
        }
    }
}

pub fn param(value: &Value) -> SqlStorageValue {
    match value {
        Value::Null => SqlStorageValue::Null,
        Value::Integer(n) => SqlStorageValue::Integer(*n),
        Value::Real(x) => SqlStorageValue::Float(*x),
        Value::Text(text) => SqlStorageValue::String(text.clone()),
    }
}

pub fn value(value: SqlStorageValue) -> Result<Value> {
    Ok(match value {
        SqlStorageValue::Null => Value::Null,
        SqlStorageValue::Boolean(b) => Value::Integer(i64::from(b)),
        SqlStorageValue::Integer(n) => Value::Integer(n),
        SqlStorageValue::Float(x) => Value::Real(x),
        SqlStorageValue::String(text) => Value::Text(text),
        SqlStorageValue::Blob(_) => return Err(StoreError::Db("a column holds bytes".into())),
    })
}

pub fn failed(e: worker::Error) -> StoreError {
    StoreError::Db(e.to_string())
}

/// Feeds `n` matches, ten at a time, to a journal of their own: how many rows that wrote.
#[cfg(feature = "selfcheck")]
pub fn feed(db: &Rc<dyn Db>, n: usize) -> Result<usize> {
    use journal_core::ids::LogTime;
    use journal_store::{feed, journal::Journal};

    let (own, roster) = ("Own-1", journal_core::roster::Roster::bundled());
    let mut journal = match Journal::over(Rc::clone(db)) {
        Some(journal) => journal,
        None => Journal::create_over(Rc::clone(db))?,
    };
    feed::begin(&mut journal, "^own-1", LogTime(0))?;
    let first = journal.newest_start()?.map_or(1_790_000_000_000, |at| at.0 + 3_600_000);
    let before = written();
    let mut last = None;
    for batch in (0..n).collect::<Vec<_>>().chunks(10) {
        let matches: Vec<_> = batch
            .iter()
            .map(|i| {
                // Sets of three, against someone new each time.
                let start = first + (*i as i64) * 480_000 + (*i as i64 / 3) * 1_800_000;
                let them = [format!("One-{}", i / 3), format!("Two-{}", i / 3)];
                let json = crate::sample::match_json(&format!("m{start}"), start, [&them[0], &them[1], "Mate-1", own]);
                journal_core::api::read_match(&json, own, &roster).map_err(|e| StoreError::Other(e.to_string()))
            })
            .collect::<Result<_>>()?;
        let _ = feed::append(&mut journal, last.as_ref(), &matches, &vec![None; matches.len()])?;
        last = matches.last().map(|m| m.set_game.clone());
    }
    Ok(written() - before)
}

/// How many rows the view `name` reads of the journal `feed` made.
#[cfg(feature = "selfcheck")]
pub fn view_reads(db: &Rc<dyn Db>, name: &str, args: &serde_json::Value) -> Result<usize> {
    use journal_core::ids::LogTime;
    use journal_store::journal::Journal;
    use journal_store::views::{dispatch, Reader, ViewCtx};

    let newest = Journal::over(Rc::clone(db)).ok_or(StoreError::NoRow)?.newest_start()?.ok_or(StoreError::NoRow)?;
    let reader = Reader::over(Rc::clone(db)).ok_or(StoreError::NoRow)?;
    let read = || READ.with(|r| r.get());
    let before = read();
    dispatch(&ViewCtx { now: newest, page_size: 100, main_team: &|_| None, games_from: LogTime(0) }, Some(&reader), name, args)?;
    Ok(read() - before)
}

/// What the real database answers where a test can only stand in for it: `[what, what came back]` pairs.
#[cfg(feature = "selfcheck")]
pub fn selfcheck(db: &dyn Db) -> serde_json::Value {
    let say = |result: Result<serde_json::Value>| result.unwrap_or_else(|e| serde_json::json!(e.to_string()));
    let numbers = || -> Result<Vec<i64>> {
        db.prepare("SELECT n FROM selfcheck ORDER BY n")?.query_map([], |r| r.get(0))?.collect()
    };
    let add = |n: i64| db.execute("INSERT INTO selfcheck(n, s) VALUES (?1, 'x')", [n]).map(drop);
    let checks: serde_json::Map<String, serde_json::Value> = [
        ("made", db.run_script("DROP TABLE IF EXISTS selfcheck; CREATE TABLE selfcheck(n INTEGER PRIMARY KEY, s TEXT, b INTEGER); CREATE INDEX selfcheck_s ON selfcheck(s)").map(|()| true.into())),
        ("insert changes 1", db.execute("INSERT INTO selfcheck(n, s) VALUES (?1, ?2)", vec![Value::Integer(1), Value::Text("a".into())]).map(Into::into)),
        ("ignored insert changes 0", db.execute("INSERT OR IGNORE INTO selfcheck(n, s) VALUES (?1, 'b')", [1i64]).map(Into::into)),
        ("update changes 0", db.execute("UPDATE selfcheck SET s = 'c' WHERE n = ?1", [9i64]).map(Into::into)),
        ("a time reads back", db.query_row("SELECT ?1", [1_797_000_000_123i64], |r| r.get::<_, i64>(0)).map(Into::into)),
        ("a failed batch leaves nothing", db.batch(&mut || { add(2)?; add(1) }).map_or_else(|e| Ok(e.to_string().into()), |()| Ok("ran".into()))),
        ("its rows", numbers().map(Into::into)),
        ("a failed inner batch undoes only itself", db.batch(&mut || { add(3)?; let _ = db.batch(&mut || { add(4)?; Err(StoreError::NoRow) }); add(5) }).map(|()| true.into())),
        ("those rows", numbers().map(Into::into)),
        ("gone", db.run_script("DROP TABLE selfcheck").map(|()| true.into())),
    ]
    .into_iter()
    .map(|(what, result)| (what.to_string(), say(result)))
    .collect();
    checks.into()
}
