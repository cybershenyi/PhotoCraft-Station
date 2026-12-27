use super::*;
use photocraft_doc::{Layer, LayerContent};
use photocraft_engine::{
    components as links,
    layer_place::{Place, insert_new},
};

#[derive(Default)]
pub(super) struct Workshop {
    text: Option<(u64, Layer, LayerId, String, String)>,
    color: Option<(u64, [f32; 9])>,
    component: bool,
}
pub(crate) fn modal(app: &PhotocraftApp) -> bool {
    let w = &app.delivery.workshop;
    w.text.is_some() || w.color.is_some()
}
pub(crate) fn open(app: &mut PhotocraftApp, color: bool) -> Result<Value, String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    if color {
        app.delivery.workshop.color = Some((st.doc.id.0, [0.; 9]));
    } else {
        app.delivery.workshop.component = true;
    }
    Ok(json!({}))
}
pub(crate) fn edit_text(app: &mut PhotocraftApp, id: LayerId) -> bool {
    let Some(st) = app.session.active() else { return false };
    let Some(l) = st.doc.layer(id) else { return false };
    let LayerContent::Text(t) = &l.content else { return false };
    let m = t.transform.m;
    if photocraft_compose::studio_surface::quad(l).is_none() && t.warp.is_none() && (m[0] * m[2] + m[1] * m[3]).abs() < 0.0001 {
        return false;
    }
    app.delivery.workshop.text = Some((st.doc.id.0, l.clone(), id, t.text.clone(), t.text.clone()));
    crate::type_tool::reveal_type_layer(app, id);
    true
}
fn apply_text(app: &mut PhotocraftApp, id: LayerId, a: &str, b: &str) -> Result<(), String> {
    let first = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let (n, m) = (a.chars().count(), b.chars().count());
    let tail = a.chars().rev().zip(b.chars().rev()).take(n.min(m) - first).take_while(|(x, y)| x == y).count();
    let text = b.chars().skip(first).take(m - first - tail).collect::<String>();
    app.run("type.edit", json!({"layer":id.0,"replace":{"start":first,"end":n-tail,"text":text}}))?;
    Ok(())
}
pub(crate) fn create_component(app: &mut PhotocraftApp) -> Result<Value, String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let selected = st.selected_layers();
    if selected.len() > 1 {
        for id in selected {
            if st.doc.effective_locks(*id).any() {return Err("请先解锁所选图层".into());}
            let path = st.doc.path_of(*id).ok_or("找不到图层")?;
            if st.doc.walk().iter().any(|(p,_,l)| links::link(l).is_some() && (p.starts_with(&path) || path.starts_with(p))) {
                return Err("暂不支持嵌套组件".into());
            }
        }
        app.run("layer.groupLayers", json!({"name":"组件"}))?;
    } else if st.active_layer.and_then(|id|st.doc.layer(id)).and_then(links::link).is_some() {
        return open(app, false);
    }
    component(app, 0)?;
    Ok(json!({}))
}
pub(crate) fn component(app: &mut PhotocraftApp, cmd: usize) -> Result<(), String> {
    let st = app.session.active().ok_or("没有文档")?;
    let id = st.active_layer.ok_or("请先选择图层")?;
    let l = st.doc.layer(id).ok_or("找不到图层")?;
    let link = links::link(l);
    let key = link.map(|k| k.0).unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    let master = links::master(&st.doc, key);
    if cmd == 4 {
        return app.session.select_layer(master.ok_or("找不到唯一母版")?).map(|_| ()).map_err(|e| e.to_string());
    }
    if st.doc.effective_locks(id).any() {
        return Err("请先解锁图层".into());
    }
    if cmd == 0 || cmd == 1 {
        let path = st.doc.path_of(id).ok_or("没有对应图层")?;
        if st.doc.walk().iter().any(|(p, _, other)| other.id != id && links::link(other).is_some() && (p.starts_with(&path) || path.starts_with(p))) {
            return Err("暂不支持嵌套组件".into());
        }
    }
    app.session
        .edit("组件", move |doc, active| {
            let err = || photocraft_engine::EngineError::Other("无法同步，请检查母版、层级与锁定状态".into());
            match cmd {
                0 => links::mark(doc.layer_mut(id).ok_or_else(err)?, Some((key, true))),
                1 => {
                    let mut child = doc.layer(master.ok_or_else(err)?).ok_or_else(err)?.duplicate();
                    child.name.push_str(" · 实例");
                    links::mark(&mut child, Some((key, false)));
                    *active = Some(if photocraft_engine::flow::copy_follows(doc,id) {doc.insert_below(Some(id),child)} else {insert_new(doc, Some(id), child, Place::AutoEditable)});
                }
                2 | 3 => {
                    let m = master.ok_or_else(err)?;
                    let (a, b) = if cmd == 2 { (id, m) } else { (m, id) };
                    if !links::sync(doc, a, b) {
                        return Err(err());
                    }
                }
                _ => links::mark(doc.layer_mut(id).ok_or_else(err)?, None),
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
}
pub(super) fn color_master(app: &mut PhotocraftApp, v: [f32; 9]) -> Result<(), String> {
    app.run("layer.studioMix", json!({"create":true,"clipToCurrent":true,"values":v})).map(|_| ())
}

#[test]
fn clipped_mixer_is_flat_and_undoes_together() {
    let mut app=PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
    app.run("file.new",json!({"width":80,"height":60})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    let base=app.session.active().unwrap().active_layer.unwrap();
    color_master(&mut app,[0.;9]).unwrap();
    let st=app.session.active().unwrap();
    let layers=&st.doc.layers;
    assert_eq!(layers.len(),5);
    assert_eq!(layers[1].id,base);
    assert!(!layers[1].clipped);
    for (l,name) in layers[2..].iter().zip(["白平衡与自然饱和度","色相与饱和度","亮度与对比度"]) {
        assert!(l.clipped && matches!(l.content,LayerContent::Adjustment(_)));
        assert_eq!(l.name.as_str(),name);
    }
    assert_eq!(st.active_layer,Some(layers[4].id));
    assert!(app.session.undo());
    assert_eq!(app.session.active().unwrap().doc.layers.len(),2);
}

pub(super) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let mut w = std::mem::take(&mut app.delivery.workshop);
    if let Some((doc, rev, id, original, mut value)) = w.text.take() {
        let mut ok = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("station-normal-type")).show(ctx, |ui| {
            ui.heading(crate::i18n::station("编辑透视文字"));
            ui.weak(crate::i18n::station("确认后沿用原图层的变换与文字样式"));
            let field = ui.add(
                egui::TextEdit::multiline(&mut value)
                    .id(egui::Id::unique(("edit-station-text", doc, id.0)))
                    .font(egui::TextStyle::Heading)
                    .desired_width(480.)
                    .desired_rows(5),
            );
            if !field.has_focus() {
                field.request_focus();
            }
            ui.horizontal(|ui| {
                cancel = ui.button(crate::i18n::station("取消")).clicked();
                ok = ui.button(crate::i18n::station("确定")).clicked();
            });
        });
        if ok && original != value {
            if app.session.active().is_some_and(|s| s.doc.id.0 == doc && s.doc.layer(id) == Some(&rev)) {
                if let Err(e) = apply_text(app, id, &original, &value) {
                    app.delivery.message = e;
                    w.text = Some((doc, rev, id, original, value));
                }
            } else {
                app.delivery.message = crate::i18n::station("原文档发生变化，未修改文字").into();
            }
        } else if !ok && !cancel && !modal.should_close() {
            w.text = Some((doc, rev, id, original, value));
        }
    }
    if let Some((doc, mut v)) = w.color.take() {
        let mut ok = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("station-color-master")).show(ctx, |ui| {
            ui.heading(crate::i18n::station("调色大师"));
            ui.weak(crate::i18n::station("作为可编辑的调整图层组添加到当前文档"));
            for (i, name) in [crate::i18n::station("色温"), crate::i18n::station("色调"), crate::i18n::station("自然饱和度"), crate::i18n::station("饱和度"), crate::i18n::station("色相"), crate::i18n::station("色彩浓度"), crate::i18n::station("明度"), crate::i18n::station("亮度"), crate::i18n::station("对比度")].iter().enumerate()
            {
                let limit = if i == 4 { 180. } else { 100. };
                ui.add(egui::Slider::new(&mut v[i], -limit..=limit).integer().text(*name));
            }
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::station("重置")).clicked() {
                    v = [0.; 9];
                }
                cancel = ui.button(crate::i18n::station("取消")).clicked();
                ok = ui.button(crate::i18n::station("添加调整组")).clicked();
            });
        });
        if ok && app.session.active().is_some_and(|s| s.doc.id.0 == doc) {
            app.delivery.message = color_master(app, v).err().unwrap_or_default();
        } else if !cancel && !modal.should_close() {
            w.color = Some((doc, v));
        }
    }
    if w.component {
        let mut cmd = None;
        egui::Window::new(crate::i18n::station("创建与管理组件")).open(&mut w.component).resizable(false).show(ctx, |ui| {
            crate::export_dialog::studio::utility_escape(ui);
            let Some(l) = app.session.active().and_then(|s| s.doc.layer(s.active_layer?)) else {
                ui.label(crate::i18n::station("请选择图层"));
                return;
            };
            let link = links::link(l);
            ui.strong(format!(
                "{} · {}",
                l.name,
                match link {
                    None => crate::i18n::station("普通图层"),
                    Some((_, true)) => crate::i18n::station("母版"),
                    _ => crate::i18n::station("实例"),
                }
            ));
            for (i, title) in [crate::i18n::station("创建组件母版"), crate::i18n::station("创建关联实例"), crate::i18n::station("推回母版"), crate::i18n::station("从母版恢复"), crate::i18n::station("定位母版"), crate::i18n::station("解除关联")].iter().enumerate()
            {
                if match i {
                    0 => link.is_none(),
                    1 | 5 => link.is_some(),
                    _ => matches!(link, Some((_, false))),
                } && ui.button(*title).clicked()
                {
                    cmd = Some(i);
                }
            }
            ui.weak(crate::i18n::station("编辑母版后，关联实例会同步更新。"));
        });
        if let Some(i) = cmd {
            app.delivery.message = if i == 0 { create_component(app).map(|_| ()) } else { component(app, i) }.err().unwrap_or_default();
        }
    }
    app.delivery.workshop = w;
}

pub(crate) fn control(app: &mut PhotocraftApp, method: &str, p: &Value) -> Result<Value, String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let action = p["action"].as_str().unwrap_or("state");
    if method == "studio.component" && action == "state" {
        let items: Vec<_> = st.doc.walk().into_iter().filter_map(|(_, _, l)| {
            let (key, master) = links::link(l)?;
            Some(json!({"layer":l.id.0,"family":key.to_string(),"master":master,
                "symbol":if master {"❖"} else {"◇"}}))
        }).collect();
        return Ok(json!({"doc":st.doc.id.0,"revision":st.revision,"layer":st.active_layer.map(|l| l.0),
            "layout":st.active_layer.and_then(|id| st.doc.layer(id)).and_then(photocraft_engine::flow::settings),
            "selected":st.selected_layers().iter().map(|l|l.0).collect::<Vec<_>>(),"links":items}));
    }
    if p["doc"] != json!(st.doc.id.0) || p["revision"] != json!(st.revision) || p["confirm"] != true {
        return Err("请核对当前文档版本并确认操作".into());
    }
    if method == "studio.text.family" {
        let family = p["font"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or("需要字体家族")?;
        if !photocraft_text::shared().lock().unwrap_or_else(|e| e.into_inner()).fonts.has_family(family) {
            return Err("未安装该字体家族".into());
        }
        let mut args = json!({"font":family,"matchFamilyWeight":true});
        if let Some(ids) = p["layers"].as_array().filter(|v| !v.is_empty()) {
            if p.get("range").is_some() || !ids.iter().all(Value::is_u64) {return Err("请指定文字图层列表或单层文字范围".into())}
            args["layers"] = json!(ids);
        } else {
            args["layer"] = json!(p["layer"].as_u64().ok_or("需要文字图层")?);
            if let Some(range) = p.get("range") {
                let pair = range.as_array().filter(|a| a.len()==2 && a.iter().all(Value::is_u64)).ok_or("需要字符范围")?;
                if pair[0].as_u64() >= pair[1].as_u64() { return Err("字符范围为空".into()) }
                args["range"] = range.clone();
            }
        }
        return app.run("type.setStyle", args);
    }
    if st.active_layer.is_none() || p["layer"] != json!(st.active_layer.map(|l| l.0)) {
        return Err("请核对当前图层".into());
    }
    if method == "studio.layout.step" {
        let mut flow = st.active_layer.and_then(|id| st.doc.layer(id)).and_then(photocraft_engine::flow::settings).ok_or("请选中自动布局组")?;
        let n = p["steps"].as_i64().ok_or("需要滚轮格数")?.clamp(-100000,100000) as i32;
        let amount = n * if p["shift"] == true {10} else {1};
        let field = match p["field"].as_str() {
            Some("gap") if !flow.button => &mut flow.gap,
            Some("left") => &mut flow.pad[0],
            Some("top") => &mut flow.pad[1],
            Some("right") => &mut flow.pad[2],
            Some("bottom") => &mut flow.pad[3],
            _ => return Err("无效的布局字段".into()),
        };
        *field = (*field + amount).clamp(0, 100000);
        app.run("layer.flowSettings",json!(flow))?;
        return control(app, "studio.component", &json!({}));
    }
    match action {
        "create" => { create_component(app)?; }
        "instance" => component(app, 1)?,
        "push" => component(app, 2)?,
        "restore" => component(app, 3)?,
        "locate" => component(app, 4)?,
        "detach" => component(app, 5)?,
        _ => return Err("未知组件操作".into()),
    }
    control(app, "studio.component", &json!({}))
}
