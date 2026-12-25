//! Updates, the report for an issue, and what Lenny is made of.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, ClipboardItem, Context, Div, div, px, transparent_black};
use lenny_support::about::{GITHUB, ISSUES, KOFI, LICENCES, RELEASES, VERSION};
use lenny_support::update::{self, InstallKind, Release};
use lenny_support::{crash, issue_url, report};

use crate::app::Lenny;
use crate::assets;
use crate::background;
use crate::look::{Palette, TEXT, cobalt, white};
use crate::parts::{button, col, icon, round_button, row, small, spinner, tap, title, txt};
use crate::settings::line;

/// Also looks again while the window stays open for days.
const LOOK: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub struct Help {
    update: Update,
    /// The last run crashed, and nobody was told yet.
    crashed: bool,
    /// The report is in the clipboard. For a short time.
    copied: bool,
    /// What came of the last try to add the plugin to OBS.
    obs: Option<std::io::Result<()>>,
    /// A page over the settings.
    page: Option<Page>,
}

#[derive(Default)]
enum Update {
    #[default]
    Unknown,
    Looking,
    Newest,
    Found(Release),
    Loading(Release),
    /// The next start is the new version.
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    News,
    Licences,
    /// The text of one of them.
    Licence(usize),
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Lenny {
    /// Once, when the window opens.
    pub fn start_help(&mut self, cx: &mut Context<Self>) {
        self.help.crashed = crash::last().is_some();
        crate::obs::refresh();
        cx.spawn(async move |this, cx| {
            loop {
                let looked = this.update(cx, |this, cx| {
                    if this.prefs.updates && update::due(this.prefs.looked, now()) {
                        this.look_for_update(cx);
                    }
                });
                if looked.is_err() {
                    break;
                }
                cx.background_executor().timer(LOOK).await;
            }
        })
        .detach();
    }

    fn look_for_update(&mut self, cx: &mut Context<Self>) {
        if matches!(self.help.update, Update::Looking | Update::Loading(_) | Update::Ready) {
            return;
        }
        self.help.update = Update::Looking;
        cx.notify();
        let check = cx.background_executor().spawn(async { update::check() });
        cx.spawn(async move |this, cx| {
            let found = check.await;
            let _ = this.update(cx, |this, cx| {
                this.help.update = match found {
                    Ok(Some(release)) => {
                        log::info!("update: {} is out", release.version);
                        Update::Found(release)
                    }
                    Ok(None) => Update::Newest,
                    Err(e) => {
                        log::warn!("update: {e}");
                        Update::Failed(e)
                    }
                };
                // After a failure too: no network is no reason to ask each hour.
                this.prefs.looked = now();
                this.save();
                cx.notify();
            });
        })
        .detach();
    }

    fn install(&mut self, release: Release, cx: &mut Context<Self>) {
        let kind = InstallKind::here();
        if !kind.updates_itself() {
            cx.write_to_clipboard(ClipboardItem::new_string(kind.how_to_update(&release)));
            cx.open_url(&release.page);
            return;
        }
        self.help.update = Update::Loading(release.clone());
        cx.notify();
        let work = cx.background_executor().spawn(async move { update::install(&kind, &release) });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |this, cx| {
                this.help.update = match done {
                    Ok(()) => Update::Ready,
                    Err(e) => {
                        log::error!("update: {e}");
                        Update::Failed(e)
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// The facts come from programs of the system, which can take a second.
    fn copy_report(&mut self, then_open: bool, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let work = cx.background_executor().spawn(async move { report(&[("Engine".into(), engine.facts())]) });
        cx.spawn(async move |this, cx| {
            let text = work.await;
            let _ = this.update(cx, |this, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                if then_open {
                    cx.open_url(&issue_url(""));
                }
                this.help.copied = true;
                cx.notify();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(4)).await;
                    let _ = this.update(cx, |this, cx| {
                        this.help.copied = false;
                        cx.notify();
                    });
                })
                .detach();
            });
        })
        .detach();
    }

    /// One card for what the user should know. Never over a live picture.
    pub fn news(&mut self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (head, body, buttons) = if self.help.crashed {
            let report =
                button("crash-report", if self.help.copied { "Copied, paste it there" } else { "Report it" }, true, p)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_report(true, cx)));
            let close = button("crash-close", "Close", false, p).on_click(cx.listener(|this, _, _, cx| {
                crash::dismiss();
                this.help.crashed = false;
                cx.notify();
            }));
            let body = "A report helps to fix it. It has no addresses and no keys, and you see it before you send it.";
            ("Lenny crashed the last time".to_string(), body.to_string(), vec![close, report])
        } else {
            match &self.help.update {
                Update::Found(r) if self.prefs.later != r.version => {
                    let (release, version) = (r.clone(), r.version.clone());
                    let itself = InstallKind::here().updates_itself();
                    let label = if itself { "Update" } else { "Get it" };
                    let get = button("get", label, true, p)
                        .on_click(cx.listener(move |this, _, _, cx| this.install(release.clone(), cx)));
                    let news = button("news", "What's new", false, p).on_click(cx.listener(|this, _, _, cx| {
                        this.help.page = Some(Page::News);
                        cx.notify();
                    }));
                    let later = button("later", "Later", false, p).on_click(cx.listener(move |this, _, _, cx| {
                        this.prefs.later.clone_from(&version);
                        this.save();
                        cx.notify();
                    }));
                    let body = if itself {
                        "It takes a few seconds. Your settings and phones stay.".into()
                    } else {
                        InstallKind::here().how_to_update(r)
                    };
                    (format!("Lenny {} is here", r.version), body, vec![later, news, get])
                }
                // The installer runs. It closes this Lenny and starts the new one.
                Update::Ready if cfg!(windows) => {
                    ("Installing the update".into(), "Lenny closes and opens again by itself.".into(), vec![])
                }
                Update::Ready => {
                    let restart =
                        button("restart", "Restart Lenny", true, p).on_click(|_, _, cx| background::restart(cx));
                    ("The update is ready".into(), "It starts with the next start of Lenny.".into(), vec![restart])
                }
                _ => return None,
            }
        };
        let card = col()
            .w(px(440.))
            .max_w_full()
            .p(px(18.))
            .gap(px(6.))
            .rounded(px(22.))
            .bg(p.panel)
            .border_1()
            .border_color(p.border)
            .occlude()
            .child(title(head, 17., p.text))
            .child(txt(body, 14., 400, p.muted))
            .child(row().justify_end().flex_wrap().gap(px(8.)).mt(px(8.)).children(buttons));
        let place = row().absolute().left_0().right_0().bottom(px(16.)).px(px(16.)).justify_center();
        Some(place.child(card).into_any_element())
    }

    /// The page in the settings.
    pub fn update_lines(&mut self, daily: AnyElement, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (about, color) = match &self.help.update {
            Update::Unknown => (String::new(), p.muted),
            Update::Looking => ("Checking".into(), p.muted),
            Update::Newest => ("This is the latest version".into(), p.live),
            Update::Found(r) => (format!("Lenny {} is here", r.version), p.accent),
            Update::Loading(r) => (format!("Downloading {}", r.version), p.muted),
            Update::Ready if cfg!(windows) => ("Installing".into(), p.accent),
            Update::Ready => ("Restart Lenny to use the new version".into(), p.accent),
            Update::Failed(e) => (e.clone(), p.danger),
        };
        let busy = matches!(self.help.update, Update::Looking | Update::Loading(_));
        let found = match &self.help.update {
            Update::Found(r) => Some(r.clone()),
            _ => None,
        };
        let mut now = line(format!("Lenny {VERSION}"), "", p).child(txt(about, 13., 500, color));
        now = if busy {
            now.child(spinner(18., p.accent))
        } else if let Some(release) = found {
            now.child(small("notes", "What's new", p.text, p).on_click(cx.listener(|this, _, _, cx| {
                this.help.page = Some(Page::News);
                cx.notify();
            })))
            .child(
                small("get-update", "Update", p.accent, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.install(release.clone(), cx))),
            )
        } else {
            now.child(small("look", "Check now", p.text, p).on_click(cx.listener(|this, _, _, cx| {
                // Asked for: a version that was put off shows again.
                this.prefs.later.clear();
                this.look_for_update(cx);
            })))
        };
        col().child(now).child(line("Check every day", "Lenny asks before it installs anything", p).child(daily))
    }

    pub fn help_lines(&mut self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let guide = |id: &'static str, label: &'static str, page: usize, cx: &mut Context<Self>| {
            small(id, label, p.text, p).on_click(cx.listener(move |this, _, _, cx| {
                (this.settings, this.guide) = (false, Some(page));
                cx.notify();
            }))
        };
        let copied = if self.help.copied { "Copied" } else { "Copy" };
        let link = |id: &'static str, path: &'static str, label: &'static str, url: &'static str| {
            tap(row(), id, label, transparent_black(), p)
                .h(px(36.))
                .px(px(10.))
                .gap(px(10.))
                .rounded(px(10.))
                .child(icon(path, 16., p.muted))
                .child(txt(label, 14., 500, p.text))
                .on_click(move |_, _, cx| cx.open_url(url))
        };
        col()
            .child(line("Set up Lenny", "The guide from the first start", p).child(guide("again", "Show guide", 0, cx)))
            .child(line("Phone app", "A code to get it on another phone", p).child(guide(
                "get-app",
                "Show code",
                1,
                cx,
            )))
            .child(
                line("Something is wrong?", "The report has no addresses, names or keys", p)
                    .child(
                        small("copy-report", copied, p.text, p)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_report(false, cx))),
                    )
                    .child(
                        small("problem", "Report it", p.text, p)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_report(true, cx))),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap(px(4.))
                    .mt(px(16.))
                    .ml(px(-10.))
                    .child(link("kofi", assets::HEART, "Support Lenny on Ko-fi", KOFI))
                    .child(link("github", assets::GITHUB, "Source code", GITHUB))
                    .child(link("releases", assets::DOWNLOAD, "All versions", RELEASES))
                    .child(link("issues", assets::DONE, "Known problems and ideas", ISSUES))
                    .child(
                        tap(row(), "licences", "Licences", transparent_black(), p)
                            .h(px(36.))
                            .px(px(10.))
                            .gap(px(10.))
                            .rounded(px(10.))
                            .child(icon(assets::SCALE, 16., p.muted))
                            .child(txt("Licences", 14., 500, p.text))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.help.page = Some(Page::Licences);
                                cx.notify();
                            })),
                    ),
            )
            .child(txt(format!("Lenny {VERSION}, {}", InstallKind::here()), 12., 400, p.muted).mt(px(14.)))
    }

    /// Goes one page back. False: no page is open.
    pub fn leave_help_page(&mut self) -> bool {
        let page = self.help.page.take();
        if matches!(page, Some(Page::Licence(_))) {
            self.help.page = Some(Page::Licences);
        }
        page.is_some()
    }

    /// OBS cannot load a file from inside an AppImage: Lenny copies its plugin out.
    pub fn obs_line(&mut self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let there = crate::obs::state()?;
        let about = match (&self.help.obs, there) {
            (Some(Err(_)), _) => "It did not work. The log says why",
            (Some(Ok(())), _) => "Added. Restart OBS",
            (None, true) => "OBS has a source with the name Lenny",
            (None, false) => "A source with the picture in its own size",
        };
        let add =
            small("obs", if there { "Add again" } else { "Add" }, p.text, p).on_click(cx.listener(|this, _, _, cx| {
                let done = crate::obs::install();
                if let Err(e) = &done {
                    log::error!("OBS plugin: {e}");
                }
                this.help.obs = Some(done);
                cx.notify();
            }));
        Some(line("Lenny in OBS", about, p).child(add))
    }

    /// Release notes and licences, over all.
    pub fn help_page(&mut self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.help.page?;
        let (head, body): (String, Div) = match (page, &self.help.update) {
            (Page::News, Update::Found(r) | Update::Loading(r)) => {
                let lines = r.notes.lines().map(|l| txt(l.to_string(), 15., 400, p.text).min_h(px(10.)));
                (format!("New in {}", r.version), col().gap(px(4.)).children(lines))
            }
            (Page::News, _) => return None,
            (Page::Licences, _) => {
                let all = LICENCES.iter().enumerate().map(|(i, (name, _))| {
                    tap(row(), ("licence", i), *name, transparent_black(), p)
                        .h(px(44.))
                        .px(px(10.))
                        .rounded(px(12.))
                        .child(txt(*name, 15., 500, p.text))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.help.page = Some(Page::Licence(i));
                            cx.notify();
                        }))
                });
                ("Licences".into(), col().children(all))
            }
            (Page::Licence(i), _) => {
                let (name, text) = LICENCES[i];
                // One piece per paragraph: a single text of 100 KB would be laid out again for each frame.
                let parts = text.split("\n\n").map(|t| txt(t.to_string(), 12., 400, p.muted));
                (name.into(), col().gap(px(8.)).children(parts))
            }
        };
        let back = if matches!(page, Page::Licence(_)) { Some(Page::Licences) } else { None };
        Some(
            col()
                .absolute()
                .top(px(crate::app::BAR))
                .left_0()
                .right_0()
                .bottom_0()
                .bg(p.page)
                .font_family(TEXT)
                .occlude()
                .child(row().justify_between().px(px(24.)).py(px(12.)).child(title(head, 21., p.text)).child(
                    round_button("page-close", assets::CLOSE, "Close", 36., false, p.control, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.help.page = back;
                            cx.notify();
                        },
                    )),
                ))
                .child(
                    div()
                        .id("page")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(24.))
                        .pb(px(24.))
                        .child(body.max_w(px(720.))),
                )
                .into_any_element(),
        )
    }

    /// A dot on the settings button: there is an update.
    pub fn dot(&self) -> Option<Div> {
        matches!(self.help.update, Update::Found(_) | Update::Ready).then(|| {
            div()
                .absolute()
                .top(px(4.))
                .right(px(4.))
                .size(px(8.))
                .rounded_full()
                .bg(cobalt())
                .border_1()
                .border_color(white())
        })
    }
}
