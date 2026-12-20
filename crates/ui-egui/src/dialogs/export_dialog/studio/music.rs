//! macOS music player. Audio is isolated from editing and from the noise mixer.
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
}
impl Default for Library {
    fn default() -> Self {
        Self { lists: vec![], list: 0, song: 0, gain: 38, order: 0 }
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
    radio_names: Vec<String>,
    radio_index: usize,
    radio: bool,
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
        if let Err(e) = std::fs::create_dir_all(config()).and_then(|_| std::fs::write(config().join("music.json"), json!(&self.store).to_string())) {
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
        self.radio = false;
        self.events = None;
        self.playing = false;
        self.duration = 0.;
        self.elapsed = 0.;
    }
    fn send(&mut self, event: Value) {
        if !self.child.as_mut().and_then(|c| c.stdin.as_mut()).is_some_and(|s| writeln!(s, "{event}").is_ok()) {
            self.stop();
            self.message = "播放服务未启动".into();
        }
    }
    fn play(&mut self, i: usize) {
        let Some((_, path)) = self.store.lists.get(self.store.list).and_then(|l| l.tracks.get(i)).cloned() else { return };
        self.launch(i, Some(path));
    }
    fn launch(&mut self, i: usize, path: Option<String>) {
        self.stop();
        let Ok(mut process) =
            std::env::current_exe().and_then(|e| Command::new(e.with_file_name("player")).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn())
        else {
            self.message = "未能启动播放器".into();
            return;
        };
        let Some(out) = process.stdout.take() else { return };
        self.radio = path.is_none();
        if !self.radio { self.store.song = i; }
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
        self.playing = true;
        self.message = "载入中…".into();
        self.send(json!({"radio": self.radio, "file":path,"gain":self.store.gain as f32/100.,"play":true}));
    }
    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        if let Some(events) = &self.events {
            ctx.request_repaint_after(std::time::Duration::from_millis(400));
            for line in events.try_iter().take(12).collect::<Vec<_>>() {
                let mut it = line.split_whitespace();
                match it.next() {
                    Some("radio") => {
                        if let Ok(v) = serde_json::from_str::<Value>(&line[6..]) {
                            if let Some(names) = v["names"].as_array() {
                                self.radio_names = names.iter().filter_map(|n| n.as_str().map(str::to_owned)).collect();
                            }
                            self.radio_index = v["track"].as_u64().unwrap_or(0) as usize;
                            self.elapsed = v["seconds"].as_f64().unwrap_or(0.) as f32;
                            self.duration = v["duration"].as_f64().unwrap_or(0.) as f32;
                            self.playing = v["playing"].as_bool().unwrap_or(false);
                            if !self.radio_names.is_empty() { self.message.clear(); }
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
    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        self.ensure();
        #[cfg(target_os="macos")]
        if ui.add(egui::Button::new("♫  冒险岛 · 网易云音乐电台").frame(false)).clicked() && !self.radio {
            self.radio_names.clear();
            self.editor = false;
            self.launch(0, None);
        }
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            for (i, l) in self.store.lists.iter().enumerate() {
                if ui.selectable_label(!self.radio && i == self.store.list, &l.name).clicked() {
                    pick = Some(i)
                }
            }
            ui.toggle_value(&mut self.editor, "＋ 添加歌单");
        });
        if let Some(i) = pick
            && (self.radio || i != self.store.list)
        {
            self.stop();
            self.store.list = i;
            self.store.song = 0;
            self.save();
        }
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
        if !self.message.is_empty() {
            ui.small(&self.message);
        }
        if self.radio {
            ui.horizontal_wrapped(|ui| {
                if ui.button("上一首").clicked() {self.send(json!({"step":-1}));}
                if ui.button(if self.playing {"暂停"} else {"播放"}).clicked() {self.send(json!({"play":!self.playing}));}
                if ui.button("下一首").clicked() {self.send(json!({"step":1}));}
                if ui.button("停止").clicked() {self.stop();self.message.clear();}
            });
            ui.spacing_mut().slider_width = (ui.available_width()-105.).max(60.);
            if ui.add(egui::Slider::new(&mut self.store.gain,0..=100).suffix("%").text("音量")).changed() {
                self.send(json!({"gain":self.store.gain as f32/100.}));
            }
            if self.duration>0. {
                let mut t=self.elapsed;let label=time(t);
                if ui.add(egui::Slider::new(&mut t,0.0..=self.duration).text(label).show_value(false)).changed(){self.send(json!({"seek":t}));}
            }
            for (i,title) in self.radio_names.iter().enumerate() {
                if ui.selectable_label(i==self.radio_index,title).clicked() {self.send(json!({"track":i}));break;}
            }
            return;
        }
        let n = self.len();
        if n == 0 {
            return;
        }
        ui.separator();
        let k = self.store.song;
        let text = &self.store.lists[self.store.list].tracks[k].0;
        ui.strong(text);
        ui.horizontal_wrapped(|ui| {
            if ui.button("上一首").clicked() {
                self.play((k + n - 1) % n)
            }
            if ui.button(if self.playing { "暂停" } else { "播放" }).clicked() {
                if self.child.is_some() {
                    self.playing = !self.playing;
                    self.send(json!({"play":self.playing}));
                } else {
                    self.play(k)
                }
            }
            if ui.button("下一首").clicked() {
                self.play((k + 1) % n)
            }
            if ui.button(["顺序播放", "单曲循环", "随机播放"][self.store.order]).clicked() {
                self.store.order = (self.store.order + 1) % 3;
                self.save();
            }
        });
        ui.spacing_mut().slider_width = (ui.available_width() - 125.).max(62.);
        ui.horizontal_wrapped(|ui| {
            let mut t = self.elapsed;
            if ui.add_enabled(self.duration > 0., egui::Slider::new(&mut t, 0.0..=self.duration.max(1.)).show_value(false)).changed() {
                self.elapsed = t;
                self.send(json!({"seek":t}));
            }
            ui.small(format!("{} / {}", time(self.elapsed), time(self.duration)));
        });
        let v = ui.add(egui::Slider::new(&mut self.store.gain, 0..=100).text("音乐音量").suffix("%"));
        if v.changed() && self.child.is_some() {
            self.send(json!({"gain":self.store.gain as f32/100.}));
        }
        if v.drag_stopped() || (v.changed() && !v.dragged()) {
            self.save();
        }
        ui.separator();
        let list = &self.store.lists[self.store.list];
        let mut song = None;
        for (j, (title, _)) in list.tracks.iter().enumerate() {
            if ui.selectable_label(j == k, format!("{:02}     {}", j + 1, title)).clicked() {
                song = Some(j)
            }
        }
        if let Some(i) = song {
            self.play(i)
        }
        ui.menu_button("删除歌单", |ui| {
            if ui.button("仅移除此歌单，保留原文件").clicked() {
                self.stop();
                self.store.lists.remove(self.store.list);
                self.store.list = 0;
                self.store.song = 0;
                self.save();
                self.editor = false;
                ui.close();
            }
        });
    }
}
