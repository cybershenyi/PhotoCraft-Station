use super::*;
use egui::{Align, Layout, Rect, Sense, Stroke, pos2};
#[derive(Default)]
pub(super) struct CreatorSize {
    opening: Option<egui::Vec2>,
    last: Option<egui::Vec2>,
    dirty: Option<std::time::Instant>,
}

impl CreatorSize {
    fn initial(&mut self, dir: &Path, default: egui::Vec2, monitor: egui::Vec2) -> egui::Vec2 {
        *self.opening.get_or_insert_with(|| {
            if self.last.is_none() {
                self.last = std::fs::read(dir.join("creator-size.json")).ok()
                    .and_then(|bytes| serde_json::from_slice::<[f32; 2]>(&bytes).ok())
                    .map(|[w,h]| vec2(w,h)).filter(|v| v.is_finite() && v.x > 0. && v.y > 0.);
            }
            self.last.unwrap_or(default).min((monitor - vec2(16., 64.)).max(vec2(320., 240.)))
        })
    }

    fn observe(&mut self, dir: &Path, size: Option<egui::Vec2>, closing: bool) {
        if let Some(v) = size.filter(|v| v.is_finite() && v.x > 0. && v.y > 0.) {
            let v = vec2(v.x.round(), v.y.round());
            if self.last != Some(v) {
                self.last = Some(v);
                self.dirty = Some(std::time::Instant::now());
            }
        }
        if closing { self.opening = None; }
        if let (Some(v), Some(since)) = (self.last, self.dirty)
            && (closing || since.elapsed().as_millis() >= 400) {
            let tmp = dir.join(format!("creator-size.{}.tmp", std::process::id()));
            if std::fs::create_dir_all(dir)
                .and_then(|_| std::fs::write(&tmp, json!([v.x,v.y]).to_string()))
                .and_then(|_| std::fs::rename(&tmp,dir.join("creator-size.json"))).is_ok() {
                self.dirty = None;
            } else { self.dirty = Some(std::time::Instant::now()); }
        }
    }
}

struct DealerDrag(usize);
enum CardAction { Move(usize, usize), Remove(usize) }

fn move_card(order: &mut [usize], from: usize, to: usize) {
    if from < to {
        order[from..=to].rotate_left(1);
    } else {
        order[to..=from].rotate_right(1);
    }
}

fn dealer_columns(count: usize) -> usize {
    match count { 5 | 6 => 3, _ => count.clamp(1, 4) }
}

const MODES: [&str; 5] = ["移除", "编辑", "创建", "扩展", "分镜"];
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
pub(super) fn fit(t: &TextureHandle, space: egui::Vec2) -> egui::Vec2 {
    let p = t.size_vec2();
    p * (space.x / p.x).min(space.y / p.y).max(0.01)
}
fn model(ui: &mut Ui, s: &mut Seat, i: usize) -> bool {
    let choices = s.model_choices(i);
    let free_text = s.alternatives.is_empty() && choices.len() <= 1;
    let room = (ui.available_width() - if free_text { 12. } else { 28. }).max(1.);
    let mut font = egui::FontId::proportional(11.);
    let width = ui.painter().layout_no_wrap(s.model.clone(), font.clone(), ui.visuals().text_color()).size().x;
    font.size = (11. * room / width.max(1.)).clamp(9., 11.);
    if free_text {
        let tip = s.model.clone();
        ui.add(egui::TextEdit::singleline(&mut s.model).vertical_align(egui::Align::Center).font(font).desired_width(f32::INFINITY)
            .hint_text(crate::i18n::station("模型 ID"))).on_hover_text(tip).lost_focus()
    } else {
        let before = s.model.clone();
        egui::ComboBox::from_id_salt(("model", i)).width(ui.available_width()).truncate().selected_text(RichText::new(&s.model).font(font)).show_ui(ui, |ui| {
            for a in choices.iter().filter(|id| !suspect_key(id)) {
                ui.selectable_value(&mut s.model, a.clone(), a);
            }
        }).response.on_hover_text(&s.model);
        s.model != before
    }
}
const GENERATE_HEIGHT: f32 = 33.;

fn billing_review(ctx: &egui::Context, count: usize, zh: bool) -> Option<bool> {
    let mut submit = false;
    let dialog = egui::Modal::new(egui::Id::unique("openai-billing-review")).show(ctx, |ui| {
        ui.set_max_width(340.);
        ui.heading(if zh { "确认重新提交" } else { "Confirm new request" });
        ui.label(if zh {
            format!("上次 OpenAI 请求可能已计费。请先核对服务商用量。继续将重新提交本批全部 {count} 个任务，可能再次计费。")
        } else {
            format!("The previous OpenAI edit may already be billed. Check usage first. Submitting all {count} tasks again may incur new charges.")
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(if zh { "取消" } else { "Cancel" }).clicked() { ui.close(); }
            submit = ui.button(if zh { "确认重新提交" } else { "Submit again" }).clicked();
        });
    });
    if dialog.should_close() { Some(false) } else { submit.then_some(true) }
}

fn creator_form(ui: &mut Ui, height: f32, fields: impl FnOnce(&mut Ui)) {
    // Keep the action outside the scrollable fields, even before the first layout settles.
    let limit = (height - GENERATE_HEIGHT - ui.spacing().item_spacing.y).max(1.);
    egui::ScrollArea::vertical().id_salt("creator-fields")
        .min_scrolled_height(1.).max_height(limit).auto_shrink([false, false])
        .show(ui, fields);
}

mod creator;
mod returns;
use creator::creator_provider;

const REFERENCE_HEIGHT: f32 = 120.;

impl Desk {
    pub(in super::super) fn panel(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, id: &str) {
        self.sync(app);
        if id == "studioImage" {
            // Keep the last few points free for the shared dock divider.
            ui.set_max_height((ui.available_height() - 6.).max(0.));
        }
        let height = ui.available_height().max(180.);
        let document = app.session.active().map(|st| st.doc.id.0);
        let pending = id == "studioImage" && self.jobs.iter().any(|t| t.in_history(false, true, document) && t.busy());
        let configuring = id == "studioAccounts" || (id == "studioCreate" && app.delivery.accounts_open);
        let mut scroll = egui::ScrollArea::vertical().id_salt((id, configuring)).auto_shrink([false, false]);
        if configuring {
            scroll = scroll.max_height((ui.available_height() - 56.).max(40.));
        }
        if id == "studioImage" {
            // Keep submit directly below short content, reserving its row on overflow.
            scroll = scroll.auto_shrink([false, true]).max_height((ui.available_height() - if pending { 80. } else { 40. }).max(12.));
        }
        scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(5., if id == "studioImage" { 3. } else { 5. });
            ui.spacing_mut().interact_size.y = 23.;
            ui.spacing_mut().button_padding = vec2(6., 3.);
            match id {
                "studioImage" => self.image(app, ui),
                "studioCreate" => self.create(app, ui, height),
                "studioDeal" => self.dealer(app, ui, height),
                "studioTasks" => self.history(app, ui, false, false),
                "studioAccounts" => self.accounts(ui, app.services.open_url.as_ref()),
                _ => {}
            }
            if !configuring && !self.message.is_empty() {
                ui.separator();
                ui.label(&self.message);
            }
        });
        if id=="studioImage" {
        if pending { self.return_progress(ui, document); }
        let selected:Vec<_>=self.tabs().into_iter().filter(|&i|self.seats[i].image && self.configured(i) && self.seats[i].enabled).collect();
        let multi = self.mode != 5 && selected.len() > 1;
        let text = if multi { format!("{}  ·  {} ({})", crate::i18n::station(MODES[self.mode]),crate::i18n::station("AI发牌手"),selected.len()) } else { if MODES[self.mode]=="编辑" {if crate::i18n::current().code().starts_with("zh") {"提交编辑".into()}else{"Submit edit".into()}}else{crate::i18n::station(MODES[self.mode]).into()} };
        if ui.add_sized([ui.available_width(), 31.], chrome::primary(&text, crate::theme::Tokens::get(ui.ctx()).dark)).clicked() {
            if multi {
                jump(app, "studioDeal");
            } else if let Err(e) = self.submit(app, selected, false) {
                self.message = e;
            }
        }
        }
        if configuring && (id == "studioAccounts" || app.delivery.accounts_open) {
            self.account_actions(ui);
        }
    }
    fn creator_seats(&self) -> Vec<usize> {
        self.tabs().into_iter().filter(|&i| self.seats[i].image && self.seats[i].valid()).collect()
    }

    fn provider_on(&self, i: usize) -> bool {
        // Earlier versions stored the selected models only.
        self.studio_providers.get(&i).copied().unwrap_or_else(|| !self.studio_models[i].is_empty())
    }

    fn selected(&self) -> Vec<usize> {
        self.creator_seats().into_iter().filter(|&i| self.provider_on(i) && !self.studio_models[i].is_empty()).collect()
    }

    fn provider_picker(&mut self, ui: &mut Ui) -> bool {
        use crate::i18n::station;
        let providers = self.creator_seats();
        let count: usize = providers.iter().filter(|&&i| self.provider_on(i)).map(|&i| self.studio_models[i].len()).sum();
        ui.horizontal_wrapped(|ui| {
            ui.strong(station("选择厂商"));
            ui.weak(format!("{} · {count}", station("已选模型")));
        });
        if providers.is_empty() {
            ui.weak(station("请先在 API 配置中添加图像接口"));
            return false;
        }
        let mut modified = false;
        let gap=6.;
        let cols=(((ui.available_width()+gap)/80.) as usize).clamp(1,4);
        let width=((ui.available_width()+gap)/cols as f32-gap).floor();
        for group in providers.chunks(cols) {
            ui.horizontal(|ui|{
                ui.spacing_mut().item_spacing.x=gap;
                for &i in group {
                    let mut on=self.provider_on(i);
                    let avatar=self.account_avatar(ui.ctx(),self.avatar_index(i));
                    if creator_provider(ui,&mut on,&self.seats[i].title(i),&avatar,width).changed(){
                        self.studio_providers.insert(i,on);
                        modified=true;
                    }
                }
            });
        }
        for i in providers {
            if !self.provider_on(i) { continue; }
            let avatar = self.account_avatar(ui.ctx(), self.avatar_index(i));
            let seat = &mut self.seats[i];
            let models = &mut self.studio_models[i];
            ui.push_id(("creator-models", i), |ui| {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let title = seat.title(i);
                    ui.horizontal(|ui| {
                        ui.add(egui::Image::new((avatar.id(), vec2(23., 23.))).corner_radius(12.));
                        let label_width = (ui.available_width()*0.25).clamp(45.,86.);
                        ui.scope(|ui| {
                            ui.set_max_width(label_width);
                            ui.add(egui::Label::new(RichText::new(&title).strong()).truncate()).on_hover_text(&title);
                        });
                        let width = ui.available_width().max(86.);
                        let caption = if models.is_empty() { station("选择模型").to_owned() }
                            else if models.len()==1 {models[0].clone()} else { format!("{} · {}", station("已选模型"), models.len()) };
                        egui::ComboBox::from_id_salt("models").width(width).truncate().selected_text(caption)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show_ui(ui, |ui| {
                                let mut seen = std::collections::HashSet::new();
                                let choices: Vec<_> = seat.model_choices(i).iter().chain(models.iter())
                                    .filter(|m| seat.visible_model(m,None) && seen.insert(m.as_str())).cloned().collect();
                                if choices.is_empty() { ui.weak(station("请先在 API 配置中添加模型")); }
                                for model in choices {
                                    let mut on = models.contains(&model);
                                    if crate::export_dialog::studio::station_check(ui, &mut on, &model).changed() {
                                        if on { models.push(model); } else { models.retain(|m| m != &model); }
                                        modified = true;
                                    }
                                }
                            }).response.accessible_name(format!("{} · {title}", station("选择模型")));
                    });
                    if let [model]=models.as_slice(){modified |= seat.controls(ui, model);}else{
                    models.retain(|model| {
                        let mut on = true;
                        modified |= crate::export_dialog::studio::station_check(ui, &mut on, model.as_str()).changed();
                        if on { modified |= seat.controls(ui, model); }
                        on
                    });}
                });
            });
        }
        modified
    }
    fn references(&mut self,app:&mut PhotocraftApp,ui:&mut Ui){
        egui::Frame::group(ui.style()).show(ui,|ui| self.reference_contents(app,ui,false));
    }
    fn creator_references(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) -> Rect {
        let width = ui.available_width();
        let frame = egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width((width - 14.).max(1.));
            let bottom = ui.cursor().top() + REFERENCE_HEIGHT;
            ui.set_min_height(REFERENCE_HEIGHT);
            self.reference_contents(app, ui, true);
            if self.studio_reference.is_empty() {
                let height = (bottom - ui.cursor().top()).max(54.);
                let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                ui.painter().rect_filled(area, 5., ui.visuals().faint_bg_color);
                ui.painter().text(area.center(), egui::Align2::CENTER_CENTER,
                    crate::i18n::station("拖入参考图"), egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color());
            }
        });
        let rect = frame.response.rect.intersect(ui.clip_rect());
        let native = ui.ctx().viewport_id() == egui::ViewportId::from_hash_of("station-creator");
        let (hover, files) = ui.input_mut(|i| {
            let inside = native || i.pointer.latest_pos().is_some_and(|p| rect.contains(p));
            let hover = inside && !i.raw.hovered_files.is_empty();
            let files = if inside { std::mem::take(&mut i.raw.dropped_files) } else { Vec::new() };
            (hover, files)
        });
        if hover {
            ui.painter().rect_stroke(rect, 5., Stroke::new(2.,ui.visuals().selection.stroke.color),egui::StrokeKind::Inside);
        }
        if !files.is_empty() {
            // Craft captured its own copy at pass start and delivers it one frame later.
            // Consume that drag too, before the editor can open a second document.
            craft::ui::runtime::drag::cancel(ui.ctx(), craft::behavior::CancelReason::Removed);
            for file in files {
                if self.studio_reference.len() >= 8 {
                    self.message = "最多添加 8 张参考图".into();
                    break;
                }
                self.add_reference(ui, true, open_pin(file.path().to_path_buf()), file.path().parent().map(Path::to_owned));
            }
            ui.ctx().request_repaint();
        }
        rect
    }
    fn reference_contents(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, large: bool) {
        let header_top = ui.cursor().top();
        let mut reply: ImageInput = Ok(None);
        let mut directory = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong(crate::i18n::station("参考图"));
            if large && ui.add_enabled(!self.studio_reference.is_empty(), Button::new(crate::i18n::station("清空"))).clicked() {
                self.studio_reference.clear();
            }
            if ui.button(crate::i18n::station("添加…")).clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("图片", &["jpg","jpeg","webp","png"]).pick_file() {
                    directory = path.parent().map(Path::to_owned);
                    reply = open_pin(path);
                }
            }
            if ui.button(crate::i18n::station("粘贴")).clicked() {
                reply = clipboard(&mut app.services.clipboard_get_image)
            }
            if ui.add_enabled(app.session.active().is_some(), Button::new(crate::i18n::station("当前图层"))).clicked() {
                reply = (|| {
                    let st = app.session.active().ok_or("请打开文档")?;
                    let id = st.active_layer.ok_or(crate::i18n::station("请选择图层"))?;
                    let pic = pixels::snapshot(&st.doc, Some(id), pixels::bounds(&st.doc)?)?;
                    Ok(Some(("图层".into(), bounded(&pic))))
                })();
            }
        });
        self.add_reference(ui, large, reply, directory);
        let refs = if large { &mut self.studio_reference } else { &mut self.reference };
        if !refs.is_empty() {
            let mut remove = None;
            let height = (REFERENCE_HEIGHT - (ui.cursor().top() - header_top)).clamp(60., 92.);
            let width = ui.available_width().clamp(48., 164.);
            ui.horizontal_wrapped(|ui| {
                for (j, r) in refs.iter().enumerate() {
                    let size = if large {
                        let fitted = fit(&r.tex, vec2(width, height));
                        vec2(fitted.x.max(30.), height)
                    } else { vec2(48., 48.) };
                    let (tile, _) = ui.allocate_exact_size(size, Sense::hover());
                    let area = Rect::from_center_size(tile.center(), fit(&r.tex, tile.size()));
                    paint(ui, &r.tex, area);
                    let thumbnail=ui.interact(area, ui.scope_id().with(("view-ref",large,j)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::ZoomIn).on_hover_text(&r.label);
                    let close = Rect::from_min_size(tile.right_top() - vec2(22.,0.),vec2(22.,22.));
                    #[cfg(test)]
                    ui.ctx().data_mut(|data|data.insert_temp(egui::Id::unique("test-remove-reference").with(j),close.center()));
                    let x = ui.interact(close, ui.scope_id().with(("remove-ref",large,j)), Sense::click())
                        .on_hover_text(crate::i18n::station("移除参考图"));
                    ui.painter().circle_filled(close.center(),10., if x.hovered(){Color32::from_rgb(195,51,58)}else{Color32::from_black_alpha(200)});
                    ui.painter().text(close.center(),egui::Align2::CENTER_CENTER,"×",egui::FontId::proportional(16.), Color32::WHITE);
                    if x.clicked() { remove=Some(j); }
                    else if thumbnail.clicked() && !thumbnail.interact_pointer_pos().is_some_and(|p|close.contains(p))
                        && let Ok(full)=image::load_from_memory(&r.bytes) {
                        let img=if full.width().max(full.height())>4096 {full.thumbnail(4096,4096)}else{full};
                        self.zoom=Some(PreviewImage::reference(r.label.clone(), pixels::texture(ui.ctx(),"reference-preview",&img.into_rgba8())));
                        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                    }
                }
            });
            if let Some(i) = remove {
                refs.remove(i);
                ui.ctx().request_repaint();
            }
        }
    }
    fn add_reference(&mut self, ui: &Ui, large: bool, reply: ImageInput, directory: Option<PathBuf>) {
        let refs = if large { &mut self.studio_reference } else { &mut self.reference };
        match reply {
            Ok(Some((label, pic))) if refs.len() < 8 => match pixels::png(&pic) {
                Ok(data) => refs.push(Reference {
                    label, directory,
                    tex: pixels::texture(ui.ctx(), "Reference", &image::DynamicImage::ImageRgba8(pic).thumbnail(192, 192).to_rgba8()),
                    bytes: Arc::new(data),
                }),
                Err(e) => self.message = e,
            },
            Ok(Some(_)) => self.message = "最多添加 8 张参考图".into(),
            Err(e) => self.message = e,
            _ => {}
        }
    }
    fn output_options(&mut self, ui:&mut Ui){
        ui.menu_button(crate::i18n::station("返图设置"),|ui|{
            crate::export_dialog::studio::station_check(ui, &mut self.range.align,crate::i18n::station("按边缘细节自动对齐"));
            crate::export_dialog::studio::station_check(ui, &mut self.range.smart,crate::i18n::station("转为智能对象"));
            ui.add_enabled_ui(self.range.smart,|ui|{
                ui.add(egui::Slider::new(&mut self.range.blur,0..=32).text(crate::i18n::station("高斯模糊 px")));
                ui.add(egui::Slider::new(&mut self.range.usm,0..=200).text(crate::i18n::station("USM 锐化 %")));
            });
        });
    }
    fn range(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, inline_refs:bool) {
        if !inline_refs {self.history_buttons(app,ui);}
        let Some(st) = app.session.active() else {
            ui.weak(crate::i18n::station("打开图像或创建文档"));
            return;
        };
        let prev = self.range;
        let Ok(a) = Area::from_doc(&st.doc, self.range) else {
            ui.weak(crate::i18n::station("选区在画布外"));
            return;
        };
        if !inline_refs {
        ui.horizontal_wrapped(|ui| {
            ui.strong(if self.preview.pinned() { "生成前选区" } else if st.doc.selection.is_some() { crate::i18n::station("当前选区") } else { crate::i18n::station("全图") });
            if ui.small_button(crate::i18n::station("刷新")).on_hover_text("使用当前可见画面更新预览和下次发牌的底图").clicked() {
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
        }
        if inline_refs { self.references(app,ui); }
        let Some(st) = app.session.active() else {return};
        if st.doc.selection.is_some() {
            let levels=["无","小","大","全图"].map(crate::i18n::station);
            let scope=if crate::i18n::current().code().starts_with("zh") {"参考周围像素"}else{crate::i18n::station("参考选区周围像素")};
            let key=egui::Id::unique("image-range-open");
            let mut expanded=!inline_refs || ui.data_mut(|d|*d.get_temp_mut_or_insert_with(key,||std::fs::read(config().join("range-open")).unwrap_or_default()!=b"0"));
            if inline_refs {
                ui.horizontal_wrapped(|ui|{
                    ui.spacing_mut().item_spacing.x=3.;
                    if ui.selectable_label(false,if expanded{"▼"}else{"▶"}).clicked(){
                        expanded=!expanded;
                        ui.data_mut(|d|d.insert_temp(key,expanded));
                        let _=std::fs::create_dir_all(config());
                        let _=std::fs::write(config().join("range-open"),if expanded{"1"}else{"0"});
                    }
                    for (name,value,n) in [(crate::i18n::station("选区扩展"),&mut self.range.expand,3),(scope,&mut self.range.context,4)] {
                        ui.label(name);
                        ui.push_id(name,|ui|ui.menu_button(levels[usize::from(*value).min(n-1)],|ui|{
                            for (i,label) in levels[..n].iter().enumerate(){
                                if ui.selectable_value(value,i as u8,*label).clicked(){ui.close();}
                            }
                        }));
                    }
                });
            }
            if expanded {
                ui.strong(crate::i18n::station("选区扩展"));
                row(ui,&levels[..3],&mut self.range.expand);
                ui.small(format!("{} {} × {} px",crate::i18n::station("扩展后"),a.edit.width(),a.edit.height()));
                ui.strong(scope);
                row(ui,&levels,&mut self.range.context);
                ui.small(format!("{} {} × {} px",scope,a.input.width(),a.input.height()));
            }
        }
        ui.spacing_mut().slider_width = (ui.available_width() - 99.).max(42.);
        for (label, v) in [(crate::i18n::station("边缘融合"), &mut self.range.edge), (crate::i18n::station("深度融合"), &mut self.range.deep)] {
            ui.horizontal_wrapped(|ui| {
                ui.label(label);
                let (rect,r)=ui.allocate_exact_size(vec2(ui.spacing().slider_width,22.),egui::Sense::click_and_drag());
                if (r.is_pointer_button_down_on() || r.clicked() || r.dragged()) && let Some(pos)=r.interact_pointer_pos(){
                    *v=(((pos.x-rect.left()-7.)/(rect.width()-14.)).clamp(0.,1.)*100.).round() as u8;
                    ui.ctx().request_repaint();
                }
                let y=rect.center().y;
                let left=egui::pos2(rect.left()+7.,y);
                let knob=left+vec2((rect.width()-14.)*f32::from(*v)/100.,0.);
                ui.painter().line_segment([left,egui::pos2(rect.right()-7.,y)],egui::Stroke::new(5.,ui.visuals().widgets.inactive.bg_fill));
                ui.painter().line_segment([left,knob],egui::Stroke::new(5.,ui.visuals().selection.bg_fill));
                ui.painter().circle(knob,7.,ui.visuals().widgets.hovered.bg_fill,egui::Stroke::new(1.,ui.visuals().text_color()));
                ui.small(format!("{}%", *v));
            });
        }
        if (prev.edge, prev.deep) != (self.range.edge, self.range.deep)
            && let Some(id) = st.active_layer
            && let Some(task) = self.jobs.iter().find(|t| t.draft.target == Some(st.doc.id.0) && t.placed.contains(&id))
            && let Some(area) = task.draft.area
            && area.canvas == st.doc.bounds()
        {
            // A hard edge still needs the existing mask for red overlay and channel editing.
            let keep_mask = st.doc.layer(id).is_some_and(|layer| layer.mask.is_some());
            let mask = area.blend_mask(task.draft.selection.as_ref(), self.range, keep_mask);
            if let Err(e) = mask.and_then(|m| pixels::update_blend(app, id, m)) {
                self.message = e;
            }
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
        if self.mode>=5 {self.mode=1;}
        let mut mode=self.mode as u8;
        row(ui,&MODES.map(crate::i18n::station),&mut mode);
        if mode==3 && self.mode!=3 && crate::crop_ui::extending(app) && crate::crop_ui::apply(app){self.preview=Default::default();}
        self.mode=mode as usize;
        if self.mode!=2 && let Some(st)=app.session.active() && let Ok(a)=Area::from_doc(&st.doc,self.range){
            self.preview.ensure(ui.ctx(), st.doc.clone(), st.revision, a);
            if self.preview.draw(ui,vec2(ui.available_width().max(50.),156.),a) {
                self.large=true;
            }
            ui.horizontal_wrapped(|ui|{
                let title=if self.preview.pinned(){"生成前选区"}else if st.doc.selection.is_some(){"当前选区"}else{"全图"};
                ui.small(format!("{}  {} × {} px",crate::i18n::station(title),a.selected.width(),a.selected.height()));
                if ui.small_button(crate::i18n::station("刷新")).clicked(){self.preview=Default::default();}
                if ui.small_button(crate::i18n::station("放大")).clicked(){self.large=true;}
            });
        }
        let visible:Vec<_>=self.tabs().into_iter().filter(|&i|self.seats[i].image && self.configured(i)).collect();
        let count=visible.iter().filter(|&&i|self.seats[i].enabled).count();
        ui.horizontal(|ui|{
            let button=ui.button(format!("{}  {}  ⌄",crate::i18n::station("模型"),count));
            egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui|{
                ui.set_width(226.);
                let mut changed=false;
                egui::ScrollArea::vertical().max_height(260.).show(ui,|ui|{
                    for &i in &visible {
                        let s=&mut self.seats[i];
                        let title=s.title(i);
                        changed|=crate::export_dialog::studio::station_check(ui, &mut s.enabled,title).changed();
                        if s.enabled {changed|=model(ui,s,i);}
                    }
                });
                if changed {self.persist();}
                if ui.button(crate::i18n::station("完成")).clicked(){ui.close();}
            });
            if ui.button(crate::i18n::station("API 配置")).clicked(){jump(app,"studioAccounts");}
        });
        if visible.is_empty(){ui.weak("请在 API 配置中添加密钥");}
        let editing=self.mode!=2;
        for row in visible.chunks(2) {
            ui.columns(2,|cols|{
                for (col,&i) in cols.iter_mut().zip(row){
                    let s=&mut self.seats[i];
                    let title = s.title(i);
                    let changed = col.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.;
                        let width = (ui.available_width() - 24.).max(32.);
                        // add_sized centers the whole checkbox, shifting the tick with the name length.
                        let check = ui.allocate_ui_with_layout(
                            egui::vec2(width, 23.), egui::Layout::left_to_right(egui::Align::Center), |cell| {
                                cell.set_min_width(width);
                                cell.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                crate::export_dialog::studio::station_check(cell, &mut s.enabled, title.clone())
                            },
                        ).inner;
                        let enabled_changed = check.on_hover_text(format!("{title} · {}", s.model)).changed();
                        let before = s.model.clone();
                        let (rect, arrow) = ui.allocate_exact_size(egui::vec2(22., 23.), Sense::click());
                        let popup = arrow.id.with("model_choices");
                        let open = egui::Popup::is_id_open(ui.ctx(), popup);
                        let visuals = ui.style().interact_selectable(&arrow, open);
                        if open || arrow.hovered() || arrow.has_focus() || arrow.is_pointer_button_down_on() {
                            ui.painter().rect_filled(rect.shrink(1.), 4., visuals.bg_fill);
                        }
                        let c = rect.center();
                        let dy = if open { -2. } else { 2. };
                        ui.painter().add(egui::Shape::line(vec![
                            pos2(c.x - 4., c.y - dy / 2.),
                            pos2(c.x, c.y + dy),
                            pos2(c.x + 4., c.y - dy / 2.),
                        ], Stroke::new(1.6, visuals.fg_stroke.color)));
                        let hint = format!("切换模型 · {title} · {}", s.model);
                        arrow.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, arrow.enabled(), &hint));
                        let arrow = arrow.on_hover_text(hint);
                        let shown=egui::Popup::menu(&arrow).id(popup).show(|ui| {
                            let ids = s.model_choices(i);
                            let mut choices: Vec<_> = ids.iter().map(String::as_str).collect();
                            ui.strong(&title);
                            choices.retain(|id|s.visible_model(id,Some(editing)));
                            let delta=ui.ctx().data_mut(|d|d.remove_temp::<f32>(popup.with("scroll"))).unwrap_or_default();
                            let mut scroll=egui::ScrollArea::vertical().id_salt(("models",i)).max_height(300.);
                            if delta!=0. {
                                let y=ui.ctx().data(|d|d.get_temp::<f32>(popup.with("offset"))).unwrap_or_default();
                                scroll=scroll.vertical_scroll_offset((y-delta).max(0.));
                            }
                            let list=scroll.show(ui, |ui| {
                                if choices.is_empty(){ui.weak("没有匹配的图像模型，请在 API 配置中添加");}
                                for id in choices {
                                    if ui.selectable_label(s.model == id, id).clicked() {
                                        s.model = id.to_owned();
                                        ui.close();
                                    }
                                }
                            });
                            ui.ctx().data_mut(|d|d.insert_temp(popup.with("offset"),list.state.offset().y));
                            if ids.len() <= 1 { ui.weak("在 API 配置中添加备选模型"); }
                        });
                        if let Some(out)=shown{
                            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::unique("station.model-wheel"),(popup,out.response.rect)));
                        }
                        enabled_changed || before != s.model
                    }).inner;
                    if changed { self.persist(); }
                }
            });
        }
        let selected:Vec<_>=visible.into_iter().filter(|&i|self.seats[i].enabled).collect();
        let hint = match self.mode {
            0 => crate::i18n::station("可先输入移除要求，再框选区域。留空则自动补全背景。"),
            1 => crate::i18n::station("描述想要的修改。有选区时，留空即移除选区内容并补全背景。"),
            2 => crate::i18n::station("描述想生成的画面"),
            3 => crate::i18n::station("描述向外延伸的背景"),
            4 => crate::i18n::station("生成横向排列的连续四帧分镜"),
            _ => "想了解这张图片的哪些细节？",
        };
        {
            let draft = if self.mode == 0 { &mut self.remove_prompt } else { &mut self.prompt };
            // Dock layout can replay the same input in multiple sizing passes.
            // Only the live editor may mutate the draft, once per input frame.
            let frame = ui.ctx().cumulative_frame_nr();
            if app.dialog_open() || ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx())
                || self.prompt_edit_frame == Some(frame)
            {
                // Export As can trigger additional layout passes within the same frame.
                // Reuse the live viewport without consuming the dialog's input.
                prompt_viewport(ui, draft, 3, hint, Some(76.), false, |_, _| {});
            } else {
                self.prompt_edit_frame = Some(frame);
                prompt_sized(ui, &self.seats, draft, 3, hint, None, Some(76.));
            }
        }
        if self.mode != 2 && app.session.active().is_some() {
            self.range(app, ui, true);
        } else {
            self.references(app,ui);
        }
        if self.mode != 5 {
            let active = selected.clone();
            if let Some(&idx) = active.first() {

                let mut n = self.seats[idx].quantity - 1;
                ui.horizontal(|ui|{
                    ui.label(crate::i18n::station("生成数量"));
                    ui.vertical(|ui|row(ui,&["1","2","3","4"],&mut n));
                });
                if n + 1 != self.seats[idx].quantity {
                    for i in active {
                        self.seats[i].quantity = n + 1;
                    }
                    self.persist();
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::station("目标"));
                let a = ui.selectable_value(&mut self.range.candidate, false, crate::i18n::station("新建图层")).changed();
                let b = ui.selectable_value(&mut self.range.candidate, true, crate::i18n::station("候选图库")).changed();
                if a || b {
                    self.persist()
                }
            });
        }

        ui.weak(crate::i18n::station("生成将按服务商标准计费"));
        self.history(app, ui, true, false);
    }
    fn history(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, inline: bool, studio: bool) {
        let target = app.session.active().map(|st| st.doc.id.0);
        let mut preview = None;
        let mut replay = None; let mut clear=None;
        let count = self.jobs.iter().filter(|t| t.draft.studio_batch.is_some() == studio).count();
        if !inline {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("{} · {}",crate::i18n::station("本次会话"), count));
                if !studio && ui.button(crate::i18n::station("候选图库")).clicked() {
                    open(&config().join("Candidates"))
                }
            });
            if count == 0 {
                ui.weak(crate::i18n::station("提交后可在这里查看结果、恢复选区或再次提交。"));
            }
        }
        if inline && !studio && !self.return_history_open(ui, target) {
            return;
        }
        let mut icons=HashMap::new();
        if inline {
            let indices: Vec<_>=self.jobs.iter().filter(|t|t.in_history(studio, inline, target)).map(|t|Self::seat_avatar(&t.draft.seat,t.draft.index)).collect();
            for index in indices {icons.entry(index).or_insert_with(||self.account_avatar(ui.ctx(),index));}
        }
        let list_key = ui.scope_id().with(("all-image-returns",target));
        let all = ui.data(|d|d.get_temp::<bool>(list_key).unwrap_or(false));
        let mut jump = None;
        let mut records = 0;
        for task in self.jobs.iter_mut().filter(|t| t.in_history(studio, inline, target)) {
            let avatar = icons.get(&Self::seat_avatar(&task.draft.seat,task.draft.index));
            if inline && !studio {
                if task.busy() { continue; }
                records += 1;
                if (!all && records > 3) || !returns::record(ui, task, avatar, &mut preview) { continue; }
            } else if let Some(icon)=avatar {
                if creator::task_row(ui,task,icon,&mut self.studio_prompt,&mut replay,&mut jump){
                    ui.horizontal_wrapped(|ui|{
                        ui.small(&task.submitted);
                        ui.small(task.summary().replace('\n'," · "));
                        if let Some(cost)=&task.cost{ui.small(cost);}
                        for (i,file) in task.images.iter().enumerate(){
                            if ui.small_button(format!("{} {}",crate::i18n::station("预览"),i+1)).clicked(){preview=Some(file.clone());}
                        }
                    });
                    ui.small(&task.result);
                }
                continue;
            }
            let frame = if inline { egui::Frame::new().fill(ui.visuals().faint_bg_color).inner_margin(6).corner_radius(5) } else { egui::Frame::group(ui.style()) };
            frame.show(ui, |ui| {
                let seat = &task.draft.seat;
                if !inline {
                let model = seat.model.strip_prefix("gpt-image-").unwrap_or(&seat.model);
                ui.horizontal_wrapped(|ui|{
                    ui.strong(format!("#{}  {}",task.id,seat.title(task.draft.index)));
                    ui.label(model).on_hover_text(&seat.model);
                    ui.small(&task.submitted);
                });
                ui.label(&task.result);
                } else {
                    ui.small(format!("提交时间  {}", task.submitted));
                    if !task.success || task.images.is_empty() || task.applied == 0 { ui.label(&task.result); }
                }
                ui.small(task.summary());
                if !task.images.is_empty() {ui.strong(task.cost.as_deref().unwrap_or("本次按服务商标准计费"));}
                if !inline {
                    ui.add(egui::Label::new(&task.draft.prompt).truncate()).on_hover_text(&task.draft.prompt);
                }
                ui.horizontal_wrapped(|ui| {
                    for p in task.images.iter().skip(usize::from(inline)) {
                        if let Some(tex) = &task.thumbnail
                            && p == &task.images[0]
                        {
                            if ui.add(Button::image((tex.id(), fit(tex, vec2(78., 58.))))).clicked() {
                                preview = Some(p.clone());
                            }
                        } else if ui.button(crate::i18n::station("预览")).clicked() {
                            preview = Some(p.clone());
                        }
                    }
                    if task.busy() {
                        if ui.button(crate::i18n::station("停止")).clicked() {
                            task.cancel()
                        }
                    } else if ui.add_enabled(task.can_retry() && !task.payment_uncertain(), Button::new(crate::i18n::station("再试"))).on_disabled_hover_text(if task.payment_uncertain() {"请先核对服务商用量，重新提交可能重复计费"} else {"旧任务已释放参考图缓存，请复用提示词并重新添加参考图"}).clicked() {
                        replay = Some(task.draft.clone());
                    }
                    if (inline || studio || !task.can_retry()) && ui.button("复用提示词").clicked() {
                        if studio {
                            self.studio_prompt.clone_from(&task.draft.prompt);
                            self.studio_history = false;
                        } else {
                            let field = if task.draft.mode == 0 { &mut self.remove_prompt } else { &mut self.prompt };
                        *field = task.draft.editable_prompt().to_owned();
                            self.mode = task.draft.mode;
                        }
                    }
                    if task.can_retry() && target.is_some() && target == task.draft.target && ui.button(crate::i18n::station("恢复")).on_hover_text("载入当时的选区、参考范围与提示词").clicked()
                    {
                        let field = if task.draft.mode == 0 { &mut self.remove_prompt } else { &mut self.prompt };
                        *field = task.draft.editable_prompt().to_owned();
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
                    if !inline && !task.busy() && !task.ready {
                        ui.menu_button(crate::i18n::station("清理…"),|ui|{
                            if ui.button(crate::i18n::station("仅移除任务记录")).clicked(){clear=Some((task.id,vec![]));ui.close();}
                            if target.is_some() && target==task.draft.target && !task.placed.is_empty() && ui.button(crate::i18n::station("同时删除该任务生成的图层")).clicked(){
                                clear=Some((task.id,task.placed.clone()));ui.close();}
                        });
                    }
                    if task.success && task.images.is_empty() && ui.button(crate::i18n::station("复制")).clicked() {
                        ui.ctx().copy_text(task.result.clone());
                    }
                });
            });
        }
        if records > 3 && ui.small_button(if all {"收起较早记录".to_owned()} else {format!("查看更早的 {} 条",records-3)}).clicked() {
            ui.data_mut(|d|d.insert_temp(list_key,!all));
        }
        if let Some((id,ids))=clear {
            if !ids.is_empty() && let Err(e)=app.session.edit("删除返图",move|doc,active|{
                for id in ids {if doc.layer(id).is_some_and(|l|!l.is_group()){doc.remove(id);if *active==Some(id){*active=None;}}}
                Ok(())
            }){self.message=e.to_string();return;}
            self.jobs.retain(|t|t.id!=id);
        }
        if let Some(path) = jump {
            if !self.gallery.iter().any(|(p,_)| *p == path) {
                match Self::image_texture(ui.ctx(), &path, 392) {
                    Ok(tex) => {
                        if self.gallery.len() >= 16 { self.gallery.pop(); }
                        self.gallery.push((path.clone(),tex));
                        self.order_candidates();
                    }
                    Err(e) => {self.message=e;return;}
                }
            }
            self.chosen.clear();
            self.picked = self.gallery.iter().position(|(p,_)| *p == path);
            self.reveal_result = true;
            ui.ctx().request_repaint();
        }
        if let Some(p) = preview {
            self.enlarge(ui.ctx(), &p)
        }
        if let Some(draft) = replay {
            if self.queue.len() + self.jobs.iter().filter(|j| j.busy()).count() >= 8 {
                self.message = "最多同时运行八个模型".into();
            } else if let Err(e) = self.enqueue(vec![draft]) {
                self.message = e;
            }
        }
    }
    pub(in super::super) fn creator_window(&mut self,app:&mut PhotocraftApp,ctx:&egui::Context){
        let id=egui::ViewportId::from_hash_of("station-creator");
        let initial=vec2(1200.,760.).min((ctx.content_rect().size()-vec2(24.,48.)).max(vec2(650.,460.)));
        let dir = config();
        let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(ctx.content_rect().size());
        let initial = self.creator_size.initial(&dir, initial, screen);
        let builder=egui::ViewportBuilder::default().with_title(crate::i18n::station("AI 创作台")).with_inner_size(initial).with_resizable(true);
        let builder = builder.with_window_level(super::super::tool_level(ctx));
        let position = &app.delivery.creator_position;
        let builder = if position.initial.is_none() && let Some(pos) = position.moved {
            builder.with_position(pos)
        } else if position.moved.is_some() {
            builder
        } else {
            at_tool(ctx,"studioCreate",builder,initial)
        };
        let mut embedded=false;
        let shown=ctx.try_show_viewport_immediate(id,builder,|ui,class|{
            if class==egui::ViewportClass::EmbeddedWindow{embedded=true;return;}
            app.delivery.creator_position.observe(ui);
            let size = ui.input(|i| {
                let v = i.viewport();
                if v.minimized == Some(true) || v.fullscreen == Some(true) { None }
                else { v.inner_rect.map(|rect| rect.size()) }
            });
            self.creator_size.observe(&dir, size, !app.delivery.creator_open);
            if self.creator_size.dirty.is_some() {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(420));
            }
            if !app.delivery.creator_open {
                self.hide_secret();
                app.delivery.creator_position.initial = None;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            if self.zoom.is_some() && (crate::window_keys::take_escape(ui.ctx())||ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Space))) {
                self.zoom=None;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            } else if close_requested(ui) {
                self.hide_secret();
                self.creator_size.observe(&dir, None, true);
                app.delivery.creator_open = false;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            egui::CentralPanel::default().show(ui,|ui|self.panel(app,ui,"studioCreate"));
        });
        if embedded || shown.is_none(){
            let mut open=true;
            let window = egui::Window::new(crate::i18n::station("AI 创作台")).open(&mut open).default_size(initial).show(ctx,|ui|{
                let size = ui.available_size();
                self.panel(app,ui,"studioCreate");
                size
            });
            app.delivery.creator_open &= open && !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            self.creator_size.observe(&dir, window.and_then(|w|w.inner), !app.delivery.creator_open);
        }
    }
    fn create(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, h: f32) {
        let top = ui.cursor().top();
        if self.gallery.is_empty() && !self.gallery_loaded {
            self.gallery(ui.ctx());
        }
        ui.horizontal_wrapped(|ui| {
            app.delivery.workspace.creator_icon(ui);
            let title = crate::i18n::station("AI 创作台");
            let label = ui.heading(egui::RichText::new(title).strong());
            // CJK fallback fonts may only have regular weight.
            ui.painter().text(label.rect.left_center() + vec2(0.55, 0.), egui::Align2::LEFT_CENTER,
                title, egui::TextStyle::Heading.resolve(ui.style()), ui.visuals().strong_text_color());
            if ui.selectable_label(!self.studio_history && !app.delivery.accounts_open, crate::i18n::station("开始创作")).clicked() {
                self.studio_history = false;
                self.hide_secret();
                app.delivery.accounts_open = false;
            }
            if ui.selectable_label(app.delivery.accounts_open, crate::i18n::station("API 配置")).clicked() {
                self.studio_history = false;
                app.delivery.accounts_open = true;
            }
            if ui.selectable_label(self.studio_history, crate::i18n::station("任务")).clicked() {
                self.hide_secret();
                app.delivery.accounts_open = false;
                self.studio_history = true;
            }
        });
        ui.separator();
        if self.studio_history {
            self.history(app,ui,false,true);
            return;
        }
        if app.delivery.accounts_open{
            ui.add_space(10.);
            self.accounts(ui, app.services.open_url.as_ref());
            return;
        }
        let height = (h - (ui.cursor().top() - top) - ui.spacing().item_spacing.y).max(96.);
        if ui.available_width() < 570. {
            self.composer(app, ui, height);
            ui.separator();
            self.results(app, ui, 500.);
        } else {
            let w = (ui.available_width() * 0.335).clamp(260., 460.);

            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(w, height), Layout::top_down(Align::Min), |ui| {
                    self.composer(app, ui, height);
                });
                ui.separator();
                ui.allocate_ui_with_layout(vec2((ui.available_width() - 5.).max(146.), height), Layout::top_down(Align::Min), |ui| {
                    self.results(app, ui, height)
                });
            });
        }
    }
    fn composer(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, height: f32) {
        creator_form(ui, height, |ui| self.composer_fields(app, ui));
        let count=self.selected().iter().map(|&i|self.studio_models[i].len()).sum::<usize>()*usize::from(self.studio_quantity.clamp(1,4));
        let text=if crate::i18n::current().code().starts_with("zh"){format!("提交生成（{count} 张）")}else{format!("{} ({count})",crate::i18n::station("生成"))};
        if ui.add_sized([ui.available_width(), GENERATE_HEIGHT], chrome::primary(&text, crate::theme::Tokens::get(ui.ctx()).dark)).clicked()
            && let Err(e) = self.submit(app, self.selected(), true)
        {
            self.message = e;
        }
    }
    fn composer_fields(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        if self.provider_picker(ui) { self.persist(); }
        #[cfg(target_os = "macos")]
        let mut requested_paste = None;
        #[cfg(not(target_os = "macos"))]
        let requested_paste = None;
        ui.horizontal(|ui| {
            ui.strong(crate::i18n::station("提示词"));
            if ui.add_enabled(!self.studio_prompt.is_empty(), Button::new(crate::i18n::station("清空"))).clicked() {
                self.studio_prompt.clear();
            }
            #[cfg(target_os = "macos")]
            if ui.button(crate::i18n::station("粘贴")).clicked() {
                if let Some(value) = prompt_clipboard() {
                    requested_paste = Some(value);
                } else { self.message = "剪贴板中没有文字".into(); }
            }
            let zh = crate::i18n::current().code().starts_with("zh");
            ui.menu_button(if zh { "提示词库" } else { "Prompt library" }, |ui| {
                for &(cn,en,items) in super::prompt::LIBRARY {
                    ui.menu_button(if zh {cn} else {en}, |ui| {
                        for &(name,label,phrase,english) in items {
                            let value = if zh { phrase } else { english };
                            if ui.button(if zh {name} else {label}).on_hover_text(value).clicked() {
                                if !self.studio_prompt.is_empty() { self.studio_prompt.push(' '); }
                                self.studio_prompt.push_str(value);
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
        prompt_field_with_paste(ui, &self.seats, &mut self.studio_prompt, 4, crate::i18n::station("描述主体、场景、光线与画面比例…"), requested_paste);
        self.creator_references(app, ui);
        if app.session.active().is_none(){self.studio_ref=false;}
        ui.add_enabled(app.session.active().is_some(),egui::Checkbox::new(&mut self.studio_ref, crate::i18n::station("使用当前画面或选区作为输入")));
        let mut n = self.studio_quantity.saturating_sub(1);
        let was = n;
        ui.horizontal_wrapped(|ui|{
            ui.strong(crate::i18n::station("每个模型生成数量"));
            for i in 0..4{
                if ui.add_sized([32.,23.],Button::new((i+1).to_string()).selected(n==i)).clicked(){ n=i; }
            }
        });
        if was != n {
            self.studio_quantity = n + 1;
            self.persist();
        }
        ui.weak(crate::i18n::station("生成将按服务商标准计费"));
    }
    fn candidates(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, h: f32) {
        let top=ui.cursor().top();
        let key=ui.scope_id().with("creator-grid");
        let mut grid=ui.data(|d|d.get_temp::<bool>(key).unwrap_or(false));
        if std::mem::take(&mut self.reveal_result) { grid=false; }
        ui.horizontal_wrapped(|ui| {
            ui.strong(crate::i18n::station("候选图库"));
            if ui.button(crate::i18n::station("刷新")).clicked() {self.gallery(ui.ctx())}
            if ui.button(crate::i18n::station("文件夹")).clicked() {
                let p = config().join("StudioCandidates");
                if std::fs::create_dir_all(&p).is_ok() {open(&p)}
            }
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                ui.selectable_value(&mut grid,false,crate::i18n::station("大图"));
                ui.selectable_value(&mut grid,true,crate::i18n::station("网格"));
            });
        });
        self.manage(app,ui);
        let remaining=h-(ui.cursor().top()-top);
        if let Some((p, t)) = self.picked.and_then(|i| self.gallery.get(i)).cloned() {
            let mut remove_thumbnail = None;
            let height=(remaining-118.).max(68.);
            if grid{
                egui::ScrollArea::vertical().id_salt("creator-grid-scroll").min_scrolled_height(1.).max_height(height).auto_shrink([false,false]).show(ui,|ui|{
                    let width=ui.available_width();
                    let n=(width/124.).floor().max(2.);
                    ui.horizontal_wrapped(|ui|self.thumbnails(ui,vec2((width+ui.spacing().item_spacing.x)/n-ui.spacing().item_spacing.x-1.,92.),&mut grid, &mut remove_thumbnail));
                });
            }else{
                let strip=(height*0.2).clamp(38.,83.);
                let size=vec2(ui.available_width().max(40.),(height-strip-10.).max(34.));
                let (r,response)=ui.allocate_exact_size(size,Sense::click());
                let t=self.gallery_texture(ui.ctx(),&p,size).unwrap_or(t);
                let picture=Rect::from_center_size(r.center(),fit(&t,size));
                ui.painter().rect_filled(picture,5.,ui.visuals().extreme_bg_color);
                paint(ui,&t,picture);
                if self.gallery.len()>1{
                    let delta=navigation(ui,r,false);
                    if delta!=0{
                        self.picked=Some((self.picked.unwrap_or_default() as isize+delta).rem_euclid(self.gallery.len() as isize) as usize);
                    }
                }
                let mut remove_current = false;
                response.context_menu(|ui| {
                    if ui.button(crate::i18n::station("导出 PNG")).clicked() {
                        ui.close();
                        output::export_png(&p, &self.jobs, &mut self.save_notice);
                    }
                    if ui.button(crate::i18n::station("打开为文档")).clicked() {
                        ui.close();
                        self.message = app.open_path(&p.to_string_lossy()).err().unwrap_or_default();
                    }
                    ui.separator();
                    if ui.button(crate::i18n::station("移除当前图"))
                        .on_hover_text(crate::i18n::station("只移除当前候选图，保留文件和任务记录")).clicked() {
                        ui.close();
                        remove_current = true;
                    }
                });
                if remove_current {
                    self.remove_candidate(&p);
                    return;
                }
                if response.on_hover_text(crate::i18n::station("查看大图")).clicked(){self.enlarge(ui.ctx(),&p);}
                let width=(ui.available_width()-3.*ui.spacing().item_spacing.x)/4.;
                egui::ScrollArea::horizontal().id_salt("creator-strip").max_height(strip).show(ui,|ui|{
                    ui.horizontal(|ui|self.thumbnails(ui,vec2((width*2.).max(110.),strip),&mut grid, &mut remove_thumbnail));
                });
            }
            if let Some(path) = remove_thumbnail {
                self.remove_candidate(&path);
                ui.ctx().request_repaint();
                return;
            }
            ui.data_mut(|d|d.insert_temp(key,grid));
            let identity=self.candidate_identity(ui.ctx(),&p);
            ui.horizontal(|ui|{
                ui.strong(format!("{} / {}",self.gallery.iter().position(|(path,_)|path==&p).unwrap_or_default()+1,self.gallery.len()));
                if let Some((icon,name))=identity{
                    ui.add(egui::Image::new((icon.id(),vec2(21.,21.))).corner_radius(11.));
                    ui.add(egui::Label::new(name).truncate());
                }else{ui.add(egui::Label::new(p.file_name().unwrap_or_default().to_string_lossy()).truncate());}
            });
            let mut preview = false;
            let mut remove = false;
            let mut clear = false;
            output::actions(ui, &p, &self.jobs, &mut self.file_info, &mut self.save_notice, true, |ui| {
                if ui.button(crate::i18n::station("打开为文档")).clicked() {
                    self.message = app.open_path(&p.to_string_lossy()).err().unwrap_or_default();
                }
                if ui.add_enabled(app.session.active().is_some(), Button::new(crate::i18n::station("置入当前文档"))).clicked() {
                    self.message = app.run("file.placeEmbedded", json!({"path":p})).err().unwrap_or_default();
                }
                preview = ui.button(crate::i18n::station("预览")).clicked();
                remove = ui.button(crate::i18n::station("移除当前图"))
                    .on_hover_text(crate::i18n::station("只移除当前候选图，保留文件和任务记录")).clicked();
                clear = ui.button(crate::i18n::station("清空"))
                    .on_hover_text(crate::i18n::station("清空候选图，保留文件和任务记录")).clicked();
            });
            if clear {
                self.clear_gallery();
                if self.zoom.as_ref().is_some_and(|p| p.path.is_some()) { self.zoom = None; }
                return;
            }
            if remove {
                self.remove_candidate(&p);
                return;
            }
            if preview { self.enlarge(ui.ctx(), &p); }
        } else {
            ui.data_mut(|d|d.insert_temp(key,grid));
            ui.allocate_ui_with_layout(vec2(ui.available_width(),(remaining-8.).max(60.)),Layout::centered_and_justified(egui::Direction::TopDown),|ui| {ui.weak(crate::i18n::station("生成的图片会显示在这里"));});
        }
    }

    pub(in super::super) fn dealer_window(&mut self, app:&mut PhotocraftApp, ctx:&egui::Context) {
        self.load();
        let id = egui::ViewportId::from_hash_of("station-dealer");
        let opening = app.delivery.dealer_size.is_none();
        if opening {
            self.intro = Some(DealerIntro {
                demo: !self.demo_seen,
                elapsed: 0.,
                last_frame: std::time::Instant::now(),
            });
            self.demo_seen = true;
            self.flip();
        }
        let count = self.slots.min(self.seats.iter().filter(|s| s.dealer_image()).count()).max(1);
        let cols = dealer_columns(count);
        let monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or_else(|| ctx.content_rect().size());
        // Resize only on seat changes, never in response to scroll measurements.
        // Budget the natural grid height plus the header, a compact composer and actions.
        let height = match count {
            1 => 610.,
            2 => 605.,
            3 => 580.,
            4 => 542., // 1120 × 570 including the Mac title bar, with a ~140 pt composer.
            5 | 6 => 852.,
            _ => 796.,
        };
        let width = [0., 730., 790., 935., 1120.][cols];
        let size = vec2(width, height).min(vec2(monitor.x * 0.96, (monitor.y - 90.).max(280.)));
        let resize = app.delivery.dealer_size.replace(size).is_some_and(|old| old != size);
        let builder = egui::ViewportBuilder::default()
            .with_title(crate::i18n::station("AI发牌手"))
            .with_resizable(true)
            .with_min_inner_size(size.min(vec2(640., 420.)))
            .with_inner_size(size);
        let builder = builder.with_window_level(super::super::tool_level(ctx));
        let position = &app.delivery.dealer_position;
        let builder = if position.initial.is_none() && let Some(pos) = position.moved {
            builder.with_position(pos)
        } else if position.moved.is_some() {
            builder
        } else {
            at_tool(ctx,"studioDeal",builder,size)
        };
        let selection = app.session.active().map(|st| (st.doc.id.0, st.doc.selection.as_ref().map(|mask| mask.generation())));
        let drawing = ctx.input(|i| i.pointer.any_down()) || crate::canvas::tools::in_gesture(app);
        if !drawing {self.remember_selection(app);}
        let focus = app.delivery.dealer_selection.update(selection, drawing) && !app.dialog_open();

        let mut embedded=false;
        let shown=ctx.try_show_viewport_immediate(id,builder,|ui,class| {
            if class==egui::ViewportClass::EmbeddedWindow { embedded=true; return; }
            app.delivery.dealer_position.observe(ui);
            if !app.delivery.dealer_open {
                self.hide_secret();
                app.delivery.dealer_position.initial = None;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            if resize {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
            if (self.large || self.zoom.is_some()) && (crate::window_keys::take_escape(ui.ctx())||ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Space))) {
                self.large = false;
                self.zoom = None;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            } else if close_requested(ui) {
                self.hide_secret();
                app.delivery.dealer_open = false;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            if focus && !ui.input(|i| i.focused || i.pointer.any_down()) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            egui::CentralPanel::default().show(ui, |ui| {
                if self.dealer_accounts {
                    self.dealer_settings(app, ui);
                    return;
                }
                let height = (ui.available_height()-if ui.available_width()<440. {74.} else {40.}).max(1.);
                egui::ScrollArea::vertical().max_height(height).auto_shrink([false, false]).show(ui,|ui|{
                    ui.spacing_mut().item_spacing=vec2(5.,5.);
                    ui.spacing_mut().interact_size.y=23.;
                    self.sync(app);
                    self.dealer(app,ui, height);
                    if !self.message.is_empty() { ui.label(&self.message); }
                });
                if !self.dealer_accounts {self.dealer_footer(app,ui);}
            });
        });
        if embedded || shown.is_none() {
            let mut open=true;
            let result = egui::Window::new(crate::i18n::station("AI发牌手")).open(&mut open).default_size(size).vscroll(true)
                .show(ctx,|ui| if self.dealer_accounts { self.dealer_settings(app, ui) } else { self.dealer(app,ui,size.y) });
            if focus && let Some(win) = result { ctx.move_to_top(win.response.layer_id); }
            app.delivery.dealer_open &= open && !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
    }
    fn dealer_settings(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("‹ 返回发牌手").clicked() {
                self.hide_secret();
                self.dealer_accounts = false;
                ui.ctx().request_repaint();
            }
            ui.heading(crate::i18n::station("API 配置"));
        });
        ui.separator();
        self.panel(app, ui, "studioAccounts");
    }
    fn dealer(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, height: f32) {
        // A cold viewport may take longer to present than the entire flip.
        // Advance once per rendered deck and never skip over a face on a slow frame.
        if let Some(intro) = self.intro.as_mut() {
            let now = std::time::Instant::now();
            intro.elapsed += (now - intro.last_frame).as_secs_f32().min(1. / 30.);
            intro.last_frame = now;
            if intro.elapsed >= (if intro.demo { 1.32 } else { 0.36 }) {
                self.intro = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        let dealer_top = ui.next_widget_position().y;
        let full = ui.available_width();
        let mut changed = false;
        ui.horizontal(|ui| {
            app.delivery.workspace.dealer_icon(ui);
            // Strong text in this theme only changes color. Thicken the title locally.
            let color = ui.visuals().strong_text_color();
            let title = ui.painter().layout_no_wrap(crate::i18n::station("AI发牌手").to_owned(), egui::FontId::proportional(18.), color);
            let (rect, _) = ui.allocate_exact_size(title.size()+vec2(1.,0.), Sense::hover());
            for offset in [0., 0.75] {
                ui.painter().galley(rect.min+vec2(offset,0.), title.clone(), color);
            }
            // Lay out from the trailing edge, reserving the controls before the hint.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true), |ui| {
                if ui.button(crate::i18n::station("任务")).clicked() {
                    jump(app, "studioTasks")
                }
                if ui.button(crate::i18n::station("API 配置")).clicked() {
                    self.dealer_accounts = true;
                    ui.ctx().request_repaint()
                }
                self.output_options(ui);
                if ![4, 6, 8].contains(&self.slots) {
                    ui.weak(format!("{} {}", self.slots, crate::i18n::station("席")));
                }
                for slots in [8, 6, 4] {
                    if ui.selectable_value(&mut self.slots, slots, format!("{slots} {}",crate::i18n::station("席"))).changed() {
                        changed = true;
                        for &i in &self.order[slots..] {
                            if self.seats[i].image {
                                self.seats[i].enabled = false;
                            }
                        }
                    }
                }
                if ui.available_rect_before_wrap().width() > 24. {
                    ui.allocate_ui_with_layout(vec2(ui.available_rect_before_wrap().width().max(0.), 22.), Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(workspace::hint("studioDeal")).weak()).truncate()).on_hover_text(workspace::hint("studioDeal"));
                    });
                }
            });
        });
        if changed {
            self.persist()
        }


        let left = full > 610.;
        let side = if left { 207. } else { 0. };
        let w = (full - side - 13.).max(141.);
        let mut action = None;
        let visible: Vec<_> = self.order.iter().enumerate().filter(|(_,i)| self.seats[**i].dealer_image()).take(self.slots).map(|(n,_)| n).collect();
        let standard = dealer_columns(visible.len());
        // Keep the controls usable on small displays. Extra rows scroll with the window.
        let cols = standard.min(((w - 8.) / 184.).floor().max(1.) as usize);
        let rows = visible.len().div_ceil(cols).max(1);
        let gap = (w / cols as f32 * 0.045).clamp(8., 14.);
        let gaps_x = gap * (cols - 1) as f32;
        let gaps_y = gap * (rows - 1) as f32;
        let max_tile = ((height - 180. - gaps_y - 8.) / rows as f32 / 1.4).clamp(174., 288.);
        let tile = ((w - gaps_x - 8.) / cols as f32).min(max_tile);
        let th = tile * 1.4;
        let grid = th * rows as f32 + gaps_y;
        let high = grid + 8.;
        if !left {
            self.range(app, ui,false);
        }
        ui.horizontal_top(|ui| {
            let row_height = if left {
                ui.allocate_ui_with_layout(vec2(side, high), Layout::top_down(Align::Min), |ui| {
                    self.range(app,ui,false);
                }).response.rect.height().max(high)
            } else { high };
            ui.allocate_ui_with_layout(vec2(w, row_height), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = gap;
                ui.add_space(((row_height - grid) * 0.5).max(0.));
                for r in 0..rows {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        ui.add_space(((w - tile * cols as f32 - gaps_x) * 0.5).max(0.));
                        for j in 0..cols {
                            let n = r * cols + j;
                            if let Some(&n) = visible.get(n) {
                                let id = self.order[n];
                                if let Some(edit) = ui.push_id(id, |ui| self.card(app, ui, n, vec2(tile, th), visible.len())).inner {
                                    action = Some(edit);
                                }
                            }
                        }
                    });
                }
            });
        });
        if let Some(edit) = action {
            match edit {
                CardAction::Move(from, to) => move_card(&mut self.order, from, to),
                CardAction::Remove(n) => {
                    self.seats[self.order[n]].enabled = false;
                    move_card(&mut self.order, n, visible[visible.len()-1]);
                    self.slots = visible.len()-1;
                }
            }
            self.persist();
            ui.ctx().request_repaint();
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        // Reserve just the action row and status. The outer scroll area handles short windows.
        let status = if self.message.is_empty() { 0. } else { 24. };
        let remaining = height - (ui.next_widget_position().y - dealer_top) - 10. - status;
        // Only a manual resize should grow the composer beyond its normal five-line budget.
        let extra = app.delivery.dealer_size.map_or(0., |size| (height + 40. - size.y).max(0.));
        let composer_height = |space: f32| space.clamp(92., 140. + extra);
        if full >= 640. {
            let field_height = composer_height(remaining);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(263., field_height), Layout::top_down(Align::Min), |ui| {
                    egui::Frame::group(ui.style()).inner_margin(6.).show(ui, |ui| {
                        ui.set_width(249.);
                        ui.set_height(field_height - 14.);
                        egui::ScrollArea::vertical().id_salt("dealer-references").auto_shrink([false,false])
                            .show(ui, |ui| self.reference_contents(app, ui, false));
                    });
                });
                prompt_sized(ui, &self.seats, &mut self.prompt, 5, crate::i18n::station("输入提示词，有选区时留空即移除选区内容。"), None, Some(field_height));
            });
        } else {
            self.references(app, ui);
            let available = height - (ui.next_widget_position().y - dealer_top) - 56. - status;
            prompt_sized(ui, &self.seats, &mut self.prompt, 5, crate::i18n::station("提示词"), None, Some(composer_height(available)));
        }
    }
    fn dealer_footer(&mut self,app:&mut PhotocraftApp,ui:&mut Ui){
        let full=ui.available_width();
        let visible:Vec<_>=self.order.iter().enumerate().filter(|(_,i)|self.seats[**i].dealer_image()).take(self.slots).map(|(n,_)|n).collect();
        ui.horizontal_wrapped(|ui| {
            if full > 640. {
                ui.add_space((full * 0.5 - 125.).max(0.));
            }
            if self.mode == 5 {
                self.mode = 1;
            }
            egui::ComboBox::from_id_salt("mode").selected_text(crate::i18n::station(MODES[self.mode])).show_ui(ui, |ui| {
                for (i, &label) in MODES.iter().take(5).enumerate() {
                    ui.selectable_value(&mut self.mode, i,crate::i18n::station(label));
                }
            });
            if ui.button(crate::i18n::station("关闭")).clicked() {
                workspace::toggle(app, "studioDeal");
            }
            if self.jobs.iter().any(|t| t.draft.studio_batch.is_none() && t.busy()) && ui.button(crate::i18n::station("全部停止")).clicked() {
                for t in &mut self.jobs {
                    if t.draft.studio_batch.is_none() && t.busy() {
                        t.cancel();
                    }
                }
            }
            if ui.add(chrome::primary(crate::i18n::station("发牌"), crate::theme::Tokens::get(ui.ctx()).dark)).clicked() {
                let list = visible.iter().map(|&n| self.order[n]).filter(|&i| self.seats[i].enabled).collect();
                if let Err(e) = self.submit(app, list, false) {
                    self.message = e;
                }
            }
        });
    }
    fn card(&mut self, app: &mut PhotocraftApp, ui: &mut Ui, n: usize, size: egui::Vec2, count: usize) -> Option<CardAction> {
        let mut action = None;
        let i = self.order[n];
        let role = self.seats[i].role;
        let (brand, frame, avatar) = roles::front(role);
        let name = self.seats[i].title(i);
        let face = egui::Id::unique(("station-card-face", i));
        let (slot, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        if resp.dragged_by(egui::PointerButton::Primary)
            && ui.input(|input| input.pointer.press_start_time().is_some_and(|start|input.time-start>=0.35)) {
            egui::DragAndDrop::set_payload(ui.ctx(),DealerDrag(n));
        }
        let now = ui.input(|i| i.time);
        if resp.is_pointer_button_down_on() || resp.secondary_clicked() {
            self.intro = None;
        }
        // Only animate the face. The demo must not change which models will run.
        let selected = self.seats[i].enabled;
        let normal = ui.ctx().animate_bool_with_time(face.with("flip"), selected, 0.32);
        let phase = match &self.intro {
            Some(intro) if selected => (intro.elapsed / 0.36).min(1.),
            Some(intro) if intro.demo => (intro.elapsed.min(1.32 - intro.elapsed) / 0.36).clamp(0., 1.),
            _ => normal,
        };
        let front = phase >= 0.5;
        let mut shift=vec2(0.,0.);
        let mut glow=0.;
        if let Some(task)=self.jobs.iter().find(|t|t.draft.studio_batch.is_none() && t.draft.index==i){
            let key=resp.id.with(("result",task.id));
            if task.busy(){ui.ctx().data_mut(|d|d.insert_temp(key,now));}
            else if !task.result.starts_with("已停止") && let Some(end)=ui.ctx().data(|d|d.get_temp::<f64>(key)){
                let progress=((now-end)/0.65).clamp(0.,1.) as f32;
                if progress<1.{
                    ui.ctx().request_repaint();
                    let wave=(progress*std::f32::consts::PI).sin();
                    if task.success {glow=wave;}else{shift=vec2((progress*30.).sin()*4.*wave,10.*wave);}
                }
            }
        }
        let width = (phase * std::f32::consts::PI).cos().abs();
        let r = Rect::from_center_size(slot.center() + shift, vec2((size.x * width).max(1.), size.y));
        let radius = (size.x * 0.08).round() as u8;
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("翻牌 · {name}")));
        let dark = crate::theme::Tokens::get(ui.ctx()).dark;
        let (night, paper, jewel, enamel) = ornament::face_colors(brand);
        let rgb = |c: u32| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
        let accent = rgb(if dark { jewel } else { enamel });
        let tint = |v: u8| Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), v);
        let bg = rgb(if dark { night } else { paper });
        let body = r.shrink2(r.size() * 0.065);
        if front {
            ui.painter().rect_filled(body, radius, bg);
            if let Some(t) = self.face_texture(ui.ctx(), 200 + role, frame) {
                ornament::draw(ui, brand, &t, slot, body, width);
            }
        }
        let mut changed = false;
        let mut retry = None;
        let mut path = None;
        if !front {
            let mode=self.seats[i].cover_mode.as_deref().unwrap_or(if role==Seat::preset(i).role {"auto"}else{"character"});
            let custom=mode=="custom";
            let icon=mode=="icon" || (mode=="auto" && !self.configured(i));
            let uploaded=custom.then(||self.cover_textures.entry(i).or_insert_with(|| {
                let path=config().join(format!("dealer-cover-{i}.png"));
                let img=image::open(path).ok()?.to_rgba8();
                Some(pixels::texture(ui.ctx(),"dealer-cover",&img))
            }).clone()).flatten();
            if let Some(tex)=uploaded {
                paint(ui,&tex,body);
            } else if icon || custom {
                ui.painter().rect_filled(body,radius,bg);
                let tex=self.account_avatar(ui.ctx(),self.avatar_index(i));
                let side=size.x*0.38;
                paint(ui,&tex,Rect::from_center_size(body.center(),vec2(side*width,side)));
                if width>0.85 {
                    ui.painter().with_clip_rect(body.intersect(ui.clip_rect())).text(body.center()+vec2(0.,size.y*0.26),egui::Align2::CENTER_CENTER,&name,egui::FontId::proportional((size.x*0.09).clamp(10.,16.)),ui.visuals().text_color());
                }
            } else if let Some(t) = self.picture(ui.ctx(), role) {
                paint(ui, &t, body);
            }
            if resp.clicked() {
                if self.seats[i].image {
                    self.seats[i].enabled = true;
                    changed = true;
                } else {
                    self.switch_account(i);
                    self.dealer_accounts = true;
                ui.ctx().request_repaint()
                }
            }
        } else if r.width() > 10. {
            // Keep widget layout stable while the visible area expands.
            let inset = if brand == "qwen" { 0.145 } else { 0.108 };
            let inner = slot.translate(shift).shrink2(vec2(size.x * inset, size.y * 0.11));
            let mut content = ui.new_child(egui::UiBuilder::new().id_salt(("card", i)).max_rect(inner).layout(Layout::top_down(Align::Min)));
            content.set_clip_rect(ui.clip_rect().intersect(inner).intersect(body));
            content.multiply_opacity(width);
            let compact = size.y < 320.;
            content.spacing_mut().item_spacing = vec2(3., if compact { 2. } else { 4. });
            content.spacing_mut().button_padding.x = 3.;
            content.spacing_mut().combo_width = 48.;
            content.spacing_mut().text_edit_width = 48.;
            // Keep controls local to this card, including hover and pressed states.
            let ink = rgb(if dark { paper } else { night });
            let shade = |amount: f32| {
                let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount) as u8;
                Color32::from_rgb(mix(bg.r(), accent.r()), mix(bg.g(), accent.g()), mix(bg.b(), accent.b()))
            };
            let v = content.visuals_mut();
            v.override_text_color = Some(ink);
            v.extreme_bg_color = shade(0.10);
            v.text_edit_bg_color = Some(shade(0.10));
            v.selection.bg_fill = accent;
            v.selection.stroke = Stroke::new(1.5, bg);
            let w = &mut v.widgets;
            for (state, fill, line) in [
                (&mut w.inactive, 0.10, 0.36),
                (&mut w.hovered, 0.19, 0.78),
                (&mut w.active, 0.26, 1.0),
                (&mut w.open, 0.20, 0.85),
            ] {
                state.bg_fill = shade(fill);
                state.weak_bg_fill = state.bg_fill;
                state.bg_stroke = Stroke::new(1., shade(line));
                state.fg_stroke.color = ink;
            }
            let icon = self.face_texture(ui.ctx(), 300 + role, avatar);
            let diameter = (size.x * 0.145).clamp(20., 41.);
            let s = &mut self.seats[i];
            content.horizontal(|ui| {
                ui.set_height(diameter);
                let (bar, _) = ui.allocate_exact_size(vec2(3., 14.), Sense::hover());
                ui.painter().rect_filled(bar, 1., accent);
                ui.add_space(3.);
                let title_width = (ui.available_width() - diameter - 3.).max(8.);
                ui.allocate_ui_with_layout(vec2(title_width, diameter), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(title_width);
                    ui.add(egui::Label::new(RichText::new(&name).strong().color(ink)).truncate()).on_hover_text(&name);
                });
                if let Some(t) = icon {
                    ui.add(egui::Image::new((t.id(), vec2(diameter, diameter))).corner_radius((diameter / 2.).ceil() as u8));
                }
            });
            content.horizontal(|ui| {
                let (hit, check) = ui.allocate_exact_size(vec2(21., 22.), Sense::click());
                let mut check = check.on_hover_text(crate::i18n::station("勾选后参与发牌"));
                if check.clicked() {
                    s.enabled = !s.enabled;
                    check.mark_changed();
                    changed = true;
                }
                check.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), s.enabled, &name));
                let center = hit.center();
                let box_rect = Rect::from_center_size(center, vec2(15., 15.));
                let hot = check.hovered() || check.has_focus();
                if s.enabled {
                    ui.painter().rect_filled(box_rect, 3., if hot { shade(0.82) } else { accent });
                    ui.painter().add(egui::Shape::line(vec![center + vec2(-4.,0.), center + vec2(-1.,3.), center + vec2(4.,-3.)], Stroke::new(1.8, bg)));
                } else {
                    ui.painter().rect_filled(box_rect, 3., shade(0.08));
                    ui.painter().rect_stroke(box_rect, 3., Stroke::new(1.2, if hot { accent } else { shade(0.58) }), egui::StrokeKind::Inside);
                }
                changed |= model(ui, s, i);
            });
            if !compact {
                content.small(crate::i18n::station("生成数量"));
            }
            let mut val = s.quantity - 1;
            // The model field can expand a horizontal row beyond a narrow eight-seat card.
            // Lay out the quantity buttons against the original card bounds.
            let controls = Rect::from_min_size(content.next_widget_position(), vec2(inner.width(), 24.));
            content.scope_builder(egui::UiBuilder::new().max_rect(controls), |ui| {
                let cell = ((controls.width() - 9.) / 4.).max(12.);
                ui.horizontal(|ui| {
                    for n in 0..4 {
                        let label = RichText::new((n + 1).to_string()).color(if n == val { bg } else { ink });
                        let mut button = Button::new(label).selected(n == val);
                        if n == val {
                            button = button.fill(accent).stroke(Stroke::new(1., accent));
                        }
                        if ui.add_sized([cell, 24.], button).clicked() {
                            val = n;
                        }
                    }
                });
            });
            if val + 1 != s.quantity {
                s.quantity = val + 1;
                changed = true;
            }
            if let Some(t) = self.jobs.iter_mut().find(|t| t.draft.studio_batch.is_none() && t.draft.index == i) {
                content.add(egui::Label::new(RichText::new(if t.images.is_empty(){t.summary()}else{format!("{} · {:.1} 秒",t.cost.as_deref().unwrap_or("按服务商计费"),t.seconds)}).small()).truncate()).on_hover_text(format!("{} · {}", t.submitted, t.summary()));
                content.add(egui::Label::new(&t.result).truncate()).on_hover_text(&t.result);
                if t.busy() {
                    content.horizontal(|ui| {
                        ui.spinner();
                        if ui.button(crate::i18n::station("取消任务")).clicked() {
                            t.cancel()
                        }
                    });
                } else {
                    let area = content.available_rect_before_wrap();
                    let retry_rect = egui::Rect::from_center_size(
                        area.center_bottom()-vec2(0.,16.),vec2(area.width().min(104.),25.));
                    if let Some(tex) = &t.thumbnail {
                        let mut preview=area.shrink(4.);
                        preview.max.y=retry_rect.top()-5.;
                        if preview.is_positive() && content.put(preview, Button::image((tex.id(),fit(tex,preview.size())))).on_hover_text(crate::i18n::station("查看大图")).clicked(){
                            path=t.images.first().cloned();
                        }
                    }
                    if t.payment_uncertain() { content.put(retry_rect, egui::Label::new("请核对用量")).on_hover_text(&t.result); } else if content.put(retry_rect,Button::new(crate::i18n::station("再次提交"))).clicked(){retry=Some(i);}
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
                        if self.prompt.is_empty() { crate::i18n::station("等待提示词") } else { "就绪" },
                        egui::TextStyle::Body.resolve(content.style()),
                        ink,
                    );
                }
            }
        }
        if front && resp.clicked() {
            self.seats[i].enabled = !self.seats[i].enabled;
            changed = true;
        }
        if front && glow > 0. {
            ui.painter().rect_filled(body, radius, accent.gamma_multiply(0.12 * glow));
        }
        if let Some(drag) = resp.dnd_hover_payload::<DealerDrag>() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if drag.0 != n {
                ui.painter().rect_stroke(slot, 8., Stroke::new(2., ui.visuals().hyperlink_color), egui::StrokeKind::Inside);
                if resp.dnd_release_payload::<DealerDrag>().is_some() {
                    action = Some(CardAction::Move(drag.0, n));
                }
            }
        }
        if i == 3 && resp.secondary_clicked() {
            self.rename_card = None;
        }
        egui::Popup::context_menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.menu_button(crate::i18n::station("替换模型"), |ui| {
                for j in 0..self.seats.len() {
                    if self.seats[j].dealer_image() && j != i && ui.button(self.seats[j].title(j)).clicked() {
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
            ui.menu_button(crate::i18n::station("替换卡面"), |ui| {
                let zh=crate::i18n::current().code().starts_with("zh");
                for (mode,label) in [("auto",if zh{"跟随 API 配置"}else{"Follow API setup"}),("icon",if zh{"厂商图标"}else{"Provider icon"})] {
                    if ui.button(label).clicked(){
                        self.seats[i].cover_mode=Some(mode.into());
                        self.seats[i].role=Seat::preset(i).role;
                        changed=true;
                        ui.close();
                    }
                }
                if ui.button(if zh{"上传图片…"}else{"Choose image…"}).clicked(){
                    ui.close();
                    if let Some(file)=rfd::FileDialog::new().add_filter("Image",&["png","jpg","jpeg","webp"]).pick_file(){
                        let result=(||->Option<()>{
                            if file.metadata().ok()?.len()>12*1024*1024{return None}
                            let reader=image::ImageReader::open(&file).ok()?.with_guessed_format().ok()?;
                            let (w,h)=reader.into_dimensions().ok()?;
                            if w==0 || h==0 || w>4096 || h>4096 || w*h>12000000{return None}
                            let img=image::open(file).ok()?.resize_to_fill(500,700,image::imageops::FilterType::Lanczos3);
                            std::fs::create_dir_all(config()).ok()?;
                            img.save(config().join(format!("dealer-cover-{i}.png"))).ok()
                        })();
                        if result.is_some(){
                            self.cover_textures.remove(&i);
                            self.seats[i].cover_mode=Some("custom".into());
                            changed=true;
                        }else{self.message=if zh{"无法读取或保存卡面图片"}else{"Could not load or save the cover"}.into();}
                    }
                }
                for j in roles::card_face_order() {
                    let Some(label) = roles::image_label(j) else { continue };
                    let item = ui.selectable_value(&mut self.seats[i].role, j, label);
                    if item.on_hover_ui(|ui| {
                        if let Some(tex) = self.picture(ui.ctx(), j) {
                            ui.image((tex.id(), egui::vec2(120., 168.)));
                        }
                    }).clicked() {
                        self.seats[i].cover_mode=Some("character".into());
                        changed = true;
                        ui.close();
                    }
                }
            });
            if i == 3 {
                let zh = crate::i18n::current().code().starts_with("zh");
                if let Some(text) = self.rename_card.as_mut() {
                    let edit = ui.add(egui::TextEdit::singleline(text).vertical_align(egui::Align::Center).char_limit(32).desired_width(166.));
                    if edit.gained_focus() { ui.ctx().request_repaint(); }
                    let enter = edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if ui.button(if zh { "保存名称" } else { "Save name" }).clicked() || enter {
                        self.seats[i].card_alias = text.trim().to_owned();
                        self.rename_card = None;
                        changed = true;
                        ui.close();
                    } else if ui.button(if zh { crate::i18n::station("取消") } else { "Cancel" }).clicked() {
                        self.rename_card = None;
                        ui.close();
                    }
                } else if ui.button(if zh { "重命名" } else { "Rename" }).clicked() {
                    self.rename_card = Some(self.seats[i].title(i));
                    ui.ctx().request_repaint();
                }
                ui.separator();
            }
            if ui.button(crate::i18n::station("配置账户")).clicked() {
                self.switch_account(i);
                self.dealer_accounts = true;
                ui.ctx().request_repaint();
                ui.close();
            }
            if ui.button(crate::i18n::station("翻回卡背")).clicked() {
                self.seats[i].enabled = false;
                changed = true;
                ui.close();
            }
            ui.separator();
            if ui.add_enabled(count > 1, Button::new(crate::i18n::station("删除模型"))).clicked() {
                action = Some(CardAction::Remove(n));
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
        action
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
    pub(in super::super) fn preview_windows(&mut self, app: &mut PhotocraftApp, ctx: &egui::Context) {
        if !self.billing_review.is_empty()
            && let Some(send) = billing_review(ctx, self.billing_review.len(), crate::i18n::current().code().starts_with("zh"))
        {
            let drafts = std::mem::take(&mut self.billing_review);
            if send {
                self.queue.extend(drafts);
                ctx.request_repaint();
            }
        }
        let size = ctx.content_rect().size() * 0.78;
        if self.large {
            if let Some(st) = app.session.active()
                && let Ok(area) = Area::from_doc(&st.doc, self.range)
            {
                self.preview.ensure(ctx, st.doc.clone(), st.revision, area);
                let mut keep = true;
                preview_surface(ctx, crate::i18n::station("选区预览"), size, &mut keep, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::i18n::station("实线   原选区"));
                        ui.label(crate::i18n::station("点线   扩展外框"));
                        ui.label(crate::i18n::station("虚线   参考范围"));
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
        let position = self.zoom.as_ref().and_then(|p| p.path.as_ref())
            .and_then(|path| self.gallery.iter().position(|(p,_)| p == path));
        let source=self.zoom.as_ref().and_then(|p|p.path.clone());
        let identity=source.and_then(|p|self.candidate_identity(ctx,&p));
        let total = self.gallery.len();
        let mut step = 0;
        if let Some(p) = &mut self.zoom {
            let mut keep = true;
            let size = p.window_size(ctx);
            let generated = p.path.is_some();
            let title = crate::i18n::station(if generated { "生成预览" } else { "参考图" });
            let mut open_document = false;
            preview_surface(ctx, title, size, &mut keep, |ui| {
                open_document |= p.draw(ui, position, total, identity.as_ref(), &self.jobs, self.file_info.as_ref(), &mut self.save_notice, &mut step);
            });
            if open_document && let Some(path) = &p.path {
                // Decode the full result into an independent, unsaved document.
                let source = photocraft_engine::jobs::OpenSource::Path(path.to_string_lossy().into_owned());
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                match crate::jobs_ui::start_open(app, &name, None, source, None, None) {
                    Ok(()) => {
                        keep = false;
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                    Err(err) => self.save_notice = err,
                }
            }
            if !keep {
                self.zoom = None;
            } else if let Some(i) = position && step != 0 {
                let next = (i as isize + step).rem_euclid(total as isize) as usize;
                let path = self.gallery[next].0.clone();
                self.enlarge(ctx,&path);
                ctx.request_repaint();
            }
        }
    }
}

pub(super) fn preview_navigation(ui: &mut Ui, r: Rect) -> isize {navigation(ui,r,true)}
fn navigation(ui:&mut Ui,r:Rect,keyboard:bool)->isize {
    let mut step = ui.input_mut(|i| {
        if !keyboard || !i.focused { return 0; }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) { -1 }
        else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) { 1 }
        else { 0 }
    });
    for (dir, x, label) in [(-1,r.left()+26.,"上一张"),(1,r.right()-26.,"下一张")] {
        let c = pos2(x,r.center().y);
        let hit = ui.interact(Rect::from_center_size(c,vec2(44.,52.)),ui.scope_id().with(("preview-step",dir)),Sense::click())
            .on_hover_text(crate::i18n::station(label));
        if hit.clicked() { step = dir; }
        let bg = if hit.hovered() { ui.visuals().selection.bg_fill } else { Color32::from_black_alpha(156) };
        ui.painter().circle_filled(c,18.,bg);
        let dx = dir as f32 * 3.;
        ui.painter().add(egui::Shape::line(vec![c+vec2(-dx,-7.),c+vec2(dx,0.),c+vec2(-dx,7.)],Stroke::new(2.,Color32::WHITE)));
    }
    step
}
fn preview_surface(ctx: &egui::Context, title: &str, size: egui::Vec2, keep: &mut bool, mut body: impl FnMut(&mut Ui)) {
    let mut embedded = false;
    let builder = egui::ViewportBuilder::default()
        .with_title(title)
        .with_transparent(true)
        .with_inner_size(size)
        .with_min_inner_size(vec2(350., 260.))
        .with_window_level(super::super::tool_level(ctx));
    let shown = ctx.try_show_viewport_immediate(egui::ViewportId::from_hash_of(("pc-studio-preview", title)), builder, |ui, class| {
        if class == egui::ViewportClass::EmbeddedWindow {
            embedded = true;
            return;
        }
        if ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Space)) || crate::window_keys::take_escape(ui.ctx()) {
            *keep = false;
        }
        egui::CentralPanel::default().frame(egui::Frame::central_panel(ui.style()).fill(ui.visuals().panel_fill)).show(ui, |ui| {
            if title == crate::i18n::station("选区预览") { ui.horizontal(|ui| {
                ui.strong(title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(crate::i18n::station(" ×  关闭 ")).clicked() {
                        *keep = false;
                    }
                });
            }); }
            body(ui);
        });
    });
    if embedded || shown.is_none() {
        if crate::window_keys::take_escape(ctx) { *keep = false; return; }
        egui::Window::new(title).open(keep).collapsible(false).default_size(size).show(ctx, |ui| body(ui));
    }
    if !*keep {
        ctx.request_repaint();
    }
}
pub(super) fn uv() -> Rect {
    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.))
}
pub(super) fn paint(ui: &Ui, t: &TextureHandle, r: Rect) {
    ui.painter().image(t.id(), r, uv(), Color32::WHITE);
}

#[cfg(target_os = "macos")]
fn prompt_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok().filter(|v| !v.is_empty())
}

// An immediate macOS viewport can receive the raw menu equivalent, a Paste
// event, or just the release. Only synthesize missing text for the focused field.
#[cfg(target_os = "macos")]
fn prompt_paste(ui: &Ui, id: egui::Id, read: impl FnOnce() -> Option<String>) {
    let state = id.with("prompt-paste-down");
    let mut down = ui.ctx().data(|d| d.get_temp::<bool>(state).unwrap_or(false));
    ui.input_mut(|input| {
        if !input.focused { down = false; return; }
        let delivered = input.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
        let mut requested = false;
        for event in &input.raw.events {
            match event {
                egui::Event::Paste(_) => down = true,
                egui::Event::Key { key: egui::Key::V, pressed, modifiers, repeat, .. } => {
                    if modifiers.command && !modifiers.alt && !repeat && (*pressed || !down) { requested = true; }
                    down = *pressed && modifiers.command;
                }
                _ => {}
            }
        }
        if !delivered {
            let supplied = input.raw.events.iter().find_map(|e| match e {
                egui::Event::Paste(text) => Some(text.clone()), _ => None,
            });
            if let Some(text) = supplied.or_else(|| if requested {read()} else {None}) {
                input.events.push(egui::Event::Paste(text));
            }
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(state, down));
}

fn prompt_field(ui: &mut Ui, accounts: &[Seat], text: &mut String, rows: usize, hint: &str) {
    prompt_field_with_paste(ui, accounts, text, rows, hint, None);
}

fn prompt_field_with_paste(ui: &mut Ui, accounts: &[Seat], text: &mut String, rows: usize, hint: &str, paste: Option<String>) {
    prompt_sized(ui, accounts, text, rows, hint, paste, None);
}

#[derive(Clone, Default)]
struct PromptLibrary {
    selected:usize,
    edit_id:u64,
    pin:Option<String>,
    items: Vec<String>,
    error: String,
}

impl PromptLibrary {
    fn load() -> Self {
        let read = |file: &str| -> std::io::Result<Vec<String>> {
            Ok(serde_json::from_slice(&std::fs::read(config().join(file))?)?)
        };
        let mut library = Self::default();
        library.pin=std::fs::read_to_string(config().join("prompt-pin")).ok().filter(|v|!v.is_empty());
        let result = if config().join("prompts-v2.json").exists() {
            read("prompts-v2.json")
        } else {
            let mut items = if config().join("prompts.json").exists() { read("prompts.json") } else { Ok(Vec::new()) };
            if let Ok(list) = &mut items {
                for text in ["保持原图构图和比例，仅修改选区内容。", "匹配周围光影、色调和纹理，边缘自然融合。", "保留人物五官和自然皮肤质感。"] {
                    let phrase = crate::i18n::station(text).to_owned();
                    if !list.contains(&phrase) { list.push(phrase); }
                }
            }
            items
        };
        match result {
            Ok(items) => library.items = items,
            Err(e) => library.error = e.to_string(),
        }
        library.items.sort_by_key(|item|library.pin.as_ref()!=Some(item));
        library
    }

    fn save(&self) -> std::io::Result<()> {
        let mut items = Vec::new();
        for phrase in self.items.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            if !items.contains(&phrase) { items.push(phrase); }
        }
        std::fs::create_dir_all(config())?;
        let temp = config().join(format!("prompts-{}.tmp", std::process::id()));
        std::fs::write(&temp, serde_json::to_vec(&items)?)?;
        std::fs::rename(temp, config().join("prompts-v2.json"))?;
        std::fs::write(config().join("prompt-pin"),self.pin.as_deref().unwrap_or("").trim())
    }
}

fn manage_prompts(ctx: &egui::Context, id: egui::Id) {
    let Some(mut library) = ctx.data_mut(|d| d.remove_temp::<PromptLibrary>(id)) else { return };
    let mut done = false;
    let mut open=true;
    use crate::i18n::station;
    let width=(ctx.content_rect().width()-54.).clamp(255.,700.);
    let height=(ctx.content_rect().height()-165.).clamp(260.,358.);
    egui::Window::new(station("管理常用提示词")).id(id).open(&mut open).collapsible(false)
        .resizable(false).movable(true).show(ctx, |ui| {
        ui.set_width(width);
        let narrow=width<505.;
        let list_width=if narrow {width} else {(width*0.4).floor()};
        let list_height=if narrow {height*0.38} else {height};
        let mut focus=false;
        let mut moved=None;
        ui.horizontal(|ui|{
            ui.strong(format!("{}  ·  {}",station("常用提示词"),library.items.len()));
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                if ui.button(station("＋ 新增")).clicked(){
                    let at=usize::from(library.pin.is_some() && !library.items.is_empty());
                    library.items.insert(at,String::new());
                    library.selected=at;
                    library.edit_id+=1;
                    focus=true;
                }
            });
        });
        ui.add_space(5.);
        let layout=if narrow {Layout::top_down(Align::Min)}else{Layout::left_to_right(Align::Min)};
        ui.allocate_ui_with_layout(vec2(width,height),layout,|ui|{
            ui.allocate_ui_with_layout(vec2(list_width,list_height),Layout::top_down(Align::Min),|ui|{
                ui.set_width(list_width);
                egui::ScrollArea::vertical().id_salt("phrases").auto_shrink([false,false]).max_height(list_height).show(ui,|ui|{
                    if library.items.is_empty(){ui.weak("暂无提示词");}
                    for (i,text) in library.items.iter().enumerate(){
                        let pinned=library.pin.as_ref()==Some(text);
                        let row=ui.horizontal(|ui|{
                            let (r,drag)=ui.allocate_exact_size(vec2(16.,34.),Sense::drag());
                            let color=ui.visuals().weak_text_color();
                            for x in [-2.,2.] {for y in [-4.,0.,4.] {
                                ui.painter().circle_filled(r.center()+vec2(x,y),1.1,color);
                            }}
                            drag.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("拖动排序").dnd_set_drag_payload(i);
                            let title=text.lines().find(|l|!l.trim().is_empty()).unwrap_or("新提示词").trim();
                            let title=if pinned {format!("置顶  ·  {title}")}else{title.to_owned()};
                            let button=egui::Button::selectable(i==library.selected,title).truncate();
                            let resp=ui.add_sized([ui.available_width(),34.],button);
                            if resp.clicked(){library.selected=i;}
                            if focus && i==library.selected {resp.scroll_to_me(None);}
                        }).response;
                        if row.dnd_hover_payload::<usize>().is_some(){
                            ui.painter().line_segment([row.rect.left_bottom(),row.rect.right_bottom()],Stroke::new(2.,ui.visuals().selection.bg_fill));
                        }
                        if let Some(from)=row.dnd_release_payload::<usize>() {moved=Some((*from,i));}
                    }
                });
            });
            if !narrow {
                let (separator,_)=ui.allocate_exact_size(vec2(1.,height),Sense::hover());
                ui.painter().vline(separator.center().x,separator.y_range(),ui.visuals().widgets.noninteractive.bg_stroke);
            }
            let h=if narrow {height-list_height-6.}else{height};
            ui.allocate_ui_with_layout(vec2(ui.available_width(),h),Layout::top_down(Align::Min),|ui|{
                let i=library.selected;
                let Some(text)=library.items.get_mut(i) else {ui.weak("点击新增，开始编辑");return};
                let pinned=library.pin.as_ref()==Some(text);
                let mut delete=false;
                let mut pin=false;
                ui.horizontal(|ui|{
                    ui.weak(format!("{} 字",text.chars().count()));
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        delete=ui.button(station("删除")).clicked();
                        pin=ui.add_enabled(!text.trim().is_empty() || pinned,egui::Button::selectable(pinned,if pinned{"取消置顶"}else{"置顶"})).clicked();
                    });
                });
                let key=id.with((library.edit_id,i));
                #[cfg(target_os="macos")]
                if ui.memory(|m|m.has_focus(key)){prompt_paste(ui,key,prompt_clipboard);}
                let size=vec2(ui.available_width(),(h-36.).max(68.));
                egui::ScrollArea::vertical().id_salt(key).max_height(size.y).show(ui,|ui|{
                    let editor=egui::TextEdit::multiline(text).id(key).hint_text("输入提示词…").desired_width(f32::INFINITY).min_size(vec2(0.,size.y-10.));
                    if ui.add(editor).changed() && pinned {library.pin=Some(text.clone());}
                });
                if focus {ui.memory_mut(|m|m.request_focus(key));}
                if delete {
                    if pinned {library.pin=None;}
                    library.items.remove(i);
                    library.selected=i.min(library.items.len().saturating_sub(1));
                    library.edit_id+=1;
                } else if pin {
                    library.pin=if pinned {None}else{Some(text.clone())};
                    if !pinned {moved=Some((i,0));}
                }
            });
        });
        if let Some((from,to))=moved && from<library.items.len() && to<library.items.len(){
            let pinned=library.pin.as_ref()==Some(&library.items[from]);
            let to=if pinned {0}else{to.max(usize::from(library.pin.is_some() && library.items.len()>1))};
            let item=library.items.remove(from);
            library.items.insert(to,item);
            library.selected=to;
            library.edit_id+=1;
        }
        if ui.rect_contains_pointer(ui.max_rect()){ui.input_mut(|i|i.smooth_scroll_delta=egui::Vec2::ZERO);}
        ui.separator();
        if !library.error.is_empty() {ui.colored_label(ui.visuals().error_fg_color,&library.error);}
        ui.horizontal(|ui|{
            if !narrow {ui.weak(station("保存时忽略空白和重复项"));}
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                if ui.add_sized([76.,28.],egui::Button::new(station("保存")).fill(ui.visuals().selection.bg_fill)).clicked(){
                    match library.save(){Ok(())=>done=true,Err(e)=>library.error=e.to_string()}
                }
                done|=ui.add_sized([68.,28.],egui::Button::new(station("取消"))).clicked();
            });
        });
    });
    if !done && open && !ctx.input(|i|i.key_pressed(egui::Key::Escape)) { ctx.data_mut(|d| d.insert_temp(id, library)); }
}

fn creator_prompt_limit(view_height: f32) -> f32 {
    (view_height * 0.45).clamp(180., 420.)
}

fn prompt_viewport(
    ui: &mut Ui, text: &mut String, rows: usize, hint: &str, height: Option<f32>,
    interactive: bool, prepare: impl FnOnce(&mut Ui, egui::Id),
) -> egui::text_edit::TextEditOutput {
    let measured = egui::Id::unique("station.image-tools.prompt.height");
    let height = if rows == 3 && height.is_some() {
        Some(ui.data(|d| d.get_temp::<f32>(measured)).unwrap_or(76.))
    } else { height };
    let viewport = egui::ScrollArea::vertical().max_height(height.unwrap_or_else(|| if rows == 4 { creator_prompt_limit(ui.clip_rect().height()) } else { 180. })).auto_shrink([false,height.is_none()]).show(ui,|ui| {
        // The dock may rebuild the flyout under a different parent scope.
        let id = if rows == 3 {
            egui::Id::unique("station.image-tools.prompt")
        } else {
            ui.scope_id().with(("session-prompt", rows))
        };
        if interactive { prepare(ui, id); }
        let mut edit = egui::TextEdit::multiline(text).interactive(interactive).id(id).desired_rows(rows.max(5)).desired_width(f32::INFINITY).hint_text(hint);
        if let Some(h) = height { edit = edit.min_size(vec2(0., h)); }
        if rows == 3 {
            let bg = ui.visuals().text_edit_bg_color.unwrap_or(ui.visuals().extreme_bg_color);
            edit = edit.desired_rows(1).frame(egui::Frame::NONE.fill(bg).inner_margin(5).corner_radius(3));
        }
        edit.show(ui) });
    let field = viewport.inner;
    if rows == 3 {
        // Keep the outline on the viewport even when the text scrolls.
        let rect = viewport.inner_rect.intersect(field.response.rect);
        let stroke = if field.response.has_focus() {
            ui.visuals().selection.stroke
        } else {
            ui.style().interact(&field.response).bg_stroke
        };
        ui.painter().rect_stroke(rect, 3., stroke, egui::StrokeKind::Inside);
    }
    if interactive && rows == 3 && height.is_some() && !ui.is_sizing_pass() {
        let target = (field.galley.size().y + 10.).ceil().clamp(76., 164.);
        if height != Some(target) {
            ui.data_mut(|d| d.insert_temp(measured, target));
            ui.ctx().request_repaint();
        }
    }
    field
}

#[test]
fn image_prompt_replay_keeps_submit_position() {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        for mut draft in [String::new(), "line\n".repeat(20), "short".to_owned()] {
            let before = draft.clone();
            let mut baseline = 0.;
            for (step, live) in [true, true, false, true, false].into_iter().enumerate() {
                let mut y = 0.;
                let mut input = egui::RawInput::default();
                if !live { input.events.push(egui::Event::Text("85".into())); }
                let _ = ctx.run_ui(input, |ui| {
                    ui.set_width(280.);
                    prompt_viewport(ui, &mut draft, 3, "Edit", Some(76.), live, |_, _| assert!(live));
                    y = ui.button("Submit").rect.top();
                });
                if step == 1 { baseline = y; }
                if step > 1 { assert_eq!(y, baseline); }
                assert_eq!(draft, before);
            }
        }
    }
}

fn prompt_sized(ui: &mut Ui, accounts: &[Seat], text: &mut String, rows: usize, hint: &str, paste: Option<String>, height: Option<f32>) {
    use egui::text::{CCursor, CCursorRange, CharIndex};
    use egui::TextBuffer;
    let mut field = prompt_viewport(ui, text, rows, hint, height, true, |ui, id| {
        if rows == 3 {
            let active = id.with("active");
            if ui.data(|d| d.get_temp::<bool>(active).unwrap_or(false)) {
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
        if let Some(value) = paste {
            ui.memory_mut(|m| m.request_focus(id));
            ui.input_mut(|i| i.events.push(egui::Event::Paste(value)));
        }
        if ui.memory(|m| m.has_focus(id)) {
            #[cfg(target_os = "macos")]
            prompt_paste(ui, id, prompt_clipboard);
            ui.input_mut(|input| {
                for event in &mut input.events {
                    if let egui::Event::Paste(value) = event {
                        let prompt = super::prompt::from_account_layer(value, accounts);
                        if prompt.len() != value.len() { *value = prompt.to_owned(); }
                    }
                }
            });
        }
    });
    if rows == 3 {
        let response = &field.response;
        let id = response.id;
        let active = id.with("active");
        let rect = response.rect.intersect(ui.clip_rect());
        let clicked = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_click());
        let inside = response.contains_pointer() && ui.input(|i| i.pointer.interact_pos().is_some_and(|p| rect.contains(p)));
        if clicked && inside {
            response.request_focus();
            ui.data_mut(|d| d.insert_temp(active, true));
        } else if clicked || ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Tab)) {
            ui.data_mut(|d| d.remove::<bool>(active));
            response.surrender_focus();
        }
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(id.with("pass"), pass));
    }
    let manager = field.response.id.with("manage-prompts");
    manage_prompts(ui.ctx(), manager);
    field.response.context_menu(|ui| {
        let end = CharIndex(text.chars().count());
        let range = field.state.cursor.char_range().map_or(end..end, |r| r.as_sorted_char_range());
        let mut library = PromptLibrary::load();
        let mut insert = None;
        ui.menu_button(crate::i18n::station("常用提示词"), |ui| {
            let mut sorted=library.items.iter().collect::<Vec<_>>();
            sorted.sort_by_key(|p| Some(*p)!=library.pin.as_ref());
            for (i,phrase) in sorted.into_iter().enumerate() {
                if i>0 {ui.separator();}
                if ui.button(phrase.chars().take(30).collect::<String>()).on_hover_text(phrase).clicked() {
                    insert = Some(phrase.to_owned());
                }
            }
        });
        let phrase = if range.is_empty() { text.as_str() } else { text.char_range(range.clone()) }.trim().to_owned();
        if library.error.is_empty() {
            if ui.button(crate::i18n::station("管理常用提示词…")).clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(manager, library.clone()));
                ui.close();
            }
            if ui.add_enabled(!phrase.is_empty(), egui::Button::new(crate::i18n::station("将选中或当前内容添加为常用提示词"))).clicked() {
                library.items.insert(0, phrase);
                if let Err(e) = library.save() {
                    ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                } else { ui.close(); }
            }
        } else {
            ui.colored_label(ui.visuals().error_fg_color, &library.error);
        }
        ui.separator();
        for (name, cmd) in [(crate::i18n::station("剪切"), egui::ViewportCommand::RequestCut), (crate::i18n::station("复制"), egui::ViewportCommand::RequestCopy), (crate::i18n::station("粘贴"), egui::ViewportCommand::RequestPaste)] {
            if ui.button(name).clicked() {
                field.response.request_focus();
                #[cfg(target_os = "macos")]
                if matches!(cmd, egui::ViewportCommand::RequestPaste) {
                    insert = prompt_clipboard().map(|s| super::prompt::from_account_layer(&s, accounts).to_owned());
                    continue;
                }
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

#[test]
fn creator_empty_reference_fills_frame() {
    for (name, theme) in [("dark", egui::Theme::Dark), ("light", egui::Theme::Light)] {
        let app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        let mut h = egui_kittest::Harness::builder().allow_missing_glyphs()
            .with_size(vec2(430., 220.)).with_theme(theme).with_context_setup(crate::theme::install_fonts)
            .build_ui_state(|ui, (desk, app): &mut (Desk, Box<PhotocraftApp>)| {
                let icon = desk.account_avatar(ui.ctx(), 26);
                ui.horizontal(|ui| {
                    creator_provider(ui, &mut true, "OpenAI", &icon, 96.);
                    creator_provider(ui, &mut false, "OpenAI", &icon, 96.);
                });
                let frame = desk.creator_references(app, ui);
                let mut area = None;
                ui.ctx().graphics(|g| {
                    if let Some(list) = g.get(ui.layer_id()) {
                        for item in list.all_entries() {
                            if let egui::Shape::Rect(r) = &item.shape
                                && r.fill == ui.visuals().faint_bg_color && r.rect.width() > 300. {
                                area = Some(r.rect);
                            }
                        }
                    }
                });
                let area = area.unwrap();
                assert!(((frame.bottom()-area.bottom()) - (area.left()-frame.left())).abs() <= 1.);
            }, (Desk::default(), app));
        h.run_steps(4);
        if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
            h.render().unwrap().save(format!("{dir}/empty-{name}.png")).unwrap();
        }
    }
}

#[test]
fn creator_reference_files_drop_in_both_themes() {
    #[derive(Debug)]
    struct Local(std::path::PathBuf);
    impl egui::DroppedFile for Local {
        fn path(&self) -> &std::path::Path { &self.0 }
        fn bytes(&self) -> Result<Vec<u8>,String> { unreachable!() }
    }
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
    let ctx = app.ctx().clone();
    let mut desk = Desk::default();
    let path = std::env::temp_dir().join(format!("pcs drop {}.png",std::process::id()));
    image::RgbaImage::new(40,25).save(&path).unwrap();
    for theme in [egui::Visuals::light(), egui::Visuals::dark()] {
        ctx.set_visuals(theme);
        let before = desk.studio_reference.len();
        for step in 0..3 {
            let mut raw = egui::RawInput::default();
            raw.events.push(egui::Event::PointerMoved(pos2(105.,85.)));
            if step == 0 { raw.hovered_files.push(egui::HoveredFile { path: Some(path.clone()), mime:"image/png".into() }); }
            if step == 1 { for _ in 0..2 { raw.dropped_files.push(Arc::new(Local(path.clone()))); } }
            let mut output = ctx.run_ui(raw,|ui| {
                ui.set_width(360.);
                let rect = desk.creator_references(&mut app,ui);
                assert!(rect.width() >= 340. && rect.height() >= 120.);
            });
            output.textures_delta.clear();
            assert!(!ctx.tessellate(output.shapes,output.pixels_per_point).is_empty());
        }
        assert_eq!(desk.studio_reference.len(),before+2);
        let first=ctx.data(|data|data.get_temp::<egui::Pos2>(egui::Id::unique("test-remove-reference").with(0usize))).unwrap();
        for pressed in [true,false] {
            let mut raw=egui::RawInput::default();
            raw.events.push(egui::Event::PointerMoved(first));
            raw.events.push(egui::Event::PointerButton {pos:first,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE});
            let _=ctx.run_ui(raw,|ui|{ui.set_width(360.);desk.creator_references(&mut app,ui);});
        }
        assert_eq!(desk.studio_reference.len(),before+1);
        assert_eq!(desk.studio_reference[0].directory.as_deref(),path.parent());
        assert!(app.session.active().is_none());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn studio_two_models_and_unrelated_image_task() {
    // Keep preferences and returned files away from the user's actual library.
    if std::env::var_os("PCS_STUDIO_TEST_CHILD").is_none() {
        let temp = std::env::temp_dir().join(format!("pcs-studio-test-{}",std::process::id()));
        std::fs::create_dir(&temp).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .env("PHOTOCRAFT_CONFIG_DIR",&temp).env("PCS_STUDIO_TEST_CHILD","1")
            .arg("studio_two_models_and_unrelated_image_task").arg("--nocapture").status().unwrap();
        std::fs::remove_dir_all(temp).unwrap();
        assert!(result.success());
        return;
    }
    use std::io::{Read,Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1",listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut requests = vec![];
        for _ in 0..4 {
            let (mut stream,_) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8;2048];
            let model = loop {
                let n = stream.read(&mut buf).unwrap();
                assert!(n>0);
                req.extend_from_slice(&buf[..n]);
                if let Some(pos) = req.windows(4).position(|w|w==b"\r\n\r\n")
                    && let Ok(v) = serde_json::from_slice::<Value>(&req[pos+4..]) {
                    break v["model"].as_str().unwrap().to_owned();
                }
            };
            let data = pixels::png(&image::RgbaImage::new(10 + requests.len() as u32,12)).unwrap();
            let encoded = base64::engine::general_purpose::STANDARD.encode(data);
            let body = json!({"data":[{"b64_json":encoded}]}).to_string();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            requests.push(model);
        }
        requests.sort();
        requests
    });
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
    let ctx = app.ctx().clone();
    let mut desk = Desk::default();
    desk.load();
    desk.seats[0].base = endpoint;
    desk.seats[0].avatar = Some(5);
    desk.seats[0].model = "other".into();
    desk.session_keys.insert(desk.seats[0].account(0),"fixture".into());
    desk.studio_models[0] = vec!["first".into(),"second".into()];
    desk.studio_prompt = "create".into();
    desk.submit(&mut app,desk.selected(),true).unwrap();
    desk.mode = 2;
    desk.prompt = "image tool".into();
    desk.submit(&mut app,vec![0],false).unwrap();
    for _ in 0..500 {
        desk.tick(&mut app,&ctx);
        if !desk.jobs.iter().any(Task::busy) {break;}
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(desk.jobs.len(),3);
    assert!(desk.jobs.iter().all(|t| t.success));
    // Submit a second image task after the first batch completed.
    desk.prompt = "next".into();
    desk.submit(&mut app,vec![0],false).unwrap();
    for _ in 0..500 {
        desk.tick(&mut app,&ctx);
        if !desk.jobs.iter().any(Task::busy) {break;}
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(desk.jobs.len(),4);
    let prompts: Vec<_> = desk.jobs.iter().filter(|t| t.in_history(false, true, None))
        .map(|t| t.draft.prompt.as_str()).collect();
    assert_eq!(prompts, ["next","image tool"]);
    desk.jobs[0].draft.target = Some(7);
    assert!(desk.jobs[0].in_history(false, true, Some(7)));
    assert!(!desk.jobs[0].in_history(false, true, Some(8)));
    assert!(desk.jobs[0].in_history(false, false, Some(8)));
    for task in &desk.jobs {assert!(task.success,"{}",task.result);}
    assert_eq!(server.join().unwrap(),["first","other","other","second"]);
    assert_eq!(desk.gallery.len(),2);
    desk.gallery(&ctx);
    assert_eq!(desk.gallery.len(),2);
    assert!(desk.gallery.iter().all(|(p,_)|p.parent().unwrap().ends_with("StudioCandidates")));
    assert_eq!(std::fs::read_dir(config().join("Candidates")).unwrap().count(),2);
    let file=desk.gallery[0].0.clone();
    desk.jobs.clear();
    desk.seats[0].avatar=Some(1);
    let (icon,_)=desk.candidate_identity(&ctx,&file).unwrap();
    assert_eq!(icon.id(),desk.account_avatar(&ctx,5).id());
}

#[test]
fn creator_preview_keys_and_resolution() {
    let ctx = egui::Context::default();
    let path = std::env::temp_dir().join(format!("pcs-preview-{}.png",std::process::id()));
    image::RgbaImage::new(1600,800).save(&path).unwrap();
    let mut desk = Desk::default();
    for (key,step,theme) in [(egui::Key::ArrowRight,1,egui::Visuals::light()),(egui::Key::ArrowLeft,-1,egui::Visuals::dark())] {
        ctx.set_visuals(theme);
        let mut raw = egui::RawInput::default();
        raw.focused = true;
        raw.events.push(egui::Event::Key { key, physical_key:None, pressed:true, repeat:false, modifiers:egui::Modifiers::NONE });
        let mut actual = 0;
        let mut output = ctx.run_ui(raw,|ui| {
            let dir = preview_navigation(ui,Rect::from_min_size(pos2(0.,0.),vec2(700.,400.)));
            if dir != 0 {actual = dir;}
            let tex = desk.gallery_texture(ui.ctx(),&path,vec2(700.,400.)).unwrap();
            assert!(tex.size()[0] >= 700);
            assert_eq!(tex.id(),desk.gallery_texture(ui.ctx(),&path,vec2(600.,300.)).unwrap().id());
        });
        output.textures_delta.clear();
        assert_eq!(actual,step);
        assert!(!ctx.tessellate(output.shapes,output.pixels_per_point).is_empty());
    }
    std::fs::remove_file(path).unwrap();
}

#[cfg(target_os="macos")]
#[test]
fn creator_prompt_paste_once() {
    let ctx = egui::Context::default();
    for (pressed,provided,expected) in [(true,false,1),(false,false,0),(true,true,1)] {
        let mut raw = egui::RawInput::default();
        raw.focused = true;
        raw.events.push(egui::Event::Key { key:egui::Key::V, physical_key:None, pressed, repeat:false, modifiers:egui::Modifiers::COMMAND });
        if provided {raw.events.push(egui::Event::Paste("文字".into()));}
        let mut count = 0;
        let mut output = ctx.run_ui(raw,|ui| {
            prompt_paste(ui,egui::Id::unique("paste-test"),|| Some("文字".into()));
            count += ui.input(|i|i.events.iter().filter(|e|matches!(e,egui::Event::Paste(s) if s=="文字")).count());
        });
        output.textures_delta.clear();
        assert_eq!(count,expected);
    }
}

#[test]
fn creator_prompt_limits_and_removal() {
    assert_eq!(creator_prompt_limit(300.), 180.);
    assert_eq!(creator_prompt_limit(800.), 360.);
    assert_eq!(creator_prompt_limit(1600.), 420.);
    let ctx = egui::Context::default();
    let mut desk = Desk::default();
    let tex = ctx.load_texture("candidate", egui::ColorImage::filled([1,1], egui::Color32::WHITE), Default::default());
    desk.gallery = ["a", "b", "c"].map(|p| (p.into(), tex.clone())).to_vec();
    desk.picked = Some(1);
    desk.chosen = vec!["a".into(), "b".into()];
    desk.remove_candidate(std::path::Path::new("a"));
    assert_eq!(desk.gallery[desk.picked.unwrap()].0, std::path::Path::new("b"));
    desk.gallery.insert(0, ("a".into(),tex.clone()));
    desk.picked = Some(1);
    desk.chosen = vec!["a".into(), "b".into()];
    desk.remove_candidate(std::path::Path::new("b"));
    assert_eq!(desk.gallery[desk.picked.unwrap()].0, std::path::Path::new("c"));
    assert_eq!(desk.chosen.len(), 1);
    desk.remove_candidate(std::path::Path::new("c"));
    assert_eq!(desk.picked, Some(0));
    desk.remove_candidate(std::path::Path::new("a"));
    assert!(desk.picked.is_none() && desk.gallery.is_empty());
}

#[test]
fn creator_prompt_pastes_layer_name_into_editor() {
    let app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    let ctx = app.ctx().clone();
    let mut text = String::new();
    let mut paste = Some("GPT-清晨的海面".to_owned());
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        prompt_field_with_paste(ui, &[], &mut text, 6, "", paste.take());
    });
    output.textures_delta.clear();
    assert_eq!(text, "清晨的海面");
}

#[test]
fn creator_with_two_batches_and_no_document() {
    use egui_kittest::kittest::Queryable;
    use crate::i18n::station;
    for (name, theme) in [("creator-dark",egui::Theme::Dark),("creator-light",egui::Theme::Light)] {
        let app=PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
        let mut d=Desk::default();
        d.loaded=true;
        d.gallery_loaded=true;
        d.seats=(0..8).map(Seat::preset).collect();
        d.seats[3].base="https://example.org".into();
        d.seats[3].name="Volcano".into();
        d.studio_models=vec![vec!["gpt-image-2.5-sunburst".into()],vec![d.seats[1].model.clone()]];
        d.studio_models.resize(8,Vec::new());
        d.studio_quantity=1;
        d.studio_batch=2;
        let path=std::env::temp_dir().join(format!("pcs-{name}-{}.png",std::process::id()));
        image::RgbaImage::from_pixel(640,360,image::Rgba([90,143,155,255])).save(&path).unwrap();
        for id in [2,1] {
            let draft=Draft{board:None,source_count:0,directory:path.parent().map(Path::to_owned),studio_batch:Some(id),target:None,area:None,preserve:None,selection:None,range:Range::default(),prompt:"Test".into(),mode:2,seat:d.seats[id-1].clone(),index:id-1,base_size:None,sources:vec![],mask:None,attach:false};
            d.jobs.push(Task{progress:Default::default(),id,draft,rx:None,began:Instant::now(),seconds:1.,result:"返回 1 张".into(),success:true,images:vec![path.clone()],applied:0,placed:vec![],usage:None,cost:None,dimensions:Some("请求 自动 · 返图 640×360".into()),ready:false,thumbnail:None,submitted:"12:00".into()});
        }
        let mut h=egui_kittest::Harness::builder().allow_missing_glyphs().with_size(vec2(1200.,760.)).with_theme(theme)
            .with_context_setup(crate::theme::install_fonts).build_ui_state(|ui: &mut egui::Ui, (d,app): &mut (Desk,Box<PhotocraftApp>)|{
                if d.studio_reference.is_empty(){
                    let file=d.jobs[0].images[0].clone();
                    d.gallery.push((file.clone(),Desk::image_texture(ui.ctx(),&file,240).unwrap()));
                    d.picked=Some(0);
                    d.add_reference(ui,true,open_pin(file.clone()),file.parent().map(Path::to_owned));
                }
                d.panel(app,ui,"studioCreate");
            },(d,app));
        h.run_steps(4);
        let desk=&h.state().0;
        assert_eq!(desk.jobs.len(),2);
        assert!(desk.file_info.as_ref().unwrap().1.contains("640 × 360"));
        assert_eq!(desk.studio_reference[0].tex.size(),[192,108]);
        assert!(h.state().1.session.active().is_none());
        if let Ok(dir)=std::env::var("PCS_SCREENSHOTS"){ h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap(); }
        let buttons = ["存到原路径", "导出 PNG", "打开为文档", "置入当前文档", "预览", "清空"]
            .map(|label| h.query_all_by_label(station(label))
                .max_by(|a,b| a.rect().left().total_cmp(&b.rect().left())).unwrap().rect());
        for pair in buttons.windows(2) {
            assert!(pair[0].right() <= pair[1].left() && pair[0].top() < pair[1].bottom() && pair[0].bottom() > pair[1].top());
        }
        let rows: Vec<_> = h.query_all_by_label("复用提示词").map(|node|node.rect()).collect();
        assert_eq!(rows.len(),2);
        assert!((rows[1].top()-rows[0].top()).abs()<=36.);
        h.get_by_label(station("网格")).click();
        h.run_steps(3);
        h.get_by_label(station("大图")).click();
        h.run_steps(3);
        h.query_all_by_label(station("清空")).max_by(|a,b| a.rect().left().total_cmp(&b.rect().left())).unwrap().click();
        h.run_steps(3);
        let desk = &h.state().0;
        assert!(desk.gallery.is_empty() && desk.picked.is_none() && desk.studio_preview.is_none());
        assert!(desk.file_info.is_none() && desk.chosen.is_empty() && desk.save_notice.is_empty());
        assert_eq!((desk.jobs.len(), desk.studio_reference.len()), (2, 1));
        assert!(path.is_file());
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn creator_first_frame_wraps_providers_and_keeps_generate_visible() {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        for (width, height) in [(365., 620.), (250., 350.), (438., 625.)] {
            let ctx = egui::Context::default();
            ctx.set_theme(theme);
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(width);
                let top = ui.cursor().top();
                let mut last = top;
                creator_form(ui, height, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for name in ["OpenAI", "Doubao", "Qianwen Image", "Volcano Plan", "Grok", "Gemini", "FLUX", "Tencent Hunyuan"] {
                            let icon=Desk::default().account_avatar(ui.ctx(),0);
                            let r = creator_provider(ui, &mut false, name,&icon,94.);
                            assert!(r.rect.height() <= 42.);
                            assert!(r.rect.right() <= ui.max_rect().right() + 1.);
                            last = r.rect.top();
                        }
                    });
                    ui.add_space(1000.);
                });
                assert!(last > top);
                let button = ui.add_sized([width, GENERATE_HEIGHT], egui::Button::new("Generate"));
                assert!(button.rect.bottom() <= top + height + 1.);
                assert!(button.rect.height() >= GENERATE_HEIGHT - 1.);
            });
        }
    }
}

#[test]
fn creator_providers_keep_models_when_unchecked() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let mut desk = Desk::default();
    desk.seats = vec![Seat::preset(0), Seat::preset(1)];
    desk.seats[0].name = "Studio A".into();
    desk.seats[1].name = "Studio B".into();
    desk.seats[0].alternatives = (0..90).map(|n| format!("model-{n}")).collect();
    desk.studio_models = vec![vec!["model-7".to_string()], Vec::new()];
    let mut h = egui_kittest::Harness::builder().allow_missing_glyphs().with_size(vec2(340., 640.))
        .with_context_setup(crate::theme::install_fonts)
        .build_ui_state(|ui: &mut Ui, desk: &mut Desk| { desk.provider_picker(ui); }, desk);
    h.run_steps(3);
    assert_eq!(h.state().selected(), vec![0]);
    h.get_by_role_and_label(Role::CheckBox, "Studio A").click();
    h.run_steps(3);
    assert!(h.state().selected().is_empty());
    h.get_by_role_and_label(Role::CheckBox, "Studio B").click();
    h.run_steps(3);
    assert!(h.state().provider_on(1) && h.state().selected().is_empty());
    h.get_by_role_and_label(Role::CheckBox, "Studio A").click();
    h.run_steps(3);
    assert_eq!(h.state().selected(), vec![0]);
    assert_eq!(h.state().studio_models[0], ["model-7"]);
}

#[test]
fn creator_size_survives_close_and_restart() {
    let dir = std::env::temp_dir().join(format!("pcs-size-{}", std::process::id()));
    let mut size = CreatorSize::default();
    let default = vec2(1200.,760.);
    let screen = vec2(1920.,1080.);
    assert_eq!(size.initial(&dir,default,screen),default);
    let resized = vec2(1450.,910.);
    size.observe(&dir,Some(resized),false);
    assert_eq!(size.initial(&dir,default,screen),default);
    size.observe(&dir,None,true);
    assert_eq!(size.initial(&dir,default,screen),resized);
    assert_eq!(CreatorSize::default().initial(&dir,default,screen),resized);
    assert_eq!(CreatorSize::default().initial(&dir,default,vec2(1100.,800.)),vec2(1084.,736.));
    std::fs::remove_file(dir.join("creator-size.json")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn dealer_header_themes() {
    crate::i18n::set_current(crate::i18n::Lang::from_code("zh-hans").unwrap_or(crate::i18n::Lang::EN));
    let Ok(dir) = std::env::var("PCS_SCREENSHOTS") else { return };
    for (name,theme) in [("dealer-dark",egui::Theme::Dark),("dealer-light",egui::Theme::Light)] {
        let app=PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
        let mut desk=Desk::default();
        desk.loaded=true;
        desk.seats=(0..8).map(Seat::preset).collect();
        desk.order=(0..8).collect();
        desk.slots=8;
        desk.demo_seen=true;
        let mut h=egui_kittest::Harness::builder().allow_missing_glyphs().with_size(vec2(1120.,800.)).with_theme(theme)
            .with_context_setup(crate::theme::install_fonts).build_ui_state(|ui: &mut egui::Ui, (d,app): &mut (Desk,Box<PhotocraftApp>)|{
                d.dealer(app,ui,780.);
            },(desk,app));
        h.run_steps(4);
        h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
    }
}

#[cfg(test)]
#[test]
fn station_prompt_manager_themes() {
    crate::i18n::set_current(crate::i18n::Lang::from_code("zh-hans").unwrap_or(crate::i18n::Lang::EN));
    use egui_kittest::{Harness,kittest::Queryable};
    for theme in [egui::Theme::Light,egui::Theme::Dark] {
        let mut h=Harness::builder().allow_missing_glyphs().with_theme(theme).with_size(vec2(820.,560.)).with_context_setup(crate::theme::install_fonts).build_ui_state(|ui,init:&mut bool|{
            let key=egui::Id::new("manager-test");
            if !*init {
                *init=true;
                let library=PromptLibrary{items:vec!["First prompt".into(),"Second prompt".into(),"Long prompt ".repeat(80)],..Default::default()};
                ui.ctx().data_mut(|d|d.insert_temp(key,library));
            }
            manage_prompts(ui.ctx(),key);
        },false);
        h.run_steps(6);
        h.get_by_label("Second prompt").click();
        h.run_steps(4);
        assert_eq!(h.ctx.data(|d|d.get_temp::<PromptLibrary>(egui::Id::new("manager-test"))).unwrap().selected,1);
        if let Ok(dir)=std::env::var("PCS_SCREENSHOTS"){
            h.render().unwrap().save(format!("{dir}/manager-{theme:?}.png")).unwrap();
        }
    }
}
