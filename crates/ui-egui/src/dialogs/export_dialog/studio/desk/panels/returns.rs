//! Compact, document-local results. Pending rows never enter the document or undo stack.
use super::*;

impl Desk {
    pub(in super::super::super) fn has_pending_layer(&self, document: u64) -> bool {
        self.pending_layer_tasks(document).next().is_some()
    }

    fn pending_layer_tasks(&self, document: u64) -> impl Iterator<Item = &Task> {
        self.jobs.iter().filter(move |t| t.busy() && t.draft.attach && t.draft.target == Some(document))
    }

    pub(in super::super::super) fn page_statuses(&self, document: u64) -> Vec<(LayerId, String)> {
        let mut pages = Vec::<(LayerId, usize, f32)>::new();
        for task in self.pending_layer_tasks(document) {
            let Some(board) = task.draft.board else { continue };
            if let Some((_, count, elapsed)) = pages.iter_mut().find(|p| p.0 == board.id) {
                *count += 1;
                *elapsed = elapsed.max(task.seconds);
            } else {
                pages.push((board.id, 1, task.seconds));
            }
        }
        pages.into_iter().map(|(id, count, elapsed)| {
            let label = if count == 1 { "生成中".to_owned() } else { format!("{count} 项生成中") };
            (id, format!("{label} {elapsed:.0} 秒"))
        }).collect()
    }

    pub(in super::super::super) fn pending_layers(&self, document: u64) -> Vec<String> {
        self.pending_layer_tasks(document).filter(|task| task.draft.board.is_none()).map(|task| {
            let title = task.draft.seat.title(task.draft.index);
            format!("#{} {title} · 生成中   {:.0} 秒", task.id, task.seconds)
        }).collect()
    }

    pub(super) fn return_progress(&mut self, ui: &mut Ui, document: Option<u64>) {
        let mut tasks = self.jobs.iter_mut().filter(|t| t.busy() && t.in_history(false, true, document));
        let Some(task) = tasks.next() else { return };
        let others = tasks.count();
        let title = task.draft.seat.title(task.draft.index);
        let label = if others == 0 { format!("#{} {title} · 等待返图", task.id) } else { format!("#{} {title} · 另 {others} 项", task.id) };
        let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.28);
        let bar = egui::Frame::new()
            .fill(fill)
            .corner_radius(5)
            .inner_margin(5)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Spinner::new().size(15.));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button(crate::i18n::station("停止")).on_hover_text(format!("停止接收 #{} 的返图，服务端仍可能计费", task.id)).clicked()
                        {
                            task.cancel();
                        }
                        ui.small(format!("{:.0} 秒", task.seconds));
                        ui.add_sized([ui.available_width().max(1.), 20.], egui::Label::new(label).halign(Align::Min).truncate());
                    });
                });
            })
            .response
            .rect;
        let x = bar.left() + (task.seconds / 1.8).fract() * bar.width();
        let y = bar.bottom() - 1.;
        ui.painter()
            .with_clip_rect(bar.intersect(ui.clip_rect()))
            .line_segment([pos2(x - 22., y), pos2(x + 22., y)], Stroke::new(1.5, ui.visuals().hyperlink_color));
    }

    pub(super) fn return_history_open(&self, ui: &mut Ui, target: Option<u64>) -> bool {
        let mut count = 0;
        let mut busy = false;
        for t in self.jobs.iter().filter(|t| t.in_history(false, true, target)) {
            if t.busy() {
                busy = true;
            } else {
                count += 1;
            }
        }
        if count == 0 {
            return false;
        }
        let key = ui.scope_id().with(("image-returns", target, busy));
        let mut open = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(!busy));
        ui.separator();
        if ui.add_sized([ui.available_width(), 23.], Button::new(format!("{}  返图记录    {count} 条", if open { "−" } else { "+" })).frame(false)).clicked()
        {
            open = !open;
            ui.data_mut(|d| d.insert_temp(key, open));
        }
        open
    }
}

pub(super) fn record(ui: &mut Ui, task: &Task, avatar: Option<&TextureHandle>, preview: &mut Option<PathBuf>) -> bool {
    let key = ui.scope_id().with(("image-result", task.id));
    let mut expanded = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
    let seat = &task.draft.seat;
    let name = format!("{} · {}", seat.title(task.draft.index), seat.model.strip_prefix("gpt-image-").unwrap_or(&seat.model));
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 49.), Sense::hover());
    let thumb = Rect::from_center_size(pos2(row.left() + 29., row.center().y), vec2(56., 38.));
    let mut body = row;
    body.min.x += 63.;
    let hit = ui.interact(body, key, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}\n{}", name, task.result));
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("返图详情 #{}", task.id)));
    if hit.clicked() {
        expanded = !expanded;
        ui.data_mut(|d| d.insert_temp(key, expanded));
    }
    let p = ui.painter();
    if hit.hovered() || expanded {
        p.rect_filled(body, 4., ui.visuals().widgets.hovered.weak_bg_fill);
    }
    p.hline(row.x_range(), row.top(), ui.visuals().widgets.noninteractive.bg_stroke);
    let ink = ui.visuals().text_color();
    let x = body.left() + 4.;
    let y = body.center().y;
    if let Some(file) = task.images.first() {
        p.rect_filled(thumb, 4., ui.visuals().extreme_bg_color);
        if let Some(tex) = &task.thumbnail {
            p.image(tex.id(), Rect::from_center_size(thumb.center(), fit(tex, thumb.size())), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
        } else {
            p.text(thumb.center(), egui::Align2::CENTER_CENTER, crate::i18n::station("预览"), egui::FontId::proportional(11.), ink);
        }
        if ui.interact(thumb, key.with("preview"), Sense::click()).on_hover_cursor(egui::CursorIcon::ZoomIn).clicked() {
            *preview = Some(file.clone());
        }
    } else if let Some(icon) = avatar {
        egui::Image::new((icon.id(), vec2(30., 30.))).corner_radius(15.).paint_at(ui, Rect::from_center_size(thumb.center(), vec2(30., 30.)));
    }
    if let Some(icon) = avatar {
        egui::Image::new((icon.id(), vec2(16., 16.))).corner_radius(8.).paint_at(ui, Rect::from_min_size(pos2(x, y - 18.), vec2(16., 16.)));
    }
    let clip = Rect::from_min_max(body.min, pos2((body.right() - 43.).max(x), body.bottom())).intersect(ui.clip_rect());
    let text = p.with_clip_rect(clip);
    text.text(pos2(x + 20., y - 10.), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.), ink);
    let status = if task.images.is_empty() && task.success { "已完成" } else { task.result.lines().next().unwrap_or("") };
    text.text(
        pos2(x, y + 10.),
        egui::Align2::LEFT_CENTER,
        format!("{} · {:.1} 秒", status, task.seconds),
        egui::FontId::proportional(11.),
        if task.success { ui.visuals().hyperlink_color } else { ink },
    );
    p.text(
        pos2(body.right() - 3., y),
        egui::Align2::RIGHT_CENTER,
        format!("#{}  {}", task.id, if expanded { "−" } else { "+" }),
        egui::FontId::proportional(11.),
        ui.visuals().weak_text_color(),
    );
    expanded
}

#[test]
fn image_history_fold_and_pending_scope() {
    use egui_kittest::kittest::Queryable;
    for (name, theme) in [("dark", egui::Theme::Dark), ("light", egui::Theme::Light)] {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", json!({"width":20,"height":12})).unwrap();
        let doc = app.session.active().unwrap().doc.id.0;
        let mut desk = Desk::default();
        desk.loaded = true;
        for id in (1..=4).rev() {
            let draft = Draft {
                source_count: 0,
                directory: None,
                studio_batch: None,
                target: Some(doc),
                board: None,
                area: None,
                preserve: None,
                selection: None,
                range: Range::default(),
                prompt: "Test".into(),
                mode: 1,
                seat: Seat::preset(0),
                index: 0,
                base_size: Some((876, 306)),
                sources: vec![],
                mask: None,
                attach: true,
            };
            desk.jobs.push(Task {
                progress: Default::default(),
                id,
                draft,
                rx: None,
                began: Instant::now(),
                seconds: 13.6,
                result: "已添加 1 个图层".into(),
                success: true,
                images: vec![PathBuf::from("sample.png")],
                applied: 1,
                placed: vec![],
                usage: Some(1854),
                cost: Some("参考费用约 US$0.028".into()),
                dimensions: Some("请求 1728×608 · 返图 1728×608".into()),
                ready: false,
                thumbnail: None,
                submitted: "16:43:49".into(),
            });
        }
        let mut h = egui_kittest::Harness::builder()
            .allow_missing_glyphs()
            .with_size(vec2(300., 490.))
            .with_theme(theme)
            .with_context_setup(crate::theme::install_fonts)
            .build_ui_state(
                |ui: &mut Ui, (d, a): &mut (Desk, Box<PhotocraftApp>)| {
                    d.history(a, ui, true, false);
                    if d.jobs[0].busy() {
                        d.return_progress(ui, d.jobs[0].draft.target);
                    }
                },
                (desk, app),
            );
        h.run_steps(3);
        assert!(h.query_all_by_label("返图详情 #1").next().is_none());
        h.get_by_label("返图详情 #4").click();
        h.run_steps(3);
        h.get_by_label("复用提示词");
        if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
            h.render().unwrap().save(format!("{dir}/returns-{name}.png")).unwrap();
        }
        h.get_by_label("查看更早的 1 条").click();
        h.run_steps(3);
        h.get_by_label("返图详情 #1");
        let (d, app) = h.state_mut();
        let (_tx, rx) = std::sync::mpsc::channel();
        d.jobs[0].rx = Some(rx);
        let (_other, rx) = std::sync::mpsc::channel();
        d.jobs[1].rx = Some(rx);
        let rows = d.pending_layers(doc);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].starts_with("#4 ") && rows[1].starts_with("#3 "));
        d.jobs[1].rx = None;
        assert_eq!(d.pending_layers(doc), rows[..1]);
        assert!(d.pending_layers(doc + 1).is_empty());
        d.jobs[0].draft.attach = false;
        assert!(d.pending_layers(doc).is_empty());
        // A stationary pointer and unchanged document must not freeze the timer.
        let version = |app: &PhotocraftApp| crate::panels::region_versions::panel(app, "layers");
        std::mem::swap(d, &mut app.delivery.desk);
        let idle = version(app);
        let ctx = app.ctx().clone();
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        assert_eq!(version(app), idle, "gallery-only jobs keep the cache");
        app.delivery.desk.jobs[0].draft.attach = true;
        app.delivery.desk.jobs[0].seconds = 11.;
        let active = version(app);
        assert_ne!(active, idle);
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        assert_ne!(version(app), active, "spinner advances even within one second");
        app.delivery.desk.jobs[0].seconds = 14.;
        assert!(app.delivery.desk.pending_layers(doc)[0].ends_with("14 秒"));
        std::mem::swap(d, &mut app.delivery.desk);
        h.run_steps(3);
        h.get_by_label(crate::i18n::station("停止")).click();
        h.run_steps(3);
        assert!(h.state().0.pending_layers(doc).is_empty());

        // A selected page owns progress and results even with another page active.
        let (desk, app) = h.state_mut();
        for x in [0, 30] {
            app.run("layer.new.artboard", json!({"rect":[x,0,20,12],"takeBackground":true})).unwrap();
        }
        let pages = &app.session.active().unwrap().doc;
        let rect = photocraft_geom::Rect::new(2, 2, 6, 6);
        let owner = board::Board::capture(pages, rect).unwrap();
        assert_eq!(owner.id, pages.artboards()[0].0);
        assert!(board::Board::capture(pages, pages.bounds()).is_none());
        for job in &mut desk.jobs[..2] {
            let (_, rx) = std::sync::mpsc::channel();
            job.rx = Some(rx);
            job.draft.attach = true;
            job.draft.board = Some(owner);
        }
        assert!(desk.pending_layers(doc).is_empty());
        let statuses = desk.page_statuses(doc);
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].0, owner.id);
        assert!(statuses[0].1.contains("2 项"));
        pixels::place_colored(app, rect, &image::RgbaImage::new(4,4), "reply", None,
            photocraft_doc::LabelColor::None, None, Some(owner.id)).unwrap();
        let st = app.session.active().unwrap();
        let placed = st.doc.layer(owner.id).unwrap().children().unwrap().last().unwrap();
        assert_eq!(Some(placed.id), st.active_layer);
        assert_eq!(placed.name, "reply");
    }
}
