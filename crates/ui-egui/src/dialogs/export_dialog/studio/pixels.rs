//! Document-space sampling and undoable output shared by the selection tools.
use super::*;
use image::RgbaImage;
use photocraft_color::PixelFormat;
use photocraft_doc::{Layer, LayerMask};
use photocraft_engine::{EngineError, layer_place};
use photocraft_geom::Rect;
use photocraft_raster::Surface;

pub(super) fn bounds(doc: &Document) -> Result<Rect, String> {
    let r = doc.selection.as_ref().map_or_else(|| doc.bounds(), |sel| sel.content_bounds().intersect(&doc.bounds()));
    if r.is_empty() {
        return Err("选区在画布外".into());
    }
    Ok(r)
}
pub(super) fn snapshot(doc: &Document, id: Option<LayerId>, rect: Rect) -> Result<RgbaImage, String> {
    if rect.is_empty() || u64::from(rect.width()) * u64::from(rect.height()) > 64_000_000 {
        return Err("请缩小取样区域至 6400 万像素以内".into());
    }
    let mut image = RgbaImage::new(rect.width(), rect.height());
    let step = (2_000_000 / rect.width().max(1)).max(16) as usize;
    let mut single = id.map(|id| doc.layer(id).cloned().ok_or("找不到图层")).transpose()?;
    if let Some(l) = &mut single {
        l.visible = true;
        l.clipped = false;
    }
    for y in (rect.y0..rect.y1).step_by(step) {
        let r = Rect::new(rect.x0, y, rect.x1, (y + step as i32).min(rect.y1));
        let part = match &single {
            Some(layer) => photocraft_compose::render_layer_in(doc, layer, r),
            None => photocraft_compose::render(doc, r),
        }
        .to_rgba8();
        let begin = (y - rect.y0) as usize * rect.width() as usize * 4;
        if part.width != r.width() || part.height != r.height() {
            return Err("无法渲染图层".into());
        }
        image.as_mut()[begin..begin + part.pixels.len()].copy_from_slice(&part.pixels);
    }
    Ok(image)
}
pub(super) fn texture(ctx: &egui::Context, label: &str, pic: &RgbaImage) -> egui::TextureHandle {
    ctx.load_texture(label, egui::ColorImage::from_rgba_unmultiplied([pic.width() as usize, pic.height() as usize], pic), Default::default())
}
pub(super) fn png(pic: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut b = std::io::Cursor::new(Vec::new());
    pic.write_to(&mut b, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(b.into_inner())
}
pub(super) fn coverage(r: Rect, values: &[u8]) -> Result<Surface, String> {
    if values.len() != r.width() as usize * r.height() as usize {
        return Err("蒙版尺寸不匹配".into());
    }
    let mut s = Surface::new(PixelFormat::GRAY8);
    let mut chunk = Vec::new();
    for (n, part) in values.chunks(64 * r.width() as usize).enumerate() {
        let y = r.y0 + (n as i32) * 64;
        chunk.clear();
        chunk.extend(part.iter().map(|a| f32::from(*a) / 255.));
        s.write_region(Rect::new(r.x0, y, r.x1, (y + 64).min(r.y1)), &chunk);
    }
    Ok(s)
}
pub(super) fn select(app: &mut PhotocraftApp, mask: Surface, attach: bool) -> Result<(), String> {
    if mask.content_bounds().is_empty() {
        return Err("蒙版为空，请调整色阶".into());
    }
    app.session
        .edit(if attach { "Apply channel mask" } else { "Load selection" }, move |doc, active| {
            if attach {
                let id = active.ok_or_else(|| EngineError::Other("请选择图层".into()))?;
                if doc.effective_locks(id).all || doc.layer(id).is_some_and(|l| l.mask.is_some()) {
                    return Err(EngineError::Other("图层锁定或已有蒙版，可改选新建图层".into()));
                }
                photocraft_engine::extra_cmds::background_to_layer_for_mask(doc, id);
                let out = photocraft_engine::commands::mask_at_depth(LayerMask { surface: mask, ..LayerMask::reveal_all() }, doc.depth)?;
                doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?.mask = Some(out);
                doc.selection = None;
            } else {
                doc.selection = Some(mask);
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
}
pub(super) fn raster(doc: &Document, r: Rect, pic: &RgbaImage, name: &str) -> Result<Layer, String> {
    if r.is_empty() || pic.dimensions() != (r.width(), r.height()) {
        return Err("无效图层尺寸".into());
    }
    let mut layer = Layer::raster(name.to_owned(), doc.pixel_format());
    let out = layer.surface_mut().ok_or("无法创建像素图层")?;
    let fmt = out.format();
    let mut row = Vec::new();
    let mut encoded = [0_f32; 32];
    for (n, part) in pic.as_raw().chunks(4 * 64 * r.width() as usize).enumerate() {
        row.clear();
        for px in part.chunks_exact(4) {
            let v = [px[0], px[1], px[2], px[3]].map(|v| f32::from(v) / 255.);
            let len = photocraft_raster::from_rgba_into(&fmt, v, &mut encoded);
            row.extend_from_slice(&encoded[..len]);
        }
        let y = r.y0 + n as i32 * 64;
        out.write_region(Rect::new(r.x0, y, r.x1, (y + 64).min(r.y1)), &row)
    }
    Ok(layer)
}
pub(super) fn place(app: &mut PhotocraftApp, r: Rect, pic: &RgbaImage, name: &str, mask: Option<Surface>) -> Result<(), String> {
    place_colored(app,r,pic,name,mask,photocraft_doc::LabelColor::None,None,None)
}
pub(super) fn place_colored(app:&mut PhotocraftApp,r:Rect,pic:&RgbaImage,name:&str,mask:Option<Surface>,color:photocraft_doc::LabelColor, custom:Option<[u8;3]>,board:Option<LayerId>)->Result<(),String>{
    let mut layer = masked_raster(app, r, pic, name, mask)?;
    photocraft_engine::layer_label_cmds::assign(&mut layer,color,custom);
    if let Some(id) = board {
        // NewPlain keeps expanded results inside the captured page even if
        // their nontransparent pixels have a centre outside the board.
        return app.session.edit(name, move |doc, active| {
            let (path, _) = layer_place::insertion_point(doc, Some(id), &layer, layer_place::Place::NewPlain);
            if doc.layer_at(&path).map(|l| l.id) != Some(id) {
                return Err(EngineError::Other("无法置入原画板，返图保留在候选图库".into()));
            }
            *active = Some(layer_place::insert_new(doc, Some(id), layer, layer_place::Place::NewPlain));
            Ok(())
        }).map_err(|e| e.to_string());
    }
    let anchor = app.session.active().and_then(|st| st.active_layer);
    insert(app, name, layer, anchor)
}

// A compressed composite must sit above the layers it sampled. Only use a
// board as the parent when it can contain the entire selection without clipping.
pub(super) fn place_quality(app: &mut PhotocraftApp, r: Rect, pic: &RgbaImage, mask: Surface) -> Result<(), String> {
    let name = "区域画质";
    let layer = masked_raster(app, r, pic, name, Some(mask))?;
    let st = app.session.active().ok_or("没有活动文档")?;
    let board = st.doc.layers.iter().rev().find(|l| {
        l.visible && !l.locks.any() && l.artboard().is_some_and(|b| b.rect.intersect(&r) == r)
    });
    let anchor = board.map(|l| l.id);
    insert(app, name, layer, anchor)
}

pub(super) fn masked_raster(app: &PhotocraftApp, r: Rect, pic: &RgbaImage, name: &str, mask: Option<Surface>) -> Result<Layer, String> {
    if r.is_empty() || pic.dimensions() != (r.width(), r.height()) {
        return Err("图层尺寸不匹配".into());
    }
    let st = app.session.active().ok_or("没有活动文档")?;
    let mut layer = raster(&st.doc, r, pic, name)?;
    if let Some(surface) = mask {
        layer.mask =
            Some(photocraft_engine::commands::mask_at_depth(LayerMask { surface, ..LayerMask::reveal_all() }, st.doc.depth).map_err(|e| e.to_string())?);
    }
    Ok(layer)
}

fn insert(app: &mut PhotocraftApp, name: &str, layer: Layer, anchor: Option<photocraft_doc::LayerId>) -> Result<(), String> {
    app.session
        .edit(name, move |doc, active| {
            *active = Some(layer_place::insert_new(doc, anchor, layer, layer_place::Place::AutoEditable));
            Ok(())
        })
        .map_err(|e| e.to_string())
}

pub(super) fn update_blend(app: &mut PhotocraftApp, id: photocraft_doc::LayerId, mask: Option<Surface>) -> Result<(), String> {
    app.session.edit("调整返图融合", move |doc, active| {
        if *active != Some(id) || doc.effective_locks(id).all {
            return Err(EngineError::Other("请先解锁返图图层".into()));
        }
        let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
        let next = mask.map(|surface| {
            let mut m = layer.mask.clone().unwrap_or_else(LayerMask::reveal_all);
            m.surface = surface;
            photocraft_engine::commands::mask_at_depth(m, doc.depth)
        }).transpose()?;
        doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?.mask = next;
        Ok(())
    }).map_err(|e| e.to_string())
}
