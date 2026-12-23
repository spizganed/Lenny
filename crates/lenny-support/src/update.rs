//! Update check and self-update.
//!
//! The check reads the releases on GitHub and sends nothing but the name and
//! version of the app. An AppImage, an unpacked archive and the Windows
//! installer can update themselves: `SHA256SUMS` must carry a good signature
//! and name the hash of the download. All others get told what to do.

use std::fmt;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::about::{RELEASES, VERSION};

const API: &str = "https://api.github.com/repos/spizganed/Lenny";
const DAY: u64 = 24 * 60 * 60;
const SUMS: &str = "SHA256SUMS";
/// The raw 64-byte Ed25519 signature of `SHA256SUMS`.
const SUMS_SIG: &str = "SHA256SUMS.sig";
/// The raw 32-byte Ed25519 public key for [`SUMS_SIG`].
/// TODO(owner): the file is empty until there is a key (packaging/README.md). Until then nothing updates itself.
const UPDATE_KEY: &[u8] = include_bytes!("update_key.bin");
const MAX_DOWNLOAD: u64 = 1 << 30;
/// Only the `.tar.gz` has this file, next to the program.
const ARCHIVE_MARK: &str = "lenny-archive.txt";

/// How this Lenny was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// The `.AppImage` file.
    AppImage(PathBuf),
    /// The folder of the unpacked `.tar.gz`.
    Archive(PathBuf),
    /// deb, rpm or AUR.
    Package,
    /// The installer for Windows.
    Windows,
    /// Built from source.
    Source,
}

impl InstallKind {
    pub fn here() -> Self {
        let dir = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf())).unwrap_or_default();
        let var = |name| std::env::var_os(name).map(PathBuf::from);
        Self::detect(&dir, var("APPIMAGE"), var("APPDIR"), |name| dir.join(name).is_file())
    }

    fn detect(dir: &Path, image: Option<PathBuf>, mount: Option<PathBuf>, has: impl Fn(&str) -> bool) -> Self {
        // A terminal that is an AppImage hands its variables to all it starts. An update must not replace that file.
        if let (Some(image), Some(mount)) = (image, mount)
            && dir.starts_with(mount)
        {
            return Self::AppImage(image);
        }
        if has("unins000.exe") {
            Self::Windows
        } else if has(ARCHIVE_MARK) {
            Self::Archive(dir.into())
        } else if dir.starts_with("/usr") {
            Self::Package
        } else {
            Self::Source
        }
    }

    /// [`install`] can work. If not, show [`InstallKind::how_to_update`].
    pub fn updates_itself(&self) -> bool {
        UPDATE_KEY.len() == 32 && self.asset("").is_some()
    }

    /// A command for the terminal, or a sentence.
    pub fn how_to_update(&self, release: &Release) -> String {
        let os = fs::read_to_string("/etc/os-release").unwrap_or_default();
        let command = if *self == Self::Package { package_command(&os, release) } else { None };
        command.unwrap_or_else(|| format!("Get it from {}", release.page))
    }

    /// What to start after [`install`]. On Windows the installer does it.
    pub fn program(&self) -> Option<PathBuf> {
        match self {
            Self::AppImage(file) => Some(file.clone()),
            Self::Archive(dir) => Some(dir.join("lenny")),
            _ => None,
        }
    }

    /// The release file for this install, as packaging/ names it.
    fn asset(&self, version: &str) -> Option<String> {
        match self {
            Self::AppImage(_) => Some(format!("Lenny-{version}-x86_64.AppImage")),
            Self::Archive(_) => Some(format!("lenny-{version}-x86_64-linux.tar.gz")),
            Self::Windows => Some(format!("Lenny-{version}-windows-x64-setup.exe")),
            _ => None,
        }
    }
}

impl fmt::Display for InstallKind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::AppImage(_) => "AppImage",
            Self::Archive(_) => "tar.gz",
            Self::Package => "package",
            Self::Windows => "Windows installer",
            Self::Source => "own build",
        })
    }
}

/// The command that installs the package of `release` over the old one.
fn package_command(os_release: &str, release: &Release) -> Option<String> {
    let ids: Vec<_> = os_release
        .lines()
        .filter_map(|l| l.strip_prefix("ID=").or(l.strip_prefix("ID_LIKE=")))
        .flat_map(|v| v.trim_matches('"').split(' '))
        .collect();
    // One word for the shell: the text comes from the network.
    let url = |end: &str| {
        let asset = release.assets.iter().find(|a| a.name.ends_with(end))?;
        Some(format!("'{}'", asset.url.replace('\'', "'\\''")))
    };
    if ids.contains(&"arch") {
        Some("Update lenny-bin or lenny-git with your AUR helper".into())
    } else if ids.contains(&"debian") || ids.contains(&"ubuntu") {
        Some(format!(
            "cd \"$(mktemp -d)\" && curl -fLo lenny.deb {} && sudo apt install ./lenny.deb",
            url("_amd64.deb")?
        ))
    } else if ids.contains(&"fedora") {
        Some(format!("sudo dnf install {}", url(".x86_64.rpm")?))
    } else {
        None
    }
}

/// `2.1.0`, `v2.1.0` or `2.1.0-rc.1`. Only stable releases are offered, so
/// all that counts of a pre-release is that it comes before its release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version([u64; 3], bool);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let (numbers, stable) = text.split_once('-').map_or((text, true), |(numbers, _)| (numbers, false));
        let numbers: Vec<u64> = numbers.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
        Some(Self(numbers.try_into().ok()?, stable))
    }
}

/// A newer Lenny.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Plain text.
    pub notes: String,
    /// The web page.
    pub page: String,
    assets: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Asset {
    name: String,
    #[serde(rename = "browser_download_url")]
    url: String,
}

#[derive(Deserialize)]
struct Raw {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    html_url: String,
    assets: Vec<Asset>,
}

/// It is time for the daily check. Both in seconds since 1970; a clock that
/// went back counts too.
pub fn due(last: u64, now: u64) -> bool {
    last > now || now - last >= DAY
}

/// Asks GitHub for a newer stable release. Blocks.
pub fn check() -> Result<Option<Release>, String> {
    check_at(API, VERSION)
}

/// The list and not `releases/latest`: that one can be a late fix of the v1
/// line, and would hide the newest v2.
fn check_at(api: &str, current: &str) -> Result<Option<Release>, String> {
    let list = get(&format!("{api}/releases?per_page=30"), 8 << 20)?;
    let list = serde_json::from_slice(&list).map_err(|e| format!("GitHub sent a strange answer: {e}"))?;
    Ok(newest(list, current))
}

fn newest(list: Vec<Raw>, current: &str) -> Option<Release> {
    let current = Version::parse(current)?;
    let stable = list.into_iter().filter(|r| !r.draft && !r.prerelease);
    let newer = stable.filter_map(|r| Some((Version::parse(&r.tag_name)?, r))).filter(|(v, _)| v.1 && *v > current);
    newer.max_by_key(|(v, _)| *v).map(|(Version([a, b, c], _), r)| Release {
        version: format!("{a}.{b}.{c}"),
        notes: plain_notes(&r.body.unwrap_or_default()),
        page: if r.html_url.starts_with(RELEASES) { r.html_url } else { RELEASES.into() },
        assets: r.assets,
    })
}

/// Markdown without its marks.
fn plain_notes(body: &str) -> String {
    let clean = |l: &str| l.trim().trim_start_matches('#').trim_start().replace("**", "").replace('`', "");
    body.lines().map(clean).collect::<Vec<_>>().join("\n").trim().to_string()
}

/// Downloads `release`, checks it and puts it in the place of this install.
/// Blocks. After an error the old version is as it was.
///
/// `Ok` on Linux: the next start is the new version. On Windows: the
/// installer runs, asks for admin rights, closes Lenny and starts it again.
pub fn install(kind: &InstallKind, release: &Release) -> Result<(), String> {
    install_with(kind, release, UPDATE_KEY)
}

fn install_with(kind: &InstallKind, release: &Release, key: &[u8]) -> Result<(), String> {
    if key.is_empty() {
        return Err("This build has no key to check updates with".into());
    }
    let name = kind.asset(&release.version).ok_or("This install cannot update itself")?;
    let url = |name: &str| {
        let asset = release.assets.iter().find(|a| a.name == name);
        asset.map(|a| a.url.as_str()).ok_or(format!("The release has no {name}"))
    };
    let file = url(&name)?;
    let sums = get(url(SUMS)?, 1 << 20)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(&sums, &get(url(SUMS_SIG)?, 1024)?)
        .map_err(|_| format!("The signature of {SUMS} is wrong"))?;
    let expected = hash_of(&String::from_utf8_lossy(&sums), &name).ok_or(format!("{SUMS} has no {name}"))?;

    let dir = match kind {
        InstallKind::AppImage(file) => file.parent().ok_or("The AppImage has no folder")?.to_path_buf(),
        InstallKind::Archive(dir) => dir.clone(),
        _ => std::env::temp_dir(),
    };
    // One fixed name: an installer or a crash that left it behind is cleaned up by the next update.
    let stage = dir.join(".lenny-update");
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir(&stage).map_err(|e| format!("Cannot write in {}: {e}", dir.display()))?;
    let part = stage.join(&name);
    let result = download(file, &part).and_then(|hash| {
        if hash != expected {
            return Err(format!("{name} does not match {SUMS}"));
        }
        match kind {
            InstallKind::AppImage(target) => replace_file(&part, target),
            InstallKind::Archive(_) => {
                unpack(&part, &stage).and_then(|new| swap(&new, &dir, &stage, |from, to| fs::rename(from, to)))
            }
            _ => run_installer(&part),
        }
    });
    if result.is_err() || *kind != InstallKind::Windows {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

/// The hash of `name` in the text of `sha256sum`.
fn hash_of(sums: &str, name: &str) -> Option<String> {
    let mut lines = sums.lines().filter_map(|l| l.split_once("  "));
    lines.find(|(hash, file)| *file == name && hash.len() == 64).map(|(hash, _)| hash.to_string())
}

fn replace_file(new: &Path, target: &Path) -> Result<(), String> {
    let write = || {
        #[cfg(unix)]
        fs::set_permissions(new, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        fs::rename(new, target)
    };
    write().map_err(|e| format!("Cannot replace {}: {e}", target.display()))
}

/// Returns the folder with the new files.
fn unpack(archive: &Path, stage: &Path) -> Result<PathBuf, String> {
    let new = stage.join("new");
    let tar = |e| format!("Cannot unpack the archive: {e}");
    fs::create_dir(&new).map_err(tar)?;
    // All is in one folder, as `lenny-2.1.0-x86_64-linux/lenny`.
    let mut command = Command::new("tar");
    command.arg("-xf").arg(archive).arg("-C").arg(&new).args(["--strip-components=1", "--no-same-owner"]);
    if !command.status().map_err(tar)?.success() || !new.join("lenny").is_file() {
        return Err("The archive is damaged".into());
    }
    Ok(new)
}

/// Moves all that is in `new` to `dir`, or nothing. Files of the user in
/// `dir` stay.
fn swap(
    new: &Path,
    dir: &Path,
    stage: &Path,
    rename: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), String> {
    let old = stage.join("old");
    let mut done = Vec::new();
    let mut work = || {
        fs::create_dir(&old)?;
        for entry in fs::read_dir(new)? {
            let name = entry?.file_name();
            match rename(&dir.join(&name), &old.join(&name)) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
                _ => done.push(name.clone()),
            }
            rename(&new.join(&name), &dir.join(&name))?;
        }
        Ok(())
    };
    let result = work();
    if result.is_err() {
        for name in done {
            // Out of the way first: a folder cannot replace a full one.
            let _ = fs::rename(dir.join(&name), new.join(&name));
            let _ = fs::rename(old.join(&name), dir.join(&name));
        }
    }
    result.map_err(|e: std::io::Error| format!("Cannot replace the files in {}: {e}", dir.display()))
}

/// It asks for the admin rights itself.
fn run_installer(setup: &Path) -> Result<(), String> {
    let run = Command::new(setup).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH=1"]).spawn();
    run.map(drop).map_err(|e| format!("Cannot start {}: {e}", setup.display()))
}

fn open(url: &str, limit: u64) -> Result<impl Read, String> {
    // Deprecated because `ring` has no post-quantum keys. The engine uses it too.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    let agent: Agent = Agent::config_builder()
        .tls_config(tls)
        .user_agent(format!("Lenny/{VERSION}"))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(20 * 60)))
        .build()
        .into();
    let answer = agent.get(url).call().map_err(|e| format!("Cannot reach GitHub: {e}"))?;
    Ok(answer.into_body().into_with_config().limit(limit).reader())
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    open(url, limit)?.read_to_end(&mut bytes).map_err(|e| format!("The download stopped: {e}"))?;
    Ok(bytes)
}

/// Returns the SHA-256 in hex.
fn download(url: &str, to: &Path) -> Result<String, String> {
    let mut body = open(url, MAX_DOWNLOAD)?;
    let disk = |e| format!("Cannot write {}: {e}", to.display());
    let mut file = File::create(to).map_err(disk)?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let n = body.read(&mut buffer).map_err(|e| format!("The download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n]).map_err(disk)?;
    }
    file.sync_all().map_err(disk)?;
    Ok(hex(hash.finish()))
}

fn hex(hash: ring::digest::Digest) -> String {
    hash.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    use ring::signature::{Ed25519KeyPair, KeyPair};

    use super::*;

    #[test]
    fn versions_compare() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("2.10.0") > v("2.9.9") && v("v3.0.0") > v("2.99.0"));
        assert!(v("2.0.0") > v("2.0.0-dev") && v("2.0.1-rc.1") > v("2.0.0"));
        assert_eq!(v("v2.0.0"), v("2.0.0"));
        for bad in ["", "2.0", "2.0.0.0.1", "nightly", "v2.0.0/../x", "deps-ffmpeg-9.1"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    fn raw(tag: &str, draft: bool, prerelease: bool) -> Raw {
        let body = Some("## New\r\n- **Fast** `x`\n".into());
        let html_url = format!("{RELEASES}/tag/{tag}");
        Raw { tag_name: tag.into(), draft, prerelease, body, html_url, assets: vec![] }
    }

    #[test]
    fn only_a_newer_stable_v2_counts() {
        let list = || {
            let more = [raw("v2.3.0-rc.1", false, true), raw("v2.4.0-rc.1", false, false), raw("v2.9.0", true, false)];
            [raw("v1.0.7", false, false), raw("v2.1.0", false, false), raw("v2.2.0", false, false)]
                .into_iter()
                .chain(more)
                .collect::<Vec<_>>()
        };
        let found = newest(list(), "2.0.0-dev").unwrap();
        assert_eq!((&*found.version, &*found.notes), ("2.2.0", "New\n- Fast x"));
        assert_eq!(newest(list(), "2.2.0"), None);
        assert_eq!(newest(vec![raw("v1.9.0", false, false)], "2.0.0-dev"), None);
    }

    #[test]
    fn the_check_is_daily() {
        assert!(!due(1000, 1000 + DAY - 1) && due(1000, 1000 + DAY) && due(5000, 10));
    }

    #[test]
    fn install_kinds() {
        let detect = |dir: &str, image: bool, file: &str| {
            let set = |s: &str| image.then(|| PathBuf::from(s));
            InstallKind::detect(Path::new(dir), set("/home/a/L.AppImage"), set("/tmp/.mount_L"), |f| f == file)
        };
        assert_eq!(detect("/tmp/.mount_L/usr/bin", true, ""), InstallKind::AppImage("/home/a/L.AppImage".into()));
        assert_eq!(detect("/usr/bin", true, ""), InstallKind::Package, "variables of another AppImage");
        assert_eq!(detect("/home/a/lenny", false, ARCHIVE_MARK), InstallKind::Archive("/home/a/lenny".into()));
        assert_eq!(detect("C:/Program Files/Lenny", false, "unins000.exe"), InstallKind::Windows);
        assert_eq!(detect("/home/a/src/target/debug", false, ""), InstallKind::Source);
        assert_eq!(InstallKind::here(), InstallKind::Source);
        assert!(!InstallKind::Package.updates_itself());
    }

    #[test]
    fn packages_get_a_command() {
        let asset = |name: &str| Asset { name: name.into(), url: format!("https://x/{name}'") };
        let assets = vec![asset("lenny_2.1.0_amd64.deb"), asset("lenny-2.1.0-1.x86_64.rpm")];
        let release = Release { version: "2.1.0".into(), notes: String::new(), page: String::new(), assets };
        let command = |os| package_command(os, &release);
        assert!(
            command("ID=pop\nID_LIKE=\"ubuntu debian\"").unwrap().contains("'https://x/lenny_2.1.0_amd64.deb'\\'''")
        );
        assert!(command("ID=fedora").unwrap().starts_with("sudo dnf install 'https://x/lenny-2.1.0-1"));
        assert!(command("ID=cachyos\nID_LIKE=arch").unwrap().contains("AUR"));
        assert_eq!(command("ID=nixos"), None);
    }

    /// Answers GET until the test process ends.
    fn serve(routes: Vec<(String, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut conn in listener.incoming().flatten() {
                let lines = BufReader::new(conn.try_clone().unwrap()).lines().map_while(Result::ok);
                let head: Vec<_> = lines.take_while(|l| !l.is_empty()).collect();
                let path = head.first().and_then(|l| l.split(' ').nth(1)).unwrap_or_default();
                let body = routes.iter().find(|(p, _)| p == path).map(|(_, body)| &body[..]);
                let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
                let body = body.unwrap_or_default();
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = conn.write_all(&[head.as_bytes(), body].concat());
            }
        });
        base
    }

    #[test]
    fn the_check_reads_the_answer_of_github() {
        let json = r#"[{"tag_name":"v2.1.0","draft":false,"prerelease":false,"body":null,"html_url":"https://evil/",
            "assets":[{"name":"a","browser_download_url":"https://x/a","size":1}]}]"#;
        let base = serve(vec![("/releases?per_page=30".into(), json.into())]);
        let release = check_at(&base, "2.0.0").unwrap().unwrap();
        assert_eq!((&*release.page, release.assets.len()), (RELEASES, 1));
        assert!(check_at(&format!("{base}/no"), "2.0.0").is_err());
    }

    /// Not a real key.
    fn test_key() -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap()
    }

    /// A release with one file. `sums` may change what gets signed, `sig` the signature.
    fn publish(name: &str, body: &[u8], sums: impl Fn(String) -> String, sig: impl Fn(&[u8]) -> Vec<u8>) -> Release {
        let hash = hex(ring::digest::digest(&ring::digest::SHA256, body));
        let sums = sums(format!("{hash}  {name}\n")).into_bytes();
        let sig = sig(&sums);
        let files = [(name, body.to_vec()), (SUMS, sums), (SUMS_SIG, sig)];
        let base = serve(files.iter().map(|(n, b)| (format!("/{n}"), b.clone())).collect());
        let assets = files.iter().map(|(n, _)| Asset { name: n.to_string(), url: format!("{base}/{n}") }).collect();
        Release { version: "2.1.0".into(), notes: String::new(), page: String::new(), assets }
    }

    fn sign(sums: &[u8]) -> Vec<u8> {
        test_key().sign(sums).as_ref().to_vec()
    }

    const IMAGE: &str = "Lenny-2.1.0-x86_64.AppImage";

    #[test]
    fn a_good_appimage_replaces_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Lenny.AppImage");
        fs::write(&target, "old").unwrap();
        let release = publish(IMAGE, b"new", |s| s, sign);
        install_with(&InstallKind::AppImage(target.clone()), &release, test_key().public_key().as_ref()).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn anything_tampered_with_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Lenny.AppImage");
        fs::write(&target, "old").unwrap();
        let kind = InstallKind::AppImage(target.clone());
        let key = test_key().public_key().as_ref().to_vec();
        let refused = |release: &Release, key: &[u8], why: &str| {
            let error = install_with(&kind, release, key).unwrap_err();
            assert!(error.contains(why), "{error}");
            assert_eq!(fs::read(&target).unwrap(), b"old");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        };
        let good = publish(IMAGE, b"new", |s| s, sign);
        refused(&good, &[], "no key");
        refused(&good, &[1; 32], "signature");
        let other_hash = |s: String| s.replace(&s[..8], "00000000");
        refused(&publish(IMAGE, b"new", other_hash, sign), &key, "does not match");
        // The hash fits the file, but was changed after signing.
        refused(&publish(IMAGE, b"new", |s| s, |_| sign(b"the real sums")), &key, "signature");
        refused(&publish(IMAGE, b"new", |s| s, |_| vec![]), &key, "signature");
        refused(&publish(IMAGE, b"new", |_| "\n".into(), sign), &key, "has no Lenny");
        let mut unsigned = good.clone();
        unsigned.assets.retain(|a| a.name != SUMS_SIG);
        refused(&unsigned, &key, SUMS_SIG);
    }

    #[cfg(unix)]
    #[test]
    fn an_archive_replaces_its_files_and_keeps_others() {
        let make = |files: &[&str]| {
            let dir = tempfile::tempdir().unwrap();
            for file in files {
                let path = dir.path().join("lenny-2.1.0-x86_64-linux").join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, "new").unwrap();
            }
            let out = Command::new("tar").arg("-czC").arg(dir.path()).arg("lenny-2.1.0-x86_64-linux").output().unwrap();
            publish("lenny-2.1.0-x86_64-linux.tar.gz", &out.stdout, |s| s, sign)
        };
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        fs::create_dir(path("lib")).unwrap();
        for file in ["lenny", "lib/a.so.1", "mine.txt"] {
            fs::write(path(file), "old").unwrap();
        }
        let install = |r| install_with(&InstallKind::Archive(dir.path().into()), &r, test_key().public_key().as_ref());
        assert!(install(make(&["lib/a.so.2"])).unwrap_err().contains("damaged"));
        assert!(path("lib/a.so.1").exists());
        install(make(&["lenny", "lib/a.so.2"])).unwrap();
        assert_eq!(fs::read(path("lenny")).unwrap(), b"new");
        assert!(path("lib/a.so.2").exists() && !path("lib/a.so.1").exists() && path("mine.txt").exists());
        assert!(!path(".lenny-update").exists());
    }

    #[test]
    fn a_failed_swap_puts_all_back() {
        let dir = tempfile::tempdir().unwrap();
        let (new, stage) = (dir.path().join(".s/new"), dir.path().join(".s"));
        fs::create_dir_all(new.join("lib")).unwrap();
        fs::create_dir(dir.path().join("lib")).unwrap();
        for file in ["lenny", "lib/a"] {
            fs::write(dir.path().join(file), "old").unwrap();
            fs::write(new.join(file), "new").unwrap();
        }
        for broken in ["lenny", "lib"] {
            let blocked = |from: &Path, to: &Path| {
                if to == dir.path().join(broken) {
                    Err(ErrorKind::PermissionDenied.into())
                } else {
                    fs::rename(from, to)
                }
            };
            assert!(swap(&new, dir.path(), &stage, blocked).is_err());
            for file in ["lenny", "lib/a"] {
                assert_eq!(fs::read(dir.path().join(file)).unwrap(), b"old", "{file} with {broken} broken");
            }
            fs::remove_dir_all(stage.join("old")).unwrap();
        }
    }
}
