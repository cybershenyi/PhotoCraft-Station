use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use photocraft_doc::{LayerId, text::TextAlign};
use serde_json::json;

use super::vertical_align_buttons_tests::{HORIZONTAL, align_of, bar, lit, new_app};
use crate::PhotocraftApp;
use crate::app::framework::BuildApp;
use crate::state::Tool;

fn fixture() -> (Box<PhotocraftApp>, [LayerId; 3]) {
    let mut app = new_app(Tool::Type);
    let layers = ["left", "center", "right"].map(|align| {
        let made = app.run("type.create", json!({"text": align, "align": align, "x": 300, "y": 80})).unwrap();
        LayerId(made["layer"].as_u64().unwrap())
    });
    assert_eq!(layers.map(|id| align_of(&app, id)), [TextAlign::Left, TextAlign::Center, TextAlign::Right]);
    (app, layers)
}

fn select(app: &mut PhotocraftApp, layers: &[LayerId]) {
    for (index, layer) in layers.iter().enumerate() {
        let mode = if index == 0 { "replace" } else { "add" };
        app.run("layer.select", json!({"layer": layer.0, "mode": mode})).unwrap();
    }
}

fn paragraph_panel(app: Box<PhotocraftApp>) -> Harness<'static, Box<PhotocraftApp>> {
    let mut h = Harness::builder().with_size(egui::vec2(440.0, 520.0)).build_app(|ui, app| super::character_panel(app, ui, true), app);
    h.run_steps(4);
    h
}

fn pressed(h: &Harness<'static, Box<PhotocraftApp>>) -> Vec<&'static str> {
    HORIZONTAL.into_iter().filter(|label| lit(h, label)).collect()
}

#[test]
fn paragraph_panel_shows_the_bottommost_selected_text_alignment_in_either_selection_order() {
    let (app, [left, center, right]) = fixture();
    let mut h = paragraph_panel(app);
    for (layers, expected) in [
        (&[right][..], HORIZONTAL[2]),
        (&[left, center, right], HORIZONTAL[0]),
        (&[right, center, left], HORIZONTAL[0]),
        (&[center, right], HORIZONTAL[1]),
        (&[right, center], HORIZONTAL[1]),
        (&[right, left], HORIZONTAL[0]),
        (&[left, right], HORIZONTAL[0]),
        (&[center, left], HORIZONTAL[0]),
    ] {
        select(h.state_mut(), layers);
        h.run_steps(2);
        assert_eq!(pressed(&h), [expected], "layers selected in order {layers:?}");
    }

    let app = h.state_mut();
    app.run("layer.moveTo", json!({"layer": right.0, "target": left.0, "position": "below"})).unwrap();
    let raster = app.run("layer.new.layer", json!({"name": "Selected raster"})).unwrap();
    let raster = LayerId(raster["layer"].as_u64().unwrap());
    app.run("layer.moveTo", json!({"layer": raster.0, "target": right.0, "position": "below"})).unwrap();
    select(app, &[right, left, raster]);
    h.run_steps(2);
    assert_eq!(pressed(&h), [HORIZONTAL[2]], "after reordering, with a raster layer selected below both");
}

#[test]
fn pressing_the_shown_alignment_updates_every_selected_layer_in_one_undo_step() {
    let (mut app, [left, center, right]) = fixture();
    select(&mut app, &[right, left]);
    let mut h = paragraph_panel(app);
    let before = h.state().session.active().unwrap().history.past_len();

    h.get_by_label(HORIZONTAL[0]).click();
    h.run_steps(3);

    let layers = [left, center, right];
    assert_eq!(layers.map(|id| align_of(h.state(), id)), [TextAlign::Left, TextAlign::Center, TextAlign::Left]);
    assert_eq!(h.state().session.active().unwrap().history.past_len(), before + 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(layers.map(|id| align_of(h.state(), id)), [TextAlign::Left, TextAlign::Center, TextAlign::Right]);
}

#[test]
fn type_options_bar_shows_the_bottommost_alignment_for_mixed_layers() {
    let (mut app, layers) = fixture();
    select(&mut app, &layers);
    let h = bar(app);
    let on: Vec<_> = HORIZONTAL.into_iter().filter(|label| lit(&h, label)).collect();
    assert_eq!(on, [HORIZONTAL[0]], "the options bar shows the bottommost layer's alignment");
}

#[cfg(any(target_os = "macos", windows))]
fn has_button_fill(shape: &egui::Shape, button: egui::Rect) -> bool {
    match shape {
        egui::Shape::Vec(children) => children.iter().any(|child| has_button_fill(child, button)),
        egui::Shape::Rect(r) => r.fill.a() > 0 && r.rect.center().distance(button.center()) < 2.
            && r.rect.width() >= button.width() - 4. && r.rect.height() >= button.height() - 4.,
        _ => false,
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn station_character_alignment_clicks() {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let (mut app, [_, _, right]) = fixture();
        select(&mut app, &[right]);
        let mut h = Harness::builder().allow_missing_glyphs().with_theme(theme)
            .with_size(egui::vec2(300., 358.)).with_context_setup(crate::theme::install_fonts)
            .build_ui_state(|ui, app: &mut Box<PhotocraftApp>| super::character_panel(app, ui, false), app);
        h.run_steps(4);
        for (label, expected) in [("左对齐", TextAlign::Left), ("居中", TextAlign::Center), ("右对齐", TextAlign::Right)] {
            let name = crate::i18n::station(label);
            h.get_by_label(name).click();
            h.run_steps(3);
            assert_eq!(align_of(h.state(), right), expected);
            // Check the resting button. Hover can mask a missing selected background.
            h.hover_at(egui::pos2(1., 1.));
            h.run_steps(12);
            assert!(lit(&h, name));
            let button = h.get_by_label(name).rect();
            assert!(h.output().shapes.iter().any(|s| has_button_fill(&s.shape, button)), "{theme:?} {label} missing selected fill");
            if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
                h.render().unwrap().save(format!("{dir}/{theme:?}-{label}.png")).unwrap();
            }
        }
    }
}

#[test]
fn station_gateway_shift_a_button() {
    use photocraft_engine::{flow::settings, layer_multi_cmds::layer_bounds};
    for reverse in [false, true] {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", json!({"width":800,"height":600})).unwrap();
        let rect = |app: &mut PhotocraftApp| LayerId(app.run("shape.create", json!({"kind":"rect","rect":[80,40,210,60],"fill":"#229966"})).unwrap()["layer"].as_u64().unwrap());
        let text = |app: &mut PhotocraftApp| LayerId(app.run("type.create", json!({"text":"Go","x":400,"y":178,"size":22})).unwrap()["layer"].as_u64().unwrap());
        let (bg, label) = if reverse {
            let word = text(&mut app);
            (rect(&mut app), word)
        } else {
            (rect(&mut app), text(&mut app))
        };
        select(&mut app, &[bg, label]);
        let bounds = |app: &PhotocraftApp, id| layer_bounds(app.session.active().unwrap().doc.layer(id).unwrap()).unwrap();
        let initial = bounds(&app, bg);
        let original = bounds(&app, label);
        crate::canvas::testing::key(&mut app, egui::Key::A, egui::Modifiers::SHIFT);
        let st = app.session.active().unwrap();
        let g = st.doc.layer(st.active_layer.unwrap()).unwrap();
        assert!(settings(g).is_some_and(|f| f.button), "Shift+A failed to create a button");
        assert_eq!(g.children().unwrap()[0].id, bg);
        assert_eq!(initial, bounds(&app, bg));
        assert!(initial.contains_rect(&bounds(&app, label)));
        #[cfg(any(target_os = "macos", windows))]
        {
            use crate::export_dialog::studio::workshop::control;
            let mut params = control(&mut app,"studio.component",&json!({})).unwrap();
            let pad = params["layout"]["pad"][0].as_i64().unwrap();
            params["confirm"] = json!(true);
            params["field"] = json!("left");
            params["steps"] = json!(1);
            params["shift"] = json!(true);
            let result = control(&mut app,"studio.layout.step",&params).unwrap();
            assert_eq!(result["layout"]["pad"][0],pad+10);
            assert!(control(&mut app,"studio.layout.step",&params).is_err());
            assert!(app.session.undo());
        }
        app.run("type.edit", json!({"layer":label.0,"text":"Go to next page"})).unwrap();
        let wider = bounds(&app, bg);
        assert!(wider.x0 < initial.x0 && wider.x1 > initial.x1);
        assert!(app.session.undo());
        assert_eq!(initial, bounds(&app, bg));
        assert!(app.session.undo());
        assert_eq!(original, bounds(&app, label));
    }
}

#[test]
fn station_weight_mixed_layers_and_range() {
    let (mut app, ids) = fixture();
    if !photocraft_text::shared().lock().unwrap().fonts.has_family("MiSans") {
        eprintln!("MiSans fixture unavailable");
        return;
    }
    for (id, w) in ids.iter().zip([400,600,700]) {
        app.run("type.setStyle", json!({"layer":id.0,"weight":w})).unwrap();
    }
    app.run("type.setStyle", json!({"layer":ids[2].0,"range":[1,3],"weight":900})).unwrap();
    select(&mut app,&ids);
    super::defaults::apply(&mut app,json!({"font":"MiSans","matchFamilyWeight":true}),None);
    let weights = |app: &PhotocraftApp, id| {
        let photocraft_doc::LayerContent::Text(t) = &app.session.active().unwrap().doc.layer(id).unwrap().content else {panic!()};
        t.char_runs().iter().map(|r| {
            assert_eq!(r.style.font_family,"MiSans");
            assert!(!r.style.faux_bold);
            eprintln!("matched {} {}",r.style.font_style,r.style.weight);
            r.style.font_style.clone()
        }).collect::<Vec<_>>()
    };
    assert_eq!(ids.map(|id|weights(&app,id)), [vec!["Regular"],vec!["Semibold"],vec!["Bold","Heavy","Bold"]]);
    app.run("type.setStyle",json!({"layer":ids[2].0,"range":[0,3],"font":"MiSans","fontStyle":"Regular"})).unwrap();
    assert_eq!(weights(&app,ids[2]),vec!["Regular","Bold"]);
    #[cfg(any(target_os = "macos", windows))]
    {
        use crate::export_dialog::studio::workshop::control;
        let mut params = control(&mut app,"studio.component",&json!({})).unwrap();
        params["confirm"]=json!(true);
        params["font"]=json!("MiSans");
        params["layer"]=json!(ids[2].0);
        params["range"]=json!([1,4]);
        control(&mut app,"studio.text.family",&params).unwrap();
        assert_eq!(weights(&app,ids[2]),vec!["Regular","Bold"]);
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn station_component_copy_color() {
    use crate::export_dialog::studio::workshop::control;
    let (mut app, ids) = fixture();
    select(&mut app, &ids[..2]);
    let invoke = |app: &mut PhotocraftApp, action: &str| {
        let mut params = control(app, "studio.component", &json!({})).unwrap();
        params["action"] = json!(action);
        params["confirm"] = json!(true);
        control(app,"studio.component",&params).unwrap()
    };
    let state = invoke(&mut app, "create");
    let master = LayerId(state["layer"].as_u64().unwrap());
    app.run("layer.duplicate",json!({"layer":master.0})).unwrap();
    let state = invoke(&mut app, "state");
    let child = LayerId(state["layer"].as_u64().unwrap());
    assert_ne!(master,child);
    assert_eq!(state["links"][0]["symbol"],"❖");
    assert_eq!(state["links"][1]["symbol"],"◇");
    let color = |app: &PhotocraftApp, group| {
        let l=&app.session.active().unwrap().doc.layer(group).unwrap().children().unwrap()[0];
        let photocraft_doc::LayerContent::Text(t)=&l.content else {panic!()};
        t.char_runs()[0].style.color
    };
    let initial=color(&app,child);
    let label=app.session.active().unwrap().doc.layer(master).unwrap().children().unwrap()[0].id;
    app.run("type.setStyle",json!({"layer":label.0,"color":"#cc4400"})).unwrap();
    assert_ne!(initial,color(&app,master));
    assert_eq!(color(&app,master),color(&app,child));
    select(&mut app,&[child]);
    assert_eq!(invoke(&mut app,"locate")["layer"],master.0);
    assert_eq!(invoke(&mut app,"instance")["links"].as_array().unwrap().len(),3);
    assert_eq!(invoke(&mut app,"detach")["links"].as_array().unwrap().len(),2);
}

#[test]
fn station_flow_copy() {
    use photocraft_engine::layer_multi_cmds::layer_bounds;
    for vertical in [false,true] {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", json!({"width":800,"height":600})).unwrap();
        let ids=[0,1].map(|i|{
            let (x,y)=if vertical {(80,50+i*90)} else {(80+i*110,50)};
            LayerId(app.run("shape.create",json!({"kind":"rect","rect":[x,y,60,40],"fill":"#229966"})).unwrap()["layer"].as_u64().unwrap())
        });
        select(&mut app,&ids);
        crate::canvas::testing::key(&mut app,egui::Key::A,egui::Modifiers::SHIFT);
        select(&mut app,&ids[..1]);
        let count=app.session.active().unwrap().history.past_len();
        app.run("layer.new.layerViaCopy",json!({})).unwrap();
        let st=app.session.active().unwrap();
        assert_eq!(st.history.past_len(),count+1);
        let copy=st.active_layer.unwrap();
        let group=photocraft_engine::flow::parent(&st.doc,ids[0]).unwrap();
        let rows=group.children().unwrap().iter().rev().map(|l|l.id).collect::<Vec<_>>();
        assert_eq!(rows,[ids[0],copy,ids[1]]);
        let positions=rows.iter().map(|id|layer_bounds(st.doc.layer(*id).unwrap()).unwrap()).collect::<Vec<_>>();
        assert!(positions.windows(2).all(|r|if vertical {r[0].y1<=r[1].y0}else{r[0].x1<=r[1].x0}));
        assert!(app.session.undo());
        assert!(app.session.active().unwrap().doc.layer(copy).is_none());
    }
}
