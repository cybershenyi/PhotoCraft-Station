use super::*;
use egui::{Align, Layout, Rect, Sense, Stroke, pos2};
const MODES: [&str; 6] = ["移除", "编辑", "创建", "扩展", "分镜", "描述"];
fn jump(app: &mut PhotocraftApp, id: &str) {
    if let Err(e) = crate::panel_docking::show_panel(app, id, Some(true)) {
        app.delivery.message = e;
    }
}
fn row(ui: &mut Ui, names: &[&str], value: &mut u8) {
    let width = ((ui.available_width() + 3.) / names.len() as f32 - 3.).max(24.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        ui.spacing_mut().button_padding.x = 2.;
        for (i, &label) in names.iter().enumerate() {
            if ui.add_sized([width, 24.], Button::new(label).selected(*value == i as u8)).clicked() {
                *value = i as u8;
            }
        }
    });
}
fn fit(t: &TextureHandle, space: egui::Vec2) -> egui::Vec2 {
    let p = t.size_vec2();
    p * (space.x / p.x).min(space.y / p.y).max(0.01)
}
fn model(ui: &mut Ui, s: &mut Seat, i: usize) -> bool {
    if s.alternatives.is_empty() {
        ui.add(egui::TextEdit::singleline(&mut s.model).desired_width(f32::INFINITY).hint_text("模型 ID")).lost_focus()
    } else {
        let before = s.model.clone();
        egui::ComboBox::from_id_salt(("model", i)).width(ui.available_width()).selected_text(&s.model).show_ui(ui, |ui| {
            for a in &s.alternatives {
                ui.selectable_value(&mut s.model, a.clone(), a);
            }
        });
        s.model != before
    }
}
impl Desk {
    pub(in super::super) fn panel(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, id: &str) {
        self.sync(app);
        let height = ui.available_height().max(180.);
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(5., if id == "studioImage" { 3. } else { 5. });
            ui.spacing_mut().interact_size.y = 23.;
            ui.spacing_mut().button_padding = vec2(6., 3.);
            match id {
                "studioImage" => self.image(app, ui),
                "studioCreate" => self.create(app, ui, height),
                "studioDeal" => self.dealer(app, ui, height),
                "studioTasks" => self.history(app, ui, false),
                "studioAccounts" => self.accounts(ui),
                _ => {}
            }
            if !self.message.is_empty() {
                ui.separator();
                ui.label(&self.message);
            }
        });
    }
    fn selected(&self) -> Vec<usize> {
        (0..8).filter(|&i| self.seats[i].enabled && self.seats[i].image).collect()
    }
    fn references(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        let mut reply: ImageInput = Ok(None);
        ui.horizontal_wrapped(|ui| {
            ui.strong("参考图");
            if ui.button("添加…").clicked() {
                reply = open_image()
            }
            if ui.button("粘贴").clicked() {
                reply = clipboard(&mut app.services.clipboard_get_image)
            }
            if ui.button("当前图层").clicked() {
                reply = (|| {
                    let st = app.session.active().ok_or("请打开文档")?;
                    let id = st.active_layer.ok_or("请选择图层")?;
                    let pic = pixels::snapshot(&st.doc, Some(id), pixels::bounds(&st.doc)?)?;
                    Ok(Some(("图层".into(), bounded(&pic))))
                })();
            }
        });
        match reply {
            Ok(Some((label, pic))) if self.reference.len() < 8 => match pixels::png(&pic) {
                Ok(data) => self.reference.push(Reference {
                    label,
                    tex: pixels::texture(ui.ctx(), "Reference", &image::imageops::thumbnail(&pic, 100, 100)),
                    bytes: Arc::new(data),
                }),
                Err(e) => self.message = e,
            },
            Ok(Some(_)) => self.message = "最多添加 8 张参考图".into(),
            Err(e) => self.message = e,
            _ => {}
        }
        if !self.reference.is_empty() {
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                for (j, r) in self.reference.iter().enumerate() {
                    ui.add(egui::Image::new((r.tex.id(), fit(&r.tex, vec2(45., 45.))))).on_hover_text(&r.label);
                    if ui.small_button("×").on_hover_text("移除参考图").clicked() {
                        remove = Some(j)
                    }
                }
            });
            if let Some(i) = remove {
                self.reference.remove(i);
            }
        }
    }
    fn range(&mut self, app: &PhotocraftApp, ui: &mut Ui) {
        let Some(st) = app.session.active() else {
            ui.weak("打开图像或创建文档");
            return;
        };
        let prev = self.range;
        let Ok(a) = Area::from_doc(&st.doc, self.range) else {
            ui.weak("选区在画布外");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(if st.doc.selection.is_some() { "当前选区" } else { "全图" });
            if ui.small_button("刷新").clicked() {
                self.preview = Default::default();
            }
        });
        self.preview.ensure(ui.ctx(), st.doc.clone(), st.revision, a);
        if self.preview.draw(ui, vec2(ui.available_width().max(50.), 115.), a) {
            self.large = true;
        }
        ui.small(format!(
            "{} × {} px    ·    {:.2} MP",
            a.selected.width(),
            a.selected.height(),
            f64::from(a.selected.width()) * f64::from(a.selected.height()) / 1_000_000.
        ));
        if st.doc.selection.is_some() {
            ui.strong("选区扩展");
            row(ui, &["无", "小", "大"], &mut self.range.expand);
            ui.small(format!("扩展后 {} × {} px", a.edit.width(), a.edit.height()));
            ui.strong("参考选区周围像素");
            row(ui, &["无", "小", "大", "全图"], &mut self.range.context);
            ui.small(format!("参考区域 {} × {} px", a.input.width(), a.input.height()));
        }
        ui.spacing_mut().slider_width = (ui.available_width() - 99.).max(42.);
        for (label, v) in [("边缘融合", &mut self.range.edge), ("深度融合", &mut self.range.deep)] {
            ui.horizontal_wrapped(|ui| {
                ui.label(label);
                ui.add(egui::Slider::new(v, 0..=100).show_value(false));
                ui.small(format!("{}%", *v));
            });
        }
        if prev != self.range {
            ui.ctx().request_repaint();
            if !ui.ctx().input(|i| i.pointer.any_down()) {
                self.persist()
            } else {
                self.range_dirty = true;
            }
        } else if self.range_dirty && !ui.ctx().input(|i| i.pointer.any_down()) {
            self.range_dirty = false;
            self.persist();
        }
    }
    fn image(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("模型");
            if ui.button("配置").clicked() {
                jump(app, "studioAccounts")
            }
            if ui.button("任务").clicked() {
                jump(app, "studioTasks")
            }
        });
        for i in 0..8 {
            let s = &mut self.seats[i];
            if s.image == (self.mode == 5) || i >= 3 && !s.enabled && s.base.is_empty() {
                continue;
            }
            let label = s.title(i);
            if ui.checkbox(&mut s.enabled, &label).on_hover_text(&s.model).changed() {
                self.persist()
            }
        }
        ui.menu_button("更多模型…", |ui| {
            for i in 0..8 {
                let s = &mut self.seats[i];
                if s.image == (self.mode == 5) {
                    continue;
                }
                let label = s.title(i);
                if ui.checkbox(&mut s.enabled, &label).changed() {
                    self.persist()
                }
            }
        });
        ui.separator();
        let w = (ui.available_width() / 3. - 4.).max(31.);
        for y in 0..2 {
            ui.horizontal(|ui| {
                for j in 0..3 {
                    let i = y * 3 + j;
                    if ui.add_sized([w, 24.], Button::new(MODES[i]).selected(self.mode == i)).clicked() {
                        self.mode = i;
                    }
                }
            });
        }
        let hint = match self.mode {
            1 => "描述想要的修改。有选区时，留空即移除选区内容并补全背景。",
            2 => "描述想生成的画面",
            3 => "描述向外延伸的背景",
            4 => "生成横向排列的连续四帧分镜",
            _ => "想了解这张图片的哪些细节？",
        };
        if self.mode != 0 {
            prompt_field(ui, &mut self.prompt, 3, hint);
        }
        if self.mode != 2 {
            self.range(app, ui)
        }
        if self.mode != 5 {
            self.references(app, ui);
            let active = self.selected();
            if let Some(&idx) = active.first() {
                ui.strong("生成数量");
                let mut n = self.seats[idx].quantity - 1;
                row(ui, &["1", "2", "3", "4"], &mut n);
                if n + 1 != self.seats[idx].quantity {
                    for i in active {
                        self.seats[i].quantity = n + 1;
                    }
                    self.persist();
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("目标");
                let a = ui.selectable_value(&mut self.range.candidate, false, "新建图层").changed();
                let b = ui.selectable_value(&mut self.range.candidate, true, "候选图库").changed();
                if a || b {
                    self.persist()
                }
            });
        }
        let selected = if self.mode == 5 { (0..8).filter(|i| !self.seats[*i].image && self.seats[*i].enabled).collect() } else { self.selected() };
        let multi = self.mode != 5 && selected.len() > 1;
        let text = if multi { format!("{}  ·  AI发牌手 ({})", MODES[self.mode], selected.len()) } else { MODES[self.mode].into() };
        if ui.add_sized([ui.available_width(), 31.], chrome::primary(&text, crate::theme::Tokens::get(ui.ctx()).dark)).clicked() {
            if multi {
                self.flip();
                jump(app, "studioDeal");
            } else if let Err(e) = self.submit(app, selected, false) {
                self.message = e;
            }
        }
        self.history(app, ui, true);
    }
    fn history(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, one: bool) {
        let target = app.session.active().map(|st| st.doc.id.0);
        let mut preview = None;
        let mut replay = None;
        if !one {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("本次会话 · {} 个任务", self.jobs.len()));
                if ui.button("候选图库").clicked() {
                    jump(app, "studioCreate")
                }
            });
            if self.jobs.is_empty() {
                ui.weak("提交后可在这里查看结果、恢复选区或再次提交。");
            }
        }
        for task in self.jobs.iter_mut().filter(|t| !one || t.draft.target == target).take(if one { 1 } else { 48 }) {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.strong(format!("#{}   {}   {}", task.id, task.draft.seat.title(task.draft.index), task.submitted));
                ui.label(&task.result);
                ui.small(task.summary());
                if !one {
                    ui.add(egui::Label::new(&task.draft.prompt).truncate()).on_hover_text(&task.draft.prompt);
                }
                ui.horizontal_wrapped(|ui| {
                    for p in &task.images {
                        if let Some(tex) = &task.thumbnail
                            && p == &task.images[0]
                        {
                            if ui.add(Button::image((tex.id(), fit(tex, vec2(78., 58.))))).clicked() {
                                preview = Some(p.clone());
                            }
                        } else if ui.button("预览").clicked() {
                            preview = Some(p.clone());
                        }
                    }
                    if task.busy() {
                        if ui.button("停止").clicked() {
                            task.cancel()
                        }
                    } else if ui.button("再试").clicked() {
                        replay = Some(task.draft.clone());
                    }
                    if target.is_some() && target == task.draft.target && ui.button("恢复").on_hover_text("载入当时的选区、参考范围与提示词").clicked()
                    {
                        self.prompt = task.draft.prompt.clone();
                        self.range = task.draft.range;
                        self.mode = task.draft.mode;
                        if let Some(mask) = task.draft.selection.clone() {
                            if let Err(e) = pixels::select(app, mask, false) {
                                self.message = e
                            }
                        } else if let Err(e) = app.run("select.deselect", json!({})) {
                            self.message = e;
                        }
                    }
                    if task.success && task.images.is_empty() && ui.button("复制").clicked() {
                        ui.ctx().copy_text(task.result.clone());
                    }
                });
            });
        }
        if let Some(p) = preview {
            self.enlarge(ui.ctx(), &p)
        }
        if let Some(draft) = replay {
            self.queue.push(draft);
        }
    }
    fn create(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, h: f32) {
        if self.gallery.is_empty() && !self.gallery_loaded {
            self.gallery(ui.ctx());
            self.gallery_loaded = true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.heading("AI 创作台");
            if ui.button("API 配置").clicked() {
                jump(app, "studioAccounts")
            }
            if ui.button("任务").clicked() {
                jump(app, "studioTasks")
            }
        });
        ui.separator();
        if ui.available_width() < 570. {
            self.composer(app, ui);
            ui.separator();
            self.candidates(app, ui, 300.);
        } else {
            let w = (ui.available_width() * 0.38).clamp(235., 388.);
            let height = (h - 64.).max(230.);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(w, height), Layout::top_down(Align::Min), |ui| {
                    self.composer(app, ui);
                });
                ui.separator();
                ui.allocate_ui_with_layout(vec2((ui.available_width() - 5.).max(146.), height), Layout::top_down(Align::Min), |ui| {
                    self.candidates(app, ui, height)
                });
            });
        }
    }
    fn composer(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        let list = self.selected();
        let text = match list.len() {
            0 => "选择模型".into(),
            1 => self.seats[list[0]].title(list[0]),
            _ => format!("已选 {} 个模型", list.len()),
        };
        egui::ComboBox::from_id_salt("studio-provider")
            .width(ui.available_width())
            .selected_text(text)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                ui.spacing_mut().interact_size.y = 28.;
                for i in 0..8 {
                    let s = &mut self.seats[i];
                    if !s.image {
                        continue;
                    }
                    let label = s.title(i);
                    if ui.checkbox(&mut s.enabled, label).changed() {
                        self.persist();
                    }
                }
            });
        for i in list {
            let t = self.picture(ui.ctx(), self.seats[i].role);
            let s = &mut self.seats[i];
            let label = s.title(i);
            let mut modified = false;
            ui.push_id(i, |ui| {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(t) = t {
                            ui.add(egui::Image::new((t.id(), vec2(23., 23.))).corner_radius(12.));
                        }
                        modified |= ui.checkbox(&mut s.enabled, RichText::new(label).strong()).changed();
                    });
                    modified |= model(ui, s, i);
                })
            });
            if modified {
                self.persist();
            }
        }
        ui.strong("提示词");
        prompt_field(ui, &mut self.studio_prompt, 6, "描述主体、场景、光线与画面比例…");
        ui.checkbox(&mut self.studio_ref, "使用当前画面或选区作为输入");
        self.references(app, ui);
        let mut n = self.selected().first().map_or(0, |&i| self.seats[i].quantity - 1);
        let was = n;
        ui.strong("每个模型生成数量");
        row(ui, &["1", "2", "3", "4"], &mut n);
        if was != n {
            for i in self.selected() {
                self.seats[i].quantity = n + 1;
            }
            self.persist();
        }
        if ui.add_sized([ui.available_width(), 33.], chrome::primary("生成", crate::theme::Tokens::get(ui.ctx()).dark)).clicked()
            && let Err(e) = self.submit(app, self.selected(), true)
        {
            self.message = e;
        }
        self.history(app, ui, true);
    }
    fn candidates(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, h: f32) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("候选图库");
            if ui.button("刷新").clicked() {
                self.gallery(ui.ctx())
            }
            if ui.button("文件夹").clicked() {
                let p = config().join("Candidates");
                if std::fs::create_dir_all(&p).is_ok() {
                    open(&p)
                }
            }
        });
        if let Some((p, t)) = self.picked.and_then(|i| self.gallery.get(i)).cloned() {
            let size = vec2(ui.available_width().max(40.), (h - 167.).max(145.));
            let (r, response) = ui.allocate_exact_size(size, Sense::click());
            ui.painter().rect_filled(r, 6., ui.visuals().extreme_bg_color);
            paint(ui, &t, Rect::from_center_size(r.center(), fit(&t, size - vec2(12., 12.))));
            if response.on_hover_text("查看大图").clicked() {
                self.enlarge(ui.ctx(), &p);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("打开为文档").clicked() {
                    self.message = app.open_path(&p.to_string_lossy()).err().unwrap_or_default();
                }
                if ui.add_enabled(app.session.active().is_some(), Button::new("置入当前文档")).clicked() {
                    self.message = app.run("file.placeEmbedded", json!({"path":p})).err().unwrap_or_default();
                }
                if ui.button("预览").clicked() {
                    self.enlarge(ui.ctx(), &p)
                }
            });
            egui::ScrollArea::horizontal().max_height(85.).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, (path, tex)) in self.gallery.iter().enumerate() {
                        let r = ui
                            .add(Button::image((tex.id(), fit(tex, vec2(74., 68.)))).selected(self.picked == Some(i)))
                            .on_hover_text(path.file_name().unwrap_or_default().to_string_lossy());
                        if r.clicked() {
                            self.picked = Some(i);
                        }
                    }
                });
            });
        } else {
            ui.add_space(25.);
            ui.centered_and_justified(|ui| ui.weak("生成的图片会显示在这里"));
        }
    }
    pub(in super::super) fn dealer_window(&mut self, app:&mut PhotocraftApp, ctx:&egui::Context) {
        let limit=ctx.input(|i| i.viewport().monitor_size).unwrap_or_else(||ctx.content_rect().size());
        let width=1120_f32.min(limit.x*0.96);
        let cap=(limit.y-90.).max(280.);
        let id=egui::ViewportId::from_hash_of("station-dealer");
        let key=egui::Id::unique("station-dealer-height");
        let height=ctx.data(|d|d.get_temp::<f32>(key)).unwrap_or(530.).min(cap);
        let builder=egui::ViewportBuilder::default().with_title("AI发牌手").with_resizable(false)
            .with_inner_size(vec2(width,height));
        let selection = app.session.active().map(|st| (st.doc.id.0, st.doc.selection.as_ref().map(|mask| mask.generation())));
        let drawing = ctx.input(|i| i.pointer.any_down()) || crate::canvas::tools::in_gesture(app);
        let focus = app.delivery.dealer_selection.update(selection, drawing) && !app.dialog_open();
        if focus { self.preview = Default::default(); }
        let mut embedded=false;
        let shown=ctx.try_show_viewport_immediate(id,builder,|ui,class| {
            if class==egui::ViewportClass::EmbeddedWindow { embedded=true; return; }
            if ui.input(|i|i.viewport().close_requested()) {
                app.delivery.dealer_open=false;
                return;
            }
            if focus {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            egui::CentralPanel::default().show(ui, |ui| {
                let margin=ui.ctx().content_rect().height()-ui.available_height();
                let out=egui::ScrollArea::vertical().auto_shrink([false,true]).show(ui,|ui|{
                    ui.spacing_mut().item_spacing=vec2(5.,5.);
                    ui.spacing_mut().interact_size.y=23.;
                    self.sync(app);
                    self.dealer(app,ui, height);
                    if !self.message.is_empty() { ui.label(&self.message); }
                });
                let desired=(out.content_size.y+margin+4.).ceil().min(cap);
                if (desired-height).abs()>2. {
                    ctx.data_mut(|d|d.insert_temp(key,desired));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(width,desired)));
                    ctx.request_repaint();
                }
            });
        });
        if embedded || shown.is_none() {
            let mut open=true;
            let result = egui::Window::new("AI发牌手").open(&mut open).resizable(false).default_width(width).max_height(cap).vscroll(true)
                .show(ctx,|ui|self.dealer(app,ui,height));
            if focus && let Some(win) = result { ctx.move_to_top(win.response.layer_id); }
            app.delivery.dealer_open &= open;
        }
    }
    fn dealer(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, _h: f32) {
        let full = ui.available_width();
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            app.delivery.workspace.dealer_icon(ui);
            ui.label(RichText::new("AI发牌手").size(18.).strong());
            if full > 940. { ui.weak(workspace::DEALER_HINT); }
            for slots in [4, 6, 8] {
                if ui.selectable_value(&mut self.slots, slots, format!("{slots} 席")).changed() {
                    changed = true;
                    for &i in &self.order[slots..] {
                        if self.seats[i].image {
                            self.seats[i].enabled = false;
                        }
                    }
                }
            }
            ui.menu_button("卡牌主题", |ui| {
                for (i, label) in ["星夜", "青瓷", "琥珀"].iter().enumerate() {
                    if ui.selectable_value(&mut self.style, i, *label).clicked() {
                        changed = true;
                        ui.close();
                    }
                }
            });
            if ui.button("API 配置").clicked() {
                jump(app, "studioAccounts")
            }
            if ui.button("任务").clicked() {
                jump(app, "studioTasks")
            }
        });
        if changed {
            self.persist()
        }
        if full <= 940. { ui.weak(workspace::DEALER_HINT); }
        ui.separator();
        // Reserve the prompt, reference toolbar and submit row before sizing
        // two rows of seats. Small docks still scroll instead of clipping actions.
        let high = if self.slots == 4 { ((full - 220.) / 4. * 1.46).clamp(300., 414.) } else { 510. };
        let left = full > 610.;
        let side = if left { 207. } else { 0. };
        if !left {
            self.range(app, ui);
        }
        ui.horizontal_top(|ui| {
            let row_height = if left {
                ui.allocate_ui_with_layout(vec2(side, high), Layout::top_down(Align::Min), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_min_height((high - 16.).max(180.));
                        self.range(app, ui);
                    });
                }).response.rect.height().max(high)
            } else { high };
            let w = (full - side - 13.).max(141.);
            let standard = if self.slots == 6 { 3 } else { 4 };
            let cols = ((w / 171.).floor() as usize).clamp(1, standard);
            let tile = (w / cols as f32 - 8.).clamp(146., 281.);
            let th = if self.slots == 4 { (tile * 1.46).clamp(267., high) } else { (high - 5.) * 0.5 };
            let rows = self.slots.div_ceil(cols);
            let grid = th * rows as f32 + ui.spacing().item_spacing.y * rows.saturating_sub(1) as f32;
            ui.allocate_ui_with_layout(vec2(w, row_height), Layout::top_down(Align::Min), |ui| {
                ui.add_space(((row_height - grid) * 0.5).max(0.));
                for r in 0..rows {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.;
                        ui.add_space(((w - (tile + 7.) * cols as f32) * 0.5).max(0.));
                        for j in 0..cols {
                            let n = r * cols + j;
                            if n < self.slots {
                                ui.push_id(n, |ui| self.card(app, ui, n, vec2(tile, th)));
                            }
                        }
                    });
                }
            });
        });
        ui.separator();
        let lines = (self.prompt.chars().count() / 65 + self.prompt.lines().count()).clamp(4, 10);
        if full >= 640. {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(263., 80.), Layout::top_down(Align::Min), |ui| self.references(app, ui));
                prompt_field(ui, &mut self.prompt, lines, "输入提示词，有选区时留空即移除选区内容。");
            });
        } else {
            self.references(app, ui);
            prompt_field(ui, &mut self.prompt, lines, "提示词");
        }
        ui.horizontal_wrapped(|ui| {
            if full > 640. {
                ui.add_space((full * 0.5 - 153.).max(0.));
            }
            if self.mode == 5 {
                self.mode = 1;
            }
            egui::ComboBox::from_id_salt("mode").selected_text(MODES[self.mode]).show_ui(ui, |ui| {
                for (i, &label) in MODES.iter().take(5).enumerate() {
                    ui.selectable_value(&mut self.mode, i, label);
                }
            });
            if ui.button("关闭").clicked() {
                workspace::toggle(app, "studioDeal");
            }
            if self.jobs.iter().any(Task::busy) && ui.button("全部停止").clicked() {
                for t in &mut self.jobs {
                    if t.busy() {
                        t.cancel();
                    }
                }
            }
            if ui.add(chrome::primary("发牌", crate::theme::Tokens::get(ui.ctx()).dark)).clicked() {
                let list = self.order[..self.slots].iter().copied().filter(|&i| self.seats[i].image && self.seats[i].enabled).collect();
                if let Err(e) = self.submit(app, list, false) {
                    self.message = e;
                }
            }
        });
    }
    fn card(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, n: usize, size: egui::Vec2) {
        let i = self.order[n];
        let role = self.seats[i].role;
        let portrait = self.picture(ui.ctx(), role);
        let name = self.seats[i].title(i);
        let front = self.seats[i].enabled && self.seats[i].image;
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("翻牌 · {name}")));
        let teal = Color32::from_rgb(78, 211, 183);
        let gold = Color32::from_rgb(245, 187, 114);
        let lilac = Color32::from_rgb(177, 161, 251);
        let accent = match self.style {
            1 => teal,
            2 => gold,
            _ => [lilac, gold, teal, Color32::from_rgb(239, 152, 187)][i % 4],
        };
        // PhotoCraft palettes can be light while egui retains its OS dark-mode flag.
        // Derive both surfaces and foregrounds from the active app theme.
        let palette = crate::theme::Tokens::get(ui.ctx());
        let dark = palette.dark;
        let base = if dark { palette.card } else { Color32::WHITE };
        let tint = |v: u8| Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), v);
        let bg = base;
        let accent = if dark { accent } else { accent.gamma_multiply(0.74) };
        let accent = if dark { accent } else { Color32::from_rgb(accent.r(), accent.g(), accent.b()) };
        ui.painter().rect_filled(r, 10., bg);
        if front {
            let p = ui.painter_at(r);
            p.rect_filled(r, 10., tint(if dark { 34 } else { 23 }));
            let head = Rect::from_min_max(r.min, r.right_top() + vec2(0., 48.));
            p.rect_filled(head, 9., tint(if dark { 24 } else { 33 }));
            p.hline((r.left() + 10.)..=(r.right() - 10.), r.top() + 48., Stroke::new(1., tint(85)));
            p.rect_stroke(r.shrink(4.), 7., Stroke::new(0.8, tint(115)), egui::StrokeKind::Inside);
        }
        let mut changed = false;
        let mut retry = None;
        let mut path = None;
        if !front {
            if let Some(t) = &portrait {
                let rect = r.shrink(3.);
                let scale = (rect.width() / t.size_vec2().x).max(rect.height() / t.size_vec2().y);
                ui.painter_at(rect).image(t.id(), Rect::from_center_size(rect.center(), t.size_vec2() * scale), uv(), Color32::WHITE);
            }
            let label = Rect::from_min_max(r.left_bottom() + vec2(7., -39.), r.right_bottom() - vec2(7., 7.));
            ui.painter().rect_filled(label, 6., Color32::from_black_alpha(175));
            ui.painter_at(label).text(label.center(), egui::Align2::CENTER_CENTER, &name, egui::TextStyle::Button.resolve(ui.style()), Color32::WHITE);
            if resp.clicked() {
                if self.seats[i].image {
                    self.seats[i].enabled = true;
                    changed = true;
                } else {
                    self.switch_account(i);
                    jump(app, "studioAccounts")
                }
            }
        } else {
            let mut content = ui.new_child(egui::UiBuilder::new().id_salt(("card", i)).max_rect(r.shrink(11.)).layout(Layout::top_down(Align::Min)));
            content.set_clip_rect(ui.clip_rect().intersect(r.shrink(5.)));
            let compact = size.y < 267.;
            content.spacing_mut().item_spacing = vec2(3., if compact { 2. } else { 4. });
            content.spacing_mut().button_padding.x = 3.;
            content.visuals_mut().selection.bg_fill = accent;
            content.visuals_mut().selection.stroke = Stroke::new(1.75, if dark { Color32::BLACK } else { Color32::WHITE });
            let s = &mut self.seats[i];
            content.horizontal(|ui| {
                changed |= ui.checkbox(&mut s.enabled, "").on_hover_text("翻回卡背").changed();
                ui.add_sized([(ui.available_width() - 38.).max(8.), 24.], egui::Label::new(RichText::new(&name).strong()).truncate()).on_hover_text(&name);
                if let Some(t) = portrait {
                    ui.add(egui::Image::new((t.id(), vec2(31., 31.))).uv(Rect::from_min_max(pos2(0., 0.), pos2(1., 0.73))).corner_radius(16.));
                }
            });
            content.add_space(6.);
            changed |= model(&mut content, s, i);
            if !compact {
                content.small("生成数量");
            }
            let mut val = s.quantity - 1;
            row(&mut content, &["1", "2", "3", "4"], &mut val);
            if val + 1 != s.quantity {
                s.quantity = val + 1;
                changed = true;
            }
            if let Some(t) = self.jobs.iter_mut().find(|t| t.draft.index == i) {
                content.add(egui::Label::new(RichText::new(t.summary()).small()).truncate()).on_hover_text(format!("{} · {}", t.submitted, t.summary()));
                content.add(egui::Label::new(&t.result).truncate()).on_hover_text(&t.result);
                if t.busy() {
                    content.horizontal(|ui| {
                        ui.spinner();
                        if ui.button("停止接收").clicked() {
                            t.cancel()
                        }
                    });
                } else if compact {
                    let height = (content.available_height() - 10.).clamp(24., 72.);
                    content.horizontal(|ui| {
                        if let Some(tex) = &t.thumbnail {
                            let space = vec2((ui.available_width() - 78.).max(32.), height);
                            if ui.add(Button::image((tex.id(), fit(tex, space)))).on_hover_text("查看大图").clicked() {
                                path = t.images.first().cloned();
                            }
                        }
                        if ui.button("再次提交").clicked() {
                            retry = Some(i);
                        }
                    });
                } else {
                    if let Some(tex) = &t.thumbnail {
                        let space = vec2(content.available_width() - 8., (content.available_height() - 39.).max(24.));
                        if content.add(Button::image((tex.id(), fit(tex, space)))).clicked() {
                            path = t.images.first().cloned();
                        }
                    }
                    if content.button("再次提交").clicked() {
                        retry = Some(i);
                    }
                }
            } else {
                let rect = content.available_rect_before_wrap().shrink(2.);
                if rect.height() > 30. {
                    let p = content.painter_at(rect);
                    p.rect_filled(rect, 6., tint(12));
                    let center = rect.center();
                    for dx in [-1., 1.] {
                        let start = center + vec2(dx * 16., -9.);
                        p.line_segment([start, start + vec2(dx * (rect.width() * 0.26), 0.)], Stroke::new(1., tint(128)));
                    }
                    p.add(egui::Shape::convex_polygon(
                        vec![center + vec2(-6., -9.), center + vec2(0., -18.), center + vec2(6., -9.), center],
                        accent,
                        Stroke::NONE,
                    ));
                    p.text(
                        center + vec2(0., 14.),
                        egui::Align2::CENTER_CENTER,
                        if self.prompt.is_empty() { "等待提示词" } else { "就绪" },
                        egui::TextStyle::Body.resolve(content.style()),
                        palette.text,
                    );
                }
            }
        }
        let border = if resp.hovered() { 3. } else { 1.6 };
        ui.painter().rect_stroke(r, 10., Stroke::new(border, accent), egui::StrokeKind::Inside);
        for p in [r.center_top() + vec2(0., 2.), r.center_bottom() - vec2(0., 2.)] {
            ui.painter().add(egui::Shape::convex_polygon(vec![p - vec2(7., 0.), p - vec2(0., 4.), p + vec2(7., 0.), p + vec2(0., 4.)], accent, Stroke::NONE));
        }
        resp.context_menu(|ui| {
            ui.menu_button("替换卡面", |ui| {
                for (j, (label, _)) in roles::PORTRAITS.iter().enumerate() {
                    if ui.selectable_value(&mut self.seats[i].role, j, *label).clicked() {
                        changed = true;
                        ui.close();
                    }
                }
            });
            ui.menu_button("替换模型", |ui| {
                for j in 0..8 {
                    if self.seats[j].image && j != i && ui.button(self.seats[j].title(j)).clicked() {
                        if let Some(k) = self.order.iter().position(|&v| v == j) {
                            self.order.swap(n, k);
                            self.seats[j].enabled = true;
                            if k >= self.slots {
                                self.seats[i].enabled = false;
                            }
                            changed = true;
                        }
                        ui.close();
                    }
                }
            });
            if ui.button("配置账户").clicked() {
                self.switch_account(i);
                jump(app, "studioAccounts");
                ui.close();
            }
            if ui.button("翻回卡背").clicked() {
                self.seats[i].enabled = false;
                changed = true;
                ui.close();
            }
        });
        if changed {
            self.persist()
        }
        if let Some(p) = path {
            self.enlarge(ui.ctx(), &p)
        }
        if let Some(i) = retry
            && let Err(e) = self.submit(app, vec![i], false)
        {
            self.message = e;
        }
    }
    pub(in super::super) fn close_preview(&mut self, raw: &mut egui::RawInput) -> bool {
        if self.zoom.is_none() && !self.large {
            return false;
        }
        let mut close = false;
        raw.events.retain(|event| {
            if let egui::Event::Key { key: egui::Key::Escape | egui::Key::Space, pressed: true, .. } = event {
                close = true;
                return false;
            }
            true
        });
        if close {
            self.zoom = None;
            self.large = false;
        }
        true
    }
    pub(in super::super) fn preview_windows(&mut self, app: &PhotocraftApp, ctx: &egui::Context) {
        let size = ctx.content_rect().size() * 0.78;
        if self.large {
            if let Some(st) = app.session.active()
                && let Ok(area) = Area::from_doc(&st.doc, self.range)
            {
                self.preview.ensure(ctx, st.doc.clone(), st.revision, area);
                let mut keep = true;
                preview_surface(ctx, "选区预览", size, &mut keep, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("实线   原选区");
                        ui.label("点线   扩展外框");
                        ui.label("虚线   参考范围");
                    });
                    if self.preview.draw(ui, ui.available_size().max(vec2(80., 80.)), area) {
                        self.large = false;
                    }
                });
                self.large &= keep;
            } else {
                self.large = false
            }
        }
        if let Some(p) = &mut self.zoom {
            let mut keep = true;
            preview_surface(ctx, "生成预览", size, &mut keep, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Label::new(&p.title).truncate());
                    if ui.button("适应窗口").clicked() {
                        p.zoom = 1.;
                        p.pan = egui::Vec2::ZERO;
                    }
                    if let Some(path) = &p.path
                        && ui.button("打开原图").clicked()
                    {
                        open(path);
                    }
                    ui.small("滚轮缩放 · 拖动平移 · 空格或 Esc 关闭");
                });
                let (r, response) = ui.allocate_exact_size(ui.available_size().max(vec2(80., 80.)), Sense::click_and_drag());
                if response.hovered() {
                    let delta = ui.input(|i| i.smooth_scroll_delta.y);
                    if let Some(at) = response.hover_pos() {
                        let next = (p.zoom * (delta * 0.006).exp()).clamp(0.1, 32.);
                        p.pan = (at - r.center()) + (p.pan - (at - r.center())) * (next / p.zoom);
                        p.zoom = next;
                    }
                }
                p.pan += response.drag_delta();
                if response.double_clicked() {
                    p.zoom = 1.;
                    p.pan = egui::Vec2::ZERO;
                }
                ui.painter_at(r).image(p.texture.id(), Rect::from_center_size(r.center() + p.pan, fit(&p.texture, r.size()) * p.zoom), uv(), Color32::WHITE);
            });
            if !keep {
                self.zoom = None;
            }
        }
    }
}
fn preview_surface(ctx: &egui::Context, title: &str, size: egui::Vec2, keep: &mut bool, mut body: impl FnMut(&mut Ui)) {
    let mut embedded = false;
    let builder = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(size.max(vec2(440., 350.)))
        .with_min_inner_size(vec2(350., 260.))
        .with_always_on_top();
    let shown = ctx.try_show_viewport_immediate(egui::ViewportId::from_hash_of(("pc-studio-preview", title)), builder, |ui, class| {
        if class == egui::ViewportClass::EmbeddedWindow {
            embedded = true;
            return;
        }
        if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Space)) {
            *keep = false;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong(title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(" ×  关闭 ").clicked() {
                        *keep = false;
                    }
                });
            });
            body(ui);
        });
    });
    if embedded || shown.is_none() {
        egui::Window::new(title).open(keep).collapsible(false).default_size(size).show(ctx, |ui| body(ui));
    }
    if !*keep {
        ctx.request_repaint();
    }
}
fn uv() -> Rect {
    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.))
}
fn paint(ui: &Ui, t: &TextureHandle, r: Rect) {
    ui.painter().image(t.id(), r, uv(), Color32::WHITE);
}

fn prompt_field(ui: &mut Ui, text: &mut String, rows: usize, hint: &str) {
    use egui::text::{CCursor, CCursorRange, CharIndex};
    use egui::TextBuffer;
    let mut field = egui::TextEdit::multiline(text).desired_rows(rows).desired_width(f32::INFINITY).hint_text(hint).show(ui);
    field.response.context_menu(|ui| {
        let end = CharIndex(text.chars().count());
        let range = field.state.cursor.char_range().map_or(end..end, |r| r.as_sorted_char_range());
        let path = config().join("prompts.json");
        let mut saved: Vec<String> = std::fs::read(&path).ok().and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default();
        let mut insert = None;
        ui.menu_button("常用提示词", |ui| {
            for phrase in saved.iter().map(String::as_str).chain(["保持原图构图和比例，仅修改选区内容。", "匹配周围光影、色调和纹理，边缘自然融合。", "保留人物五官和自然皮肤质感。"]) {
                if ui.button(phrase.chars().take(30).collect::<String>()).on_hover_text(phrase).clicked() {
                    insert = Some(phrase.to_owned());
                }
            }
        });
        let phrase = if range.is_empty() { text.as_str() } else { text.char_range(range.clone()) }.trim().to_owned();
        let mut changed = false;
        if ui.add_enabled(!phrase.is_empty(), egui::Button::new("将选中或当前内容添加为常用提示词")).clicked() {
            saved.retain(|s| s != &phrase);
            saved.insert(0, phrase);
            changed = true;
        }
        if !saved.is_empty() {
            ui.menu_button("移除常用提示词", |ui| {
                saved.retain(|s| {
                    let remove = ui.button(s.chars().take(30).collect::<String>()).on_hover_text(s).clicked();
                    changed |= remove;
                    !remove
                });
            });
        }
        if changed {
            if let Err(e) = std::fs::create_dir_all(config()).and_then(|_| std::fs::write(path, serde_json::json!(saved).to_string())) {
                ui.colored_label(ui.visuals().error_fg_color, e.to_string());
            } else { ui.close(); }
        }
        ui.separator();
        for (name, cmd) in [("剪切", egui::ViewportCommand::RequestCut), ("复制", egui::ViewportCommand::RequestCopy), ("粘贴", egui::ViewportCommand::RequestPaste)] {
            if ui.button(name).clicked() {
                field.response.request_focus();
                ui.ctx().send_viewport_cmd(cmd);
                ui.close();
            }
        }
        if let Some(value) = insert {
            text.delete_char_range(range.clone());
            let len = text.insert_text(&value, range.start);
            let cursor = CCursor::new(CharIndex(range.start.0 + len));
            field.state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
            field.state.clone().store(ui.ctx(), field.response.id);
            field.response.request_focus();
            ui.close();
        }
    });
}
