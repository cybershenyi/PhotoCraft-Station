//! Photo browser. Keep enumeration and title recognition off the paint path.
use super::*;
use egui::Ui;
use std::sync::mpsc::{self, Receiver};
const PAGE: usize = 24;
type Entries = (Vec<PathBuf>, Vec<String>);
#[derive(Default)]
pub(super) struct Library {
    path: Option<PathBuf>,
    query: String,
    page: usize,
    data: Entries,
    index: Option<Receiver<Result<Entries, String>>>,
    names: Vec<Draft>,
    work: Option<Receiver<(usize, Result<String, String>)>>,
    message: String,
    review: bool,
}
struct Draft {
    file: PathBuf,
    enabled: bool,
    title: String,
    result: String,
    modified: Option<std::time::SystemTime>,
}
fn read(folder: &Path) -> Result<Entries, String> {
    let mut folders = Vec::new();
    let mut photos = Vec::new();
    for e in std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten() {
        let path = e.path();
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            folders.push(path);
            continue;
        }
        if !t.is_file() {
            continue;
        }
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        if matches!(
            ext.as_str(),
            "jpg"
                | "jpeg"
                | "png"
                | "bmp"
                | "psd"
                | "psb"
                | "gif"
                | "tiff"
                | "tif"
                | "webp"
                | "exr"
                | "avif"
                | "heic"
                | "svg"
                | "pdf"
                | "dng"
                | "ora"
                | "photocraft"
        ) {
            photos.push((e.metadata().ok().and_then(|m| m.modified().ok()), path));
        }
    }
    folders.sort();
    photos.sort_unstable_by(|a, b| b.cmp(a));
    Ok((folders, photos.into_iter().filter_map(|(_, p)| p.into_os_string().into_string().ok()).collect()))
}
impl Library {
    pub(super) fn active(&self) -> bool {
        self.path.is_some()
    }
    pub(super) fn scan(&mut self, folder: PathBuf, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        *self = Self { path: Some(folder.clone()), index: Some(rx), ..Self::default() };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(read(&folder));
            ctx.request_repaint();
        });
    }
    fn suggest(&mut self, paths: &[String], ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.work = Some(rx);
        self.names = paths
            .iter()
            .map(|p| Draft {
                file: p.into(),
                title: String::new(),
                enabled: false,
                result: "识别中".into(),
                modified: std::fs::metadata(p).ok().and_then(|m| m.modified().ok()),
            })
            .collect();
        let paths = paths.to_vec();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for (i, p) in paths.iter().enumerate() {
                if tx.send((i, ocr::suggest(Path::new(p)))).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
            drop(tx);
            ctx.request_repaint();
        });
    }
    fn drafts(&mut self, ui: &mut Ui, current: &[String]) {
        if let Some(rx) = &self.work {
            loop {
                match rx.try_recv() {
                    Ok((i, value)) => {
                        if let Some(d) = self.names.get_mut(i) {
                            match value {
                                Ok(t) if !t.is_empty() => {
                                    d.title = t;
                                    d.enabled = true;
                                    d.result.clear();
                                }
                                _ => {
                                    d.title = d.file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                                    d.result = "手动填写".into();
                                }
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.work = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
        }
        ui.weak("本机识别标题和关键词。名称可逐项修改，保留扩展名，跳过重名和正在编辑的文件。");
        let mut count = 0;
        for (i, d) in self.names.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    let busy = current.iter().any(|p| Path::new(p) == d.file);
                    ui.add_enabled_ui(!busy && !d.title.is_empty() && d.result != "已完成", |ui| {
                        ui.checkbox(&mut d.enabled, "");
                    });
                    ui.add_sized([210., 22.], egui::Label::new(d.file.file_name().unwrap_or_default().to_string_lossy()).truncate());
                    ui.add_enabled(d.result != "识别中" && d.result != "已完成" && !busy, egui::TextEdit::singleline(&mut d.title).desired_width(300.));
                    if busy {
                        d.enabled = false;
                    }
                    ui.weak(if busy { "已打开" } else { &d.result });
                    if d.enabled && !d.title.trim().is_empty() {
                        count += 1;
                    }
                })
            });
        }
        let mut apply = false;
        ui.horizontal(|ui| {
            if self.work.is_some() {
                ui.spinner();
            }
            if ui.button("返回文件夹").clicked() {
                self.work = None;
                self.names.clear();
                self.review = false;
            }
            if self.review {
                apply = ui.button(format!("确认重命名 {count} 个文件")).clicked() && count > 0;
                if ui.button("取消").clicked() {
                    self.review = false;
                }
            } else if ui.add_enabled(count > 0 && self.work.is_none(), egui::Button::new(format!("应用所选  ·  {count}"))).clicked() {
                self.review = true;
            }
        });
        if apply {
            self.review = false;
            for d in self.names.iter_mut().filter(|d| d.enabled && !d.title.trim().is_empty()) {
                let check = std::fs::symlink_metadata(&d.file).ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok());
                if check.is_none() || check != d.modified {
                    d.result = "原文件有变化，请刷新".into();
                    continue;
                }
                match rename(&d.file, &d.title) {
                    Ok(dest) => {
                        if let Some(p) = self.data.1.iter_mut().find(|p| Path::new(p) == d.file) {
                            *p = dest.to_string_lossy().into_owned();
                        }
                        d.file = dest;
                        d.enabled = false;
                        d.result = "已完成".into();
                    }
                    Err(e) => d.result = e,
                }
            }
        }
    }
    pub(super) fn view(&mut self, ui: &mut Ui, current: &[String]) -> Vec<String> {
        if let Some(rx) = &self.index {
            match rx.try_recv() {
                Ok(data) => {
                    match data {
                        Ok(d) => self.data = d,
                        Err(e) => self.message = e,
                    }
                    self.index = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return vec![];
                }
                Err(_) => {
                    self.message = "文件夹读取失败".into();
                    self.index = None;
                }
            }
        }
        let Some(folder) = self.path.clone() else { return vec![] };
        if !self.names.is_empty() {
            self.drafts(ui, current);
            return vec![];
        }
        ui.separator();
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("最近项目").clicked() {
                *self = Self::default();
            }
            if ui.button("上一级").clicked() {
                next = folder.parent().map(Path::to_owned);
            }
            if ui.button("刷新").clicked() {
                next = Some(folder.clone())
            }
            ui.strong(folder.file_name().unwrap_or_default().to_string_lossy()).on_hover_text(folder.display().to_string());
            if ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("搜索文件名").desired_width(156.)).changed() {
                self.page = 0;
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        let query = self.query.to_lowercase();
        let matches = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase().contains(&query);
        let entries = self
            .data
            .0
            .iter()
            .filter(|p| matches(p))
            .chain(self.data.1.iter().map(Path::new).filter(|p| matches(p)).map(Path::to_owned).collect::<Vec<_>>().iter())
            .cloned()
            .collect::<Vec<_>>();
        let pages = entries.len().div_ceil(PAGE).max(1);
        self.page = self.page.min(pages - 1);
        let mut files = Vec::new();
        ui.horizontal_wrapped(|ui| {
            for file in entries.iter().skip(self.page * PAGE).take(PAGE) {
                if self.data.0.binary_search(file).is_ok() {
                    let item = ui.button(format!("       {}", file.file_name().unwrap_or_default().to_string_lossy()));
                    let at = item.rect.left_center() + egui::vec2(6., -5.);
                    let blue = ui.visuals().hyperlink_color;
                    for (offset, size) in [(0.,egui::vec2(7.,5.)),(2.,egui::vec2(14.,10.))] {
                        ui.painter().rect_filled(egui::Rect::from_min_size(at+egui::vec2(0.,offset),size),1.5,blue);
                    }
                    if item.clicked() {
                        next = Some(file.clone());
                    }
                } else {
                    files.push(file.to_string_lossy().into_owned())
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("共 {} 项    {}/{}", entries.len(), self.page + 1, pages));
            if pages > 1 {
                if ui.add_enabled(self.page > 0, egui::Button::new("上一页")).clicked() {
                    self.page = self.page.saturating_sub(1);
                }
                if ui.add_enabled(self.page + 1 < pages, egui::Button::new("下一页")).clicked() {
                    self.page += 1;
                }
            }
            if !files.is_empty() && ui.button("本页批量拟名…").clicked() {
                self.suggest(&files, ui.ctx());
            }
        });
        if let Some(p) = next {
            self.scan(p, ui.ctx());
            return vec![];
        }
        files
    }
}
