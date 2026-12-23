//! Files in the data folder: the certificate, known phones, the output format.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
use ring::digest::{SHA256, digest};
use rustls::ServerConfig;
use rustls::pki_types::PrivatePkcs8KeyDer;
use serde::{Deserialize, Serialize};

use crate::Output;
use crate::pair::{Paired, base64url};
use crate::tls::provider;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub output: Output,
    pub phones: Vec<Paired>,
}

pub struct Store {
    dir: PathBuf,
    pub saved: Saved,
    on_disk: Saved,
}

impl Store {
    pub fn open(dir: &Path) -> Self {
        let saved: Saved = match fs::read(dir.join("state.json")) {
            Ok(json) => serde_json::from_slice(&json).unwrap_or_else(|e| {
                log::error!("state.json is damaged, starting with an empty one: {e}");
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        Self { dir: dir.into(), on_disk: saved.clone(), saved }
    }

    pub fn save(&mut self) -> io::Result<()> {
        if self.saved != self.on_disk {
            write_private(&self.dir.join("state.json"), &serde_json::to_vec_pretty(&self.saved)?)?;
            self.on_disk.clone_from(&self.saved);
        }
        Ok(())
    }
}

pub struct Identity {
    pub tls: Arc<ServerConfig>,
    pub fingerprint: String,
}

/// The certificate phones have pinned. Made at the first start.
/// The second value says why it could not be kept.
pub fn identity(dir: &Path) -> (Identity, Option<io::Error>) {
    let path = dir.join("identity.json");
    let old = fs::read(&path).ok().and_then(|b| serde_json::from_slice::<(Vec<u8>, Vec<u8>)>(&b).ok());
    if let Some(id) = old.and_then(|(cert, key)| server_config(cert, key).ok()) {
        return (id, None);
    }
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).expect("P-256 key");
    let cert = CertificateParams::new(vec!["lenny".into()])
        .and_then(|p| p.self_signed(&key))
        .expect("self-signed certificate");
    let pair = (cert.der().to_vec(), key.serialize_der());
    let saved = serde_json::to_vec(&pair).map_err(io::Error::from).and_then(|json| write_private(&path, &json));
    (server_config(pair.0, pair.1).expect("a new certificate is valid"), saved.err())
}

fn server_config(cert: Vec<u8>, key: Vec<u8>) -> Result<Identity, rustls::Error> {
    let fingerprint = base64url(digest(&SHA256, &cert).as_ref());
    let mut tls = ServerConfig::builder_with_provider(provider().into())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![cert.into()], PrivatePkcs8KeyDer::from(key).into())?;
    // Phones never read them on the video connection, and unread bytes at close reset it.
    tls.send_tls13_tickets = 0;
    Ok(Identity { tls: tls.into(), fingerprint })
}

/// Only the owner may read it. The old file stays whole when this fails.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file: File = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_state_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("lenny-store-{}", crate::pair::random(6)));
        let (first, problem) = identity(&dir);
        assert!(problem.is_none());
        assert_eq!(identity(&dir).0.fingerprint, first.fingerprint);

        let mut store = Store::open(&dir);
        store.saved.output.w = 1280;
        store.saved.phones.push(Paired { id: "a".into(), name: "A".into(), hash: "h".into() });
        store.save().unwrap();
        assert_eq!(Store::open(&dir).saved, store.saved);
        #[cfg(unix)]
        for f in ["identity.json", "state.json"] {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(dir.join(f)).unwrap().permissions().mode() & 0o777, 0o600);
        }

        fs::write(dir.join("state.json"), "{ damaged").unwrap();
        assert_eq!(Store::open(&dir).saved, Saved::default());
        fs::remove_dir_all(dir).unwrap();
    }
}
