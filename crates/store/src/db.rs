//! The database as the store sees it: a few calls any SQLite can answer, whatever host it runs in.
//!
//! What a host may lack is not here: a statement never runs a pragma, makes a temporary object or
//! opens a transaction in SQL text, and parameters bind by position (`?1`), never by name.

use crate::{Result, StoreError};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
}

/// One row of an answer, its columns in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Row(pub Vec<Value>);

/// What a host implements. The store calls it through the methods of `dyn Db` below.
pub trait Db {
    /// Runs one statement that answers no rows; how many rows it changed.
    fn run(&self, sql: &str, params: &[Value]) -> Result<usize>;
    /// Runs one query, handing each row to `row` in order; stops at the first error.
    fn each_row(&self, sql: &str, params: &[Value], row: &mut dyn FnMut(Row) -> Result<()>) -> Result<()>;
    /// Runs several statements with no parameters.
    fn run_script(&self, sql: &str) -> Result<()>;
    /// Calls `work` once, in a transaction: when it fails, nothing it wrote stays. Batches nest, and
    /// an inner one that fails undoes only itself.
    fn batch(&self, work: &mut dyn FnMut() -> Result<()>) -> Result<()>;
}

impl<'d> dyn Db + 'd {
    pub fn execute(&self, sql: &str, params: impl Params) -> Result<usize> {
        self.run(sql, &params.values())
    }

    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        self.run_script(sql)
    }

    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>> {
        Ok(Statement { db: self, sql: sql.to_string() })
    }

    /// Every row of the answer.
    pub fn rows<T>(&self, sql: &str, params: impl Params, one: impl FnMut(&Row) -> Result<T>) -> Result<Vec<T>> {
        self.prepare(sql)?.query_map(params, one)?.collect()
    }

    /// The first row of the answer; `StoreError::NoRow` when there is none.
    pub fn query_row<T>(&self, sql: &str, params: impl Params, one: impl FnOnce(&Row) -> Result<T>) -> Result<T> {
        self.prepare(sql)?.query_row(params, one)
    }
}

pub struct Statement<'d> {
    db: &'d (dyn Db + 'd),
    sql: String,
}

impl Statement<'_> {
    pub fn execute(&mut self, params: impl Params) -> Result<usize> {
        self.db.run(&self.sql, &params.values())
    }

    /// Hands each row of the answer to `one` as it is read; stops at the first error.
    pub fn for_each(&mut self, params: impl Params, mut one: impl FnMut(&Row) -> Result<()>) -> Result<()> {
        self.db.each_row(&self.sql, &params.values(), &mut |row| one(&row))
    }

    pub fn query_map<T>(
        &mut self,
        params: impl Params,
        mut one: impl FnMut(&Row) -> Result<T>,
    ) -> Result<std::vec::IntoIter<Result<T>>> {
        let mut mapped = Vec::new();
        self.for_each(params, |row| {
            mapped.push(one(row));
            Ok(())
        })?;
        Ok(mapped.into_iter())
    }

    pub fn query_row<T>(&mut self, params: impl Params, one: impl FnOnce(&Row) -> Result<T>) -> Result<T> {
        let mut first = None;
        self.db.each_row(&self.sql, &params.values(), &mut |row| {
            first.get_or_insert(row);
            Ok(())
        })?;
        one(&first.ok_or(StoreError::NoRow)?)
    }
}

impl Row {
    pub fn get<I: Column, T: FromValue>(&self, column: I) -> Result<T> {
        let column = column.index();
        let value = self.0.get(column).ok_or_else(|| StoreError::Db(format!("no column {column}")))?;
        T::from_value(value).ok_or_else(|| StoreError::Db(format!("column {column} holds another type")))
    }
}

/// Only `usize`: a trait so that `get::<_, T>(0)` names its type the way rusqlite's does.
pub trait Column {
    fn index(self) -> usize;
}

impl Column for usize {
    fn index(self) -> usize {
        self
    }
}

pub trait OptionalExtension<T> {
    /// `None` for an answer with no row.
    fn optional(self) -> Result<Option<T>>;
}

impl<T> OptionalExtension<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(StoreError::NoRow) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

pub trait ToValue {
    fn to_value(&self) -> Value;
}

pub trait FromValue: Sized {
    /// `None` when the value is of another type, or too big for this one.
    fn from_value(value: &Value) -> Option<Self>;
}

macro_rules! integers {
    ($($t:ty),*) => {$(
        impl FromValue for $t {
            fn from_value(value: &Value) -> Option<Self> {
                match value {
                    Value::Integer(n) => <$t>::try_from(*n).ok(),
                    _ => None,
                }
            }
        }
    )*};
}
integers!(i64, u64, u32, u8);

macro_rules! integer_params {
    ($($t:ty),*) => {$(
        impl ToValue for $t {
            fn to_value(&self) -> Value {
                Value::Integer(i64::from(*self))
            }
        }
    )*};
}
// A boolean goes in as 0 or 1: not every host takes one as a parameter.
integer_params!(i64, u32, u8, bool);

impl FromValue for bool {
    fn from_value(value: &Value) -> Option<Self> {
        i64::from_value(value).map(|n| n != 0)
    }
}

impl FromValue for f64 {
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Real(x) => Some(*x),
            Value::Integer(n) => Some(*n as f64),
            _ => None,
        }
    }
}

impl FromValue for String {
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Text(text) => Some(text.clone()),
            _ => None,
        }
    }
}

impl<T: FromValue> FromValue for Option<T> {
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Null => Some(None),
            value => T::from_value(value).map(Some),
        }
    }
}

impl ToValue for str {
    fn to_value(&self) -> Value {
        Value::Text(self.to_string())
    }
}

impl ToValue for String {
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
}

impl<T: ToValue> ToValue for Option<T> {
    fn to_value(&self) -> Value {
        self.as_ref().map_or(Value::Null, ToValue::to_value)
    }
}

impl<T: ToValue + ?Sized> ToValue for &T {
    fn to_value(&self) -> Value {
        (**self).to_value()
    }
}

/// A statement's parameters: `[]`, `[one]`, or `params![a, b]`.
pub trait Params {
    fn values(self) -> Vec<Value>;
}

impl Params for [&str; 0] {
    fn values(self) -> Vec<Value> {
        Vec::new()
    }
}

impl<T: ToValue> Params for [T; 1] {
    fn values(self) -> Vec<Value> {
        vec![self[0].to_value()]
    }
}

impl<T: ToValue> Params for [T; 2] {
    fn values(self) -> Vec<Value> {
        self.iter().map(ToValue::to_value).collect()
    }
}

impl Params for Vec<Value> {
    fn values(self) -> Vec<Value> {
        self
    }
}

macro_rules! params {
    ($($value:expr),* $(,)?) => {
        vec![$($crate::db::ToValue::to_value(&$value)),*]
    };
}
pub(crate) use params;

#[cfg(feature = "files")]
mod sqlite {
    use rusqlite::types::{ToSqlOutput, ValueRef};
    use rusqlite::{params_from_iter, Connection};

    use super::{Db, Row, Value};
    use crate::{Result, StoreError};

    impl rusqlite::ToSql for Value {
        fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
            Ok(ToSqlOutput::Borrowed(match self {
                Value::Null => ValueRef::Null,
                Value::Integer(n) => ValueRef::Integer(*n),
                Value::Real(x) => ValueRef::Real(*x),
                Value::Text(text) => ValueRef::Text(text.as_bytes()),
            }))
        }
    }

    fn value(column: ValueRef<'_>) -> Result<Value> {
        Ok(match column {
            ValueRef::Null => Value::Null,
            ValueRef::Integer(n) => Value::Integer(n),
            ValueRef::Real(x) => Value::Real(x),
            ValueRef::Text(_) => Value::Text(column.as_str().map_err(|e| StoreError::Db(e.to_string()))?.to_string()),
            ValueRef::Blob(_) => return Err(StoreError::Db("a column holds bytes".into())),
        })
    }

    impl Db for Connection {
        fn run(&self, sql: &str, params: &[Value]) -> Result<usize> {
            Ok(self.prepare_cached(sql)?.execute(params_from_iter(params))?)
        }

        fn each_row(&self, sql: &str, params: &[Value], row: &mut dyn FnMut(Row) -> Result<()>) -> Result<()> {
            let mut statement = self.prepare_cached(sql)?;
            let columns = statement.column_count();
            let mut rows = statement.query(params_from_iter(params))?;
            while let Some(found) = rows.next()? {
                row(Row((0..columns).map(|i| value(found.get_ref(i)?)).collect::<Result<_>>()?))?;
            }
            Ok(())
        }

        fn run_script(&self, sql: &str) -> Result<()> {
            Ok(self.execute_batch(sql)?)
        }

        /// A savepoint, so batches nest.
        fn batch(&self, work: &mut dyn FnMut() -> Result<()>) -> Result<()> {
            self.execute_batch("SAVEPOINT batch")?;
            match work() {
                Ok(()) => Ok(self.execute_batch("RELEASE batch")?),
                Err(e) => {
                    // The original error is the one worth reporting.
                    let _ = self.execute_batch("ROLLBACK TO batch; RELEASE batch");
                    Err(e)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use journal_core::ids::LogTime;
    use rusqlite::Connection;

    use super::*;
    use crate::journal::Journal;
    use crate::testdata::*;
    use crate::views::{CharSort, HistoryFilter, HomeWindow, Reader, RivalSort};

    fn numbers(db: &dyn Db) -> Vec<i64> {
        let mut statement = db.prepare("SELECT n FROM t ORDER BY n").unwrap();
        let rows = statement.query_map([], |r| r.get(0)).unwrap();
        rows.map(|n| n.unwrap()).collect()
    }

    fn with_table() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE t(n INTEGER PRIMARY KEY)").unwrap();
        conn
    }

    /// ONE-db: a batch is all of its work or none of it, and an inner one that fails undoes only itself.
    #[test]
    fn one_db_a_batch_is_all_or_nothing_and_nests() {
        let conn = with_table();
        let db: &dyn Db = &conn;
        let add = |n: i64| db.execute("INSERT INTO t VALUES (?1)", [n]);
        let failed = db.batch(&mut || {
            add(1)?;
            add(2)?;
            add(2).map(|_| ())
        });
        assert!(failed.unwrap_err().to_string().contains("UNIQUE"), "the work's own error is the one reported");
        assert_eq!(numbers(db), [0i64; 0], "a failed batch leaves nothing");

        db.batch(&mut || {
            add(1)?;
            let inner = db.batch(&mut || {
                add(2)?;
                add(1).map(|_| ())
            });
            assert!(inner.is_err());
            add(3).map(|_| ())
        })
        .unwrap();
        assert_eq!(numbers(db), [1, 3], "the inner batch undid only itself");
    }

    /// ONE-db: a value comes back as it went in, and one of another type is an error, never a default.
    #[test]
    fn one_db_values_keep_their_type() {
        let conn = Connection::open_in_memory().unwrap();
        let db: &dyn Db = &conn;
        let row = |r: &Row| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?));
        let none: Option<String> = None;
        let got = db.query_row("SELECT ?1, ?2, ?3, ?4", params![i64::MIN, true, "\u{e1}", none], row).unwrap();
        assert_eq!(got, (i64::MIN, true, "\u{e1}".to_string(), None));
        for (sql, why) in [("SELECT 'a'", "text as a number"), ("SELECT NULL", "nothing as a number"), ("SELECT -1", "below zero")] {
            assert!(db.query_row(sql, [], |r| r.get::<_, u32>(0)).is_err(), "{why}");
        }
        assert!(matches!(db.query_row("SELECT 1 WHERE 0", [], |r| r.get::<_, i64>(0)), Err(StoreError::NoRow)));
        assert_eq!(db.query_row("SELECT 1 WHERE 0", [], |r| r.get::<_, i64>(0)).optional().unwrap(), None);
        assert!(db.query_row("SELECT * FROM missing", [], |r| r.get::<_, i64>(0)).optional().is_err(), "a failed query is not an empty one");
    }

    fn fill(j: &mut Journal) {
        j.put_run("r", LogTime(DAY), false).unwrap();
        j.set_run_facts("r", None, Some("me")).unwrap();
        play_set(j, "s1", DAY, &[rec("g1", "s1", ["lux", "thresh"], ["akali", "yasuo"], true, 100)], true);
        play_set(j, "s2", 2 * DAY, &[rec("g2", "s2", ["lux", "thresh"], ["vi", "ekko"], false, 90)], true);
        j.batch(|j| j.settle_accounts()).unwrap();
    }

    fn shown(reader: &Reader) -> Vec<serde_json::Value> {
        let now = LogTime(3 * DAY);
        let window = HomeWindow { today: (2 * DAY, 3 * DAY), week: (0..8).map(|i| i * DAY).collect() };
        let lux = HistoryFilter { character: Some("lux".into()), mine: true, ..HistoryFilter::default() };
        vec![
            serde_json::to_value(reader.history_page(None, 10, now, &HistoryFilter::default()).unwrap()).unwrap(),
            serde_json::to_value(reader.history_page(Some(2 * DAY), 10, now, &lux).unwrap()).unwrap(),
            serde_json::to_value(reader.set_detail("s1").unwrap()).unwrap(),
            serde_json::to_value(reader.home(&window, None, now).unwrap()).unwrap(),
            serde_json::to_value(reader.characters(CharSort::Games, None).unwrap()).unwrap(),
            serde_json::to_value(reader.rivals(RivalSort::Games, true, None, None).unwrap()).unwrap(),
            serde_json::to_value(reader.accounts().unwrap()).unwrap(),
            serde_json::to_value(reader.account().unwrap()).unwrap(),
        ]
    }

    /// ONE-db: a journal in a database the host opened, read with no account views, shows what the same journal
    /// in its file shows.
    #[test]
    fn one_db_an_open_database_shows_what_the_file_shows() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("journal.db");
        fill(&mut Journal::create(&path).unwrap());
        let file = Reader::open(&path).unwrap().unwrap();

        let db: Rc<dyn Db> = Rc::new(Connection::open_in_memory().unwrap());
        assert!(Journal::over(Rc::clone(&db)).is_none() && Reader::over(Rc::clone(&db)).is_none(), "an empty database is no journal");
        fill(&mut Journal::create_over(Rc::clone(&db)).unwrap());
        assert!(Journal::over(Rc::clone(&db)).is_some());
        let open = Reader::over(db).unwrap();

        let shown_by_file = shown(&file);
        assert_eq!(shown_by_file[0]["rows"].as_array().unwrap().len(), 2, "the journal has something to show");
        assert_eq!(shown(&open), shown_by_file);
    }
}
