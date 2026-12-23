//! macOS music player. Audio is isolated from editing.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::Receiver,
};
#[derive(Default, Serialize, Deserialize)]
struct Playlist {
    name: String,
    tracks: Vec<(String, String)>,
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Library {
    lists: Vec<Playlist>,
    list: usize,
    song: usize,
    gain: u8,
    order: usize,
    radio_names: Vec<String>,
    radio_index: usize,
    radio_selected: bool,
}
impl Default for Library {
    fn default() -> Self {
        Self { lists: vec![], list: 0, song: 0, gain: 38, order: 0, radio_names: vec![], radio_index: 0, radio_selected: false }
    }
}
#[derive(Default)]
pub(super) struct Player {
    store: Library,
    loaded: bool,
    child: Option<Child>,
    events: Option<Receiver<String>>,
    playing: bool,
    elapsed: f32,
    duration: f32,
    message: String,
    name: String,
    urls: String,
    editor: bool,
    radio: bool,
    catalog_requested: bool,
    catalog_only: bool,
}
impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}
fn time(v: f32) -> String {
    let n = v.max(0.) as u32;
    format!("{:02}:{:02}", n / 60, n % 60)
}
impl Player {
    fn save(&mut self) {
        self.store.radio_selected = self.radio;
        let tmp = config().join(format!("music-{}.tmp", std::process::id()));
        if let Err(e) = std::fs::create_dir_all(config())
            .and_then(|_| std::fs::write(&tmp, json!(&self.store).to_string()))
            .and_then(|_| std::fs::rename(tmp, config().join("music.json")))
        {
            self.message = e.to_string();
        }
    }
    fn ensure(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.store = std::fs::read(config().join("music.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        self.store.lists.retain(|list| !list.tracks.is_empty());
        self.store.list = self.store.list.min(self.store.lists.len().saturating_sub(1));
        self.store.song = self.store.song.min(self.len().saturating_sub(1));
        self.store.gain = self.store.gain.min(100);
        self.store.order %= 3;
        self.radio = cfg!(target_os = "macos") && (self.store.radio_selected || self.store.lists.is_empty());
        self.store.radio_index = self.store.radio_index.min(self.store.radio_names.len().saturating_sub(1));
        self.editor = false;
    }
    fn len(&self) -> usize {
        self.store.lists.get(self.store.list).map_or(0, |l| l.tracks.len())
    }
    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        self.catalog_only = false;
        self.events = None;
        self.playing = false;
        self.duration = 0.;
        self.elapsed = 0.;
    }
    fn send(&mut self, event: Value) {
        if event["play"] == true || (event["radio"] != true && event["track"].is_number()) || event["step"].is_number() {
            self.catalog_only = false;
        }
        if !self.child.as_mut().and_then(|c| c.stdin.as_mut()).is_some_and(|s| writeln!(s, "{event}").is_ok()) {
            self.stop();
            self.message = "播放服务未启动".into();
        }
    }
    fn play(&mut self, i: usize) {
        let Some((_, path)) = self.store.lists.get(self.store.list).and_then(|l| l.tracks.get(i)).cloned() else { return };
        self.launch(i, Some(path), true);
    }
    fn launch(&mut self, i: usize, path: Option<String>, autoplay: bool) {
        if path.is_some() && !self.radio && self.child.is_some() {
            self.store.song = i;
            self.elapsed = 0.;
            self.duration = 0.;
            self.playing = true;
            self.message = "载入中…".into();
            self.send(json!({"file":path,"play":true,"title":self.title()}));
            self.save();
            return;
        }
        self.stop();
        let Ok(mut process) =
            std::env::current_exe().and_then(|e| Command::new(e.with_file_name("player")).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn())
        else {
            self.message = "未能启动播放器".into();
            return;
        };
        let Some(out) = process.stdout.take() else { return };
        self.radio = path.is_none();
        if self.radio {
            self.store.radio_index = i;
        } else {
            self.store.song = i;
        }
        self.save();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for msg in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        self.child = Some(process);
        self.events = Some(rx);
        self.catalog_only = !autoplay;
        self.playing = autoplay;
        self.message = "载入中…".into();
        self.send(json!({"radio": self.radio,"order":self.store.order, "file":path,"title":self.title(),"track":i,"gain":self.store.gain as f32/100.,"play":autoplay}));
    }
    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        if let Some(events) = &self.events {
            ctx.request_repaint_after(std::time::Duration::from_millis(400));
            for line in events.try_iter().take(12).collect::<Vec<_>>() {
                let mut it = line.split_whitespace();
                match it.next() {
                    Some("remote") => match it.next() {
                        Some("next") => self.step(1),
                        Some("previous") => self.step(-1),
                        Some("play") => self.playing(true),
                        Some("pause") => self.playing(false),
                        Some("toggle") => self.playing(!self.playing),
                        _ => {}
                    },
                    Some("radio") => {
                        if let Ok(v) = serde_json::from_str::<Value>(&line[6..]) {
                            let old = self.store.radio_index;
                            if let Some(names) = v["names"].as_array() {
                                self.store.radio_names = names.iter().filter_map(|n| n.as_str().map(str::to_owned)).collect();
                            }
                            if self.catalog_only && !self.store.radio_names.is_empty() {
                                self.store.radio_index = self.store.radio_index.min(self.store.radio_names.len()-1);
                                self.save();
                                self.stop();
                                self.message.clear();
                                break;
                            }
                            if let Some(i) = v["track"].as_u64().map(|i| i as usize).filter(|&i| i < self.store.radio_names.len()) {
                                self.store.radio_index = i;
                            }
                            if v["names"].is_array() || old != self.store.radio_index {
                                self.save();
                            }
                            self.elapsed = v["seconds"].as_f64().unwrap_or(0.) as f32;
                            self.duration = v["duration"].as_f64().unwrap_or(0.) as f32;
                            self.playing = v["playing"].as_bool().unwrap_or(false);
                            if !self.store.radio_names.is_empty() {
                                self.message.clear();
                            }
                        }
                    }
                    Some("unavailable") => {
                        self.stop();
                        self.message = "电台暂不可用，请检查网络或稍后重试".into();
                        break;
                    }
                    Some("end") => {
                        self.play(self.next());
                        break;
                    }
                    Some("error") => {
                        self.stop();
                        self.message = "无法播放，请检查音频地址或格式".into();
                        break;
                    }
                    Some(state) => {
                        if matches!(state, "playing" | "paused") {
                            self.playing = state == "playing";
                        }
                        self.message = if state == "loading" { "缓冲中…".into() } else { String::new() };
                        self.elapsed = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.);
                        self.duration = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.);
                    }
                    _ => {}
                }
            }
            if self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(Some(_)))) {
                self.stop();
                self.message = "播放器已退出".into();
            }
        }
    }
    fn next(&self) -> usize {
        let n = self.len().max(1);
        match self.store.order {
            1 => self.store.song,
            2 if n > 1 => {
                let k = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |v| v.subsec_nanos() as usize);
                (self.store.song + 1 + k % (n - 1)) % n
            }
            _ => (self.store.song + 1) % n,
        }
    }

    fn title(&self) -> Option<&str> {
        if self.radio {
            self.store.radio_names.get(self.store.radio_index).map(String::as_str)
        } else {
            self.store.lists.get(self.store.list)?.tracks.get(self.store.song).map(|x| x.0.as_str())
        }
    }
    fn select(&mut self, i: usize) {
        if self.radio {
            if self.child.is_some() {
                self.send(json!({"track":i}));
                self.playing = self.child.is_some();
            } else {
                self.launch(i, None, true);
            }
        } else {
            self.play(i);
        }
    }
    fn playing(&mut self, play: bool) {
        if self.child.is_some() {
            self.send(json!({"play":play}));
            self.playing = play && self.child.is_some();
        } else if play {
            self.select(if self.radio { self.store.radio_index } else { self.store.song });
        }
    }
    fn step(&mut self, delta: isize) {
        if self.radio && self.child.is_some() {
            self.send(json!({"step":delta}));
            return;
        }
        let (i, n) = if self.radio { (self.store.radio_index, self.store.radio_names.len()) } else { (self.store.song, self.len()) };
        self.select((i as isize + delta).rem_euclid(n.max(1) as isize) as usize);
    }
    fn row(ui: &mut egui::Ui, text: String, selected: bool) -> egui::Response {
        let w = ui.available_width().max(1.);
        ui.add(egui::Button::selectable(selected, &text).truncate().min_size(egui::vec2(w, 29.))).on_hover_text(text)
    }
    fn library(&mut self, ui: &mut egui::Ui) {
        ui.strong("歌单");
        ui.separator();
        let mut remove = None;
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("albums").max_height((ui.available_height() - 40.).max(64.)).auto_shrink([false, false]).show(ui, |ui| {
            #[cfg(target_os = "macos")]
            if Self::row(ui, "冒险岛 · 网易云电台".into(), self.radio && !self.editor).clicked() {
                self.editor = false;
                if !self.radio {
                    self.stop();
                    self.radio = true;
                    self.catalog_requested = false;
                    self.message.clear();
                    self.save();
                }
            }
            for (i, l) in self.store.lists.iter().enumerate() {
                let r = Self::row(ui, l.name.clone(), !self.editor && !self.radio && i == self.store.list);
                if r.clicked() {
                    pick = Some(i);
                }
                r.context_menu(|ui| {
                    if ui.button("删除歌单").on_hover_text("仅从本地列表移除").clicked() {
                        remove = Some(i);
                        ui.close();
                    }
                });
            }
        });
        ui.separator();
        ui.toggle_value(&mut self.editor, "＋ 添加歌单");
        if let Some(i) = remove {
            if i == self.store.list {
                if !self.radio {
                    self.stop();
                }
                self.store.list = 0;
                self.store.song = 0;
            } else if i < self.store.list {
                self.store.list -= 1;
            }
            self.store.lists.remove(i);
            if self.store.lists.is_empty() {
                self.radio = cfg!(target_os = "macos");
            }
            self.save();
        } else if let Some(i) = pick {
            self.editor = false;
            if self.radio || i != self.store.list {
                self.stop();
                self.radio = false;
                self.message.clear();
                self.store.list = i;
                self.store.song = 0;
                self.save();
            }
        }
    }
    fn tracks(&mut self, ui: &mut egui::Ui) {
        let n = if self.radio { self.store.radio_names.len() } else { self.len() };
        let current = if self.radio { self.store.radio_index } else { self.store.song };
        ui.horizontal(|ui| {
            ui.strong("曲目");
            ui.weak(format!("共 {n} 首"));
        });
        ui.separator();
        if n == 0 {
            if !self.radio {
                ui.weak("请先添加歌单");
            } else if self.child.is_some() {
                ui.weak("正在加载电台曲目…");
            } else if !self.catalog_requested || ui.button("重新加载曲目").clicked() {
                self.catalog_requested = true;
                self.launch(self.store.radio_index, None, false);
                ui.ctx().request_repaint();
            }
            return;
        }
        egui::ScrollArea::vertical().id_salt(("tracks", self.radio, self.store.list)).auto_shrink([false, false]).show_rows(ui, 29., n, |ui, range| {
            for i in range {
                let name = if self.radio { &self.store.radio_names[i] } else { &self.store.lists[self.store.list].tracks[i].0 };
                if Self::row(ui, format!("{:02}     {}", i + 1, name), i == current).clicked() {
                    self.select(i);
                }
            }
        });
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        self.ensure();
        let width = ui.available_width();
        let reserve = if width < 330. {
            193.
        } else if width < 510. {
            155.
        } else {
            120.
        };
        let height = (ui.available_height() - reserve).max(100.);
        let left = (width * 0.29).clamp(92., 213.).min(width * 0.45);
        ui.allocate_ui_with_layout(egui::vec2(width, height), egui::Layout::left_to_right(egui::Align::Min), |ui| {
            ui.set_height(height);
            ui.allocate_ui_with_layout(egui::vec2(left, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_size(egui::vec2(left, height));
                self.library(ui);
            });
            ui.separator();
            let size = egui::vec2(ui.available_width().max(1.), height);
            ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_size(size);
                if self.editor {
                    egui::ScrollArea::vertical().id_salt("add").show(ui, |ui| self.add_list(ui));
                } else {
                    self.tracks(ui);
                }
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            let state = if !self.message.is_empty() {
                &self.message
            } else if self.playing {
                "正在播放"
            } else if self.child.is_some() {
                "已暂停"
            } else {
                "待播放"
            };
            ui.weak(state);
            ui.add(
                egui::Label::new(egui::RichText::new(self.title().unwrap_or(if self.radio { "冒险岛 · 网易云音乐电台" } else { "未选择曲目" })).strong())
                    .truncate(),
            );
        });
        ui.horizontal(|ui| {
            ui.monospace(time(self.elapsed));
            ui.spacing_mut().slider_width = (ui.available_width() - 56.).max(20.);
            let mut pos = self.elapsed;
            if ui.add_enabled(self.duration > 0., egui::Slider::new(&mut pos, 0.0..=self.duration.max(1.)).show_value(false)).changed() {
                self.elapsed = pos;
                self.send(json!({"seek":pos}));
            }
            ui.monospace(time(self.duration));
        });
        ui.horizontal_wrapped(|ui| {
            let ready = self.radio || self.len() != 0;
            for (action, label) in [(-1, "上一首"), (0, if self.playing { "暂停" } else { "播放" }), (1, "下一首"), (2, "停止")] {
                let (r, res) = ui.allocate_exact_size(egui::vec2(if action == 0 { 84. } else { 75. }, 33.), egui::Sense::click());
                let v = ui.style().interact(&res);
                let primary = action == 0 && ready;
                let color = if primary {
                    egui::Color32::WHITE
                } else if ready {
                    v.text_color()
                } else {
                    ui.visuals().weak_text_color()
                };
                let bg =
                    if primary { if res.hovered() { egui::Color32::from_rgb(0, 120, 216) } else { egui::Color32::from_rgb(0, 101, 184) } } else { v.bg_fill };
                let p = ui.painter();
                p.rect_filled(r, 6., bg);
                let caption = p.layout_no_wrap(label.to_owned(), egui::FontId::proportional(13.), color);
                let c = r.center() - egui::vec2((caption.size().x + 6.) * 0.5, 0.);
                let point = |x, y| c + egui::vec2(x, y);
                let bar = |x| p.rect_filled(egui::Rect::from_center_size(point(x, 0.), egui::vec2(2.7, 12.)), 0.6, color);
                if action == 2 {
                    p.rect_filled(egui::Rect::from_center_size(c, egui::vec2(10., 10.)), 1., color);
                } else if action == 0 && self.playing {
                    bar(-3.);
                    bar(3.);
                } else {
                    let d = if action < 0 { -1. } else { 1. };
                    p.add(egui::Shape::convex_polygon(vec![point(-5. * d, -6.), point(4. * d, 0.), point(-5. * d, 6.)], color, egui::Stroke::NONE));
                    if action != 0 {
                        bar(5. * d);
                    }
                }
                p.galley(point(12., -caption.size().y * 0.5), caption, color);
                if ready && res.clicked() {
                    match action {
                        0 => self.playing(!self.playing),
                        2 => {
                            self.stop();
                            self.message.clear();
                        }
                        _ => self.step(action),
                    }
                }
            }
            if width >= 510. {
                self.volume(ui);
            }
        });
        if width < 510. {
            ui.horizontal(|ui| self.volume(ui));
        }
    }
    fn volume(&mut self, ui: &mut egui::Ui) {
        ui.label("音量");
        ui.spacing_mut().slider_width = (ui.available_width() - 85.).clamp(28., 185.);
        let v = ui.scope(|ui| {
            let dark = ui.visuals().dark_mode;
            ui.visuals_mut().widgets.inactive.bg_fill = egui::Color32::from_gray(if dark { 94 } else { 184 });
            ui.visuals_mut().selection.bg_fill = ui.visuals().hyperlink_color;
            ui.add(egui::Slider::new(&mut self.store.gain, 0..=100).trailing_fill(true).show_value(false))
        }).inner;
        ui.monospace(format!("{}%", self.store.gain));
        let order = self.store.order;
        let name = crate::i18n::station(["列表循环", "单曲循环", "随机播放"][order]);
        let (rect, button) = ui.allocate_exact_size(egui::vec2(30.,30.), egui::Sense::click());
        button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        let style = ui.style().interact(&button);
        let painter = ui.painter();
        if button.hovered() || button.has_focus() {
            painter.rect_filled(rect, 5., style.bg_fill);
        }
        let stroke = egui::Stroke::new(1.6, style.text_color());
        let pt = |x,y| rect.center() + egui::vec2(x,y);
        for d in [-1_f32,1.] {
            if order == 2 {
                let line = vec![pt(-9.,-5.*d),pt(-5.,-5.*d),pt(4.,5.*d),pt(9.,5.*d)];
                painter.add(egui::Shape::line(line, stroke));
                painter.add(egui::Shape::line(vec![pt(6.,2.*d),pt(9.,5.*d),pt(6.,8.*d)],stroke));
            } else {
                painter.add(egui::Shape::line(vec![pt(-8.*d,2.*d),pt(-8.*d,-4.*d),pt(-6.*d,-6.*d),pt(7.*d,-6.*d)],stroke));
                painter.add(egui::Shape::line(vec![pt(4.*d,-9.*d),pt(7.*d,-6.*d),pt(4.*d,-3.*d)],stroke));
            }
        }
        if order == 1 {
            painter.text(rect.center(),egui::Align2::CENTER_CENTER,"1",egui::FontId::proportional(10.),stroke.color);
        }
        if button.on_hover_text(name).clicked() {
            self.store.order = (order + 1) % 3;
            if self.radio && self.child.is_some() { self.send(json!({"order":self.store.order})); }
            self.save();
        }
        if v.changed() && self.child.is_some() {
            self.send(json!({"gain":self.store.gain as f32/100.}));
        }
        if v.drag_stopped() || (v.changed() && !v.dragged()) {
            self.save();
        }
    }
    fn add_list(&mut self, ui: &mut egui::Ui) {
        if self.editor {
            let mut items = Vec::new();
            ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("歌单名称"));
            ui.add(
                egui::TextEdit::multiline(&mut self.urls).desired_width(f32::INFINITY).desired_rows(3).hint_text("每行一个 HTTPS 音频直链，也可填 歌名 | 链接"),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("添加链接").clicked() {
                    for line in self.urls.lines().map(str::trim).filter(|s| !s.is_empty()) {
                        let (name, url) = line.split_once('|').map_or((line.rsplit('/').next().unwrap_or(line), line), |(a, b)| (a.trim(), b.trim()));
                        if !url.starts_with("https://") || url.contains(char::is_whitespace) {
                            self.message = "只支持 HTTPS 音频直链".into();
                            items.clear();
                            break;
                        }
                        items.push((name.split('?').next().unwrap_or(name).to_string(), url.to_string()));
                    }
                }
                if ui.button("本地音乐…").clicked()
                    && let Some(files) = rfd::FileDialog::new().add_filter("音频", &["m4a", "mp3", "wav", "aac", "aiff", "flac"]).pick_files()
                {
                    for p in files {
                        items.push((p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p.to_string_lossy().into_owned()));
                    }
                }
            });
            if !items.is_empty() {
                self.stop();
                self.radio = false;
                let i = self.store.lists.len();
                let name = if self.name.trim().is_empty() { format!("歌单 {}", i + 1) } else { self.name.trim().into() };
                self.store.lists.push(Playlist { name, tracks: items });
                self.store.list = i;
                self.store.song = 0;
                self.message.clear();
                self.editor = false;
                self.urls.clear();
                self.name.clear();
                self.save();
            }
        }
    }
}
