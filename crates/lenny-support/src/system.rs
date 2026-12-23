//! Facts about this computer for the problem report.

/// A line of the report: name and value.
pub type Fact = (&'static str, String);

pub use os::{facts, os};

#[cfg(not(windows))]
mod os {
    use std::fs;
    use std::process::Command;

    use super::Fact;

    fn read(path: &str) -> Option<String> {
        Some(fs::read_to_string(path).ok()?.trim().to_string()).filter(|s| !s.is_empty())
    }

    /// The value of the first line `<key><separator><value>`.
    fn field(text: &str, key: &str, separator: char) -> Option<String> {
        let mut pairs = text.lines().filter_map(|l| l.split_once(separator));
        pairs.find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().trim_matches('"').to_string())
    }

    fn first_line(program: &str, args: &[&str], with: &str) -> Option<String> {
        let out = Command::new(program).args(args).output().ok().filter(|o| o.status.success())?;
        String::from_utf8_lossy(&out.stdout).lines().find(|l| l.contains(with)).map(|l| l.trim().to_string())
    }

    pub fn os() -> String {
        let name = read("/etc/os-release").and_then(|t| field(&t, "PRETTY_NAME", '='));
        let kernel = read("/proc/sys/kernel/osrelease").unwrap_or_default();
        format!("{}, kernel {kernel}", name.unwrap_or_else(|| std::env::consts::OS.into()))
    }

    pub fn facts() -> Vec<Fact> {
        let var = |name| std::env::var(name).unwrap_or_else(|_| "?".into());
        let unknown = || "unknown".to_string();
        let mut facts = vec![("Desktop", format!("{}, {}", var("XDG_CURRENT_DESKTOP"), var("XDG_SESSION_TYPE")))];
        facts.extend(gpus().into_iter().map(|gpu| ("GPU", gpu)));
        let cpu = read("/proc/cpuinfo").and_then(|t| field(&t, "model name", ':'));
        facts.push(("CPU", cpu.unwrap_or_else(unknown)));
        facts.push(("Memory", read("/proc/meminfo").and_then(|t| memory(&t)).unwrap_or_else(unknown)));
        facts.push(("v4l2loopback", v4l2loopback()));
        let pipewire = first_line("pipewire", &["--version"], "Linked with").or_else(|| {
            // Without the daemon's program, as in some containers.
            first_line("pw-cli", &["--version"], "Linked with")
        });
        facts.push(("PipeWire", pipewire.map_or_else(unknown, |l| l.replace("Linked with libpipewire ", ""))));
        facts
    }

    fn memory(meminfo: &str) -> Option<String> {
        let mb = |key| Some(field(meminfo, key, ':')?.strip_suffix(" kB")?.parse::<u64>().ok()? / 1024);
        Some(format!("{} MB, {} MB free", mb("MemTotal")?, mb("MemAvailable")?))
    }

    fn v4l2loopback() -> String {
        if std::path::Path::new("/sys/module/v4l2loopback").exists() {
            return format!("{}, loaded", read("/sys/module/v4l2loopback/version").unwrap_or_default());
        }
        match first_line("modinfo", &["-F", "version", "v4l2loopback"], "") {
            Some(version) => format!("{version}, not loaded"),
            None => "not installed".into(),
        }
    }

    /// As "NVIDIA GeForce RTX 2060, nvidia 620.73.04".
    fn gpus() -> Vec<String> {
        let nvidia = read("/proc/driver/nvidia/version").and_then(|t| {
            // "NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  620.73.04  Release Build ..."
            t.split_whitespace()
                .find(|w| w.starts_with(|c: char| c.is_ascii_digit()) && w.contains('.'))
                .map(str::to_string)
        });
        let names = read("/usr/share/hwdata/pci.ids").or_else(|| read("/usr/share/misc/pci.ids")).unwrap_or_default();
        let mut cards: Vec<_> = fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().collect();
        // `card1`, not its outputs as `card1-DP-1`.
        cards.retain(|c| c.file_name().to_string_lossy().strip_prefix("card").is_some_and(|n| n.parse::<u8>().is_ok()));
        cards.sort_by_key(|c| c.file_name());
        let describe = |card: &fs::DirEntry| {
            let device = card.path().join("device");
            let id = |name| Some(read(device.join(name).to_str()?)?.trim_start_matches("0x").to_string());
            let (vendor, model) = (id("vendor")?, id("device")?);
            let driver = fs::read_link(device.join("driver")).ok()?.file_name()?.to_string_lossy().into_owned();
            let version = nvidia.as_ref().filter(|_| driver == "nvidia").map_or(String::new(), |v| format!(" {v}"));
            Some(format!("{}, {driver}{version}", name(&names, &vendor, &model)))
        };
        cards.iter().filter_map(describe).collect()
    }

    /// `pci.ids`: a line `<vendor>  <name>`, below it `\t<device>  <name>`.
    fn name(pci_ids: &str, vendor: &str, model: &str) -> String {
        let mut lines = pci_ids.lines().skip_while(|l| !l.starts_with(vendor));
        let maker = lines.next().and_then(|l| l.split_once("  ")).map_or(vendor, |(_, name)| name);
        let key = format!("\t{model}  ");
        let found = lines.take_while(|l| l.starts_with(['\t', '#'])).find_map(|l| l.strip_prefix(&key));
        format!("{maker} {} [{vendor}:{model}]", found.unwrap_or("?"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn system_files() {
            assert_eq!(field("ID=arch\nPRETTY_NAME=\"Arch Linux\"\n", "PRETTY_NAME", '=').unwrap(), "Arch Linux");
            let text = "MemTotal:       16303452 kB\nMemFree: 1 kB\nMemAvailable:    8151726 kB\n";
            assert_eq!(memory(text).unwrap(), "15921 MB, 7960 MB free");
            let ids =
                "1002  AMD\n\t1f08  Wrong\n10de  NVIDIA Corporation\n# x\n\t1f08  TU106\n\t\t1043  Sub\n8086  Intel\n";
            assert_eq!(name(ids, "10de", "1f08"), "NVIDIA Corporation TU106 [10de:1f08]");
            assert_eq!(name(ids, "8086", "1f08"), "Intel ? [8086:1f08]");
            assert_eq!(name("", "8086", "1"), "8086 ? [8086:1]");
        }
    }
}

#[cfg(windows)]
mod os {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::core::HSTRING;

    use super::Fact;

    /// A text in `HKEY_LOCAL_MACHINE`.
    fn registry(key: &str, value: &str) -> Option<String> {
        let mut text = [0u16; 256];
        let mut size = size_of_val(&text) as u32;
        let (key, value) = (HSTRING::from(key), HSTRING::from(value));
        // SAFETY: `text` holds `size` bytes, and the call ends the text with a zero.
        let result = unsafe {
            let data = Some(text.as_mut_ptr().cast());
            RegGetValueW(HKEY_LOCAL_MACHINE, &key, &value, RRF_RT_REG_SZ, None, data, Some(&mut size))
        };
        let len = text.iter().position(|&c| c == 0)?;
        result.is_ok().then(|| String::from_utf16_lossy(&text[..len]).trim().to_string())
    }

    pub fn os() -> String {
        let get = |value| registry(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", value).unwrap_or_default();
        let build = get("CurrentBuildNumber");
        // Windows 11 calls itself Windows 10 here.
        let name = if build.parse().unwrap_or(0) >= 22000 { "Windows 11" } else { "Windows" };
        format!("{name} {} (build {build})", get("DisplayVersion"))
    }

    pub fn facts() -> Vec<Fact> {
        let mut facts = Vec::new();
        // The class of display adapters, one subkey for each.
        for n in 0..8 {
            let key =
                format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{n:04}");
            if let Some(name) = registry(&key, "DriverDesc") {
                facts.push(("GPU", format!("{name}, {}", registry(&key, "DriverVersion").unwrap_or_default())));
            }
        }
        let cpu = registry(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString");
        facts.push(("CPU", cpu.unwrap_or_else(|| "unknown".into())));
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: the length is set.
        if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
            let mb = |bytes| bytes / 1024 / 1024;
            facts.push(("Memory", format!("{} MB, {} MB free", mb(memory.ullTotalPhys), mb(memory.ullAvailPhys))));
        }
        facts
    }
}
