//! One JSON question to a server of ours, and its answer.
use std::time::Duration;

use serde_json::Value;

use crate::feedback::SendError;
use crate::riot::agent;

/// The most of an answer that is read.
const ANSWER_MAX: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    /// `Null` when the answer is no JSON.
    pub body: Value,
}

/// Posts `body` to `url` once: verified TLS, no redirect, no proxy, `timeout` for the whole call. Any status is an
/// answer. `key` goes along as a bearer token.
pub fn post(url: &str, key: Option<&str>, body: &Value, timeout: Duration) -> Result<Reply, SendError> {
    let mut request = agent(false).post(url).header("Content-Type", "application/json");
    if let Some(key) = key {
        request = request.header("Authorization", format!("Bearer {key}"));
    }
    let reply = request.config().timeout_global(Some(timeout)).build().send(body.to_string().as_bytes());
    let mut reply = reply.map_err(|e| match e {
        ureq::Error::Timeout(_) => SendError::Timeout,
        _ => SendError::NoConnection,
    })?;
    let text = reply.body_mut().with_config().limit(ANSWER_MAX).read_to_string().unwrap_or_default();
    Ok(Reply { status: reply.status().as_u16(), body: serde_json::from_str(&text).unwrap_or_default() })
}
