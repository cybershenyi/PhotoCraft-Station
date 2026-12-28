use photocraft_doc::LayerId;
use photocraft_engine::{Session, layer_multi_cmds::layer_bounds};
use serde_json::json;

#[test]
fn copied_bitmap_keeps_its_own_cross_axis_offset() {
    photocraft_engine::install().unwrap();
    for vertical in [false, true] {
        let mut s = Session::new();
        s.execute("file.new", json!({"width":500,"height":500})).unwrap();
        let source = s.execute("layer.new.layer", json!({"name":"source"})).unwrap()["layer"].as_u64().unwrap();
        s.execute("select.rect", json!({"x":80,"y":80,"width":30,"height":30})).unwrap();
        s.execute("edit.fill", json!({"contents":"color","color":"#2184cd"})).unwrap();
        s.execute("select.deselect", json!({})).unwrap();
        let copy = s.execute("layer.new.layerViaCopy", json!({})).unwrap()["layer"].as_u64().unwrap();
        let (dx, dy) = if vertical { (0, 80) } else { (80, 0) };
        s.execute("layer.translate", json!({"dx":dx,"dy":dy})).unwrap();
        s.execute("layer.select", json!({"layer":source,"mode":"add"})).unwrap();
        let group = s.execute("layer.flow", json!({})).unwrap()["layer"].clone();
        s.execute("layer.select", json!({"layer":copy,"mode":"replace"})).unwrap();
        let positions = |s: &Session| [source, copy].map(|id| layer_bounds(s.active().unwrap().doc.layer(LayerId(id)).unwrap()).unwrap());
        let [a, b] = positions(&s);
        let (x, y) = if vertical { (-6, 0) } else { (0, -6) };
        s.execute("layer.translate", json!({"dx":x,"dy":y})).unwrap();
        assert_eq!(positions(&s), [a, b.translate(x, y)]);
        assert!(s.undo());
        assert_eq!(positions(&s), [a, b]);
        s.execute("layer.translate", json!({"dx":x,"dy":y})).unwrap();
        s.execute("layer.select", json!({"layer":group,"mode":"replace"})).unwrap();
        s.execute("layer.flowSettings", json!({"vertical":vertical,"gap":20,"align":[1,1],"pad":[0,0,0,0],"button":false})).unwrap();
        let [a, b] = positions(&s);
        assert_eq!(if vertical { b.x0 - a.x0 } else { b.y0 - a.y0 }, -6);
        assert_eq!(if vertical { b.y0 - a.y1 } else { b.x0 - a.x1 }, 20);
    }
}
