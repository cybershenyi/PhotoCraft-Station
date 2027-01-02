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
        let split = key.with("height-fraction");
        let ratio = ui.data(|d| d.get_temp::<f32>(split));
        let max_height = (h - 295.).max(line).min(h * 0.55);
        let target = ratio.map_or_else(|| (line * count as f32 + 6.).min((h * 0.29).max(line * 4. + 6.)), |n| n*h);
        let height = if folded {0.} else {target.max(line).min(max_height)};
        let top = ui.cursor().top();
        let room = (h - height - 50.).max(1.);
        self.candidates(app, ui, room);
        ui.add_space((top + room - ui.cursor().top()).max(0.));
        let (bar, drag) = ui.allocate_exact_size(vec2(ui.available_width(), 7.), if folded { Sense::hover() } else { Sense::drag() });
        let active = !folded && (drag.hovered() || drag.dragged());
        ui.painter().hline(bar.x_range(),bar.center().y,if active {ui.visuals().selection.stroke} else {ui.visuals().widgets.noninteractive.bg_stroke});
        if active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            if drag.dragged() {
                let next = (height-drag.drag_delta().y).max(line).min(max_height);
                ui.data_mut(|d|d.insert_temp(split,next/h.max(1.)));
                ui.ctx().request_repaint();
            }
        }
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

pub(super) fn task_row(ui: &mut Ui, task: &mut Task, avatar: &TextureHandle, prompt: &mut String, replay: &mut Option<Draft>, jump: &mut Option<PathBuf>) -> bool {
    use crate::i18n::station;
    let key = ui.scope_id().with(("task-detail", task.id));
    let mut expanded = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
    let seat = &task.draft.seat;
    let name = format!("{}   {}", seat.title(task.draft.index), seat.model);
    let narrow = ui.available_width() < 420.;
    let failed = !task.busy() && !task.success && !task.result.is_empty();
    let mut end = ui.cursor().right();
    let row = ui.push_id(task.id, |ui| {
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
                } else if ui.add_enabled(task.can_retry() && !task.payment_uncertain(), Button::new(station("再试"))).clicked() {
                    *replay = Some(task.draft.clone());
                }
                end = ui.available_rect_before_wrap().right();
                ui.small(format!("{:.1} s", task.seconds));
                let w = ui.available_width();
                if !failed {
                    ui.add_sized([w.min(230.) * 0.45, 22.], egui::Label::new(RichText::new(&task.result).small()).truncate()).on_hover_text(&task.result);
                }
                if task.busy() && !narrow {
                    ui.add(egui::Spinner::new().size(13.));
                }
                let room = vec2(ui.available_width().max(1.), 22.);
                ui.allocate_ui_with_layout(room, Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(&name).truncate()).on_hover_text(&name);
                });
            });
        })
    });
    if let Some(path) = task.images.first() {
        let mut area = row.response.rect;
        area.max.x = end.min(area.right());
        if area.is_positive() && ui.interact(area, key.with("jump"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *jump=Some(path.clone());
        }
    }
    if failed && !expanded {
        ui.add(egui::Label::new(RichText::new(&task.result).small().color(ui.visuals().warn_fg_color)).wrap().selectable(true));
    }
    expanded
}

impl Desk {
    pub(super) fn thumbnails(&mut self, ui: &mut Ui, size: egui::Vec2, grid: &mut bool, remove: &mut Option<PathBuf>) {
        let key = ui.scope_id().with("picked-candidate");
        let previous = ui.data(|d| d.get_temp::<PathBuf>(key));
        let mut preview = None;
        for (i, (path, tex)) in self.gallery.iter().enumerate() {
            let size = fit(tex, size - vec2(4.,4.)) + vec2(4.,4.);
            let (_, rect) = ui.allocate_space(size);
            let r = ui.interact(rect, ui.scope_id().with(("candidate",path)), Sense::click());
            r.context_menu(|ui| {
                if ui.button(crate::i18n::station("导出 PNG")).clicked() {
                    ui.close();
                    output::export_png(path, &self.jobs, &mut self.save_notice);
                }
                if ui.button(crate::i18n::station("移除当前图"))
                    .on_hover_text(crate::i18n::station("只移除当前候选图，保留文件和任务记录")).clicked() {
                    ui.close();
                    *remove = Some(path.clone());
                }
            });
            let current = self.picked == Some(i);
            if current && previous.as_ref() != Some(path) {
                r.scroll_to_me(None);
                ui.data_mut(|d| d.insert_temp(key, path.clone()));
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
            if current && r.has_focus() && self.zoom.is_none() && !r.context_menu_opened() {
                let pressed = ui.input_mut(|input| {
                    let mut pressed = false;
                    input.events.retain(|event| {
                        if let egui::Event::Key { key: egui::Key::Space, pressed: true, repeat, modifiers, .. } = event
                            && modifiers.is_none()
                        {
                            pressed |= !repeat;
                            return false;
                        }
                        true
                    });
                    pressed
                });
                if pressed {
                    preview = Some(path.clone());
                    continue;
                }
            }
            if r.clicked() { r.request_focus(); }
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
        if let Some(path) = preview {
            self.enlarge(ui.ctx(), &path);
        }
    }
}

#[test]
fn thumbnail_space_previews_only_focused_image() {
    let dir = tempfile::tempdir().unwrap();
    for theme in [egui::Visuals::light(), egui::Visuals::dark()] {
        let ctx = egui::Context::default();
        ctx.set_visuals(theme);
        let mut desk = Desk::default();
        let path = dir.path().join("candidate.png");
        image::RgbaImage::new(40, 25).save(&path).unwrap();
        desk.gallery.push((path.clone(), Desk::image_texture(&ctx, &path, 240).unwrap()));
        desk.picked = Some(0);
        for step in 0..5 {
            let mut raw = egui::RawInput { focused: true, ..Default::default() };
            if step == 1 || step >= 3 {
                raw.events.push(egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed: true,
                    repeat: step == 3, modifiers: egui::Modifiers::NONE });
                // egui derives repeat from keys held across frames. Release only after the repeat.
                if step == 3 {
                    raw.events.push(egui::Event::Key { key: egui::Key::Space, physical_key: None, pressed: false,
                        repeat: false, modifiers: egui::Modifiers::NONE });
                }
            }
            let _ = ctx.run_ui(raw, |ui| {
                if step == 2 { ui.memory_mut(|m| m.request_focus(ui.scope_id().with(("candidate", &path)))); }
                desk.thumbnails(ui, vec2(90., 80.), &mut false, &mut None);
            });
            assert_eq!(desk.zoom.is_some(), step == 4, "step {step}");
        }
        assert_eq!(desk.zoom.unwrap().path.as_ref(), Some(&path));
    }
}
