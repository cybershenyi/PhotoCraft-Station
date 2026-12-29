use super::Ocr;
use egui::{Align, Button, Color32, FontId, Layout, RichText, Sense, Stroke, Ui, vec2};

fn blue(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(113, 183, 255) } else { Color32::from_rgb(0, 99, 196) }
}

pub(super) fn tabs(ui: &mut Ui, quick: &mut bool) -> bool {
    let mut import = false;
    ui.horizontal(|ui| {
        for (value, label) in [(false, "识字复制"), (true, "原位快改")] {
            let color = if value == *quick { blue(ui) } else { ui.visuals().weak_text_color() };
            let response = ui.add_sized(
                [94., 32.],
                Button::new(RichText::new(format!("     {}", crate::i18n::station(label))).size(13.).strong().color(color)).frame(false),
            );
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::i18n::station(label)));
            let p = response.rect.left_center() + vec2(8., -6.);
            let stroke = Stroke::new(1.2, color);
            if value {
                ui.painter().add(egui::Shape::closed_line([(0., 12.), (1., 8.), (9., 0.), (12., 3.), (4., 11.)].map(|(x, y)| p + vec2(x, y)).to_vec(), stroke));
                ui.painter().line_segment([p + vec2(7., 2.), p + vec2(10., 5.)], stroke);
            } else {
                for d in [0., 4.] {
                    ui.painter().rect_stroke(egui::Rect::from_min_size(p + vec2(d, d), vec2(8., 8.)), 1., stroke, egui::StrokeKind::Inside);
                }
            }
            if value == *quick {
                ui.painter().line_segment([response.rect.left_bottom(), response.rect.right_bottom()], Stroke::new(2.5, color));
            }
            if response.clicked() {
                *quick = value;
            }
        }
        if *quick {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("•••", |ui| {
                    if ui.button("导入训练库").clicked() {
                        import = true;
                        ui.close();
                    }
                });
            });
        }
    });
    ui.separator();
    import
}

fn action(ui: &mut Ui, enabled: bool, text: &str, paths: &[&[(f32, f32)]]) -> bool {
    let r = ui.add_enabled(enabled, Button::new(format!("      {text}")).frame(false));
    let p = r.rect.left_center() + vec2(4., -6.);
    let color = if r.hovered() { blue(ui) } else { ui.visuals().text_color() }.gamma_multiply(if enabled { 1. } else { 0.5 });
    for path in paths {
        ui.painter().add(egui::Shape::line(path.iter().map(|&(x, y)| p + vec2(x, y)).collect(), Stroke::new(1.2, color)));
    }
    r.clicked()
}
impl Ocr {
    pub(super) fn toolbar(&mut self, ui: &mut Ui, current: bool) -> bool {
        ui.horizontal(|ui| {
            ui.set_height(32.);
            let label = if self.hide_boxes { "显示识别框" } else { "隐藏识别框" };
            if action(
                ui,
                current && !self.lines.is_empty(),
                label,
                &[
                    &[(4., 1.), (1., 1.), (1., 4.)],
                    &[(8., 1.), (11., 1.), (11., 4.)],
                    &[(1., 8.), (1., 11.), (4., 11.)],
                    &[(8., 11.), (11., 11.), (11., 8.)],
                    &[(3.5, 4.), (8.5, 4.)],
                    &[(6., 4.), (6., 9.)],
                ],
            ) {
                self.hide_boxes = !self.hide_boxes;
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                action(
                    ui,
                    true,
                    "重新识别",
                    &[&[(11., 8.), (9., 10.5), (6., 11.), (3., 10.), (1., 7.), (1.5, 4.), (4., 1.5), (7., 1.), (11., 4.)], &[(11., 0.), (11., 4.), (7., 4.)]],
                )
            })
            .inner
        })
        .inner
    }

    fn original(&self, i: usize) -> &str {
        self.written.get(&i).map_or(&self.lines[i].text, |entry| &entry.2)
    }
    fn marked(&self, i: usize) -> bool {
        self.editing == Some(i) || self.batch.contains_key(&i)
    }
    fn count(&self) -> usize {
        self.batch.len() + usize::from(self.editing.is_some_and(|i| !self.batch.contains_key(&i)))
    }
    fn unmark(&mut self, i: usize) {
        self.batch.remove(&i);
        if self.editing == Some(i) {
            self.editing = None;
            self.drawing = false;
            self.segment = None;
            self.preview = None;
            self.focus = false;
            self.searching = false;
            self.popup_rect = None;
        }
    }
    fn mark(&mut self, i: usize) {
        let text = if self.editing == Some(i) { self.draft.clone() } else { self.original(i).to_owned() };
        self.batch.entry(i).or_insert(text);
    }
    fn rows(&mut self, ui: &mut Ui) {
        for i in 0..self.lines.len() {
            let active = self.editing == Some(i);
            let marked = self.marked(i);
            let text = if active { &self.draft } else { self.batch.get(&i).map_or(self.original(i), String::as_str) };
            let ink = if self.lines[i].confidence < 0.4 {
                ui.visuals().warn_fg_color
            } else if self.written.contains_key(&i) {
                blue(ui)
            } else {
                ui.visuals().strong_text_color()
            };
            let w = ui.available_width();
            let label =
                ui.painter().layout(if text.is_empty() { "（空行）".into() } else { text.to_owned() }, FontId::proportional(14.), ink, (w - 44.).max(10.));
            let (rect, _) = ui.allocate_exact_size(vec2(w, (label.size().y + 19.).max(40.)), Sense::hover());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let mut check = rect;
            check.max.x += 32. - w;
            let mut body = rect;
            body.min.x = check.max.x;
            let toggle = ui.interact(check, ui.make_persistent_id(("check", i)), Sense::click());
            toggle.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), marked, format!("选择第 {} 行", i + 1)));
            let edit = ui.interact(body, ui.make_persistent_id(("edit", i)), Sense::click());
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("{:02}   {text}", i + 1)));
            let hover = toggle.hovered() || edit.hovered();
            let paint = ui.painter();
            if marked || hover {
                paint.rect_filled(
                    rect,
                    6.,
                    Color32::from_rgba_unmultiplied(43, 140, 245, if marked { if ui.visuals().dark_mode { 54 } else { 32 } } else { 16 }),
                );
            }
            if active {
                let mut bar = rect.shrink2(vec2(0., 2.));
                bar.max.x = bar.min.x + 3.;
                paint.rect_filled(bar, 2., blue(ui));
            }
            let c = check.center_top() + vec2(0., 20.);
            if marked {
                paint.circle_filled(c, 8., Color32::from_rgb(12, 115, 227));
                paint.line_segment([c + vec2(-4., 0.), c + vec2(-1., 3.)], Stroke::new(1.6, Color32::WHITE));
                paint.line_segment([c + vec2(-1., 3.), c + vec2(4., -3.)], Stroke::new(1.6, Color32::WHITE));
            } else {
                paint.circle_stroke(c, 7.5, Stroke::new(1., if hover { blue(ui) } else { ui.visuals().weak_text_color() }));
            }
            paint.galley(body.min + vec2(1., 9.), label, ink);
            if toggle.clicked() && marked {
                self.unmark(i);
            } else if toggle.clicked() || edit.clicked() {
                if let Some(old) = self.editing {
                    self.mark(old);
                }
                self.mark(i);
                if !active {
                    self.select(i);
                    self.focus = false;
                }
            } else {
                continue;
            }
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    pub(super) fn results(&mut self, ui: &mut Ui, current: bool) -> (bool, bool) {
        let mut write = false;
        let mut done = false;
        ui.horizontal(|ui| {
            ui.set_height(28.);
            ui.strong("识别结果");
            ui.weak(format!("{} 行", self.lines.len()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let all = self.count() == self.lines.len();
                if ui.add_enabled(current, Button::new(RichText::new(if all { "取消全选" } else { "全选" }).color(blue(ui))).frame(false)).clicked() {
                    for i in 0..self.lines.len() {
                        if all {
                            self.unmark(i);
                        } else {
                            self.mark(i);
                        }
                    }
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
            });
        });
        let editing = self.editing;
        let reserve = if editing.is_some() { 158. } else { 54. };
        let height = (ui.ctx().content_rect().bottom() - ui.cursor().top() - reserve - 16.).max(48.);
        egui::ScrollArea::vertical().id_salt("words-lines").auto_shrink([false, false]).max_height(height).show(ui, |ui| {
            if !self.import_notice.is_empty() {
                ui.label(&self.import_notice);
            }
            if !self.status.is_empty() && self.status != format!("识别到 {} 行", self.lines.len()) {
                ui.label(&self.status);
            }
            ui.add_enabled_ui(current, |ui| self.rows(ui));
        });
        ui.separator();
        if let Some(i) = editing.filter(|i| Some(*i) == self.editing) {
            ui.add_enabled_ui(current, |ui| {
                let mut restore = false;
                ui.horizontal(|ui| {
                    ui.set_height(26.);
                    ui.strong(format!("编辑第 {} 行", i + 1));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        restore = action(ui, true, "还原", &[&[(5., 1.), (1., 5.), (5., 9.)], &[(1., 5.), (8., 5.), (10., 6.), (11., 8.), (11., 11.)]]);
                    });
                });
                if restore {
                    self.draft = self.original(i).to_owned();
                }
                let response = egui::ScrollArea::vertical()
                    .id_salt(("draft", i))
                    .max_height(68.)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.draft)
                                .id_salt(("row", i))
                                .font(FontId::proportional(14.))
                                .desired_width(f32::INFINITY)
                                .desired_rows(3)
                                .margin(6),
                        )
                    })
                    .inner;
                if restore || response.changed() {
                    self.segment = None;
                    self.focus = false;
                    self.preview = None;
                    self.status.clear();
                    self.batch.insert(i, self.draft.clone());
                    ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                }
            });
        }
        ui.add_space(5.);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("已选 {} 行", self.count())).color(blue(ui)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready =
                    current && self.can_write() && self.pending.is_none() && self.batch.iter().all(|(&i, s)| Some(i) == self.editing || !s.trim().is_empty());
                let mut button = Button::new(RichText::new("写入图层").strong().color(Color32::WHITE)).min_size(vec2(99., 32.)).corner_radius(6.);
                button = button.fill(if ready { Color32::from_rgb(5, 108, 218) } else { Color32::GRAY });
                write = super::editor_click(ui.add_enabled(ready, button));
                done = ui.add_sized([58., 32.], Button::new("完成").corner_radius(6.)).clicked();
            });
        });
        (write, done)
    }
}
