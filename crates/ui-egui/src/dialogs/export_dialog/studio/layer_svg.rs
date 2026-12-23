//! Clipboard SVG in document coordinates, cropped to the selected artwork.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use photocraft_doc::{BlendMode, Color, Document, Fill, FillRule, Layer, LayerContent, LayerId, Path, PathOp};
use std::{collections::HashSet, fmt::Write};

fn path_data(path: &Path) -> Option<String> {
    let mut data = String::new();
    for sub in &path.subpaths {
        let first = sub.knots.first()?;
        write!(data, "M{} {}", first.anchor.x, first.anchor.y).ok()?;
        let mut prev = first;
        for k in sub.knots.iter().skip(1).chain(sub.closed.then_some(first)) {
            let (a, b, c) = (prev.out_ctrl, k.in_ctrl, k.anchor);
            if a == prev.anchor && b == c {
                write!(data, "L{} {}", c.x, c.y).ok()?;
            } else {
                write!(data, "C{} {} {} {} {} {}", a.x, a.y, b.x, b.y, c.x, c.y).ok()?;
            }
            prev = k;
        }
        if sub.closed {
            data.push('Z');
        }
    }
    (!data.is_empty()).then_some(data)
}

fn paint(color: &Color) -> String {
    let [r, g, b] = color.to_rgb().map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn vector(doc: &Document, l: &Layer) -> Option<String> {
    if l.mask.is_some()
        || l.vector_mask.is_some()
        || !l.effects.items.is_empty()
        || l.frame.is_some()
        || l.blend != BlendMode::Normal
        || l.excluded_channels != 0
    {
        return None;
    }
    let outlines;
    let (path, color) = match &l.content {
        LayerContent::Shape(s) if s.stroke.is_none() && !s.path.inverted && s.path.subpaths.iter().skip(1).all(|sub| sub.op == PathOp::Join) => {
            let Fill::Solid(c) = s.fill.as_ref()? else { return None };
            (&s.path, c)
        }
        LayerContent::Text(t) if t.runs.iter().all(|r| r.style.color == t.color) => {
            outlines = photocraft_engine::type_extra_cmds::text_path(doc, t);
            (&outlines, &t.color)
        }
        _ => return None,
    };
    let rule = if path.fill_rule == FillRule::EvenOdd { "evenodd" } else { "nonzero" };
    Some(format!(r#"<path d="{}" fill="{}" fill-rule="{rule}" opacity="{}"/>"#, path_data(path)?, paint(color), color.alpha * l.fill_opacity * l.opacity))
}

fn build(doc: &Document, ids: &[LayerId]) -> Option<String> {
    let wanted: HashSet<_> = ids.iter().copied().collect();
    let mut layers = Vec::new();
    let mut parent = None;
    for (_, depth, layer) in doc.walk() {
        if parent.is_some_and(|d| depth > d) {
            continue;
        }
        parent = None;
        if wanted.contains(&layer.id) {
            let mut item = layer.clone();
            item.visible = true;
            if layers.is_empty() {
                item.clipped = false;
            }
            layers.push(item);
            parent = Some(depth);
        }
    }
    if layers.is_empty() {
        return None;
    }
    let mut isolated = doc.clone();
    isolated.layers = layers.into();
    isolated.selection = None;
    let pic = super::pixels::snapshot(&isolated, None, doc.bounds()).ok()?;
    let (mut x, mut y, mut right, mut bottom) = (pic.width(), pic.height(), 0, 0);
    for (i, j, p) in pic.enumerate_pixels() {
        if p[3] != 0 {
            x = x.min(i);
            y = y.min(j);
            right = right.max(i + 1);
            bottom = bottom.max(j + 1);
        }
    }
    if right <= x || bottom <= y {
        return None;
    }
    let (w, h) = (right - x, bottom - y);
    let paths = isolated.layers.iter().map(|l| if l.clipped { None } else { vector(doc, l) }).collect::<Option<String>>();
    let body = if let Some(paths) = paths {
        paths
    } else {
        let crop = image::imageops::crop_imm(&pic, x, y, w, h).to_image();
        let png = STANDARD.encode(super::pixels::png(&crop).ok()?);
        format!(r#"<image x="{x}" y="{y}" width="{w}" height="{h}" xlink:href="data:image/png;base64,{png}"/>"#)
    };
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{w}" height="{h}" viewBox="{x} {y} {w} {h}">{body}</svg>"#
    ))
}

pub(crate) fn copy(ctx: &egui::Context, doc: &Document, ids: &[LayerId]) -> String {
    let zh = crate::i18n::current().code().starts_with("zh");
    let Some(svg) = build(doc, ids) else {
        return if zh { "无法复制 SVG，请检查图层内容和画布大小" } else { "Cannot copy SVG. Check layer contents and canvas size." }.into();
    };
    ctx.copy_text(svg);
    if zh { "已将所选图层复制为 SVG" } else { "Copied selected layers as SVG" }.into()
}
