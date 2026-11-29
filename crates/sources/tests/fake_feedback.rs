//! The feedback sender against a local fake server: what it sends and how each answer reads.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use journal_sources::feedback::{send, SendError};

/// One received request: content type and body.
type Seen = Arc<Mutex<Vec<(Option<String>, String)>>>;

/// A server answering every POST with `status` after `delay`.
fn fake(status: u16, delay: Duration) -> (String, Seen, Arc<tiny_http::Server>) {
    let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let url = format!("http://{}/", server.server_addr().to_ip().unwrap());
    let seen: Seen = Arc::default();
    let (srv, log) = (server.clone(), seen.clone());
    std::thread::spawn(move || {
        for mut req in srv.incoming_requests() {
            let kind = req
                .headers()
                .iter()
                .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("content-type"))
                .map(|h| h.value.as_str().to_string());
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            log.lock().unwrap().push((kind, body));
            std::thread::sleep(delay);
            let _ = req.respond(tiny_http::Response::from_string("{\"ok\":true}").with_status_code(status));
        }
    });
    (url, seen, server)
}

fn body() -> serde_json::Value {
    serde_json::json!({ "v": 1, "message": "it crashed", "app": "0.9.2" })
}

#[test]
fn fb_result_200_is_sent_with_the_json_body() {
    let (url, seen, _server) = fake(200, Duration::ZERO);
    assert_eq!(send(&url, &body(), Duration::from_secs(5)), Ok(()));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "one try");
    assert_eq!(seen[0].0.as_deref(), Some("application/json"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&seen[0].1).unwrap(), body());
}

#[test]
fn fb_result_429_says_too_many_reports() {
    let (url, _seen, _server) = fake(429, Duration::ZERO);
    let err = send(&url, &body(), Duration::from_secs(5)).unwrap_err();
    assert_eq!(err, SendError::TooMany, "429 says too many reports");
    assert_eq!(err.to_string(), "Couldn't send: too many reports, try again in a minute");
}

#[test]
fn fb_result_another_status_names_its_code() {
    let (url, seen, _server) = fake(500, Duration::ZERO);
    let err = send(&url, &body(), Duration::from_secs(5)).unwrap_err();
    assert_eq!(err, SendError::Server(500));
    assert_eq!(err.to_string(), "Couldn't send: the server said 500");
    assert_eq!(seen.lock().unwrap().len(), 1, "no retry");
}

#[test]
fn fb_result_a_slow_server_is_a_timeout() {
    let (url, _seen, _server) = fake(200, Duration::from_secs(3));
    let err = send(&url, &body(), Duration::from_millis(300)).unwrap_err();
    assert_eq!(err, SendError::Timeout);
    assert_eq!(err.to_string(), "No answer in 20 s; it may have gone through");
}

#[test]
fn fb_result_nobody_listening_is_no_connection() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let err = send(&format!("http://127.0.0.1:{port}/"), &body(), Duration::from_secs(5)).unwrap_err();
    assert_eq!(err, SendError::NoConnection);
    assert_eq!(err.to_string(), "Couldn't send: no connection");
}
