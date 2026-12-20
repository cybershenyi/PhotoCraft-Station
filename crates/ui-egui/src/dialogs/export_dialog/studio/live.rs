//! Non-destructive layer filters. The same engine command serves controls,
//! recorded actions, and drops onto a row in the layer tree.
use super::*;
use egui::{DragAndDrop, Ui};
use photocraft_compose::studio_filters::{self as fx, Filter};
const LABELS: [&str; 7] = ["高斯模糊", "动感模糊", "波纹", "锐化", "马赛克", "颗粒", "浑厚 Plus"];
#[derive(Default)]
pub(super) struct Editor {
    source: Option<(u64, u64, Option<usize>)>,
    pending: Option<(u64, u64, Vec<Filter>)>,
}
#[derive(Clone)]
struct Drag {
    doc: u64,
    source: u64,
    index: Option<usize>,
    copy: bool,
}
fn handle(ui: &mut Ui, doc: u64, source: u64, index: Option<usize>) {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(18., 22.), egui::Sense::drag());
    let r = r.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("拖到目标图层，按住 Option 可复制");
    let ink = ui.style().interact(&r).text_color();
    for y in [-5., 0., 5.] {
        for x in [-2.5, 2.5] {
            ui.painter().circle_filled(rect.center() + egui::vec2(x, y), 1.35, ink);
        }
    }
    if r.drag_started() {
        DragAndDrop::set_payload(ui.ctx(), Drag { doc, source, index, copy: ui.input(|i| i.modifiers.alt) });
    }
    if r.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}
pub(crate) fn drop_on_layer(app: &mut PhotocraftApp, ui: &Ui, over: Option<LayerId>) {
    if let Some(id) = over
        && ui.input(|i| i.pointer.any_released())
        && let Some(drag) = DragAndDrop::take_payload::<Drag>(ui.ctx())
        && app.session.active().is_some_and(|st| st.doc.id.0 == drag.doc)
        && id.0 != drag.source
    {
        let copy = drag.copy || ui.input(|i| i.modifiers.alt);
        app.delivery.message =
            app.run("layer.liveFilters", json!({"layer":id.0,"source":drag.source,"index":drag.index,"copy":copy})).err().unwrap_or_default();
    }
}
pub(super) fn panel(app: &mut PhotocraftApp, ui: &mut Ui) {
    let Some(st) = app.session.active() else {
        ui.label("请先打开文档");
        return;
    };
    let Some(layer) = st.active_layer.and_then(|id| st.doc.layer(id)) else {
        ui.label("请选择图层");
        return;
    };
    let id = layer.id.0;
    let doc = st.doc.id.0;
    ui.strong(&layer.name);
    if st.doc.mode != photocraft_color::ColorMode::Rgb || st.doc.depth != photocraft_color::SampleType::U8 {
        ui.weak("此滤镜组适用于 RGB 8 位文档");
        return;
    }
    let state = &mut app.delivery.live;
    let mut stack = state.pending.take().filter(|(d, l, _)| *d == doc && *l == id).map_or_else(|| fx::read(layer), |p| p.2);
    let mut changed = false;
    let mut copy = None;
    ui.horizontal_wrapped(|ui| {
        ui.menu_button("＋ 添加滤镜", |ui| {
            for (i, name) in LABELS.iter().enumerate() {
                if ui.button(*name).clicked() {
                    stack.push(Filter { kind: i as u8, radius: if i == 1 { 12 } else { 4 }, angle: 0, mix: 100, enabled: true });
                    changed = true;
                    ui.close();
                }
            }
        });
        if !stack.is_empty() {
            handle(ui, doc, id, None);
            if ui.button("复制整组").clicked() {
                state.source = Some((doc, id, None));
            }
        }
        if let Some((d, from, i)) = state.source
            && d == doc
            && id != from
            && ui.button("粘贴滤镜").clicked()
        {
            copy = Some(json!({"layer":id,"source":from,"index":i,"copy":true}));
        }
    });
    if stack.is_empty() {
        ui.weak("保留文字、位图或组的可编辑性。滤镜设置随 PSD 保存，在 PhotoCraft Station 里可继续调整。");
    }
    let mut remove = None;
    let mut swap = None;
    let len = stack.len();
    for (i, f) in stack.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    handle(ui, doc, id, Some(i));
                    changed |= ui.checkbox(&mut f.enabled, LABELS[f.kind as usize]).changed();
                    if ui.small_button("复制").clicked() {
                        state.source = Some((doc, id, Some(i)))
                    }
                    if i > 0 && ui.small_button("↑").clicked() {
                        swap = Some((i, i - 1))
                    }
                    if i + 1 < len && ui.small_button("↓").clicked() {
                        swap = Some((i, i + 1))
                    }
                    if ui.small_button("删除").clicked() {
                        remove = Some(i)
                    }
                });
                ui.spacing_mut().slider_width = (ui.available_width() - 120.).max(48.);
                ui.add_enabled_ui(f.enabled, |ui| {
                    if f.kind == fx::THICKEN {
                        let mut width = f32::from(f.radius) / 10.;
                        if ui.add(egui::Slider::new(&mut width, 0.1..=3.2).step_by(0.1).text("增厚").suffix(" px")).changed() {
                            f.radius = (width * 10.).round() as u8;
                            changed = true;
                        }
                    } else {
                        changed |= ui.add(egui::Slider::new(&mut f.radius, 1..=32).text(if f.kind == 5 { "强度" } else { "半径" })).changed();
                    }
                    if f.kind == 1 {
                        changed |= ui.add(egui::Slider::new(&mut f.angle, -180..=180).text("角度").suffix("°")).changed();
                    }
                    changed |= ui.add(egui::Slider::new(&mut f.mix, 0..=100).text("混合").suffix("%")).changed();
                });
            });
        });
    }
    if let Some((i, j)) = swap {
        stack.swap(i, j);
        changed = true;
    }
    if let Some(i) = remove {
        stack.remove(i);
        changed = true;
    }
    if !stack.is_empty() {
        ui.small("拖到其他图层可移动，按住 Option 拖动可复制。");
    }
    if let Some(params) = copy {
        app.delivery.message = app.run("layer.liveFilters", params).err().unwrap_or_default();
    } else if changed || stack != fx::read(layer) {
        if ui.input(|i| i.pointer.any_down()) {
            state.pending = Some((doc, id, stack));
        } else {
            apply(app, id, stack);
        }
    }
}

fn apply(app: &mut PhotocraftApp, id: u64, stack: Vec<Filter>) {
    let values = stack
        .into_iter()
        .map(|f| json!({"kind":fx::KINDS[f.kind as usize],"radius":f.radius,"angle":f.angle,"mix":f.mix,"enabled":f.enabled}))
        .collect::<Vec<_>>();
    app.delivery.message = app.run("layer.liveFilters", json!({"layer":id,"filters":values})).err().unwrap_or_default();
}

pub(crate) fn weight_control(app: &mut PhotocraftApp, ui: &mut Ui) {
    let Some(st) = app.session.active() else { return };
    let Some(l) = st.active_layer.and_then(|i| st.doc.layer(i)) else { return };
    if !matches!(&l.content, photocraft_doc::LayerContent::Text(_)) {
        return;
    }
    let id = l.id.0;
    let mut stack = fx::read(l);
    let i = stack.iter().position(|f| f.kind == fx::THICKEN);
    let mut on = i.is_some_and(|n| stack[n].enabled);
    let can = (i.is_some() || stack.len() < fx::MAX)
        && !st.doc.effective_locks(l.id).all
        && st.selected_layers().len() == 1
        && app.ui.text_edit.is_none()
        && st.doc.mode == photocraft_color::ColorMode::Rgb
        && st.doc.depth == photocraft_color::SampleType::U8;
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(can, egui::Checkbox::new(&mut on, "浑厚 Plus")).on_hover_text("增厚当前文字笔画，保留可编辑文字。在智能滤镜中微调。").changed()
        {
            if let Some(n) = i {
                stack[n].enabled = on;
            } else {
                stack.insert(0, Filter { kind: fx::THICKEN, radius: 6, angle: 0, mix: 100, enabled: true });
            }
            apply(app, id, stack);
        }
        if on && ui.small_button("调节…").clicked() {
            let _ = crate::panel_docking::show_panel(app, "studioFilters", Some(true));
        }
    });
}
