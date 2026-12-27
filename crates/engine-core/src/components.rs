//! Local component relationships travel with the PSD, without relying on
//! ephemeral session layer IDs. Changes propagate inside the same undo step.
use photocraft_doc::{Document, Layer, LayerId};
use std::sync::Arc;
const KEY: [u8; 4] = *b"PcCm";
pub fn link(l: &Layer) -> Option<(u128, bool)> {
    let bytes = &l.psd_blocks.iter().find(|(k, _)| *k == KEY)?.1;
    let bytes = if bytes.len() == 18 && bytes[17] == 0 { &bytes[..17] } else { bytes.as_slice() };
    if bytes.len() != 17 || bytes[16] > 1 {
        return None;
    }
    Some((u128::from_le_bytes(bytes[..16].try_into().ok()?), bytes[16] == 1))
}
pub fn mark(l: &mut Layer, m: Option<(u128, bool)>) {
    l.psd_blocks.retain(|(k, _)| *k != KEY);
    if let Some((key, master)) = m {
        let mut bytes = key.to_le_bytes().to_vec();
        bytes.push(master as u8);
        l.psd_blocks.push((KEY, Arc::new(bytes)));
    }
}
pub fn master(doc: &Document, key: u128) -> Option<LayerId> {
    let mut found = None;
    for (_, _, l) in doc.walk() {
        if link(l) == Some((key, true)) {
            if found.is_some() {
                return None;
            }
            found = Some(l.id);
        }
    }
    found
}
pub fn sync(doc: &mut Document, from: LayerId, to: LayerId) -> bool {
    let (Some(a), Some(b)) = (doc.path_of(from), doc.path_of(to)) else { return false };
    if a.starts_with(&b) || b.starts_with(&a) || doc.effective_locks(to).any() {
        return false;
    }
    let (Some(src), Some(dst)) = (doc.layer(from), doc.layer(to)) else { return false };
    let mut new = src.duplicate();
    let bounds = |l| photocraft_compose::layer_bounds(l, doc.bounds());
    let (s, t) = (bounds(src), bounds(dst));
    if !s.is_empty() && !t.is_empty() {
        crate::cmd::translate_layer(doc, &mut new, t.x0.saturating_sub(s.x0), t.y0.saturating_sub(s.y0));
    }
    new.name = dst.name.clone();
    new.id = dst.id;
    new.psd_id = dst.psd_id;
    new.visible = dst.visible;
    new.locks = dst.locks;
    new.link_group = dst.link_group;
    mark(&mut new, link(dst));
    if let Some(l) = doc.layer_mut(to) {
        *l = new;
        return true;
    }
    false
}
// Duplicating a group copies its PSD blocks verbatim. Keep the existing source even
// if the new layer was inserted below it. Old files default to the bottommost source.
pub(crate) fn normalize_masters(doc: &mut Document, old: Option<&Document>) {
    let mut seen = std::collections::HashMap::new();
    let mut copies = Vec::new();
    for (_, _, layer) in doc.walk() {
        let Some((key, true)) = link(layer) else { continue };
        let source = seen.entry(key).or_insert(layer.id);
        if *source != layer.id {
            let original = |id| old.and_then(|d| d.layer(id)).and_then(link) == Some((key, true));
            if original(layer.id) && !original(*source) {
                copies.push((*source, key));
                *source = layer.id;
            } else {
                copies.push((layer.id, key));
            }
        }
    }
    for (id, key) in copies {
        if let Some(layer) = doc.layer_mut(id) {
            mark(layer, Some((key, false)));
        }
    }
}

pub(crate) fn propagate(old: &Document, doc: &mut Document) {
    fn any(ls: &[Layer]) -> bool {
        ls.iter().any(|l| link(l).is_some() || l.children().is_some_and(any))
    }
    if !any(&doc.layers) {
        return;
    }
    normalize_masters(doc, Some(old));
    let mut changed = vec![];
    for (_, _, l) in doc.walk() {
        if let Some((key, true)) = link(l)
            && let Some(prev) = old.layer(l.id)
            && link(prev) == link(l)
            && (l.content != prev.content
                || l.mask != prev.mask
                || l.effects != prev.effects
                || l.opacity != prev.opacity
                || l.blend != prev.blend
                || l.psd_blocks != prev.psd_blocks)
        {
            changed.push((key, l.id));
        }
    }
    for (key, id) in changed {
        if master(doc, key) != Some(id) {
            continue;
        }
        let targets: Vec<_> = doc.walk().into_iter().filter_map(|(_, _, l)| (link(l) == Some((key, false))).then_some(l.id)).collect();
        for target in targets {
            sync(doc, id, target);
        }
    }
}
