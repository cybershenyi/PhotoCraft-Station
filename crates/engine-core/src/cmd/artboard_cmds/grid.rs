use super::*;
mod plan;

pub(super) fn arrange(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "layer.artboard.arrange";
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    // PDF import stores pages in document order, opposite to the Layers panel.
    let boards = doc.artboards();
    let n = boards.len();
    if n < 2 {
        return Err(bad(cmd, "至少需要两个画板"));
    }
    let dimension = |key: &str| {
        p.get(key)
            .map(|v| {
                v.as_u64().and_then(|v| usize::try_from(v).ok()).filter(|v| (1..=n).contains(v)).ok_or_else(|| bad(cmd, "行列数应为正整数且不能超过画板数"))
            })
            .transpose()
    };
    let (rows, columns, by_rows) = match (dimension("rows")?, dimension("columns")?) {
        (Some(r), Some(c)) => (r, c, false),
        (Some(r), None) => (r, n.div_ceil(r), true),
        (None, Some(c)) => (n.div_ceil(c), c, false),
        _ => return Err(bad(cmd, "请指定行数或列数")),
    };
    let vertical = match p.get("vertical") {
        None => by_rows,
        Some(v) => v.as_bool().ok_or_else(|| bad(cmd, "vertical 应为布尔值"))?,
    };
    let limit = crate::document_preset_cmds::MAX_DIMENSION;
    let gap = match p.get("gap") {
        None => 80,
        Some(v) => v.as_u64().filter(|&g| g <= u64::from(limit)).ok_or_else(|| bad(cmd, "间距超出范围"))? as u32,
    };
    let sizes = boards.iter().map(|(_, _, a)| (a.rect.width(), a.rect.height())).collect::<Vec<_>>();
    let plan = plan::layout(&sizes, rows, columns, gap, vertical, limit).map_err(|e| bad(cmd, e))?;
    let (mut w, mut h) = plan.size;
    if doc.layers.len() != n {
        w = w.max(doc.size.width);
        h = h.max(doc.size.height);
    }
    let mut moves = Vec::new();
    for ((id, name, a), (x, y)) in boards.into_iter().zip(plan.origins) {
        let (Some(dx), Some(dy)) = (x.checked_sub(a.rect.x0), y.checked_sub(a.rect.y0)) else { return Err(bad(cmd, "画板移动距离超出范围")) };
        if (dx, dy) == (0, 0) {
            continue;
        }
        let locks = doc.effective_locks(id);
        if locks.position || locks.all {
            return Err(bad(cmd, format!("请先解锁画板「{name}」")));
        }
        moves.push((id, dx, dy));
    }
    let size = Size::new(w, h);
    if !moves.is_empty() || doc.size != size {
        s.edit("重新排列画板", |doc, _| {
            let snapshot = doc.clone();
            for (id, dx, dy) in moves {
                let layer = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
                crate::commands::translate_layer(&snapshot, layer, dx, dy);
                crate::vector_cmds::translate_vectors(&snapshot, layer, f64::from(dx), f64::from(dy));
            }
            if size != doc.size {
                doc.size = size;
                crate::canvas_geom::refresh(doc, crate::canvas_geom::Refresh::Shapes);
            }
            Ok(())
        })?;
    }
    Ok(json!({"count":n,"rows":rows,"columns":columns,"width":w,"height":h,"vertical":vertical,"gap":gap}))
}
