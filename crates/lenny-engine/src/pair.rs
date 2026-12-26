//! Who may connect: the token of the QR code, the secrets of known phones.

use std::hint::black_box;
use std::time::{Duration, Instant};

use lenny_proto::PROTOCOL;
use lenny_proto::message::{ByeReason, Hello};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

const TOKEN_LIFE: Duration = Duration::from_secs(90);
/// A code scanned just before it is renewed still works.
const TOKEN_RENEW: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paired {
    pub id: String,
    pub name: String,
    /// SHA-256 of its secret. The secret itself is only on the phone.
    pub hash: String,
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// With a secret: a new pairing, the phone has to keep it.
    Welcome(Option<String>),
    Ask,
    Refuse(ByeReason),
}

#[derive(Default)]
pub struct Tokens(Vec<(String, Instant)>);

impl Tokens {
    /// The token for the QR code.
    pub fn current(&mut self, now: Instant) -> &str {
        self.0.retain(|(_, made)| now.duration_since(*made) < TOKEN_LIFE);
        if self.0.last().is_none_or(|(_, made)| now.duration_since(*made) >= TOKEN_RENEW) {
            self.0.push((random(16), now));
        }
        &self.0[self.0.len() - 1].0
    }

    fn take(&mut self, token: &str, now: Instant) -> bool {
        let found = self.0.iter().position(|(t, made)| same(t, token) && now.duration_since(*made) < TOKEN_LIFE);
        found.map(|i| self.0.remove(i)).is_some()
    }
}

/// A new pairing goes into `phones`.
pub fn judge(hello: &Hello, tokens: &mut Tokens, phones: &mut Vec<Paired>, now: Instant) -> Verdict {
    if hello.proto != PROTOCOL {
        return Verdict::Refuse(ByeReason::Version);
    }
    if hello.token.as_ref().is_some_and(|t| tokens.take(t, now)) {
        return Verdict::Welcome(Some(pair(hello, phones)));
    }
    if let Some(secret) = &hello.secret
        && let Some(known) = phones.iter_mut().find(|p| p.id == hello.id)
        && same(&known.hash, &hash(secret))
    {
        known.name.clone_from(&hello.name);
        return Verdict::Welcome(None);
    }
    // A wrong secret is no better than none: the phone was forgotten here, or lies.
    if hello.token.is_some() { Verdict::Refuse(ByeReason::Expired) } else { Verdict::Ask }
}

/// Gives the secret for the phone.
pub fn pair(hello: &Hello, phones: &mut Vec<Paired>) -> String {
    let secret = random(32);
    phones.retain(|p| p.id != hello.id);
    phones.push(Paired { id: hello.id.clone(), name: hello.name.clone(), hash: hash(&secret) });
    secret
}

pub fn hash(secret: &str) -> String {
    base64url(digest(&SHA256, secret.as_bytes()).as_ref())
}

pub fn random(bytes: usize) -> String {
    let mut b = vec![0; bytes];
    SystemRandom::new().fill(&mut b).expect("the system has random numbers");
    base64url(&b)
}

/// Takes the same time wherever the first difference is.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| black_box(d | (a ^ b))) == 0
}

/// Without padding.
pub fn base64url(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (0..3).fold(0, |n, i| n << 8 | *c.get(i).unwrap_or(&0) as usize);
        for i in 0..=c.len() {
            out.push(ABC[n >> (18 - 6 * i) & 63] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(token: Option<&str>, secret: Option<&str>) -> Hello {
        let (token, secret) = (token.map(Into::into), secret.map(Into::into));
        Hello { proto: PROTOCOL, id: "a".into(), name: "Phone".into(), app: "2".into(), token, secret, usb: false }
    }

    #[test]
    fn token_works_once_then_the_secret() {
        let (mut t, mut phones, now) = (Tokens::default(), vec![], Instant::now());
        let token = t.current(now).to_owned();
        let Verdict::Welcome(Some(secret)) = judge(&hello(Some(&token), None), &mut t, &mut phones, now) else {
            panic!("the token is good");
        };
        let again = judge(&hello(Some(&token), None), &mut t, &mut phones, now);
        assert_eq!(again, Verdict::Refuse(ByeReason::Expired));
        assert_ne!(t.current(now), token);

        assert!(!phones[0].hash.contains(&secret), "only the hash is kept");
        assert_eq!(judge(&hello(None, Some(&secret)), &mut t, &mut phones, now), Verdict::Welcome(None));
        // The used token does not lock a paired phone out.
        assert_eq!(judge(&hello(Some(&token), Some(&secret)), &mut t, &mut phones, now), Verdict::Welcome(None));
        assert_eq!(judge(&hello(None, Some("wrong")), &mut t, &mut phones, now), Verdict::Ask);
        phones.clear();
        assert_eq!(judge(&hello(None, Some(&secret)), &mut t, &mut phones, now), Verdict::Ask);
    }

    #[test]
    fn token_is_renewed_before_it_expires() {
        let (mut t, mut phones, t0) = (Tokens::default(), vec![], Instant::now());
        let at = |s| t0 + Duration::from_secs(s);
        let first = t.current(t0).to_owned();
        assert_eq!(t.current(at(59)), first);
        let second = t.current(at(61)).to_owned();
        assert_ne!(second, first);
        let late = judge(&hello(Some(&first), None), &mut t, &mut phones, at(90));
        assert_eq!(late, Verdict::Refuse(ByeReason::Expired));
        let good = judge(&hello(Some(&second), None), &mut t, &mut phones, at(90));
        assert!(matches!(good, Verdict::Welcome(Some(_))));
    }

    #[test]
    fn other_version_is_refused_first() {
        let mut h = hello(None, None);
        h.proto += 1;
        let verdict = judge(&h, &mut Tokens::default(), &mut vec![], Instant::now());
        assert_eq!(verdict, Verdict::Refuse(ByeReason::Version));
    }

    #[test]
    fn base64url_has_no_padding() {
        assert_eq!(base64url(b"\xff\xfe"), "__4");
        assert_eq!(base64url(b"foobar"), "Zm9vYmFy");
        assert_eq!(random(16).len(), 22);
    }
}
