//! A bounded, non-destructive bridge for CPU-only live effects on individual layers.
use super::{Document, Layer, LayerContent, Rect, Surface, Unsupported, bounds, has_effects};
use photocraft_compose::{studio_filters as fx, studio_surface};
use std::sync::{Arc, Mutex};

// RGBA32F. Charge at least one allocation block around each edge, including sparse layers.
const MAX_PIXELS: u64 = 8 * 1024 * 1024;
fn cost(r: Rect) -> u64 {
    (u64::from(r.width()) + 512).saturating_mul(u64::from(r.height()) + 512)
}
fn region(layer: &Layer, canvas: Rect) -> Rect {
    bounds::layer_bounds(layer, canvas).intersect(&canvas)
}

pub(super) fn check(doc: &Document) -> Result<(), Unsupported> {
    let mut remaining = MAX_PIXELS;
    for (_, _, layer) in doc.walk() {
        if !layer.visible || !fx::active(layer) {
            continue;
        }
        if doc.mode != photocraft_color::ColorMode::Rgb
            || doc.depth != photocraft_color::SampleType::U8
            || !matches!(layer.content, LayerContent::Raster(_) | LayerContent::Text(_))
            || studio_surface::active(layer)
            || has_effects(layer)
            || layer.surface().is_none()
        {
            return Err(Unsupported("Studio filter stack requires CPU compositing for this layer".into()));
        }
        remaining =
            remaining.checked_sub(cost(region(layer, doc.bounds()))).ok_or_else(|| Unsupported("Studio filter textures exceed the cache budget".into()))?;
    }
    Ok(())
}

struct Entry {
    generation: u64,
    rect: Rect,
    filters: Vec<fx::Filter>,
    surface: Arc<Surface>,
}

// Surface generations change on mutation and are shared by unmodified clones.
// Never hold the cache lock across filter execution or parallel raster writes.
static CACHE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

pub(super) fn source(layer: &Layer, surface: &Surface, canvas: Rect) -> Result<Arc<Surface>, Unsupported> {
    let rect = region(layer, canvas);
    let pixels = cost(rect);
    if pixels > MAX_PIXELS {
        return Err(Unsupported("Studio filter source exceeds the cache budget".into()));
    }
    let generation = surface.generation();
    let filters = fx::read(layer);
    {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|e| e.generation == generation && e.rect == rect && e.filters == filters) {
            let hit = cache.remove(i);
            let result = hit.surface.clone();
            cache.push(hit);
            return Ok(result);
        }
    }
    let filtered = Arc::new(fx::filtered_source(layer, surface, rect));
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    while pixels + cache.iter().map(|e| cost(e.rect)).sum::<u64>() > MAX_PIXELS {
        cache.remove(0);
    }
    cache.push(Entry { generation, rect, filters, surface: filtered.clone() });
    Ok(filtered)
}
