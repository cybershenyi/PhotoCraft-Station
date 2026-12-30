//! Reflow in the same document transaction as the edit. Child order in the tree
//! is back to front; the visual order, like the Layers panel, is its reverse.
use crate::{EngineError, Result, Session, damage::layer_bounds};
use photocraft_doc::{Document, Layer, LayerContent, LayerId, LiveShape, text::TextAlign};
use photocraft_geom::Rect;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Flow {
    pub vertical: bool,
    pub gap: i32,
    pub align: [i32; 2],
    pub pad: [i32; 4],
    pub button: bool,
}
const KEY: [u8; 4] = *b"PcFL";
pub fn settings(l: &Layer) -> Option<Flow> {
    let bytes = &l.psd_blocks.iter().find(|(k, _)| *k == KEY)?.1;
    if bytes.len() > 512 {
        return None;
    }
    // PSD additional-layer blocks may include the even-byte padding in their length.
    let flow: Flow = serde_json::from_slice(bytes.strip_suffix(&[0]).unwrap_or(bytes)).ok()?;
    flow.valid().then_some(flow)
}
impl Flow {
    fn valid(&self) -> bool {
        (0..=100000).contains(&self.gap) && self.align.iter().all(|a| (0..=2).contains(a)) && self.pad.iter().all(|x| (0..=100000).contains(x))
    }
    fn write(&self, l: &mut Layer) -> Result<()> {
        if !self.valid() {
            return Err(EngineError::Other("Invalid layout settings".into()));
        }
        let mut bytes = serde_json::to_vec(self).map_err(|e| EngineError::Other(e.to_string()))?;
        if bytes.len() % 2 != 0 {
            bytes.push(b' ');
        }
        l.psd_blocks.retain(|(k, _)| *k != KEY);
        l.psd_blocks.push((KEY, Arc::new(bytes)));
        Ok(())
    }
}
// A manual nudge belongs to the child, not the group's alignment. Keep the
// logical frame independent of overhang so repeated reflows never drift.
const NUDGE: [u8; 4] = *b"PcFO";

fn cross_offset(l: &Layer, vertical: bool) -> i32 {
    let Some((_, bytes)) = l.psd_blocks.iter().find(|(key, _)| *key == NUDGE) else { return 0 };
    let Ok(data) = <[u8; 8]>::try_from(bytes.as_slice()) else { return 0 };
    let [a,b,c,d,e,f,g,h] = data;
    i32::from_le_bytes(if vertical { [a,b,c,d] } else { [e,f,g,h] }).clamp(-1_000_000, 1_000_000)
}

pub(crate) fn nudge(l: &mut Layer, vertical: bool, delta: i32) -> Result<()> {
    let mut offsets = [cross_offset(l, true), cross_offset(l, false)];
    let value = &mut offsets[usize::from(!vertical)];
    *value = value.checked_add(delta).filter(|v| v.unsigned_abs() <= 1_000_000)
        .ok_or_else(|| EngineError::Other("微调距离超出范围".into()))?;
    l.psd_blocks.retain(|(key, _)| *key != NUDGE);
    if offsets != [0, 0] {
        let bytes = offsets.into_iter().flat_map(i32::to_le_bytes).collect();
        l.psd_blocks.push((NUDGE, Arc::new(bytes)));
    }
    Ok(())
}

fn bounds(l: &Layer) -> Option<Rect> {
    if !l.visible {
        return None;
    }
    if let Some(c) = l.children() {
        let layout = settings(l).filter(|f| !f.button);
        let r = c.iter().filter_map(|child| {
            let rect = bounds(child)?;
            let Some(f) = layout else { return Some(rect) };
            let shift = -cross_offset(child, f.vertical);
            Some(if f.vertical { rect.translate(shift, 0) } else { rect.translate(0, shift) })
        }).reduce(|a, b| a.union(&b))?;
        if let Some(f) = layout {
            let [a, b, c, d] = f.pad;
            return Some(Rect { x0: r.x0.saturating_sub(a), y0: r.y0.saturating_sub(b), x1: r.x1.saturating_add(c), y1: r.y1.saturating_add(d) });
        }
        return Some(r);
    }
    layer_bounds(l)
}
fn start(r: Rect, v: bool) -> i32 {
    if v { r.y0 } else { r.x0 }
}
fn end(r: Rect, v: bool) -> i32 {
    if v { r.y1 } else { r.x1 }
}
fn extent(r: Rect, v: bool) -> i32 {
    end(r, v).saturating_sub(start(r, v))
}
// PSD rectangles can have just a vector path and no live shape metadata.
fn rectangle(layer: &Layer) -> Option<LiveShape> {
    let LayerContent::Shape(sh) = &layer.content else { return None };
    if let Some(live) = &sh.live {
        return matches!(live, LiveShape::Rect { .. }).then(|| live.clone());
    }
    let [path] = sh.path.subpaths.as_slice() else { return None };
    if sh.path.inverted || !path.closed || path.op != photocraft_doc::PathOp::Combine {
        return None;
    }
    let [a, b, c, d] = path.knots.as_slice() else { return None };
    if path.knots.iter().any(|k| k.in_ctrl != k.anchor || k.out_ctrl != k.anchor) {
        return None;
    }
    let [a, b, c, d] = [a, b, c, d].map(|k| k.anchor);
    let horizontal = a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x;
    let vertical = a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y;
    if !(horizontal || vertical) || a.x == c.x || a.y == c.y {
        return None;
    }
    Some(LiveShape::Rect { rect: [a.x.min(c.x), a.y.min(c.y), (a.x-c.x).abs(), (a.y-c.y).abs()], radii: [0.; 4] })
}
pub fn is_button_pair(a: &Layer, b: &Layer) -> bool {
    let rect = |l: &Layer| rectangle(l).is_some();
    (rect(a) && matches!(b.content, LayerContent::Text(_))) || (rect(b) && matches!(a.content, LayerContent::Text(_)))
}
fn button(l: &Layer) -> Option<(usize, usize)> {
    let c = l.children()?;
    if c.len() != 2 || !is_button_pair(&c[0], &c[1]) {
        return None;
    }
    let t = usize::from(matches!(c[1].content, LayerContent::Text(_)));
    Some((t, 1 - t))
}
pub(crate) fn init(g: &mut Layer) -> Result<()> {
    g.label = photocraft_doc::LabelColor::Blue;
    let pair = button(g);
    let c = g.children_mut().ok_or_else(|| EngineError::Other("Expected group".into()))?;
    for child in c.iter_mut() {
        child.psd_blocks.retain(|(key, _)| *key != NUDGE);
    }
    let mut boxes: Vec<_> = c.iter().filter_map(bounds).collect();
    if boxes.len() < 2 || c.iter().any(|x| x.clipped || x.locks.position || x.locks.all) {
        return Err(EngineError::Other("Select at least two visible, unlocked layers without clipping".into()));
    }
    let mut f = Flow { vertical: true, gap: 0, align: [1, 1], pad: [0; 4], button: false };
    if let Some((t, b)) = pair {
        let (r, s) = (boxes[t], boxes[b]);
        // The selected rectangle is the background, even when the label starts outside it.
        let dx = (extent(s, false) - extent(r, false)).max(0);
        let dy = (extent(s, true) - extent(r, true)).max(0);
        f.pad = [dx / 2, dy / 2, dx - dx / 2, dy - dy / 2];

        let live = rectangle(&c[b]);
        if let LayerContent::Shape(sh) = &mut c[b].content {
            sh.live = live;
        }
        f.button = true;
        if b != 0 {
            c.swap(t, b)
        }
        g.name = "自适应按钮".into();
        return f.write(g);
    }
    let span = |v| {
        let (mut a, mut b) = (i64::MAX, i64::MIN);
        for r in &boxes {
            let mid = i64::from(start(*r, v)) + i64::from(end(*r, v));
            a = a.min(mid);
            b = b.max(mid)
        }
        b - a
    };
    let v = span(true) >= span(false);
    f.vertical = v;
    // Infer cross-axis alignment from the nearest common edge or centre.
    // Double coordinates keep half-pixel centres exact. Favour centre on ties.
    let spread = |a: i32| {
        let mut range = (i64::MAX, i64::MIN);
        for r in &boxes {
            let pos = i64::from(start(*r, !v)) * (2 - i64::from(a)) + i64::from(end(*r, !v)) * i64::from(a);
            range.0 = range.0.min(pos);
            range.1 = range.1.max(pos);
        }
        range.1 - range.0
    };
    f.align[usize::from(!v)] = [1, 0, 2].into_iter().min_by_key(|&a| spread(a)).unwrap_or(1);
    let text_align = |l: &Layer| {
        if let LayerContent::Text(t) = &l.content {
            Some(match t.paragraphs.first().map(|p| p.style.align).unwrap_or_default() {
                TextAlign::Right => 2,
                TextAlign::Center => 1,
                _ => 0,
            })
        } else {
            None
        }
    };
    if let Some(a) = text_align(&c[0])
        && c.iter().all(|l| text_align(l) == Some(a))
    {
        f.align[0] = a
    }
    if v {
        f.align[1] = 0
    }
    boxes.sort_by_key(|r| start(*r, v));
    c.sort_by_key(|l| std::cmp::Reverse(bounds(l).map(|r| start(r, v))));
    let mut gaps: Vec<_> = boxes.windows(2).map(|p| start(p[1], v).saturating_sub(end(p[0], v)).max(0)).collect();
    gaps.sort_unstable();
    let mid = gaps.len() / 2;
    f.gap = gaps[mid].midpoint(gaps[(gaps.len() - 1) / 2]).min(100000);
    f.write(g)
}
pub fn parent(doc: &Document, id: LayerId) -> Option<&Layer> {
    let path = doc.path_of(id)?;
    doc.layer_at(path.split_last()?.1).filter(|g| settings(g).is_some())
}
/// The layer list and the visual flow both run in reverse storage order.
pub fn copy_follows(doc:&Document,id:LayerId)->bool {
    parent(doc,id).and_then(settings).is_some_and(|f| !f.button)
}
pub fn configure(s: &mut Session, p: &Value) -> Result<Value> {
    let id = s.active().and_then(|d| d.active_layer).ok_or(EngineError::NoDocument)?;
    let f: Flow = serde_json::from_value(p.clone()).map_err(|e| EngineError::Other(e.to_string()))?;
    s.edit("Layout settings", |doc, _| {
        let g = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        if settings(g).is_none_or(|old| old.button != f.button) {
            return Err(EngineError::Other("Select a layout group".into()));
        }
        f.write(g)
    })?;
    Ok(json!({"layer":id.0}))
}
fn offset(size: i32, alignment: i32) -> i32 {
    match alignment {
        2 => size,
        1 => size.div_euclid(2),
        _ => 0,
    }
}
fn shift(doc: &Document, l: &mut Layer, r: Rect, x: i32, y: i32) {
    if (x, y) != (r.x0, r.y0) {
        let (dx, dy) = (x.saturating_sub(r.x0), y.saturating_sub(r.y0));
        crate::cmd::translate_layer(doc, l, dx, dy);
        crate::vector_cmds::translate_vectors(doc, l, f64::from(dx), f64::from(dy))
    }
}
fn layout(doc: &Document, g: &mut Layer, old: Option<&Layer>, f: Flow) {
    let Some(frame) = old.and_then(bounds).or_else(|| bounds(g)) else { return };
    let Some(c) = g.children_mut() else { return };
    if c.iter().any(|x| x.clipped || x.locks.all || x.locks.position) {
        return;
    }
    let [left, top, right, bottom] = f.pad;
    let frame = if f.button && old.is_none() {
        c.first().and_then(bounds).unwrap_or(frame)
    } else {
        frame
    };
    let anchor = |w, h| (frame.x0 + offset(extent(frame, false) - w, f.align[0]), frame.y0 + offset(extent(frame, true) - h, f.align[1]));
    if f.button && c.len() == 2 && matches!(c[1].content, LayerContent::Text(_)) {
        let Some(r) = bounds(&c[1]) else { return };
        let w = extent(r, false) + left + right;
        let h = extent(r, true) + top + bottom;
        let (x, y) = anchor(w, h);
        if let LayerContent::Shape(sh) = &mut c[0].content
            && let Some(LiveShape::Rect { rect, .. }) = &mut sh.live
        {
            let target = [x as f64, y as f64, w as f64, h as f64];
            if *rect != target {
                *rect = target;
                if let Some(live) = &sh.live {
                    sh.path = photocraft_vector::shapes::live_path(live)
                }
                sh.psd_raw = None;
                crate::vector_cmds::refresh_shape(doc, sh);
            }
            shift(doc, &mut c[1], r, x + left, y + top);
        }
        return;
    }
    let v = f.vertical;
    let visible: Vec<_> = c.iter().enumerate().rev().filter_map(|(i, l)| Some((i, bounds(l)?))).collect();
    if visible.is_empty() {
        return;
    }
    let len = visible.iter().map(|(_, r)| i64::from(extent(*r, v))).sum::<i64>() + i64::from(f.gap) * (visible.len() as i64 - 1);
    if len > 1_000_000 {
        return;
    }
    let cross = visible.iter().map(|(_, r)| extent(*r, !v)).max().unwrap_or(0);
    let (w, h) = if v { (cross, len as i32) } else { (len as i32, cross) };
    let (x, y) = anchor(w + left + right, h + top + bottom);
    let mut at = 0;
    for (i, r) in visible {
        let off = offset(cross - extent(r, !v), f.align[usize::from(!v)]) + cross_offset(&c[i], v);
        let (dx, dy) = if v { (off, at) } else { (at, off) };
        shift(doc, &mut c[i], r, x + left + dx, y + top + dy);
        at += extent(r, v) + f.gap;
    }
}
pub fn reflow(before: &Document, doc: &mut Document) -> bool {
    fn visit(before: &Document, layers: &mut [Layer]) -> bool {
        let mut reflowed = false;
        for g in layers.iter_mut().filter(|l| l.is_group()) {
            if let Some(children) = g.children_mut() {
                reflowed |= visit(before, children);
            }
            let Some(f) = settings(g) else { continue };
            let old = before.layer(g.id);
            if let Some(prev) = old
                && settings(prev) == Some(f)
                && let (Some(a), Some(b)) = (prev.children(), g.children())
                && a.len() == b.len()
            {
                // A common displacement is a move of the container itself.
                let mut delta = None;
                if a.iter().zip(b).all(|(u, v)| {
                    if u.id != v.id {
                        return false;
                    }
                    match (bounds(u), bounds(v)) {
                        (None, None) => true,
                        (Some(r), Some(s)) if r.size() == s.size() => {
                            let d = (s.x0 - r.x0, s.y0 - r.y0);
                            *delta.get_or_insert(d) == d
                        }
                        _ => false,
                    }
                }) {
                    continue;
                }
            }
            layout(before, g, old, f);
            reflowed = true;
        }
        reflowed
    }
    visit(before, &mut doc.layers)
}

/// A pass-through stack uses native adjustment records, including after PSD round trips.
pub fn mixer(layer: &Layer) -> Option<[f32; 9]> {
    use photocraft_doc::Adjustment::*;
    let [a, b, c] = layer.children()? else { return None };
    let LayerContent::Adjustment(Vibrance { temperature, tint, vibrance, saturation, .. }) = &a.content else { return None };
    let LayerContent::Adjustment(HueSaturation { hue, saturation: second, lightness, .. }) = &b.content else { return None };
    let LayerContent::Adjustment(BrightnessContrast { brightness, contrast, .. }) = &c.content else { return None };
    Some([*temperature, *tint, *vibrance, *saturation, *hue, *second, *lightness, *brightness, *contrast])
}
pub fn mix(s: &mut Session, p: &Value) -> Result<Value> {
    use photocraft_doc::Adjustment::*;
    let values: [f32; 9] = serde_json::from_value(p["values"].clone()).map_err(|_| EngineError::Other("Expected nine controls".into()))?;
    for (n, v) in values.iter().enumerate() {
        let (a, b) = match n {
            4 => (-180., 180.),
            7 => (-150., 150.),
            8 => (-50., 100.),
            _ => (-100., 100.),
        };
        if !(a..=b).contains(v) {
            return Err(EngineError::Other("Value outside mixer range".into()));
        }
    }
    let [temperature, tint, vibrance, saturation, hue, second, lightness, brightness, contrast] = values;
    let id = s.edit("Color mixer", |doc, active| {
        if p["create"] == true {
            let stack = vec![
                Layer::new("白平衡与自然饱和度", LayerContent::Adjustment(Vibrance { temperature, tint, vibrance, saturation, use_legacy: false })),
                Layer::new(
                    "色相与饱和度",
                    LayerContent::Adjustment(HueSaturation {
                        hue,
                        saturation: second,
                        lightness,
                        colorize: false, inactive: None,
                        ranges: photocraft_doc::adjust::HueRange::defaults(),
                    }),
                ),
                Layer::new("亮度与对比度", LayerContent::Adjustment(BrightnessContrast { brightness, contrast, legacy: false })),
            ];
            if p["clipToCurrent"] == true {
                // Layer order is bottom to top. All three share the original
                // clipping base, parent and undo step and remain native adjustments.
                let mut anchor = active.ok_or_else(|| EngineError::Other("请先选中要调色的图层".into()))?;
                if doc.layer(anchor).is_none() { return Err(EngineError::NoLayer(anchor)); }
                for mut layer in stack {
                    layer.clipped = true;
                    anchor = doc.insert_above(Some(anchor), layer);
                }
                *active = Some(anchor);
                return Ok(anchor);
            }
            // Existing recorded actions can still create and edit a legacy mixer.
            if doc.max_group_depth() > 80 {
                return Err(EngineError::Other("Too many nested groups".into()));
            }
            let group = Layer::group("调色大师", stack);
            let id = doc.insert_above(*active, group);
            *active = Some(id);
            return Ok(id);
        }
        let id = active.ok_or(EngineError::NoDocument)?;
        let group = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        if mixer(group).is_none() || group.locks.all {
            return Err(EngineError::Other("Select an editable mixer".into()));
        }
        for l in group.children_mut().into_iter().flatten() {
            if l.locks.all {
                return Err(EngineError::Other("Adjustment is locked".into()));
            }
            match &mut l.content {
                LayerContent::Adjustment(Vibrance { temperature: a, tint: b, vibrance: c, saturation: d, .. }) => {
                    *a = temperature;
                    *b = tint;
                    *c = vibrance;
                    *d = saturation;
                }
                LayerContent::Adjustment(HueSaturation { hue: a, saturation: b, lightness: c, .. }) => {
                    *a = hue;
                    *b = second;
                    *c = lightness;
                }
                LayerContent::Adjustment(BrightnessContrast { brightness: a, contrast: b, .. }) => {
                    *a = brightness;
                    *b = contrast;
                }
                _ => {}
            }
        }
        Ok(id)
    })?;
    Ok(json!({"layer":id.0}))
}

/// Only existing, unlocked layers in this exact revision may be renamed.
pub fn apply_names(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.active().ok_or(EngineError::NoDocument)?;
    if p["doc"].as_u64() != Some(st.doc.id.0) || p["revision"].as_u64() != Some(st.revision) {
        return Err(EngineError::Other("Document changed. Review again.".into()));
    }
    let changes: Vec<(u64, String, String)> = serde_json::from_value(p["changes"].clone()).map_err(|_| EngineError::Other("Invalid rename list".into()))?;
    if changes.is_empty() || changes.len() > 1024 {
        return Err(EngineError::Other("Invalid number of changes".into()));
    }
    s.edit("Review layer names", |doc, _| {
        for (id, old, new) in &changes {
            let l = doc.layer_mut(LayerId(*id)).ok_or(EngineError::NoLayer(LayerId(*id)))?;
            if l.locks.all || &l.name != old || new.trim().is_empty() || new.chars().count() > 100 || new.chars().any(char::is_control) {
                return Err(EngineError::Other("Check the proposed names and layer locks".into()));
            }
            l.name = new.trim().to_string();
        }
        if p["group"] == true {
            let mut end = doc.layers.len();
            while end > 1 {
                let qualifies = |i: usize| {
                    let l = &doc.layers[i];
                    !l.locks.all
                        && !l.locks.position
                        && !l.clipped
                        && l.children().is_none()
                        && !doc.is_background(l.id)
                        && !doc.layers.get(i + 1).is_some_and(|l| l.clipped)
                        && changes.iter().any(|(id, _, _)| *id == l.id.0)
                };
                let mut first = end - 1;
                if qualifies(first) {
                    while first > 0 && qualifies(first - 1) && doc.layers[first - 1].content.kind_name() == doc.layers[end - 1].content.kind_name() {
                        first -= 1;
                    }
                }
                if end - first > 1 {
                    let name = format!("{}  ·  {}", doc.layers[first].name, end - first);
                    let stack = doc.layers.drain(first..end).collect();
                    let group = Layer::group(name, stack);
                    doc.layers.insert(first, group);
                }
                end = first;
            }
        }
        Ok(())
    })?;
    Ok(json!({"count":changes.len()}))
}

/// A normalized quad follows a text edit even if it changes the glyph bounds.
pub fn perspective(s: &mut Session, p: &Value) -> Result<Value> {
    use photocraft_compose::studio_surface as fx;
    let st = s.active().ok_or(EngineError::NoDocument)?;
    let bad = || EngineError::Other("请选择可编辑文字层，四角不可交叉".into());
    let q: fx::Quad = serde_json::from_value(p["quad"].clone()).map_err(|_| bad())?;
    let ids = match p.get("layers") {
        None => st.selected_layers().to_vec(),
        Some(v) => v.as_array().ok_or_else(bad)?.iter().map(|a| a.as_u64().map(LayerId).ok_or_else(bad)).collect::<Result<Vec<_>>>()?,
    };
    if ids.is_empty() || ids.len() > 256 || !fx::valid(q) {
        return Err(bad());
    }
    s.edit("Type perspective", |doc, _| {
        for &id in &ids {
            crate::type_cmds::check_text_unlocked(doc, id)?;
            if doc.effective_locks(id).position || !fx::set_quad(doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?, q) {
                return Err(bad());
            }
        }
        Ok(())
    })?;
    Ok(json!({"count":ids.len()}))
}
/// Commit a photo to a shape as an editable paint rather than rasterizing its outline.
pub fn picture(s: &mut Session, p: &Value) -> Result<Value> {
    use base64::Engine as _;
    use photocraft_compose::studio_surface as fx;
    let bad = || EngineError::Other("请选择可编辑形状，并使用 4096 像素以内的图片".into());
    let id = LayerId(p["layer"].as_u64().ok_or_else(bad)?);
    let stroke = p["stroke"] == true;
    let remove = p["remove"] == true;
    let bytes = if let Some(v) = p["rgba"].as_str() {
        if v.len() > 90_000_000 {
            return Err(bad());
        }
        Some(base64::engine::general_purpose::STANDARD.decode(v).map_err(|_| bad())?)
    } else {
        None
    };
    s.edit("Shape image paint", |doc, _| {
        let locked = doc.effective_locks(id);
        if locked.all || locked.pixels {
            return Err(bad());
        }
        let mut layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?.clone();
        if !matches!(layer.content, LayerContent::Shape(_)) {
            return Err(bad());
        }
        if remove {
            if !fx::set_photo(&mut layer, stroke, None) {
                return Err(bad());
            }
        } else {
            let dims = |key: &str| p[key].as_u64().and_then(|v| u32::try_from(v).ok()).ok_or_else(bad);
            let src = doc.layer(id).ok_or_else(bad)?;
            let mut img = if let Some(data) = &bytes {
                fx::Photo { width: dims("width")?, height: dims("height")?, data, options: [1., 0., 0., 0., 0.], tint: [0; 3] }
            } else {
                fx::photo(src, stroke).ok_or_else(bad)?
            };
            if let Some(v) = p.get("tint") {
                img.tint = serde_json::from_value(v.clone()).map_err(|_| bad())?;
            }
            if let Some(v) = p.get("options") {
                img.options = serde_json::from_value(v.clone()).map_err(|_| bad())?;
            }
            if !fx::set_photo(&mut layer, stroke, Some(img)) {
                return Err(bad());
            }
            if let LayerContent::Shape(sh) = &mut layer.content {
                if stroke && sh.stroke.is_none() {
                    sh.stroke = Some(Default::default());
                }
                if !stroke && sh.fill.is_none() {
                    sh.fill = Some(photocraft_doc::Fill::Solid(photocraft_color::Color::BLACK));
                }
                crate::vector_cmds::refresh_shape(doc, sh);
            }
        }
        *doc.layer_mut(id).ok_or_else(bad)? = layer;
        Ok(())
    })?;
    Ok(json!({"layer":id.0}))
}

/// Replace each layer's changed span in a single history item, with the same
/// text run boundary rules as direct typing. A stale preview is never applied.
pub fn batch_text(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.active().ok_or(EngineError::NoDocument)?;
    let stale = || EngineError::Other("文字已变化，请刷新文案列表".into());
    if p["doc"].as_u64() != Some(st.doc.id.0) || p["revision"].as_u64() != Some(st.revision) {
        return Err(stale());
    }
    let rows: Vec<(u64, String, String)> = serde_json::from_value(p["changes"].clone()).map_err(|_| stale())?;
    if rows.is_empty() || rows.len() > 1024 || rows.iter().any(|(_, _, t)| t.len() > 128 * 1024 || t.contains('\0')) {
        return Err(stale());
    }
    s.edit("Batch text", |doc, _| {
        let dpi = doc.resolution_dpi;
        for (id, before, after) in &rows {
            let id = LayerId(*id);
            crate::type_cmds::check_text_unlocked(doc, id)?;
            let fmt = doc.pixel_format();
            let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
            let LayerContent::Text(t) = &mut l.content else { return Err(stale()) };
            if &t.text != before {
                return Err(stale());
            }
            let normalized = crate::type_cmds::norm_text(after);
            let (a, b, span) = crate::type_cmds::changed_span(&t.text, &normalized);
            crate::type_cmds::replace_text(t, a, b, span);
            crate::type_cmds::refresh_at(dpi, fmt, t);
        }
        Ok(())
    })?;
    Ok(json!({"count":rows.len()}))
}

/// One edit per stack replacement or cross-layer transfer. The underlying
/// bitmap, type, group and Photoshop smart-object representation stay intact.
fn into_native_filter(f: photocraft_compose::studio_filters::Filter) -> Result<photocraft_doc::SmartFilter> {
    use photocraft_compose::studio_filters as fx;
    let native = || fx::COMMANDS[f.kind as usize];
    let precise = f64::from(f.radius) / 10.;
    let (command, params) = match f.kind {
        fx::RIPPLE => (native(), json!({"amount":f.amount,"size":match f.radius {1=>"small",3=>"large",_=>"medium"}})),
        fx::USM => (native(), json!({"amount":f.amount,"threshold":f.threshold,"radius":precise})),
        fx::SMART => (native(), json!({"amount":f.amount,"reduceNoise":f.threshold,"radius":precise})),
        fx::HIGH_PASS => (native(), json!({"radius":precise})),
        fx::BOX_BLUR => (native(), json!({"radius":f.radius})),
        fx::DUST | fx::SURFACE => (native(), json!({"radius":f.radius,"threshold":f.threshold})),
        fx::EMBOSS => (native(), json!({"angle":f.angle,"height":f.radius,"amount":f.amount})),
        fx::MINIMUM | fx::MAXIMUM => (native(), json!({"radius":f.radius,"preserve":if f.threshold==1 {"roundness"} else {"squareness"}})),
        fx::EDGES | fx::MORE | fx::BLUR | fx::BLUR_MORE | fx::DESPECKLE | fx::FIND_EDGES | fx::SOLARIZE => (native(), json!({})),
        0 => ("filter.blur.gaussianBlur", json!({"radius":f.radius})),
        1 => ("filter.blur.motionBlur", json!({"distance":f.radius,"angle":f.angle})),
        3 => ("filter.sharpen.sharpen", json!({})),
        4 if f.radius >= 2 => ("filter.pixelate.mosaic", json!({"cellSize":f.radius})),
        photocraft_compose::studio_filters::MEDIAN => ("filter.noise.median", json!({"radius":f.radius})),
        _ => return Err(EngineError::Other("此滤镜无法转换为智能对象滤镜，原图层已保留".into())),
    };
    Ok(photocraft_doc::SmartFilter {
        command: command.into(), params, visible: f.enabled,
        opacity: f32::from(f.mix) / 100., blend: photocraft_color::BlendMode::Normal,
    })
}

pub fn live_filters(s: &mut Session, p: &Value) -> Result<Value> {
    use photocraft_compose::studio_filters::{self as filters, Filter};
    let st = s.active().ok_or(EngineError::NoDocument)?;
    if st.doc.mode != photocraft_color::ColorMode::Rgb || st.doc.depth != photocraft_color::SampleType::U8 {
        return Err(EngineError::Other("Studio filters require RGB 8-bit".into()));
    }
    let id = p["layer"].as_u64().map(LayerId).or(st.active_layer).ok_or_else(|| EngineError::Other("Select a layer".into()))?;
    let l = st.doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    if st.doc.effective_locks(id).all || matches!(l.content, LayerContent::Adjustment(_) | LayerContent::Fill(_)) {
        return Err(EngineError::Other("Select an unlocked image, shape, text or group layer".into()));
    }
    let invalid = || EngineError::Other("Invalid live filter parameters".into());
    if let Some(on) = p["visible"].as_bool() {
        if filters::read(l).is_empty() { return Err(invalid()); }
        s.edit("Toggle Live Filters", move |doc, _| {
            filters::set_enabled(doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?, on);
            Ok(())
        })?;
        return Ok(json!({"layer":id.0,"visible":on}));
    }
    let native = matches!(l.content, LayerContent::Smart(_)) && p["source"].is_u64();
    let mut stack = if native { Vec::new() } else { filters::read(l) };
    let mut update = None;
    if let Some(from) = p["source"].as_u64().map(LayerId) {
        if from == id && p["copy"] != true {
            return Err(invalid());
        }
        let mut source = filters::read(st.doc.layer(from).ok_or(EngineError::NoLayer(from))?);
        if source.is_empty() {
            return Err(invalid());
        }
        if let Some(n) = p["index"].as_u64() {
            if n >= source.len() as u64 {
                return Err(invalid());
            }
            let slot = match p.get("slot") {
                None => stack.len(),
                Some(v) => v.as_u64().filter(|&i| i <= stack.len() as u64).ok_or_else(invalid)? as usize,
            };
            stack.insert(slot, source.remove(n as usize));
        } else if p["index"].is_null() {
            stack.append(&mut source)
        } else {
            return Err(invalid());
        }
        if p["copy"] == false {
            if st.doc.effective_locks(from).all {
                return Err(invalid());
            }
            update = Some((from, source));
        }
    } else {
        let a = p["filters"].as_array().ok_or_else(invalid)?;
        if a.len() > filters::MAX {
            return Err(invalid());
        }
        stack.clear();
        for v in a {
            let kind = filters::KINDS.iter().position(|&k| v["kind"] == k).ok_or_else(invalid)? as u8;
            let radius = u8::try_from(v["radius"].as_u64().ok_or_else(invalid)?).map_err(|_| invalid())?;
            let angle = i16::try_from(v["angle"].as_i64().unwrap_or(0)).map_err(|_| invalid())?;
            let mix = u8::try_from(v["mix"].as_u64().unwrap_or(100)).map_err(|_| invalid())?;
            let defaults = Filter::new(kind);
            let amount = i16::try_from(v["amount"].as_i64().unwrap_or(i64::from(defaults.amount))).map_err(|_| invalid())?;
            let threshold = u8::try_from(v["threshold"].as_u64().unwrap_or(u64::from(defaults.threshold))).map_err(|_| invalid())?;
            let filter = Filter { kind, radius, angle, amount, threshold, mix, enabled: v["enabled"].as_bool().unwrap_or(true) };
            if !filter.valid() { return Err(invalid()); }
            stack.push(filter);
        }
    }
    let count = stack.len();
    let converted = if native {
        Some(stack.iter().copied().map(into_native_filter).collect::<Result<Vec<_>>>()?)
    } else { None };
    s.edit("Studio live filters", move |doc, _| {
        let dst = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        if let Some(items) = converted {
            let LayerContent::Smart(sm) = &mut dst.content else { return Err(invalid()) };
            sm.smart_filters.extend(items);
            crate::smart_cmds::refresh_or_fail(doc, id)?;
        } else if !filters::write(dst, &stack) {
            return Err(EngineError::Other("最多 8 个滤镜，作用半径之和不超过 96 像素".into()));
        }
        if let Some((from, remaining)) = update
            && !filters::write(doc.layer_mut(from).ok_or(EngineError::NoLayer(from))?, &remaining)
        {
            return Err(invalid());
        }
        Ok(())
    })?;
    Ok(json!({"layer":id.0,"count":count}))
}

#[cfg(test)]
mod layout_read_tests {
    use super::*;

    #[test]
    fn legacy_button_with_even_padding() {
        let mut g = Layer::group("Button", vec![]);
        let mut raw = br#"{"vertical":true,"gap":0,"align":[1,1],"pad":[78,30,79,30],"button":true}"#.to_vec();
        raw.push(0);
        g.psd_blocks.push((KEY, Arc::new(raw)));
        let f = settings(&g).expect("padded rectangle metadata");
        assert!(f.button);
        f.write(&mut g).unwrap();
        assert_eq!(g.psd_blocks[0].1.len() % 2, 0);
        assert_eq!(settings(&g), Some(f));
    }
}
