//! Undoable layer colour labels. A group applies the label to its existing descendants,
//! without changing pixels, visibility, locks or the layer selection.

use photocraft_doc::{LabelColor, Layer};
use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

const ID: &str = "layer.setLabelColor";

/// Extra layer information travels with the layer through undo, duplication and PSD round trips.
/// Standard PSD sheet colours remain unchanged.
const CUSTOM_KEY: [u8; 4] = *b"PcLC";

/// The classic green used by GPT result layers.
pub const CHATGPT_GREEN: [u8; 3] = [0x10, 0xA3, 0x7F];

/// Parse a six-digit RGB label without accepting partial or alpha values.
pub fn parse_rgb(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// Return a custom label when no standard label supersedes it.
pub fn custom_rgb(layer: &Layer) -> Option<[u8; 3]> {
    if layer.label != LabelColor::None { return None; }
    layer.psd_blocks.iter().find(|(k, _)| *k == CUSTOM_KEY)?.1.as_slice().try_into().ok()
}

/// Assign one label, clearing any previous custom colour.
pub fn assign(layer: &mut Layer, standard: LabelColor, custom: Option<[u8; 3]>) {
    layer.psd_blocks.retain(|(k, _)| *k != CUSTOM_KEY);
    layer.label = standard;
    if let Some(rgb) = custom {
        layer.label = LabelColor::None;
        layer.psd_blocks.push((CUSTOM_KEY, std::sync::Arc::new(rgb.to_vec())));
    }
}

fn bad(message: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: ID.into(), msg: message.into() }
}

fn enabled(s: &Session) -> std::result::Result<(), String> {
    let st = s.active().ok_or("no document open")?;
    if st.selected_layers().is_empty() { Err("no layer selected".into()) } else { Ok(()) }
}

/// Label an explicit layer or the selected layers, including a group's descendants.
fn set_label(s: &mut Session, p: &Value) -> Result<Value> {
    p.as_object().ok_or_else(|| bad("expected an object"))?;
    let name = p.get("color").and_then(Value::as_str).ok_or_else(|| bad("missing layer colour id"))?;
    let rgb = parse_rgb(name);
    let color = if rgb.is_some() { LabelColor::None } else {
        LabelColor::from_id(name).ok_or_else(|| bad("expected a layer colour id or #RRGGBB"))?
    };
    let st = s.active().ok_or(EngineError::NoDocument)?;
    if p.get("layer") == Some(&Value::Null) {
        return Err(bad("`layer` must name a layer when supplied"));
    }
    let roots = match crate::commands::explicit_layer(s, p)? {
        Some(id) => vec![id],
        None => st.selected_layers().to_vec(),
    };
    if roots.is_empty() {
        return Err(bad("no layer selected"));
    }
    let walk = st.doc.walk();
    let mut paths = Vec::with_capacity(roots.len());
    for id in roots {
        let (path, _, _) = walk.iter().find(|(_, _, l)| l.id == id).ok_or(EngineError::NoLayer(id))?;
        paths.push(path);
    }
    // A single walk also deduplicates a selected child whose parent is selected.
    let mut changed = false;
    let targets: Vec<_> = walk
        .iter()
        .filter(|(path, _, _)| paths.iter().any(|root| path.starts_with(root)))
        .map(|(path, _, l)| {
            changed |= l.label != color || custom_rgb(l) != rgb;
            (path.clone(), l.id)
        })
        .collect();
    if changed {
        s.edit("Color Change", |doc, _| {
            for (path, id) in &targets {
                assign(doc.layer_at_mut(path).ok_or(EngineError::NoLayer(*id))?, color, rgb);
            }
            Ok(())
        })?;
        if let Some(st) = s.active_mut() {
            // This is saved document metadata; no canvas pixels need recompositing.
            st.last_damage = Some(photocraft_geom::Rect::EMPTY);
            st.record_damage();
        }
    }
    Ok(json!({"color": name, "layers": targets.iter().map(|(_, id)| id.0).collect::<Vec<_>>(), "changed": changed}))
}

/// Register the undoable layer-label command and its target options.
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: ID,
        label: "Layer Color",
        menu: &[],
        shortcut: None,
        params: r#"{"color":"none|red|orange|yellow|green|seafoam|blue|indigo|magenta|fuchsia|violet|gray|#RRGGBB","layer":id|name|{"background":true}?} (no layer: selected layers; groups include descendants)"#,
        enabled,
        run: set_label,
        journal: true,
    }]
}

#[cfg(test)]
mod tests;
