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
fn bounds(l: &Layer) -> Option<Rect> {
    if !l.visible {
        return None;
    }
    if let Some(c) = l.children() {
        let r = c.iter().filter_map(bounds).reduce(|a, b| a.union(&b))?;
        if let Some(f) = settings(l)
            && !f.button
        {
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
fn button(l: &Layer) -> Option<(usize, usize)> {
    let c = l.children()?;
    if c.len() != 2 {
        return None;
    }
    let t = c.iter().position(|x| matches!(x.content, LayerContent::Text(_)))?;
    let b = 1 - t;
    if let LayerContent::Shape(sh) = &c[b].content
        && matches!(sh.live, Some(LiveShape::Rect { .. }))
    {
        Some((t, b))
    } else {
        None
    }
}
pub(crate) fn init(g: &mut Layer) -> Result<()> {
    g.label = photocraft_doc::LabelColor::Blue;
    let pair = button(g);
    let c = g.children_mut().ok_or_else(|| EngineError::Other("Expected group".into()))?;
    let mut boxes: Vec<_> = c.iter().filter_map(bounds).collect();
    if boxes.len() < 2 || c.iter().any(|x| x.clipped || x.locks.position || x.locks.all) {
        return Err(EngineError::Other("Select at least two visible, unlocked layers without clipping".into()));
    }
    let mut f = Flow { vertical: true, gap: 0, align: [1, 1], pad: [0; 4], button: false };
    if let Some((t, b)) = pair
        && boxes[b].contains_rect(&boxes[t])
    {
        let (r, s) = (boxes[t], boxes[b]);
        f.pad = [r.x0 - s.x0, r.y0 - s.y0, s.x1 - r.x1, s.y1 - r.y1];
        f.button = true;
        if b != 0 {
            c.swap(t, b)
        }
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
        let off = offset(cross - extent(r, !v), f.align[usize::from(!v)]);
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
            if doc.max_group_depth() > 80 {
                return Err(EngineError::Other("Too many nested groups".into()));
            }
            let group = Layer::group(
                "调色大师",
                vec![
                    Layer::new("白平衡与自然饱和度", LayerContent::Adjustment(Vibrance { temperature, tint, vibrance, saturation, use_legacy: false })),
                    Layer::new(
                        "色相与饱和度",
                        LayerContent::Adjustment(HueSaturation {
                            hue,
                            saturation: second,
                            lightness,
                            colorize: false,
                            ranges: photocraft_doc::adjust::HueRange::defaults(),
                        }),
                    ),
                    Layer::new("亮度与对比度", LayerContent::Adjustment(BrightnessContrast { brightness, contrast, legacy: false })),
                ],
            );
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
        Ok(())
    })?;
    Ok(json!({"count":changes.len()}))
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
