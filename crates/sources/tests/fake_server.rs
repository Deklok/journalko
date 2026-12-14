//! A question to a server of ours against a local one: what goes out, and how each answer reads.
use std::time::Duration;

use journal_sources::feedback::SendError;
use journal_sources::server::{post, Reply};
use serde_json::{json, Value};

const A_WHILE: Duration = Duration::from_secs(5);
const MOST: u64 = 64;

/// Key, content type, body.
type Asked = (Option<String>, Option<String>, String);

/// Answers one call with `status` and `body`; the thread ends with what it was asked.
fn fake(status: u16, body: impl Into<String>) -> (String, std::thread::JoinHandle<Asked>) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/pc/v1/sets", server.server_addr().to_ip().unwrap());
    let body = body.into();
    let asked = std::thread::spawn(move || {
        let mut ask = server.recv().unwrap();
        let header = |name: &'static str| ask.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string());
        let (key, kind) = (header("Authorization"), header("Content-Type"));
        let mut text = String::new();
        ask.as_reader().read_to_string(&mut text).unwrap();
        ask.respond(tiny_http::Response::from_string(body).with_status_code(status)).unwrap();
        (key, kind, text)
    });
    (url, asked)
}

#[test]
fn an_answer_is_its_status_and_its_json() {
    let (url, asked) = fake(200, r#"{"whose":"yours"}"#);
    let sent = json!({ "sets": [] });
    assert_eq!(post(&url, Some("the key"), &sent, A_WHILE, MOST), Ok(Reply { status: 200, body: json!({ "whose": "yours" }) }));
    let (key, kind, text) = asked.join().unwrap();
    assert_eq!((key.as_deref(), kind.as_deref()), (Some("Bearer the key"), Some("application/json")));
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), sent);
}

#[test]
fn a_refusal_is_an_answer_too_and_no_key_sends_no_header() {
    let (url, asked) = fake(401, "not json");
    assert_eq!(post(&url, None, &json!({}), A_WHILE, MOST), Ok(Reply { status: 401, body: Value::Null }));
    assert_eq!(asked.join().unwrap().0, None);
}

#[test]
fn nobody_listening_is_no_connection() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert_eq!(post(&format!("http://127.0.0.1:{port}/"), None, &json!({}), A_WHILE, MOST), Err(SendError::NoConnection));
}

/// PST-big: each question says how much of an answer it reads.
#[test]
fn pst_big_an_answer_that_is_too_long_is_none() {
    let long = json!({ "whose": "y".repeat(64) });
    for (most, body) in [(MOST, Value::Null), (2 * MOST, long.clone())] {
        let (url, asked) = fake(200, long.to_string());
        assert_eq!(post(&url, None, &json!({}), A_WHILE, most), Ok(Reply { status: 200, body }));
        asked.join().unwrap();
    }
}
