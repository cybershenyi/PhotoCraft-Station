use photocraft_doc::LayerId;
use photocraft_engine::actions_cmds::ActionsExt;
use photocraft_engine::{
    Session,
    layer_multi_cmds::{layer_bounds, set_selection},
};
use serde_json::json;
fn doc() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width":800,"height":600})).unwrap();
    s
}
fn add(s: &mut Session, x: i32, y: i32, w: i32) -> LayerId {
    LayerId(s.execute("shape.create", json!({"kind":"rect","rect":[x,y,w,60],"fill":"#229966"})).unwrap()["layer"].as_u64().unwrap())
}
fn layout(s: &mut Session, ids: &[LayerId]) -> LayerId {
    set_selection(s, ids.to_vec(), Some(ids[0]), Some(ids[0])).unwrap();
    LayerId(s.execute("layer.flow", json!({})).unwrap()["layer"].as_u64().unwrap())
}
fn geom(s: &Session, id: LayerId) -> [i32; 4] {
    let r = layer_bounds(s.active().unwrap().doc.layer(id).unwrap()).unwrap();
    [r.x0, r.y0, r.x1, r.y1]
}
#[test]
fn copy_reflows_and_undo_does_not_move_the_anchor() {
    let mut s = doc();
    let a = add(&mut s, 70, 40, 90);
    let b = add(&mut s, 80, 130, 70);
    let g = layout(&mut s, &[a, b]);
    assert_eq!(s.active().unwrap().doc.layer(g).unwrap().children().unwrap()[1].id, a);
    s.execute("layer.translate", json!({"dx":120,"dy":60})).unwrap();
    let base = geom(&s, a);
    set_selection(&mut s, vec![b], Some(b), Some(b)).unwrap();
    s.execute("layer.duplicate", json!({})).unwrap();
    assert_eq!(geom(&s, a), base);
    let mut ys = s.active().unwrap().doc.layer(g).unwrap().children().unwrap().iter().map(|l| geom(&s, l.id)[1] - base[1]).collect::<Vec<_>>();
    ys.sort();
    assert_eq!(ys, vec![0, 90, 180]);
    assert!(s.undo());
    assert_eq!(geom(&s, b)[1] - base[1], 90);
    s.execute("layer.translate", json!({"dx":0,"dy":-1})).unwrap();
    assert_eq!(geom(&s, b)[1], base[1]);
}
#[test]
fn label_tracks_width() {
    let mut s = doc();
    let back = add(&mut s, 80, 40, 210);
    let word = LayerId(s.execute("type.create", json!({"text":"Go","x":150,"y":78,"size":22})).unwrap()["layer"].as_u64().unwrap());
    let g = layout(&mut s, &[back, word]);
    assert!(photocraft_engine::flow::settings(s.active().unwrap().doc.layer(g).unwrap()).unwrap().button);
    let old = geom(&s, back);
    s.execute("type.edit", json!({"layer":word.0,"text":"Go to next page"})).unwrap();
    let new = geom(&s, back);
    assert!(new[2] > old[2] && new[0] < old[0]);
    assert!(s.undo());
    assert_eq!(geom(&s, back), old);
}
#[test]
fn alpha_from_children_and_step_resume() {
    let mut s = doc();
    let a = add(&mut s, 70, 40, 90);
    let b = add(&mut s, 70, 130, 90);
    let g = layout(&mut s, &[a, b]);
    s.execute("select.loadSelection", json!({"channel":"transparency","layer":g.0,"groupAlpha":true})).unwrap();
    let mask = s.active().unwrap().doc.selection.as_ref().unwrap();
    assert!(mask.sample_channel(90, 80, 0) > 0.99);
    assert_eq!(mask.sample_channel(90, 115, 0), 0.);
    let i = s.execute("actions.record", json!({"name":"Flow"})).unwrap()["index"].as_u64().unwrap() as usize;
    for expanded in [false, true] {
        if expanded {
            s.execute("actions.record", json!({"action":i})).unwrap();
        }
        s.execute("layer.setExpanded", json!({"layer":g.0,"expanded":expanded})).unwrap();
        s.execute("actions.stop", json!({})).unwrap();
    }
    assert_eq!(s.actions().list.action(i).unwrap().steps.len(), 2);
}
#[test]
fn han_boundary_spacing() {
    let mut s = doc();
    let id = LayerId(s.execute("type.create", json!({"text":"2026年12月14日","x":80,"y":78,"size":30})).unwrap()["layer"].as_u64().unwrap());
    let width = |s: &Session| {
        let r = geom(s, id);
        r[2] - r[0]
    };
    let old = width(&s);
    s.execute("type.setStyle", json!({"mixedGap":40})).unwrap();
    let inc = width(&s) - old;
    assert!((57..=63).contains(&inc), "expected 5 gaps of 12px, got {inc}");
    assert!(s.undo());
    assert_eq!(width(&s), old);
}
#[test]
fn mixer_gesture() {
    let mut s = doc();
    let g = LayerId(s.execute("layer.studioMix", json!({"create":true,"values":[0,0,0,0,0,0,0,0,0]})).unwrap()["layer"].as_u64().unwrap());
    for v in [15, 35, 55] {
        s.execute("layer.studioMix", json!({"values":[v,0,0,0,0,0,0,0,0],"coalesce":"drag-1"})).unwrap();
    }
    let temp = |s: &Session| photocraft_engine::flow::mixer(s.active().unwrap().doc.layer(g).unwrap()).unwrap()[0];
    assert_eq!(temp(&s), 55.);
    assert!(s.undo());
    assert_eq!(temp(&s), 0.);
}
#[test]
fn name_review_is_atomic_and_revision_bound() {
    let mut s = doc();
    let a = add(&mut s, 50, 30, 60);
    let b = add(&mut s, 120, 30, 60);
    let st = s.active().unwrap();
    let params =
        json!({"doc":st.doc.id.0,"revision":st.revision,"changes":[[a.0,st.doc.layer(a).unwrap().name,"one"],[b.0,st.doc.layer(b).unwrap().name,"two"]]});
    s.execute("layer.reviewNames", params.clone()).unwrap();
    assert_eq!(s.active().unwrap().doc.layer(a).unwrap().name, "one");
    assert!(s.execute("layer.reviewNames", params).is_err());
    assert!(s.undo());
    assert_ne!(s.active().unwrap().doc.layer(b).unwrap().name, "two");
}

#[test]
fn button_repaints_outside_the_text_tiles() {
    let mut s = doc();
    let back = add(&mut s, 225, 40, 360);
    let word = LayerId(s.execute("type.create", json!({"text":"Go","x":389,"y":78,"size":22})).unwrap()["layer"].as_u64().unwrap());
    layout(&mut s, &[back, word]);
    for label in ["Go to next page", "Go"] {
        let old = geom(&s, back);
        s.execute("type.edit", json!({"layer":word.0,"text":label})).unwrap();
        let new = geom(&s, back);
        assert_ne!(old, new);
        if let Some(r) = s.active().unwrap().last_damage {
            assert!(r.x0 <= old[0].min(new[0]) && r.x1 >= old[2].max(new[2]), "incomplete damage {r:?}");
        }
    }
}
