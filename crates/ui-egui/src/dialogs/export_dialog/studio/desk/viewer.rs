//! Candidate preview. Each request owns its receiver so late decodes cannot replace another image.
use super::*;
use crate::i18n::station;
use egui::{Rect, Sense, Vec2, pos2};

#[derive(Default)]
struct Picture {
    tex: Option<TextureHandle>,
    rx: Option<Receiver<Result<TextureHandle, String>>>,
    error: Option<String>,
}

impl Picture {
    fn load(
        ctx: &egui::Context,
        cached: Option<TextureHandle>,
        decode: impl FnOnce(&egui::Context, u32) -> Result<TextureHandle, String> + Send + 'static,
    ) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let limit = ctx.input(|i| i.max_texture_side).min(4096) as u32;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if tx.send(decode(&ctx, limit)).is_ok() {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        });
        Self { tex: cached, rx: Some(rx), error: None }
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Ok(t)) => self.tex = Some(t),
                Ok(Err(e)) => self.error = Some(e),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.error = Some("Decode failed".into()),
            }
            self.rx = None;
        }
    }
}

pub(super) struct PreviewImage {
    pub(super) path: Option<PathBuf>,
    title: String,
    aspect: f32,
    result: Picture,
    original: Picture,
    sources: Vec<Arc<Vec<u8>>>,
    has_base: bool,
    selected: usize,
    compare: bool,
    split: f32,
    zoom: f32,
    pan: Vec2,
}

impl Desk {
    pub(super) fn enlarge(&mut self, ctx: &egui::Context, path: &Path) {
        let item = self.gallery.iter().position(|(p, _)| p == path);
        if item.is_some() {
            self.picked = item;
        }
        let cached = self.studio_preview.as_ref().filter(|(p, _, _)| p == path).map(|(_, _, t)| t.clone()).or_else(|| item.map(|i| self.gallery[i].1.clone()));
        let size = cached
            .as_ref()
            .map(|t| t.size_vec2())
            .or_else(|| image::image_dimensions(path).ok().map(|(w, h)| vec2(w as f32, h as f32)))
            .unwrap_or(Vec2::splat(1.));
        let draft = self.jobs.iter().find(|t| t.images.iter().any(|x| x == path)).map(|t| &t.draft);
        let file = path.to_owned();
        let mut p = PreviewImage::new(
            path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            size,
            Picture::load(ctx, cached, move |ctx, limit| Desk::image_texture(ctx, &file, limit)),
        );
        p.path = Some(path.to_owned());
        if let Some(d) = draft {
            p.sources = d.sources.clone();
            p.has_base = d.base_size.is_some();
            if let Some(old) = &self.zoom {
                p.compare = old.compare && !p.sources.is_empty();
                p.split = old.split;
                if let Some(src) = old.sources.get(old.selected) {
                    p.selected = p.sources.iter().position(|s| Arc::ptr_eq(src, s)).unwrap_or(0);
                }
            }
        }
        self.zoom = Some(p);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

fn size_for(aspect: f32, screen: Vec2) -> Vec2 {
    let bounds = (screen * 0.9).max(vec2(350., 260.));
    let h = (bounds.y - 100.).min((bounds.x - 16.) / aspect);
    vec2((h * aspect + 16.).max(520.), (h + 100.).max(320.)).min(bounds)
}

impl PreviewImage {
    fn new(title: String, size: Vec2, result: Picture) -> Self {
        Self {
            title,
            result,
            path: None,
            aspect: size.x / size.y.max(1.),
            original: Picture::default(),
            sources: vec![],
            has_base: false,
            selected: 0,
            compare: false,
            split: 0.5,
            zoom: 1.,
            pan: Vec2::ZERO,
        }
    }
    pub(super) fn reference(title: String, t: TextureHandle) -> Self {
        Self::new(title, t.size_vec2(), Picture { tex: Some(t), ..Default::default() })
    }
    pub(super) fn window_size(&self, ctx: &egui::Context) -> Vec2 {
        let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or_else(|| ctx.content_rect().size());
        size_for(self.aspect * if self.compare { 2. } else { 1. }, screen)
    }
    fn reset(&mut self) {
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
    }
    fn load_source(&mut self, ctx: &egui::Context) {
        let bytes = self.sources[self.selected].clone();
        self.original = Picture::load(ctx, None, move |ctx, limit| {
            let pic = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
            let img = if pic.width().max(pic.height()) > limit { pic.thumbnail(limit, limit) } else { pic };
            Ok(pixels::texture(ctx, "comparison-source", &img.into_rgba8()))
        });
    }
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        position: Option<usize>,
        total: usize,
        identity: Option<&(TextureHandle, String)>,
        tasks: &[Task],
        file: Option<&output::FileInfo>,
        notice: &mut String,
        step: &mut isize,
    ) -> bool {
        let mut open_document = false;
        let zh = crate::i18n::current().code().starts_with("zh");
        let lang = |cn: &'static str, en: &'static str| if zh { cn } else { en };
        self.result.poll();
        self.original.poll();
        let width = ui.available_width();
        let single = lang("单图", "Single");
        let compare = lang("对比参考图", "Compare");
        let mut separate = false;
        let modes = |ui: &mut Ui, this: &mut Self, separate: &mut bool| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding.x = 4.;
            let font = egui::TextStyle::Button.resolve(ui.style());
            let measure = |text: &str| ui.painter().layout_no_wrap(text.into(), font.clone(), Color32::WHITE)
                .size().x.ceil() + 8.;
            let group = measure(single) + measure(compare) + 4.;
            let right = measure(station("存到原路径")) + measure(station("导出 PNG")) + 16.;
            let gap = ui.available_rect_before_wrap().width() - (width + group) / 2.;
            if !*separate && (gap < 2. || (width - group) / 2. < right) {
                *separate = true;
                return;
            }
            ui.add_space(gap.max(0.));
            if ui.add(Button::new(single).selected(!this.compare)).clicked() {
                this.compare = false;
            }
            if ui.add_enabled(!this.sources.is_empty(), Button::new(compare).selected(this.compare))
                .on_disabled_hover_text(lang("该任务没有可用的原图或参考图", "No source image available for this task"))
                .clicked() {
                this.compare = true;
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding.x = 4.;
            if let Some(i) = position {
                ui.small(format!("{}/{}", i + 1, total)).on_hover_text(&self.title);
            }
            if let Some((icon, name)) = identity {
                ui.add(egui::Image::new((icon.id(), vec2(21., 21.))).corner_radius(11.)).on_hover_text(name);
            }
            if ui.button(station("适应窗口")).clicked() {
                self.reset();
            }
            if let Some(path) = &self.path {
                open_document = ui.button(station("打开为新文档")).on_hover_text(path.display().to_string()).clicked();
            }
            if self.path.is_some() {
                if self.compare {
                    if self.sources.len() > 1 {
                        let base = self.has_base;
                        let title = |i: usize| {
                            if i == 0 && base {
                                lang("底图", "Base").to_string()
                            } else {
                                format!("{} {}", lang("参考图", "Ref"), i + 1 - usize::from(base))
                            }
                        };
                        let prev = self.selected;
                        egui::ComboBox::from_id_salt("compare-source").width(68.).selected_text(title(prev)).show_ui(ui, |ui| {
                            for i in 0..self.sources.len() {
                                ui.selectable_value(&mut self.selected, i, title(i));
                            }
                        });
                        if self.selected != prev {
                            self.original = Picture::default();
                            self.reset();
                        }
                    }
                }
            }
            if self.path.is_some() {
                modes(ui, self, &mut separate);
            }
            if let Some(path) = &self.path {
                let font = egui::TextStyle::Button.resolve(ui.style());
                let needed = ["存到原路径", "导出 PNG"]
                    .iter()
                    .map(|key| ui.painter().layout_no_wrap(station(key).into(), font.clone(), Color32::WHITE).size().x + 2. * ui.spacing().button_padding.x)
                    .sum::<f32>();
                let gap = ui.available_rect_before_wrap().width() - needed - 12.;
                if gap > 0. {
                    ui.add_space(gap);
                }
                output::save_buttons(ui, path, tasks, notice);
            }
        });
        if separate {
            ui.horizontal(|ui| modes(ui, self, &mut separate));
        }
        if self.compare && self.original.tex.is_none() && self.original.rx.is_none() && self.original.error.is_none() {
            self.load_source(ui.ctx());
        }
        if self.path.is_some() && !notice.is_empty() {
            ui.add(egui::Label::new(notice.as_str()).truncate()).on_hover_text(notice.as_str());
        }
        let foot = if self.path.is_some() { 2. * (ui.text_style_height(&egui::TextStyle::Small) + ui.spacing().item_spacing.y) + 6. } else { 0. };
        let (r, _) = ui.allocate_exact_size(vec2(width, (ui.available_height() - foot).max(40.)), Sense::hover());
        let mut result = r;
        let mut left = None;
        if self.compare {
            let middle = r.left() + r.width() * self.split;
            let bar = ui
                .interact(Rect::from_center_size(pos2(middle, r.center().y), vec2(10., r.height())), ui.scope_id().with("divider"), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if bar.dragged()
                && let Some(at) = bar.interact_pointer_pos()
            {
                self.split = ((at.x - r.left()) / r.width()).clamp(0.15, 0.85);
            }
            let x = r.left() + r.width() * self.split;
            let mut a = r;
            a.max.x = x - 5.;
            result.min.x = x + 5.;
            left = Some(a);
            ui.painter().vline(
                x,
                r.y_range(),
                if bar.hovered() || bar.dragged() { ui.visuals().selection.stroke } else { ui.visuals().widgets.noninteractive.bg_stroke },
            );
        }
        let panes = [(left, &self.original, lang("原图", "Source")), (Some(result), &self.result, lang("生成图", "Result"))];
        // Pan in units of fitted image size so different resolutions stay registered.
        for (area, pic, label) in panes {
            if let (Some(a), Some(t)) = (area, &pic.tex) {
                let size = panels::fit(t, a.size());
                let hit = ui.interact(a, ui.scope_id().with(label), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
                if hit.hovered()
                    && let Some(at) = hit.hover_pos()
                {
                    let next = (self.zoom * (ui.input(|i| i.smooth_scroll_delta.y) * 0.006).exp()).clamp(0.1, 32.);
                    let point = (at - a.center()) / size;
                    self.pan = point + (self.pan - point) * (next / self.zoom);
                    self.zoom = next;
                }
                self.pan += hit.drag_delta() / size;
                if hit.double_clicked() {
                    self.zoom = 1.;
                    self.pan = Vec2::ZERO;
                }
            }
        }
        for (area, pic, label) in panes {
            let Some(a) = area else { continue };
            let painter = ui.painter_at(a);
            painter.rect_filled(a, 3., ui.visuals().extreme_bg_color);
            if let Some(t) = &pic.tex {
                let size = panels::fit(t, a.size());
                painter.image(t.id(), Rect::from_center_size(a.center() + self.pan * size, size * self.zoom), panels::uv(), Color32::WHITE);
            }
            if pic.tex.is_none() || pic.error.is_some() {
                painter.text(
                    a.center(),
                    egui::Align2::CENTER_CENTER,
                    pic.error.as_deref().unwrap_or(lang("正在加载…", "Loading…")),
                    egui::FontId::proportional(13.),
                    ui.visuals().text_color(),
                );
            }
            if self.compare {
                let tag = Rect::from_min_size(a.min + vec2(8., 8.), vec2(56., 22.));
                painter.rect_filled(tag, 5., Color32::from_black_alpha(165));
                painter.text(tag.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(12.), Color32::WHITE);
            }
        }
        if position.is_some() && total > 1 {
            *step = panels::preview_navigation(ui, r);
        }
        if let Some((path, local, receipt)) = file
            && self.path.as_ref() == Some(path)
        {
            let info = receipt.as_ref().map(|r| r.describe(zh)).unwrap_or_default();
            let full = format!("{}\n{} {}", info, lang("本地文件", "Local file"), local);
            let lines = if let Some(r) = receipt {
                let tokens = r.tokens.total.map(|v| v.to_string()).unwrap_or_else(|| "—".into());
                let cost = r.cost.as_deref().unwrap_or(lang("费用未提供", "Cost N/A"));
                let input = r.inputs.iter().map(|v| v.map_or_else(|| "—".into(), |(w, h)| format!("{w}×{h}"))).collect::<Vec<_>>().join(" + ");
                let requested = r.requested.as_deref().unwrap_or(lang("自动", "Auto"));
                let (w, h) = r.returned;
                let bytes = output::file_size(r.bytes as u64);
                [
                    format!("{} · {:.1} s · {} · {} {} · Token {tokens} · {cost}", r.submitted, r.seconds, r.model, r.count, lang("张", "img")),
                    format!(
                        "{} {} · {} {requested} · {} {w}×{h} px ({bytes}) · {} {local}",
                        lang("提交", "Input"),
                        if input.is_empty() { "—" } else { &input },
                        lang("请求", "Request"),
                        lang("返图", "Output"),
                        lang("本地", "Local")
                    ),
                ]
            } else {
                [self.title.clone(), local.clone()]
            };
            for text in lines {
                ui.add(egui::Label::new(RichText::new(text.trim_matches([' ', '·'])).small().weak()).truncate()).on_hover_text(&full);
            }
        }
        open_document
    }
}

#[test]
fn station_viewer_compare_and_fit() {
    use egui_kittest::kittest::Queryable;
    let screen = vec2(1440., 900.);
    let portrait = size_for(0.65, screen);
    assert!(portrait.x < portrait.y && size_for(1.8, screen).x > portrait.x);
    assert!(size_for(1., screen).y <= screen.y);
    let ctx = egui::Context::default();
    let image = image::RgbaImage::from_pixel(120, 180, image::Rgba([32, 122, 204, 255]));
    let mut p = PreviewImage::reference("Preview".into(), pixels::texture(&ctx, "test", &image));
    p.path = Some("test.png".into());
    p.sources.push(Arc::new(pixels::png(&image).unwrap()));
    p.sources.push(Arc::new(pixels::png(&image).unwrap()));
    let file = (
        PathBuf::from("test.png"),
        "120 × 180 px · PNG · 1 KB".into(),
        Some(receipt::Receipt {
            avatar: None,
            provider: "Example".into(),
            submitted: "2026-12-27 15:54:51".into(),
            seconds: 27.4,
            model: "example-image".into(),
            inputs: vec![Some((80, 120))],
            requested: None,
            returned: (120, 180),
            bytes: 1024,
            count: 1,
            tokens: receipt::Tokens::read(&serde_json::json!({"usage":{"total_tokens":2809}})),
            cost: Some("US$0.054".into()),
        }),
    );
    let mut h = egui_kittest::Harness::builder().allow_missing_glyphs().with_context(ctx.clone()).with_size(vec2(820., 580.)).build_ui_state(
        move |ui, p: &mut PreviewImage| {
            p.draw(ui, Some(0), 2, None, &[], Some(&file), &mut String::new(), &mut 0);
        },
        p,
    );
    h.run_steps(3);
    h.get_by_label(station("打开为新文档"));
    let center = |a: f32, b: f32| assert!(((a+b)/2. - 410.).abs() < 3., "{a}..{b}");
    center(h.get_by_label("Single").rect().left() as f32, h.get_by_label("Compare").rect().right() as f32);
    h.get_by_label("Compare").click();
    h.run_steps(5);
    assert!(h.state().compare);
    for (theme, name) in [(egui::Visuals::light(), "light"), (egui::Visuals::dark(), "dark")] {
        ctx.set_visuals(theme);
        h.run_steps(4);
        if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
            h.render().unwrap().save(format!("{dir}/viewer-{name}.png")).unwrap();
        }
    }
    assert!(h.state().original.tex.is_some());
    center(h.get_by_label("Single").rect().left() as f32, h.get_by_label("Compare").rect().right() as f32);
    assert!((h.get_by_label("Compare").rect().center().y - h.get_by_label("Export PNG").rect().center().y).abs() < 5.);
    h.get_by_label("Single").click();
    h.run_steps(3);
    assert!(!h.state().compare);
}
