//! Everything outside this code, as Cloudflare gives it.

use journal_store::db::{Row, Value};
use journal_store::{Result, StoreError};
use serde::Deserialize;
use wasm_bindgen::prelude::*;
use worker::wasm_bindgen_futures::JsFuture;
use worker::{Bucket, Date, Env, Fetch, Headers, Method, Request, RequestInit, SqlStorageValue, Storage, Stub, Url};

use super::db;
use crate::host::{Host, PlayerCall, RiotAnswer, RiotKey, SigningKey};
use crate::pace::{GateAnswer, GateAsk};
use crate::riot::escaped;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = crypto, js_name = getRandomValues)]
    fn get_random_values(bytes: &js_sys::Uint8Array);

    #[wasm_bindgen(js_namespace = AbortSignal, js_name = timeout)]
    fn after_ms(ms: u32) -> worker::web_sys::AbortSignal;

    #[wasm_bindgen(js_namespace = ["crypto", "subtle"], js_name = importKey, catch)]
    fn import_key(
        format: &str,
        key: &JsValue,
        algorithm: &JsValue,
        extractable: bool,
        usages: &JsValue,
    ) -> std::result::Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["crypto", "subtle"], js_name = digest, catch)]
    fn digest(algorithm: &str, data: &js_sys::Uint8Array) -> std::result::Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["crypto", "subtle"], js_name = sign, catch)]
    fn sign(algorithm: &JsValue, key: &JsValue, data: &js_sys::Uint8Array) -> std::result::Result<js_sys::Promise, JsValue>;

    #[wasm_bindgen(js_namespace = ["crypto", "subtle"], js_name = verify, catch)]
    fn verify(
        algorithm: &JsValue,
        key: &JsValue,
        signature: &js_sys::Uint8Array,
        data: &js_sys::Uint8Array,
    ) -> std::result::Result<js_sys::Promise, JsValue>;
}

const RS256: &str = r#"{"name":"RSASSA-PKCS1-v1_5","hash":"SHA-256"}"#;
const HMAC: &str = r#"{"name":"HMAC","hash":"SHA-256"}"#;

const RIOT: &str = "https://americas.api.riotgames.com";
const STARTGG: &str = "https://api.start.gg/gql/alpha";
/// Riot's games wait while start.gg is asked.
const STARTGG_WAIT_MS: u32 = 10_000;
/// Someone waits on the page while Riot's sign-in is asked.
const SIGN_IN_WAIT_MS: u32 = 10_000;
const SIGN_IN_SAID_NOTHING: &str = "no answer from Riot's sign-in";

/// Sends `init` to `url`, giving up after `wait_ms`. A failure says only `what`: the request can hold a key or a code.
async fn sent(url: &str, init: &RequestInit, wait_ms: u32, what: &str) -> Result<(u16, String)> {
    let no_answer = |_: worker::Error| StoreError::Other(what.into());
    let req = Request::new_with_init(url, init).map_err(no_answer)?;
    let mut answer = Fetch::Request(req).send_with_signal(&after_ms(wait_ms).into()).await.map_err(no_answer)?;
    Ok((answer.status_code(), answer.text().await.map_err(no_answer)?))
}

pub struct CloudHost {
    env: Env,
    /// The storage of the object this runs in, if it runs in one.
    storage: Option<Storage>,
}

impl CloudHost {
    pub fn new(env: Env) -> CloudHost {
        CloudHost { env, storage: None }
    }

    pub fn in_object(env: Env, storage: Storage) -> CloudHost {
        CloudHost { env, storage: Some(storage) }
    }

    fn matches(&self) -> Result<Bucket> {
        self.env.bucket("MATCHES").map_err(failed)
    }

    fn var(&self, name: &str) -> Result<String> {
        Ok(self.env.var(name).map_err(db::failed)?.to_string())
    }
}

impl Host for CloudHost {
    fn now_ms(&self) -> i64 {
        Date::now().as_millis() as i64
    }

    fn log(&self, line: &str) {
        worker::console_error!("{line}");
    }

    async fn signing_keys(&self) -> Result<Vec<SigningKey>> {
        #[derive(Deserialize)]
        struct Certs {
            keys: Vec<SigningKey>,
        }
        let url = format!("{}/cdn-cgi/access/certs", self.var("ACCESS_TEAM")?);
        let url = Url::parse(&url).map_err(|_| StoreError::Other("the login's address is wrong".into()))?;
        let mut answer = Fetch::Url(url).send().await.map_err(failed)?;
        if answer.status_code() != 200 {
            return Err(StoreError::Other(format!("the login's keys: {}", answer.status_code())));
        }
        Ok(answer.json::<Certs>().await.map_err(failed)?.keys)
    }

    async fn rs256(&self, key: &SigningKey, signed: &[u8], signature: &[u8]) -> Result<bool> {
        let jwk = serde_json::json!({ "kty": "RSA", "n": key.n, "e": key.e, "alg": "RS256", "ext": true });
        let algorithm = js(RS256)?;
        let key = import_key("jwk", &js(&jwk.to_string())?, &algorithm, false, &js(r#"["verify"]"#)?).map_err(thrown)?;
        let key = JsFuture::from(key).await.map_err(thrown)?;
        let valid = verify(&algorithm, &key, &signature.into(), &signed.into()).map_err(thrown)?;
        Ok(JsFuture::from(valid).await.map_err(thrown)?.is_truthy())
    }

    async fn index(&self, sql: &str, params: Vec<Value>) -> Result<Vec<Row>> {
        let index = self.env.d1("INDEX").map_err(failed)?;
        let params: Vec<JsValue> = params.iter().map(|p| db::param(p).into()).collect();
        let rows = index.prepare(sql).bind(&params).map_err(failed)?.raw_js_value().await.map_err(failed)?;
        rows.into_iter().map(row).collect()
    }

    async fn player(&self, call: PlayerCall) -> Result<serde_json::Value> {
        let journals = self.env.durable_object("JOURNALS").map_err(failed)?;
        ask(&journals.get_by_name(&call.player).map_err(failed)?, &call).await
    }

    async fn gate(&self, question: GateAsk) -> Result<GateAnswer> {
        let gate = self.env.durable_object("RIOT_GATE").map_err(failed)?;
        ask(&gate.get_by_name(question.door()).map_err(failed)?, &question).await
    }

    fn riot_key(&self, which: RiotKey) -> Option<String> {
        let name = match which {
            RiotKey::Current => "RIOT_KEY",
            RiotKey::Old => "RIOT_KEY_OLD",
        };
        self.var(name).ok().filter(|key| !key.is_empty())
    }

    async fn riot(&self, path: &str, key: RiotKey) -> Result<RiotAnswer> {
        // What went wrong is not passed on: it can hold the address, which holds the player's id.
        let no_answer = |_| StoreError::Other("no answer from Riot".into());
        let base = self.var("RIOT_BASE").unwrap_or_else(|_| RIOT.into());
        let headers = Headers::new();
        let key = self.riot_key(key).ok_or_else(|| StoreError::Other("that Riot key is not set".into()))?;
        headers.set("X-Riot-Token", &key).map_err(no_answer)?;
        let mut init = RequestInit::new();
        init.with_headers(headers);
        let req = Request::new_with_init(&format!("{base}{path}"), &init).map_err(no_answer)?;
        let mut answer = Fetch::Request(req).send().await.map_err(no_answer)?;
        let retry_after = answer.headers().get("Retry-After").map_err(no_answer)?;
        Ok(RiotAnswer {
            status: answer.status_code(),
            retry_after_s: retry_after.and_then(|s| s.parse().ok()),
            body: answer.text().await.map_err(no_answer)?,
        })
    }

    async fn post_form(&self, url: &str, form: &[(&str, &str)], authorization: Option<&str>) -> Result<(u16, String)> {
        // What went wrong can hold the code or the client's secret.
        let no_answer = |_| StoreError::Other(SIGN_IN_SAID_NOTHING.into());
        let headers = Headers::new();
        headers.set("Content-Type", "application/x-www-form-urlencoded").map_err(no_answer)?;
        if let Some(authorization) = authorization {
            headers.set("Authorization", authorization).map_err(no_answer)?;
        }
        let body: Vec<String> = form.iter().map(|(key, value)| format!("{}={}", escaped(key), escaped(value))).collect();
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_headers(headers).with_body(Some(body.join("&").into()));
        sent(url, &init, SIGN_IN_WAIT_MS, SIGN_IN_SAID_NOTHING).await
    }

    async fn get_bearer(&self, url: &str, token: &str) -> Result<(u16, String)> {
        let headers = Headers::new();
        headers.set("Authorization", &format!("Bearer {token}")).map_err(|_| StoreError::Other(SIGN_IN_SAID_NOTHING.into()))?;
        let mut init = RequestInit::new();
        init.with_headers(headers);
        sent(url, &init, SIGN_IN_WAIT_MS, SIGN_IN_SAID_NOTHING).await
    }

    async fn hmac(&self, key: &[u8], text: &[u8]) -> Result<Vec<u8>> {
        let algorithm = js(HMAC)?;
        let key = import_key("raw", &js_sys::Uint8Array::from(key).into(), &algorithm, false, &js(r#"["sign"]"#)?).map_err(thrown)?;
        let key = JsFuture::from(key).await.map_err(thrown)?;
        let signed = JsFuture::from(sign(&algorithm, &key, &text.into()).map_err(thrown)?).await.map_err(thrown)?;
        Ok(js_sys::Uint8Array::new(&signed).to_vec())
    }

    fn has_startgg(&self) -> bool {
        self.var("STARTGG_TOKEN").is_ok_and(|token| !token.is_empty())
    }

    async fn startgg(&self, query: &str, variables: serde_json::Value) -> Result<(u16, String)> {
        // What went wrong can hold the key or the player.
        let no_answer = |_| StoreError::Other("no answer".into());
        let headers = Headers::new();
        headers.set("Authorization", &format!("Bearer {}", self.var("STARTGG_TOKEN")?)).map_err(no_answer)?;
        headers.set("Content-Type", "application/json").map_err(no_answer)?;
        let body = serde_json::json!({ "query": query, "variables": variables }).to_string();
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_headers(headers).with_body(Some(body.into()));
        let base = self.var("STARTGG_BASE").unwrap_or_else(|_| STARTGG.into());
        sent(&base, &init, STARTGG_WAIT_MS, "no answer").await
    }

    async fn kept_match(&self, id: &str) -> Result<Option<String>> {
        let kept = self.matches()?.get(match_key(id)).execute().await.map_err(failed)?;
        match kept.as_ref().and_then(|object| object.body()) {
            Some(body) => body.text().await.map(Some).map_err(failed),
            None => Ok(None),
        }
    }

    async fn keep_match(&self, id: &str, json: &str) -> Result<()> {
        self.matches()?.put(match_key(id), json.to_string()).execute().await.map(drop).map_err(failed)
    }

    async fn drop_matches(&self, ids: &[String]) -> Result<()> {
        for some in ids.chunks(1_000) {
            let keys = some.iter().map(|id| match_key(id)).collect::<Vec<_>>();
            self.matches()?.delete_multiple(keys).await.map_err(failed)?;
        }
        Ok(())
    }

    async fn drop_every_match(&self) -> Result<()> {
        let matches = self.matches()?;
        loop {
            let listed = matches.list().prefix("m/").execute().await.map_err(failed)?;
            let keys: Vec<String> = listed.objects().iter().map(|object| object.key()).collect();
            if keys.is_empty() {
                return Ok(());
            }
            matches.delete_multiple(keys).await.map_err(failed)?;
        }
    }

    fn random(&self, n: usize) -> Vec<u8> {
        let bytes = js_sys::Uint8Array::new_with_length(n as u32);
        get_random_values(&bytes);
        bytes.to_vec()
    }

    async fn few(&self, what: &str, address: &str, most: usize) -> Result<Option<i64>> {
        let tries = self.env.durable_object("TRIES").map_err(failed)?;
        ask(&tries.get_by_name(&format!("{what} {address}")).map_err(failed)?, &most).await
    }

    async fn digest(&self, text: &str) -> Result<String> {
        let hash = digest("SHA-256", &text.as_bytes().into()).map_err(thrown)?;
        let hash = js_sys::Uint8Array::new(&JsFuture::from(hash).await.map_err(thrown)?);
        Ok(crate::pc::hex(&hash.to_vec()))
    }

    async fn wipe(&self) -> Result<()> {
        match &self.storage {
            Some(storage) => storage.delete_all().await.map_err(failed),
            None => Err(StoreError::Other("nothing to wipe here".into())),
        }
    }

    async fn wake(&self, at_ms: i64) -> Result<()> {
        let Some(storage) = &self.storage else { return Ok(()) };
        let set = storage.get_alarm().await.map_err(failed)?;
        if set.is_some_and(|set| set <= at_ms) {
            return Ok(());
        }
        storage.set_alarm((at_ms - self.now_ms()).max(0)).await.map_err(failed)
    }
}

/// Asks an object something, and reads what it answers.
async fn ask<A: serde::de::DeserializeOwned>(object: &Stub, question: &impl serde::Serialize) -> Result<A> {
    let body = serde_json::to_string(question).map_err(|e| StoreError::Other(e.to_string()))?;
    let mut init = RequestInit::new();
    init.with_method(Method::Post).with_body(Some(body.into()));
    let req = Request::new_with_init("https://object/", &init).map_err(failed)?;
    let mut answer = object.fetch_with_request(req).await.map_err(failed)?;
    if answer.status_code() != 200 {
        return Err(StoreError::Other(answer.text().await.map_err(failed)?));
    }
    answer.json().await.map_err(failed)
}

fn match_key(id: &str) -> String {
    format!("m/{id}.json")
}

/// One row of an index answer.
fn row(row: JsValue) -> Result<Row> {
    let columns: js_sys::Array = row.dyn_into().map_err(thrown)?;
    columns.iter().map(|v| db::value(SqlStorageValue::try_from(v).map_err(failed)?)).collect::<Result<_>>().map(Row)
}

fn js(json: &str) -> Result<JsValue> {
    js_sys::JSON::parse(json).map_err(thrown)
}

fn failed(e: worker::Error) -> StoreError {
    StoreError::Other(e.to_string())
}

fn thrown(e: JsValue) -> StoreError {
    StoreError::Other(format!("{e:?}"))
}
