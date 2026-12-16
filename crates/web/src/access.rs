//! The login: every request carries a token Cloudflare Access signed, and the token names an email.

use std::cell::RefCell;

use serde::Deserialize;
use serde_json::Value;

use crate::host::{Host, SigningKey};

pub struct Access {
    /// `https://<team>.cloudflareaccess.com`.
    pub team: String,
    /// The one application whose tokens count.
    pub audience: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denied {
    /// No token, or one that does not count. `.0` says why, with nothing of the token in it.
    Token(&'static str),
    /// The token could not be checked.
    Unavailable(String),
}

const KEYS_FOR_MS: i64 = 60 * 60 * 1000;
/// How far the signer's clock may run ahead.
const SKEW_S: i64 = 60;

/// The login's keys, kept for an hour.
#[derive(Default)]
pub struct KeyCache(RefCell<(Vec<SigningKey>, i64)>);

impl KeyCache {
    pub const fn new() -> KeyCache {
        KeyCache(RefCell::new((Vec::new(), 0)))
    }

    /// Asks for the keys again when they are old or none is `kid`.
    async fn find(&self, host: &impl Host, kid: &str) -> Result<Option<SigningKey>, Denied> {
        let found = |keys: &[SigningKey]| keys.iter().find(|k| k.kid == kid).cloned();
        let now = host.now_ms();
        let kept = {
            let (keys, at) = &*self.0.borrow();
            if now - at < KEYS_FOR_MS { found(keys) } else { None }
        };
        if kept.is_some() {
            return Ok(kept);
        }
        let keys = host.signing_keys().await.map_err(|e| Denied::Unavailable(e.to_string()))?;
        let key = found(&keys);
        *self.0.borrow_mut() = (keys, now);
        Ok(key)
    }
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: String,
}

/// The email, lower case, of whoever `token` was signed for.
pub async fn signed_in(host: &impl Host, access: &Access, keys: &KeyCache, token: Option<&str>) -> Result<String, Denied> {
    let token = token.ok_or(Denied::Token("no token"))?;
    let (signed, signature) = token.rsplit_once('.').ok_or(Denied::Token("not a token"))?;
    let (header, claims) = signed.split_once('.').ok_or(Denied::Token("not a token"))?;
    let header: Header = decoded(header)?;
    if header.alg != "RS256" {
        return Err(Denied::Token("another algorithm"));
    }
    let key = keys.find(host, &header.kid).await?.ok_or(Denied::Token("an unknown key"))?;
    let signature = base64url(signature).ok_or(Denied::Token("not a token"))?;
    let valid = host.rs256(&key, signed.as_bytes(), &signature).await.map_err(|e| Denied::Unavailable(e.to_string()))?;
    if !valid {
        return Err(Denied::Token("a bad signature"));
    }

    let claims: Value = decoded(claims)?;
    let now_s = host.now_ms() / 1000;
    if claims["iss"].as_str() != Some(access.team.as_str()) {
        return Err(Denied::Token("another login"));
    }
    let audience = &claims["aud"];
    let named = |v: &Value| v.as_str() == Some(access.audience.as_str());
    if !(named(audience) || audience.as_array().is_some_and(|all| all.iter().any(named))) {
        return Err(Denied::Token("another application"));
    }
    if claims["exp"].as_i64().is_none_or(|exp| exp <= now_s) {
        return Err(Denied::Token("expired"));
    }
    if claims["nbf"].as_i64().is_some_and(|nbf| nbf > now_s + SKEW_S) {
        return Err(Denied::Token("not valid yet"));
    }
    let email = claims["email"].as_str().unwrap_or_default().trim().to_lowercase();
    if email.is_empty() {
        return Err(Denied::Token("no email"));
    }
    Ok(email)
}

fn decoded<T: serde::de::DeserializeOwned>(part: &str) -> Result<T, Denied> {
    base64url(part).and_then(|bytes| serde_json::from_slice(&bytes).ok()).ok_or(Denied::Token("not a token"))
}

const URL_LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encoded(bytes: &[u8], letters: &[u8; 64]) -> String {
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let held = three.iter().fold(0u32, |held, b| (held << 8) | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..=three.len() {
            out.push(letters[(held >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

/// Base64 in the URL alphabet, without padding.
pub fn to_base64url(bytes: &[u8]) -> String {
    encoded(bytes, URL_LETTERS)
}

/// Base64 as HTTP Basic writes it.
pub fn to_base64(bytes: &[u8]) -> String {
    let mut out = encoded(bytes, LETTERS);
    out.extend(std::iter::repeat_n('=', (4 - out.len() % 4) % 4));
    out
}

/// Base64 as tokens write it: the URL alphabet, with or without its padding.
pub fn base64url(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut held, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        held = (held << 6) | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    (bits < 6).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testworld::{block_on, login, token, token_by, World, NOW_S};
    use serde_json::json;

    fn who(world: &World, keys: &KeyCache, token: &str) -> Result<String, Denied> {
        block_on(signed_in(world, &login(), keys, Some(token)))
    }

    fn refused(changed: Value) -> Denied {
        who(&World::new(), &KeyCache::new(), &token(changed)).unwrap_err()
    }

    #[test]
    fn web_gate_the_email_is_lower_case() {
        let email = who(&World::new(), &KeyCache::new(), &token(json!({ "email": "Ana@Example.com" })));
        assert_eq!(email, Ok("ana@example.com".into()));
    }

    #[test]
    fn web_gate_a_token_must_be_for_this_application_from_this_login_and_now() {
        assert_eq!(refused(json!({ "aud": ["that-app"] })), Denied::Token("another application"));
        assert_eq!(refused(json!({ "aud": null })), Denied::Token("another application"));
        assert_eq!(refused(json!({ "iss": "https://elsewhere.example" })), Denied::Token("another login"));
        assert_eq!(refused(json!({ "exp": NOW_S })), Denied::Token("expired"));
        assert_eq!(refused(json!({ "exp": null })), Denied::Token("expired"));
        assert_eq!(refused(json!({ "nbf": NOW_S + 61 })), Denied::Token("not valid yet"));
        assert_eq!(refused(json!({ "email": null })), Denied::Token("no email"));
    }

    #[test]
    fn web_gate_a_signature_must_hold() {
        let good = token(json!({}));
        let (signed, _) = good.rsplit_once('.').unwrap();
        let world = World::new();
        for (token, why) in [
            (format!("{signed}.YmFk"), "a bad signature"),
            (token_by("key-1", "HS256", json!({})), "another algorithm"),
            (signed.to_string(), "not a token"),
            ("abc".to_string(), "not a token"),
            ("a.b.c".to_string(), "not a token"),
        ] {
            assert_eq!(who(&world, &KeyCache::new(), &token), Err(Denied::Token(why)), "{token}");
        }
    }

    #[test]
    fn web_gate_keys_are_kept_an_hour_and_asked_again_for_an_unknown_one() {
        let (world, keys) = (World::new(), KeyCache::new());
        let asked = || world.key_requests.get();
        who(&world, &keys, &token(json!({}))).unwrap();
        who(&world, &keys, &token(json!({}))).unwrap();
        assert_eq!(asked(), 1);
        let unknown = token_by("key-2", "RS256", json!({}));
        assert_eq!(who(&world, &keys, &unknown), Err(Denied::Token("an unknown key")));
        assert_eq!(asked(), 2);
        world.now_ms.set(world.now_ms.get() + KEYS_FOR_MS);
        who(&world, &keys, &token(json!({ "exp": NOW_S + 9000 }))).unwrap();
        assert_eq!(asked(), 3);
    }

    #[test]
    fn web_gate_without_the_keys_no_one_is_refused_for_good() {
        let world = World::new();
        world.login_down.set(true);
        assert!(matches!(who(&world, &KeyCache::new(), &token(json!({}))), Err(Denied::Unavailable(_))));
    }

    #[test]
    fn base64url_reads_every_length() {
        for (text, bytes) in [("", &b""[..]), ("YQ", b"a"), ("YWI", b"ab"), ("YWJj", b"abc"), ("_-8=", &[255, 239])] {
            assert_eq!(base64url(text).as_deref(), Some(bytes), "{text}");
        }
        for (bytes, text) in [(&b""[..], ""), (b"a", "YQ=="), (b"ab", "YWI="), (b"abc", "YWJj"), (&[255, 239], "/+8=")] {
            assert_eq!(to_base64(bytes), text);
            assert_eq!(base64url(&to_base64url(bytes)).as_deref(), Some(bytes));
        }
        assert_eq!(base64url("a+b/"), None);
        assert_eq!(base64url("YWJjZ"), None);
    }
}
