use super::*;

pub(super) fn creator_provider(ui: &mut Ui, on: &mut bool, title: &str, avatar: &TextureHandle, width: f32) -> egui::Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(width, 42.), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, title));
    let v = ui.style().interact_selectable(&r, *on);
    let stroke = if *on { ui.visuals().selection.stroke } else { v.bg_stroke };
    ui.painter().rect(rect, 6., v.weak_bg_fill, stroke, egui::StrokeKind::Inside);
    let side = if width >= 100. { 26. } else { 20. };
    let face = Rect::from_center_size(rect.left_center() + vec2(side / 2. + 5., 0.), vec2(side, side));
    egui::Image::new((avatar.id(), face.size())).corner_radius(16.).paint_at(ui, face);
    let label = Rect::from_min_max(pos2(face.right() + 4., rect.top()), rect.right_bottom() - vec2(3., 0.));
    let text = ui.painter().layout(title.to_string(), egui::FontId::proportional(11.), v.text_color(), label.width());
    ui.painter().with_clip_rect(label.shrink2(vec2(0., 3.))).galley(pos2(label.left(), label.center().y - text.size().y.min(30.) / 2.), text, v.text_color());
    if *on {
        let c = face.right_bottom() - vec2(2., 2.);
        ui.painter().circle_filled(c, 6., v.text_color());
        ui.painter().add(egui::Shape::line(vec![c - vec2(3., 0.), c + vec2(-1., 2.), c + vec2(3., -2.)], Stroke::new(1.4, v.weak_bg_fill)));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(title)
}

impl Desk {
    pub(super) fn candidate_identity(&mut self, ctx: &egui::Context, path: &Path) -> Option<(TextureHandle, String)> {
        output::refresh(path, &mut self.file_info, &mut self.save_notice);
        let saved = self.file_info.as_ref()?.2.as_ref();
        let live = self.jobs.iter().find(|t| t.images.iter().any(|p| p == path)).map(|t| &t.draft);
        let (index, title) = if let Some(d) = live {
            (Desk::seat_avatar(&d.seat, d.index), format!("{}   {}", d.seat.title(d.index), d.seat.model))
        } else {
            let info = saved?;
            if let Some(index) = info.avatar {
                (index, format!("{}   {}", info.provider, info.model))
            } else {
                let mut matches = self.seats.iter().enumerate().filter(|(_, s)| s.model == info.model || s.alternatives.contains(&info.model));
                let (i, s) = matches.next()?;
                if matches.next().is_some() {
                    return None;
                }
                (self.avatar_index(i), format!("{}   {}", s.title(i), info.model))
            }
        };
        Some((self.account_avatar(ctx, index), title))
    }

    pub(super) fn results(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, h: f32) {
        let mut tasks = self.jobs.iter().filter(|t| t.draft.studio_batch.is_some());
        let latest = tasks.next().map(|t| t.id);
        let Some(id) = latest else {
            self.candidates(app, ui, h);
            return;
        };
        let count = 1 + tasks.count();
        let key = ui.scope_id().with("creator-tasks");
        let folded = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
        let line = ui.spacing().interact_size.y.max(24.) + ui.spacing().item_spacing.y;
        let height = if folded { 0. } else { (line * count.min(3) as f32 + 3.).min(h * 0.32) };
        self.candidates(app, ui, h - height - 42.);
        ui.separator();
        if ui
            .add_sized(
                [ui.available_width(), 23.],
                Button::new(format!("{}   {count}   {}", crate::i18n::station("任务"), if folded { "+" } else { "−" })).frame(false),
            )
            .clicked()
        {
            ui.data_mut(|d| d.insert_temp(key, !folded));
        }
        if !folded {
            let mut list = egui::ScrollArea::vertical().id_salt("creator-results").min_scrolled_height(1.).max_height(height).auto_shrink([false, true]);
            if ui.data_mut(|d| {
                let prev = d.get_temp::<usize>(key.with("latest"));
                d.insert_temp(key.with("latest"), id);
                prev != Some(id)
            }) {
                list = list.vertical_scroll_offset(0.);
            }
            list.show(ui, |ui| self.history(app, ui, true, true));
        }
    }
}

pub(super) fn task_row(ui: &mut Ui, task: &mut Task, avatar: &TextureHandle, prompt: &mut String, replay: &mut Option<Draft>) -> bool {
    use crate::i18n::station;
    let key = ui.scope_id().with(("task-detail", task.id));
    let mut expanded = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
    let seat = &task.draft.seat;
    let name = format!("{}   {}", seat.title(task.draft.index), seat.model);
    let narrow = ui.available_width() < 420.;
    ui.push_id(task.id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding.x = 4.;
            ui.spacing_mut().item_spacing.x = 5.;
            ui.set_min_height(24.);
            ui.small(format!("#{}", task.id));
            ui.add(egui::Image::new((avatar.id(), vec2(21., 21.))).corner_radius(11.)).on_hover_text(&name);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button(if expanded { "−" } else { "+" }).clicked() {
                    expanded = !expanded;
                    ui.data_mut(|d| d.insert_temp(key, expanded));
                }
                if ui.button(if narrow { "复用" } else { "复用提示词" }).on_hover_text("复用提示词").clicked() {
                    prompt.clone_from(&task.draft.prompt);
                }
                if task.busy() {
                    if ui.button(station("停止")).clicked() {
                        task.cancel();
                    }
                } else if ui.add_enabled(task.can_retry(), Button::new(station("再试"))).clicked() {
                    *replay = Some(task.draft.clone());
                }
                ui.small(format!("{:.1} s", task.seconds));
                let w = ui.available_width();
                ui.add_sized([w.min(180.) * 0.45, 22.], egui::Label::new(RichText::new(&task.result).small()).truncate()).on_hover_text(&task.result);
                if task.busy() && !narrow {
                    ui.add(egui::Spinner::new().size(13.));
                }
                ui.add_sized([ui.available_width().max(1.), 22.], egui::Label::new(&name).halign(Align::Min).truncate()).on_hover_text(&name);
            });
        })
    });
    expanded
}

impl Desk {
    pub(super) fn thumbnails(&mut self, ui: &mut Ui, size: egui::Vec2, grid: &mut bool) {
        let key = ui.scope_id().with("picked-candidate");
        let previous = ui.data(|d| d.get_temp::<usize>(key));
        for (i, (path, tex)) in self.gallery.iter().enumerate() {
            let (rect, r) = ui.allocate_exact_size(size, Sense::click());
            let current = self.picked == Some(i);
            if current && previous != Some(i) {
                r.scroll_to_me(None);
                ui.data_mut(|d| d.insert_temp(key, i));
            }
            if ui.is_rect_visible(rect) {
                ui.painter().rect_filled(rect, 4., ui.visuals().extreme_bg_color);
                paint(ui, tex, Rect::from_center_size(rect.center(), fit(tex, size - vec2(4., 4.))));
                if current || self.chosen.contains(path) || r.hovered() {
                    let color = if self.chosen.contains(path) || current && self.chosen.is_empty() {
                        ui.visuals().selection.stroke.color
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.painter().rect_stroke(rect, 4., Stroke::new(2., color), egui::StrokeKind::Inside);
                }
            }
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(path.file_name().unwrap_or_default().to_string_lossy()).clicked() {
                if ui.input(|i| i.modifiers.command || i.modifiers.ctrl) {
                    if self.chosen.contains(path) {
                        self.chosen.retain(|p| p != path);
                    } else {
                        self.chosen.push(path.clone());
                    }
                } else {
                    self.chosen.clear();
                    *grid = false;
                }
                self.picked = Some(i);
            }
        }
    }
}
