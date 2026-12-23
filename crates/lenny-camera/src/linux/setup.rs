//! Finds out why there is no camera device, and which command helps.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use crate::Error;

/// Loads the driver now and at every start, and lets the user of this computer add devices without a password.
/// `$1` is the name of the camera. A text and not a file, because root cannot read inside an AppImage.
/// If another program already chose options for the driver, they stay, and Lenny adds its device later.
/// Drivers before 0.13 cannot add devices, so they load again with the device of Lenny.
const SETUP: &str = r#"set -e
options="devices=1 video_nr=10 exclusive_caps=1"
grep -Eqs '^ *options +v4l2loopback' /etc/modprobe.d/*.conf ||
    echo "options v4l2loopback $options card_label=\"$1\"" > /etc/modprobe.d/lenny.conf
echo v4l2loopback > /etc/modules-load.d/lenny.conf
echo 'KERNEL=="v4l2loopback", GROUP="video", MODE="0660", TAG+="uaccess"' > /etc/udev/rules.d/60-lenny.rules
udevadm control --reload
modprobe v4l2loopback
if [ ! -e /sys/class/misc/v4l2loopback ] && ! grep -qsxF "$1" /sys/class/video4linux/*/name; then
    modprobe -r v4l2loopback
    modprobe v4l2loopback $options card_label="$1"
fi
udevadm trigger --subsystem-match=misc --sysname-match=v4l2loopback
udevadm settle"#;

/// What matters on this system. Only [`Facts::collect`] looks at it, so the tests can invent systems.
#[derive(Default)]
pub struct Facts {
    loaded: bool,
    /// The driver can add devices, but not for us.
    refused: bool,
    /// Path of the driver below `/lib/modules/<kernel>/`.
    module: Option<String>,
    secure_boot: bool,
    /// The key that signs drivers built on this computer, if the firmware does not know it yet.
    unknown_key: Option<String>,
    /// `ID` and `ID_LIKE` of the distribution.
    distro: Vec<String>,
    /// The system files cannot be changed (Silverblue, Bazzite).
    image: bool,
}

impl Facts {
    /// `control` is the error from opening `/dev/v4l2loopback`.
    pub fn collect(control: ErrorKind) -> Self {
        let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
        let kernel = read("/proc/sys/kernel/osrelease");
        // 4 bytes of attributes, then 1 if it is on.
        let secure_boot = fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c")
            .is_ok_and(|value| value.get(4) == Some(&1));
        let keys =
            ["/var/lib/shim-signed/mok/MOK.der", "/var/lib/dkms/mok.pub", "/etc/pki/akmods/certs/public_key.der"];
        let unknown = |key: &&str| {
            let test = Command::new("mokutil").args(["--test-key", key]).output();
            test.is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("is not enrolled"))
        };
        Self {
            loaded: Path::new("/sys/module/v4l2loopback").exists(),
            refused: control == ErrorKind::PermissionDenied,
            module: module(&read(&format!("/lib/modules/{}/modules.dep", kernel.trim()))),
            secure_boot,
            unknown_key: keys.iter().filter(|_| secure_boot).find(|key| unknown(key)).map(|key| key.to_string()),
            distro: distro(&read("/etc/os-release")),
            image: Path::new("/run/ostree-booted").exists(),
        }
    }
}

fn module(dependencies: &str) -> Option<String> {
    let paths = dependencies.lines().filter_map(|line| line.split_once(':')).map(|(path, _)| path);
    paths.into_iter().find(|path| path.contains("/v4l2loopback.ko")).map(Into::into)
}

fn distro(os_release: &str) -> Vec<String> {
    let value = |key: &str| os_release.lines().find_map(|line| line.strip_prefix(key)).unwrap_or("").replace('"', "");
    format!("{} {}", value("ID="), value("ID_LIKE=")).split_whitespace().map(Into::into).collect()
}

fn command(words: &[&str]) -> Option<Vec<String>> {
    Some(words.iter().map(|word| word.to_string()).collect())
}

pub fn no_rights(device: &Path) -> Error {
    let user = std::env::var("USER").unwrap_or_default();
    Error::Missing {
        why: format!(
            "You have no rights to use the camera {}. After the command, log out and log in again",
            device.display()
        ),
        fix: command(&["usermod", "-aG", "video", &user]).filter(|_| !user.is_empty()),
    }
}

/// There is no device with the name of the camera, and we could not add one.
pub fn diagnose(facts: &Facts, name: &str) -> Error {
    let setup = command(&["sh", "-c", SETUP, "lenny", name]);
    let missing = |why: &str, fix| Error::Missing { why: why.into(), fix };
    if facts.loaded {
        return if facts.refused {
            missing("Lenny has no rights to add its camera to the v4l2loopback driver", setup)
        } else {
            missing(
                "The v4l2loopback driver runs without a camera for Lenny, and it is too old to add one. \
                 The command starts it again. Close all apps that use a camera first",
                setup,
            )
        };
    }
    let Some(module) = &facts.module else {
        let is = |id: &str| facts.distro.iter().any(|d| d == id);
        if facts.image {
            return missing("This system has no v4l2loopback driver, and its system files cannot be changed", None);
        }
        let install = if is("debian") || is("ubuntu") {
            command(&["apt-get", "install", "-y", "v4l2loopback-dkms"])
        } else if is("fedora") {
            command(&["dnf", "install", "-y", "akmod-v4l2loopback"])
        } else if is("arch") {
            command(&["pacman", "-S", "--needed", "--noconfirm", "v4l2loopback-dkms"])
        } else if facts.distro.iter().any(|d| d.contains("suse")) {
            command(&["zypper", "-n", "install", "v4l2loopback-kmp-default"])
        } else {
            None
        };
        let why = if is("fedora") {
            "The v4l2loopback driver is not installed for this Linux kernel. It is in the RPM Fusion repository"
        } else if is("arch") {
            "The v4l2loopback driver is not installed for this Linux kernel. It also needs the headers package of \
             your kernel"
        } else {
            "The v4l2loopback driver is not installed for this Linux kernel"
        };
        return missing(why, install);
    };
    // Drivers from the distribution carry its own key, which the firmware accepts.
    let built_here = !module.starts_with("kernel/");
    match &facts.unknown_key {
        Some(key) if built_here => missing(
            "Secure Boot blocks the v4l2loopback driver, because it was built on this computer. Run the command in a \
             terminal, choose a password, restart, pick \"Enroll MOK\" on the blue screen and type the password",
            command(&["mokutil", "--import", key]),
        ),
        _ if facts.secure_boot => missing(
            "The v4l2loopback driver is not loaded. If the command says \"Key was rejected by service\", Secure Boot \
             blocks the driver: enroll its key with mokutil or turn Secure Boot off",
            setup,
        ),
        _ => missing("The v4l2loopback driver is installed but not loaded", setup),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(facts: &Facts) -> (String, String) {
        match diagnose(facts, "Lenny") {
            Error::Missing { why, fix } => (why, fix.unwrap_or_default().join(" ")),
            e => panic!("{e:?}"),
        }
    }

    #[test]
    fn each_system_gets_its_command() {
        let distro = |id: &str| Facts { distro: vec![id.into()], ..Default::default() };
        for (id, tool) in [("ubuntu", "apt-get"), ("fedora", "dnf"), ("arch", "pacman"), ("opensuse", "zypper")] {
            assert!(fix(&distro(id)).1.starts_with(tool));
        }
        assert_eq!(fix(&distro("nixos")).1, "");
        assert_eq!(fix(&Facts { image: true, ..distro("fedora") }).1, "");
    }

    #[test]
    fn loaded_driver_without_our_device() {
        let (why, command) = fix(&Facts { loaded: true, refused: true, ..Default::default() });
        assert!(why.contains("no rights") && command.starts_with("sh -c ") && command.ends_with(" lenny Lenny"));
        assert!(fix(&Facts { loaded: true, ..Default::default() }).0.contains("too old"));
    }

    #[test]
    fn installed_driver_and_secure_boot() {
        let built = Facts { module: Some("updates/dkms/v4l2loopback.ko.zst".into()), ..Default::default() };
        assert!(fix(&built).0.ends_with("not loaded"));
        let blocked = Facts { secure_boot: true, unknown_key: Some("/k.der".into()), ..built };
        assert_eq!(fix(&blocked).1, "mokutil --import /k.der");
        let signed = Facts { module: Some("kernel/v4l2loopback/v4l2loopback.ko".into()), ..blocked };
        assert!(fix(&signed).1.starts_with("sh -c "));
    }

    #[test]
    fn system_files() {
        let text = "kernel/a/videodev.ko.zst:\nupdates/v4l2loopback.ko: kernel/a/videodev.ko.zst\n";
        assert_eq!(module(text).as_deref(), Some("updates/v4l2loopback.ko"));
        assert_eq!(module("kernel/b.ko: updates/v4l2loopback.ko\n"), None);
        assert_eq!(distro("NAME=x\nID=pop\nID_LIKE=\"ubuntu debian\"\n"), ["pop", "ubuntu", "debian"]);
    }

    #[test]
    fn the_setup_script_is_valid_shell() {
        let status = Command::new("sh").args(["-n", "-c", SETUP]).status().unwrap();
        assert!(status.success());
    }
}
