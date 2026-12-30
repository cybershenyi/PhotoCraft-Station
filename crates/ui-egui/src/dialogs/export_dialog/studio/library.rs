//! Photo browser. Keep enumeration and title recognition off the paint path.
use super::*;
use egui::Ui;
use std::sync::mpsc::{self, Receiver};
// Subfolders and files have independent quotas on the same page.
const PAGE: usize = 100;

fn page_slice<T>(items: &[T], page: usize) -> &[T] {
    let start = (page * PAGE).min(items.len());
    &items[start..(start + PAGE).min(items.len())]
}

type Entries = (Vec<PathBuf>, Vec<String>);
#[derive(Default)]
pub(super) struct Library {
    pub(super) path: Option<PathBuf>,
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
                | "pcraft"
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
                        crate::export_dialog::studio::station_check(ui, &mut d.enabled, "");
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
    pub(super) fn view(&mut self, ui: &mut Ui, current: &[String], list: bool) -> Vec<String> {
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

            if ui.button("刷新").clicked() {
                next = Some(folder.clone())
            }
            let trail=folder.ancestors().take(3).collect::<Vec<_>>();
            for dir in trail.iter().rev() {
                if ui.selectable_label(*dir==folder,dir.file_name().map_or_else(||"/".into(),|n|n.to_string_lossy())).on_hover_text(dir.display().to_string()).clicked(){next=Some(dir.to_path_buf());}
                if *dir!=folder {ui.weak("›");}
            }
            let parent = folder.parent().filter(|path| !path.as_os_str().is_empty());
            if ui.add_enabled(parent.is_some(), egui::Button::new("↑ 上级目录")).clicked() {
                next = parent.map(Path::to_owned);
            }
            if ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("搜索文件名").desired_width(156.)).changed() {
                self.page = 0;
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        let query = self.query.to_lowercase();
        let matches = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase().contains(&query);
        let matching_dirs: Vec<_> = self.data.0.iter().filter(|p| matches(p)).collect();
        let matching_files: Vec<_> = self.data.1.iter().filter(|p| matches(Path::new(p))).collect();
        let total = matching_dirs.len() + matching_files.len();
        let pages = matching_dirs.len().max(matching_files.len()).div_ceil(PAGE).max(1);
        self.page = self.page.min(pages - 1);
        let folders = page_slice(&matching_dirs, self.page);
        let files: Vec<String> = page_slice(&matching_files, self.page).iter().copied().cloned().collect();
        let gap = ui.spacing().item_spacing.x;
        let width = ui.available_width();
        let cols = if list { 1 } else { ((width + gap) / (124. + gap)).floor().max(1.) as usize };
        let w = ((width + gap) / cols as f32 - gap).floor().max(1.);
        for row in folders.chunks(cols) {
            ui.horizontal(|ui| {
                for file in row {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    let height = if list { 32. } else { 88. };
                    let (rect, item) = ui.allocate_exact_size(egui::vec2(w,height), egui::Sense::click_and_drag());
                    super::chrome::pin_item(&item,file,true);
                    let item = item.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(file.display().to_string());
                    let style = ui.style().interact(&item);
                    let bg = if item.hovered() || item.has_focus() || item.is_pointer_button_down_on() {
                        style.bg_fill
                    } else { egui::Color32::TRANSPARENT };
                    ui.painter().rect_filled(rect, 6., bg);
                    let scale = if list { 0.42 } else { 1. };
                    let at = rect.min + if list { egui::vec2(8.,8.) } else { egui::vec2(w/2.-25.,12.) };
                    let blue = ui.visuals().hyperlink_color;
                    for (y,xsize,ysize,tint) in [(0.,21.,14.,0.72),(5.,50.,33.,0.72),(10.,50.,28.,1.)] {
                        let r = egui::Rect::from_min_size(at+egui::vec2(0.,y*scale),egui::vec2(xsize,ysize)*scale);
                        ui.painter().rect_filled(r, 4.*scale, blue.gamma_multiply(tint));
                    }
                    let label = if list { rect.shrink2(egui::vec2(5.,0.)).with_min_x(rect.left()+38.) }
                        else { rect.shrink2(egui::vec2(6.,0.)).with_min_y(rect.top()+51.) };
                    ui.place(label, egui::Label::new(name.as_ref()).truncate().halign(if list { egui::Align::Min } else { egui::Align::Center }).selectable(false));
                    if item.clicked() { next = Some((*file).clone()); }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("共 {} 项    {}/{}", total, self.page + 1, pages));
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
