use super::{LayerId, PhotocraftApp, json, text_layer};
use craft::text::ui::editor::EditKind;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Snapshot {
    text: String,
    styles: serde_json::Value,
    anchor: usize,
    caret: usize,
}
#[derive(Clone, Default)]
struct Stack {
    undo: Vec<Arc<Snapshot>>,
    redo: Vec<Arc<Snapshot>>,
    composing: bool,
}
fn key(app: &PhotocraftApp) -> Option<egui::Id> {
    let ed = app.ui.text_edit.as_ref()?;
    Some(egui::Id::new(("type-history", &ed.session, ed.document, ed.layer)))
}
pub(super) fn snapshot(app: &PhotocraftApp) -> Option<Arc<Snapshot>> {
    let ed = app.ui.text_edit.as_ref()?;
    let st = app.session.active()?;
    let t = text_layer(&st.doc, LayerId(ed.layer))?;
    let styles = json!([t.char_runs().into_iter().collect::<Vec<_>>(), t.paragraph_runs().into_iter().collect::<Vec<_>>()]);
    Some(Arc::new(Snapshot { text: t.text.clone(), styles, anchor: ed.anchor, caret: ed.caret }))
}
pub(super) fn record(app: &PhotocraftApp, before: Option<Arc<Snapshot>>, kind: EditKind) {
    let (Some(id), Some(before)) = (key(app), before) else { return };
    app.ctx().data_mut(|d| {
        let stack = d.get_temp_mut_or_default::<Stack>(id);
        if !stack.composing || !matches!(kind, EditKind::Composing | EditKind::Committed) {
            if stack.undo.len() >= 100 {
                stack.undo.remove(0);
            }
            stack.undo.push(before);
        }
        stack.composing = kind == EditKind::Composing;
        stack.redo.clear();
    });
}
pub(super) fn available(app: &PhotocraftApp) -> (bool, bool) {
    let Some(id) = key(app) else { return (false, false) };
    app.ctx().data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Stack>(id);
        (!s.undo.is_empty(), !s.redo.is_empty())
    })
}

pub(super) fn step(app: &mut PhotocraftApp, redo: bool) -> Option<(usize, usize)> {
    let id = key(app)?;
    let ctx = app.ctx().clone();
    let mut stack = ctx.data_mut(|d| d.remove_temp::<Stack>(id))?;
    let mut result = None;
    if !stack.composing {
        let (from, to) = if redo { (&mut stack.redo, &mut stack.undo) } else { (&mut stack.undo, &mut stack.redo) };
        if let (Some(previous), Some(current), Some(ed)) = (from.last(), snapshot(app), app.ui.text_edit.clone()) {
            let mut params = json!({"layer":ed.layer,"replace":{"start":0,"end":current.text.chars().count(),"text":previous.text},"coalesce":ed.session});
            if !previous.text.is_empty() {
                params["replace"]["styles"] = previous.styles.clone();
            }
            match app.run("type.edit", params) {
                Ok(_) => {
                    if let Some(e) = app.ui.text_edit.as_mut() {
                        e.anchor = previous.anchor;
                        e.caret = previous.caret;
                    }
                    app.ui.type_insertion_style = None;
                    result = Some((previous.anchor, previous.caret));
                    from.pop();
                    to.push(current);
                    stack.composing = false;
                    ctx.request_repaint();
                }
                Err(e) => {
                    app.ui.status = e;
                    app.ui.status_error = true;
                }
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, stack));
    result
}
