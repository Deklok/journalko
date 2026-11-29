//! Sends one feedback report: a JSON body posted once to the feedback server.
use std::fmt;
use std::time::Duration;

use crate::riot::agent;

/// Why a report did not go out. The text is English, for logs; the window words the kind itself.
/// `Timeout` alone does not say "Couldn't send": the report may have arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    NoConnection,
    Timeout,
    TooMany,
    Server(u16),
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SendError::NoConnection => f.write_str("Couldn't send: no connection"),
            SendError::Timeout => f.write_str("No answer in 20 s; it may have gone through"),
            SendError::TooMany => f.write_str("Couldn't send: too many reports, try again in a minute"),
            SendError::Server(code) => write!(f, "Couldn't send: the server said {code}"),
        }
    }
}

/// Posts `body` to `url` once: verified TLS, no redirect, no proxy, `timeout` for the whole call.
/// Any 2xx is `Ok`; nothing is retried, so a timeout may still have delivered the report.
pub fn send(url: &str, body: &serde_json::Value, timeout: Duration) -> Result<(), SendError> {
    let reply = agent(false)
        .post(url)
        .header("Content-Type", "application/json")
        .config()
        .timeout_global(Some(timeout))
        .build()
        .send(body.to_string().as_bytes());
    match reply {
        Ok(resp) => match resp.status().as_u16() {
            200..=299 => Ok(()),
            429 => Err(SendError::TooMany),
            code => Err(SendError::Server(code)),
        },
        Err(ureq::Error::Timeout(_)) => Err(SendError::Timeout),
        Err(_) => Err(SendError::NoConnection),
    }
}
