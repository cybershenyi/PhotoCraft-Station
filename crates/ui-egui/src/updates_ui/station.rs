//! Public Station releases only. Never install or execute downloaded content.
use super::station_version;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::mpsc, time::Duration};

const API: &str = "https://api.github.com/repos/cybershenyi/PhotoCraft-Station/releases";
const WEB: &str = "https://github.com/cybershenyi/PhotoCraft-Station/releases";

#[derive(Clone, Deserialize, Serialize, Default)]
struct Release {
    tag_name: String,
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Asset {
    name: String,
}

fn number(tag: &str) -> Option<Vec<u32>> {
    let version = tag.strip_prefix("studio-v").or_else(|| tag.strip_prefix('v')).unwrap_or(tag);
    let mut n = version
        .split('.')
        .map(|part| {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        })
        .collect::<Option<Vec<u32>>>()?;
    if !(3..=5).contains(&n.len()) {
        return None;
    }
    n.resize(5, 0);
    Some(n)
}

impl Release {
    fn version(&self) -> &str {
        self.tag_name.trim_start_matches("studio-").trim_start_matches('v')
    }
    fn link(&self, download: bool) -> String {
        if number(&self.tag_name).is_none() {
            return WEB.into();
        }
        if download {
            let suffix = if cfg!(windows) { "windows-x64.zip" } else { "macOS-arm64.dmg" };
            let name = format!("PhotoCraft-Station-{}-{suffix}", self.version());
            if self.assets.iter().any(|a| a.name == name)
                && (cfg!(all(target_os = "macos", target_arch = "aarch64")) || cfg!(all(windows, target_arch = "x86_64")))
            {
                return format!("{WEB}/download/{}/{name}", self.tag_name);
            }
        }
        format!("{WEB}/tag/{}", self.tag_name)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct History {
    seen: Vec<String>,
    announced: Option<Release>,
}

fn fetch() -> Result<Vec<Release>, ()> {
    let agent = ureq::Agent::new_with_config(ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).build());
    let mut response = agent
        .get(format!("{API}?per_page=50"))
        .header("User-Agent", "PhotoCraft-Station")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|_| ())?;
    let bytes = response.body_mut().with_config().limit(5 * 1024 * 1024).read_to_vec().map_err(|_| ())?;
    serde_json::from_slice(&bytes).map_err(|_| ())
}

enum Notice {
    Checking,
    Failed,
    Current,
    Installed(Release),
    Available(Release),
}

#[derive(Default)]
pub(crate) struct Updates {
    started: bool,
    manual: bool,
    history: History,
    rx: Option<mpsc::Receiver<Result<Vec<Release>, ()>>>,
    queue: VecDeque<Notice>,
}

fn state_path() -> std::path::PathBuf {
    crate::export_dialog::studio::config().join("station-release-notices.json")
}

impl Updates {
    pub(super) fn start(&mut self, ctx: &egui::Context, auto: bool) {
        if self.started {
            return;
        }
        self.started = true;
        self.history = std::fs::read(state_path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        // The bundled history window already covers this install, even offline.
        if !self.history.seen.iter().any(|v| v == station_version()) {
            self.history.seen.push(station_version().to_owned());
        }
        if auto {
            self.request(ctx);
        }
    }

    pub(crate) fn manual(&mut self, ctx: &egui::Context) {
        self.start(ctx, false);
        self.manual = true;
        self.queue.clear();
        self.queue.push_back(Notice::Checking);
        self.request(ctx);
    }

    fn request(&mut self, ctx: &egui::Context) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let repaint = ctx.clone();
        if std::thread::Builder::new()
            .name("station-releases".into())
            .spawn(move || {
                let _ = tx.send(fetch());
                repaint.request_repaint();
            })
            .is_err()
        {
            ctx.request_repaint();
        }
    }

    fn received(&mut self, result: Result<Vec<Release>, ()>, version: &str) {
        self.queue.clear();
        let manual = std::mem::take(&mut self.manual);
        let nightly = version.split_once("-nightly.").map(|(base, _)| base);
        let Some(local) = number(nightly.unwrap_or(version)) else { return };
        let mut releases = result.unwrap_or_default().into_iter().filter(|r| !r.draft && !r.prerelease && number(&r.tag_name).is_some()).collect::<Vec<_>>();
        releases.sort_by_key(|r| number(&r.tag_name));
        let cached = self.history.announced.as_ref().filter(|r| !r.draft && !r.prerelease);
        if nightly.is_none() && !self.history.seen.iter().any(|v| number(v) == Some(local.clone()))
            && let Some(current) = releases.iter().chain(cached).find(|r| number(&r.tag_name).as_ref() == Some(&local))
            && current.body.as_ref().is_some_and(|b| !b.trim().is_empty())
        {
            self.queue.push_back(Notice::Installed(current.clone()));
        }
        match releases.pop() {
            Some(latest) if number(&latest.tag_name).is_some_and(|v| v > local || (nightly.is_some() && v == local)) => {
                if manual || cached.is_none_or(|r| number(&r.tag_name) != number(&latest.tag_name)) {
                    self.queue.push_back(Notice::Available(latest));
                }
            }
            Some(_) if manual && self.queue.is_empty() => self.queue.push_back(Notice::Current),
            None if manual && self.queue.is_empty() => self.queue.push_back(Notice::Failed),
            _ => {}
        }
    }

    fn dismiss(&mut self, path: &std::path::Path) {
        match self.queue.pop_front() {
            Some(Notice::Installed(r)) => self.history.seen.push(r.version().to_owned()),
            Some(Notice::Available(r)) => self.history.announced = Some(r),
            Some(Notice::Checking) => {
                self.rx = None;
                self.manual = false;
                return;
            }
            _ => return,
        }

        if let Ok(bytes) = serde_json::to_vec(&self.history) {
            let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
            let _ = std::fs::create_dir_all(path.parent().unwrap_or_else(|| std::path::Path::new(".")))
                .and_then(|_| std::fs::write(&tmp, bytes))
                .and_then(|_| std::fs::rename(tmp, path));
        }
    }

    pub(super) fn show(&mut self, ctx: &egui::Context) -> Option<String> {
        if let Some(rx) = &self.rx {
            let result = match rx.try_recv() {
                Ok(data) => Some(data),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.rx = None;
                self.received(result, station_version());
            }
        }
        let notice = self.queue.front()?;
        let (close, url) = dialog(ctx, notice);
        if close {
            self.dismiss(&state_path());
            ctx.request_repaint();
        }
        url
    }
}

fn dialog(ctx: &egui::Context, notice: &Notice) -> (bool, Option<String>) {
    let zh = crate::i18n::current().code().starts_with("zh");
    let tr = |cn: &'static str, en: &'static str| if zh { cn } else { en };
    let (title, release) = match notice {
        Notice::Checking => (tr("正在检查更新…", "Checking for updates…"), None),
        Notice::Failed => (tr("暂时无法获取更新", "Could not check for updates"), None),
        Notice::Current => (tr("已是最新版本", "You're up to date"), None),
        Notice::Available(r) => (tr("发现新版本", "Update available"), Some(r)),
        Notice::Installed(r) => ("What's New", Some(r)),
    };
    let available = matches!(notice, Notice::Available(_));
    let mut close = false;
    let mut url = None;
    let modal = egui::Modal::new(egui::Id::unique("station-release")).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.).clamp(220., if release.is_some() { 490. } else { 350. }));
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.add_sized([32., 30.], egui::Button::new("×").frame(false)).clicked();
            });
        });
        let version = release.map(Release::version).unwrap_or_else(|| station_version());
        ui.strong(format!("PhotoCraft Station  {version}"));
        if available {
            ui.weak(format!("{}  {}", tr("当前版本", "Installed"), station_version()));
        }
        ui.separator();
        if let Some(r) = release {
            egui::ScrollArea::vertical().id_salt(version).max_height((ctx.content_rect().height() * 0.52).min(390.)).show(ui, |ui| {
                for line in r.body.as_deref().unwrap_or_default().lines().take(600) {
                    let s = line.trim().replace("**", "");
                    if s.starts_with('#') {
                        ui.add_space(4.);
                        ui.strong(s.trim_start_matches('#').trim());
                    } else if let Some(item) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
                        ui.label(format!("•  {item}"));
                    } else if !s.is_empty() {
                        ui.label(s);
                    }
                }
            });
            ui.separator();
        }
        ui.horizontal_wrapped(|ui| {
            if matches!(notice, Notice::Checking) {
                ui.spinner();
            } else if ui.button(tr("查看 GitHub 发布页", "View on GitHub")).clicked() {
                url = Some(release.map_or_else(|| WEB.into(), |r| r.link(false)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Notice::Available(r) = notice
                    && ui.add_sized([104., 30.], egui::Button::new(tr("下载新版", "Download")).fill(ui.visuals().selection.bg_fill)).clicked()
                {
                    url = Some(r.link(true));
                    close = true;
                }
                close |= ui.add_sized([84., 30.], egui::Button::new(if available { tr("稍后再说", "Not now") } else { tr("关闭", "Close") })).clicked();
            });
        });
    });
    (close || modal.should_close() || crate::window_keys::take_escape(ctx), url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        Release { tag_name: tag.into(), body: Some("## This release\n- Faster preview\n- Clipboard fixes".into()), ..Release::default() }
    }

    #[test]
    fn station_upgrade_and_offline_notes_once() {
        let mut u = Updates::default();
        let next = release("studio-v0.24.6.4.010");
        let file = std::env::temp_dir().join(format!("pcs-release-test-{}.json", std::process::id()));
        u.received(Ok(vec![next.clone(), release("studio-v0.3.0")]), "0.24.6.4.006");
        assert!(matches!(u.queue.front(), Some(Notice::Available(_))));
        u.dismiss(&file);
        u.history = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        u.received(Ok(vec![next.clone()]), "0.24.6.4.006");
        assert!(u.queue.is_empty());
        u.manual = true;
        u.received(Ok(vec![next.clone()]), "0.24.6.4.006");
        assert!(matches!(u.queue.front(), Some(Notice::Available(_))));
        u.received(Err(()), "0.24.6.4.010");
        assert!(matches!(u.queue.front(), Some(Notice::Installed(_))));
        u.dismiss(&file);
        u.history = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        u.received(Ok(vec![next]), "0.24.6.4.010");
        assert!(u.queue.is_empty());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn nightly_is_manual_download_only() {
        for manual in [false, true] {
            let mut u = Updates { manual, ..Default::default() };
            let mut next = release("studio-v0.24.6.9");
            next.prerelease = true;
            u.received(Ok(vec![release("studio-v0.24.6.9-nightly.20261226"), next, release("v0.24.6.7")]), "0.24.6.8");
            assert!(!u.queue.iter().any(|n| matches!(n, Notice::Available(_) | Notice::Installed(_))));
        }
        let mut u = Updates::default();
        u.received(Ok(vec![release("studio-v0.24.6.9")]), "0.24.6.9-nightly.20261226");
        assert!(matches!(u.queue.front(), Some(Notice::Available(_))));
    }

    #[test]
    fn station_release_channels() {
        let mut u = Updates::default();
        let mut beta = release("v2.0.0");
        beta.prerelease = true;
        let mut draft = release("v3.0.0");
        draft.draft = true;
        u.received(Ok(vec![beta, draft, release("studio-v0.3.0"), release("v99.0.0-rc1")]), "0.24.6.4.006");
        assert!(u.queue.is_empty());
        u.received(Ok(vec![release("studio-v0.24.6.4.006"), release("v0.25.0")]), "0.24.6.4.006");
        assert!(matches!(u.queue.pop_front(), Some(Notice::Installed(_))));
        assert!(matches!(u.queue.pop_front(), Some(Notice::Available(_))));
        assert!(number("v1.2.3/../../").is_none());
        u.received(Err(()), "0.24.6.4.006");
        assert!(u.queue.is_empty());
        u.manual = true;
        u.received(Err(()), "0.24.6.4.006");
        assert!(matches!(u.queue.front(), Some(Notice::Failed)));
    }

    #[test]
    fn station_dialog_themes_escape() {
        for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
            for n in [Notice::Installed(release("studio-v0.24.6.4.006")), Notice::Available(release("studio-v0.24.6.4.007"))] {
                let ctx = egui::Context::default();
                ctx.set_visuals(visuals.clone());
                let mut closed = false;
                for i in 0..3 {
                    let mut raw = egui::RawInput::default();
                    raw.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 650.)));
                    if i == 2 {
                        raw.events.push(egui::Event::Key {
                            key: egui::Key::Escape,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                    let mut out = ctx.run_ui(raw, |ui| {
                        closed |= dialog(ui.ctx(), &n).0;
                    });
                    out.textures_delta.clear();
                    if i == 1 {
                        assert!(!ctx.tessellate(out.shapes, out.pixels_per_point).is_empty());
                        assert!(!closed);
                    }
                }
                assert!(closed);
            }
        }
    }

    #[test]
    #[ignore = "queries public GitHub Releases"]
    fn station_public_feed() {
        let releases = fetch().unwrap();
        assert!(releases.iter().any(|r| number(&r.tag_name).is_some() && r.body.is_some()));
    }
}
