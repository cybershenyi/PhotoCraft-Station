//! Reviewable text changes and in-place transfers between already open documents.
use super::*;
use egui::{TextEdit, Ui};
use photocraft_doc::LayerContent;
#[derive(Default)]
pub(super) struct Batch {
    src: u64,
    targets: Vec<u64>,
    selected: bool,
    load: (u64, u64),
    rows: Vec<Row>,
    paste: String,
    before: String,
    after: String,
    copy_status: String,
    status: String,
}
struct Row {
    id: u64,
    name: String,
    old: String,
    value: String,
    checked: bool,
}
impl Batch {
    pub(super) fn copy(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        let Some(st) = app.session.active() else {
            ui.label("请先打开源文档");
            return;
        };
        let source = st.doc.id.0;
        if source != self.src {
            self.src = source;
            self.targets.clear();
            self.copy_status.clear();
        }
        let ids: Vec<_> = st.selected_layers().iter().map(|l| l.0).collect();
        let Some(idx) = app.session.active_index() else { return };
        let docs: Vec<_> = app.session.documents().iter().enumerate().filter(|(i, _)| *i != idx).map(|(i, d)| (i, d.doc.id.0, d.doc.name.clone())).collect();
        ui.strong(&st.doc.name);
        ui.label(format!("已选 {} 个图层   ·   保留画布坐标", ids.len()));
        for l in st.selected_layers().iter().take(5).filter_map(|id| st.doc.layer(*id)) {
            ui.weak(&l.name);
        }
        ui.separator();
        if docs.is_empty() {
            ui.label("打开其他文档后，就可以选择复制目标。");
            return;
        }
        self.targets.retain(|id| docs.iter().any(|(_, doc, _)| doc == id));
        ui.horizontal(|ui| {
            if ui.button("全选").clicked() {
                self.targets = docs.iter().map(|(_, id, _)| *id).collect();
            }
            if ui.button("清空").clicked() {
                self.targets.clear();
            }
        });
        for (_, id, name) in &docs {
            let mut v = self.targets.contains(id);
            if ui.push_id(id, |ui| crate::export_dialog::studio::station_check(ui, &mut v, name)).inner.changed() {
                if v {
                    self.targets.push(*id);
                } else {
                    self.targets.retain(|t| t != id);
                }
            }
        }
        if ui.add_enabled(!self.targets.is_empty() && !ids.is_empty(), egui::Button::new(format!("拷贝到 {} 个文档", self.targets.len()))).clicked() {
            let mut feedback = Vec::new();
            for (i, id, name) in docs {
                if !self.targets.contains(&id) {
                    continue;
                }
                match app.run("layer.copyToDocument", json!({"document":i,"source":idx,"layers":ids})) {
                    Ok(_) => feedback.push(format!("已复制    {name}")),
                    Err(e) => feedback.push(format!("{name}    {e}")),
                }
            }
            app.session.set_active(idx);
            self.copy_status = feedback.join("\n");
        }
        ui.weak("每个目标文档各保留一步撤销。");
        ui.label(&self.copy_status);
    }
    pub(super) fn text(&mut self, app: &mut PhotocraftApp, ui: &mut Ui) {
        let Some(st) = app.session.active() else {
            ui.label("请先打开含文字的文档");
            return;
        };
        let doc = &st.doc;
        let now = (doc.id.0, st.revision);
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong(&doc.name);
            refresh = ui.button("重新读取").clicked();
            refresh |= crate::export_dialog::studio::station_check(ui, &mut self.selected, "限所选文字层").changed();
        });
        if self.load.0 != now.0 || refresh || self.load == (0, 0) {
            self.rows = doc
                .walk()
                .into_iter()
                .filter_map(|(_, _, l)| {
                    let LayerContent::Text(t) = &l.content else { return None };
                    if doc.effective_locks(l.id).all || (self.selected && !st.selected_layers().contains(&l.id)) {
                        return None;
                    }
                    Some(Row { id: l.id.0, name: l.name.clone(), old: t.text.clone(), value: t.text.clone(), checked: true })
                })
                .take(1024)
                .collect();
            self.rows.reverse();
            self.load = now;
            if refresh {
                self.status.clear();
            }
        }
        ui.label(&self.status);
        if self.load != now {
            ui.label("文档已变化，请重新读取。");
            return;
        }
        if self.rows.is_empty() {
            ui.label("未发现可编辑的文字层");
            return;
        }
        ui.collapsing("逐行粘贴文案", |ui| {
            ui.add(TextEdit::multiline(&mut self.paste).desired_rows(4).desired_width(f32::INFINITY).hint_text("每行对应下方一个勾选的图层"));
            if ui.button("填入预览").clicked() {
                for (line, row) in self.paste.lines().zip(self.rows.iter_mut().filter(|r| r.checked)) {
                    row.value = line.to_owned();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(TextEdit::singleline(&mut self.before).desired_width(105.).hint_text("查找"));
            ui.add(TextEdit::singleline(&mut self.after).desired_width(105.).hint_text("替换成"));
            if ui.add_enabled(!self.before.is_empty(), egui::Button::new("预览替换")).clicked() {
                for r in self.rows.iter_mut().filter(|r| r.checked) {
                    r.value = r.value.replace(&self.before, &self.after);
                }
            }
        });
        let changes: Vec<_> = self.rows.iter().filter(|r| r.checked && r.old != r.value).map(|r| (r.id, r.old.clone(), r.value.clone())).collect();
        let mut commit = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("全选").clicked() {
                for r in &mut self.rows {
                    r.checked = true;
                }
            }
            if ui.button("反选").clicked() {
                for r in &mut self.rows {
                    r.checked = !r.checked;
                }
            }
            commit = ui.add_enabled(!changes.is_empty(), egui::Button::new(format!("应用 {} 处修改", changes.len()))).clicked();
        });
        ui.weak("保留图层名和未改动的文字样式，所有替换可一步撤销。");
        for (i, row) in self.rows.iter_mut().enumerate() {
            ui.push_id(row.id, |ui| {
                ui.separator();
                crate::export_dialog::studio::station_check(ui, &mut row.checked, format!("{:02}   {}", i + 1, row.name));
                if row.old != row.value {
                    ui.weak(&row.old);
                }
                ui.add_enabled(row.checked, TextEdit::multiline(&mut row.value).desired_rows(1).desired_width(f32::INFINITY));
            });
        }
        if commit {
            match app.run("layer.studioText", json!({"doc":now.0,"revision":now.1,"changes":changes})) {
                Ok(_) => {
                    self.load = (0, 0);
                    self.status = format!("已替换 {} 处", changes.len());
                }
                Err(e) => self.status = e,
            }
        }
    }
}
