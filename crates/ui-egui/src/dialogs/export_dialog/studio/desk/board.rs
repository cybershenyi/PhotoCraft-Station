//! Capture the page before the asynchronous request. Context and feathering can
//! extend past the page, so only the original selection identifies the owner.
use photocraft_doc::{Document, LayerId};
use photocraft_geom::Rect;

#[derive(Clone, Copy)]
pub(super) struct Board {
    pub id: LayerId,
    rect: Rect,
}

impl Board {
    pub fn capture(doc: &Document, selected: Rect) -> Option<Self> {
        doc.layers.iter().rev().find_map(|layer| {
            let rect = layer.artboard()?.rect;
            (layer.visible && !selected.is_empty() && rect.intersect(&selected) == selected).then_some(Self { id: layer.id, rect })
        })
    }

    pub fn check(self, doc: &Document) -> Result<(), String> {
        let Some(layer) = doc.layer(self.id) else {
            return Err("原画板已删除，返图保留在候选图库".into());
        };
        if layer.artboard().map(|a| a.rect) != Some(self.rect) || layer.locks.any() {
            return Err("原画板位置、尺寸或锁定状态已改变，返图保留在候选图库".into());
        }
        Ok(())
    }
}
