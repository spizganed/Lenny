//! The report that a user pastes into a GitHub issue.

use std::fmt::Write;

use crate::log::redact;
use crate::update::InstallKind;
use crate::{about, crash, system};

/// GitHub takes 65,536 chars in one text.
const LIMIT: usize = 60_000;
/// For the facts of the caller. The rest is for the crash and the log.
const FACTS: usize = 20_000;
const LINE: usize = 400;
const LOG_LINES: usize = 150;
const ERRORS: usize = 15;
const CRASH_LINES: usize = 40;

/// Plain Markdown, under 60 KB. `sections` are a title and names with values:
/// the facts of the engine and of the phone. Starts a few programs of the
/// system, so not for the thread of the window.
pub fn report(sections: &[(String, Vec<(String, String)>)]) -> String {
    let own =
        [("Lenny", about::VERSION.to_string()), ("Install", InstallKind::here().to_string()), ("OS", system::os())];
    let own = own.into_iter().chain(system::facts()).map(|(k, v)| (k.to_string(), v)).collect();
    let log = crate::DIR.get().map(|dir| {
        let read = |name| std::fs::read(dir.join(name)).unwrap_or_default();
        let bytes = [read("lenny.log.old"), read(crate::log::FILE)].concat();
        String::from_utf8_lossy(&bytes).into_owned()
    });
    build(own, sections, crash::last(), &log.unwrap_or_default())
}

type Facts = Vec<(String, String)>;

fn build(own: Facts, sections: &[(String, Facts)], crash: Option<crash::Crash>, log: &str) -> String {
    let mut out = String::new();
    block(&mut out, "System", own.iter().map(|(k, v)| format!("{k}: {v}")), FACTS);
    for (title, facts) in sections {
        let left = FACTS.saturating_sub(out.len());
        block(&mut out, &redact(title), facts.iter().map(|(k, v)| redact(&format!("{k}: {v}"))), left);
    }
    if let Some(c) = crash {
        let head = [c.line, format!("Lenny {}, {}", c.version, c.time), String::new()];
        let lines: Vec<_> = c.log.lines().collect();
        let tail = lines[lines.len().saturating_sub(CRASH_LINES)..].iter().map(|l| l.to_string());
        block(&mut out, "Last crash", head.into_iter().chain(tail), LINE * (CRASH_LINES + 3));
    }
    let lines: Vec<&str> = log.lines().collect();
    let bad = |l: &&&str| l.contains(" ERROR ") || l.contains(" WARN ");
    let mut errors: Vec<_> = lines.iter().rev().filter(bad).take(ERRORS).map(|l| l.to_string()).collect();
    errors.reverse();
    if !errors.is_empty() {
        block(&mut out, "Last errors", errors.into_iter(), LINE * (ERRORS + 1));
    }
    // The newest lines count, so an overfull log loses its start.
    let mut left = LIMIT - 200 - out.len();
    let mut tail = Vec::new();
    for line in lines.iter().rev().take(LOG_LINES).map(|l| plain(l)) {
        left = left.saturating_sub(line.len() + 1);
        if left == 0 {
            break;
        }
        tail.push(line);
    }
    tail.reverse();
    let _ = write!(
        out,
        "<details><summary>Log, last {} lines</summary>\n\n```text\n{}\n```\n\n</details>\n",
        tail.len(),
        tail.join("\n")
    );
    out
}

/// In a code block nothing becomes a link, a mention or HTML.
fn block(out: &mut String, title: &str, lines: impl Iterator<Item = String>, limit: usize) {
    let _ = write!(out, "### {}\n\n```text\n", plain(title));
    let end = out.len() + limit;
    for line in lines {
        let line = plain(&line);
        if out.len() + line.len() > end {
            *out += "...\n";
            break;
        }
        let _ = writeln!(out, "{line}");
    }
    *out += "```\n\n";
}

/// One line that cannot end the code block.
fn plain(text: &str) -> String {
    let text = text.replace(['\n', '\r'], " ").replace("```", "'''");
    let end = text.char_indices().map(|(i, c)| i + c.len_utf8()).take_while(|&end| end <= LINE).last();
    text[..end.unwrap_or(0)].to_string()
}

/// The bug form with title, version and system filled in. The report is too
/// long for a link and goes through the clipboard.
pub fn issue_url(title: &str) -> String {
    let title = redact(title);
    let system = format!("{}, {}", system::os(), InstallKind::here());
    let mut url = format!("{}/new?template=bug_report.yml", about::ISSUES);
    for (key, value) in [("title", plain(&title).as_str()), ("version", about::VERSION), ("system", &plain(&system))] {
        let _ = write!(url, "&{key}=");
        for b in value.bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                url.push(b as char);
            } else {
                let _ = write!(url, "%{b:02X}");
            }
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(k: &str, v: &str) -> Facts {
        vec![(k.into(), v.into())]
    }

    #[test]
    fn has_all_parts_and_no_addresses() {
        let crash = crash::Crash {
            time: "2026-12-23 20:00:00 UTC".into(),
            version: "2.0.0".into(),
            line: "crash: pid 1 signal 11".into(),
            log: "a\nb".into(),
        };
        let log = "t INFO lenny: one\nt ERROR lenny: no ``` picture\nt INFO lenny: two\n";
        let sections = [("Phone".into(), facts("Link", "Wi-Fi 192.0.2.7\n```"))];
        let text = build(facts("OS", "Linux"), &sections, Some(crash), log);
        assert!(text.starts_with("### System\n\n```text\nOS: Linux\n```\n\n### Phone\n\n```text\nLink: Wi-Fi x.x.x.x"));
        assert!(text.contains("### Last crash\n\n```text\ncrash: pid 1 signal 11\nLenny 2.0.0, 2026-12-23"));
        assert!(text.contains("### Last errors\n\n```text\nt ERROR lenny: no ''' picture\n```"));
        assert!(text.contains("last 3 lines</summary>\n\n```text\nt INFO lenny: one\n"));
        assert_eq!(text.matches("```").count(), 10);
    }

    #[test]
    fn stays_under_the_limit_of_github() {
        let long = "ä WARN ".repeat(1000);
        let facts: Facts = (0..500).map(|i| (i.to_string(), long.clone())).collect();
        let crash = crash::Crash {
            time: String::new(),
            version: String::new(),
            line: long.clone(),
            log: format!("{long}\n").repeat(100),
        };
        let log = format!("{}\nnewest", format!("{long}\n").repeat(400));
        let text = build(facts.clone(), &[("A".into(), facts.clone()), ("B".into(), facts)], Some(crash), &log);
        assert!(text.len() < LIMIT, "{}", text.len());
        assert!(text.ends_with("\nnewest\n```\n\n</details>\n"));
    }

    #[test]
    fn this_computer_fits() {
        let text = report(&[]);
        assert!(text.contains(&format!("Lenny: {}", about::VERSION)) && text.contains("\nCPU: "), "{text}");
    }

    #[test]
    fn issue_link_is_escaped() {
        let url = issue_url("No picture & 192.0.2.7 #1");
        assert!(url.starts_with("https://github.com/spizganed/Lenny/issues/new?template=bug_report.yml&title="));
        assert!(url.contains("&title=No%20picture%20%26%20x.x.x.x%20%231&version=2."), "{url}");
    }
}
