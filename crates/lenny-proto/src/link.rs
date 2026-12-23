//! The `lenny://` link: in the QR code, and as the answer to a discovery probe.

use std::fmt::Write;
use std::net::IpAddr;

use crate::PROTOCOL;

pub struct Link<'a> {
    /// Empty in a discovery answer: the sender's address is the host.
    pub hosts: &'a [IpAddr],
    pub port: u16,
    /// Only in the QR code.
    pub token: Option<&'a str>,
    /// SHA-256 of the PC's certificate, base64url without padding.
    pub fingerprint: &'a str,
    pub name: &'a str,
}

impl Link<'_> {
    pub fn to_uri(&self) -> String {
        let mut s = format!("lenny://c?v={PROTOCOL}&p={}&f={}", self.port, self.fingerprint);
        if !self.hosts.is_empty() {
            let hosts: Vec<_> = self.hosts.iter().map(IpAddr::to_string).collect();
            s += &format!("&h={}", hosts.join(","));
        }
        if let Some(token) = self.token {
            s += &format!("&t={token}");
        }
        s += "&n=";
        for b in self.name.bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                s.push(b as char);
            } else {
                let _ = write!(s, "%{b:02X}");
            }
        }
        s
    }
}
