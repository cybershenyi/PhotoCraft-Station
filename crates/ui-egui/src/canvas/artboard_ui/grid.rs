#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub rows: usize,
    pub columns: usize,
    pub gap: u32,
    pub vertical: bool,
}

pub(super) fn controls(ui: &mut egui::Ui, doc: impl std::hash::Hash + std::fmt::Debug, n: usize) -> Option<Grid> {
    if n < 2 {
        return None;
    }
    let key = egui::Id::unique(("artboard-grid", doc, n));
    let mut g = ui.ctx().data_mut(|d| d.get_temp::<Grid>(key)).unwrap_or_else(|| {
        let columns = ((n as f64 * 1.6).sqrt().ceil() as usize).min(n);
        Grid { rows: n.div_ceil(columns), columns, gap: 80, vertical: false }
    });
    ui.separator();
    ui.strong("重新排列画板");
    ui.horizontal_wrapped(|ui| {
        ui.label("行");
        if ui.add(egui::DragValue::new(&mut g.rows).range(1..=n)).changed() {
            g.columns = n.div_ceil(g.rows);
            if n.div_ceil(g.columns) != g.rows {
                g.vertical = true;
            }
        }
        ui.label("列");
        if ui.add(egui::DragValue::new(&mut g.columns).range(1..=n)).changed() {
            g.rows = n.div_ceil(g.columns);
            if n.div_ceil(g.rows) != g.columns {
                g.vertical = false;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("间距");
        ui.add(egui::DragValue::new(&mut g.gap).range(0..=300000).suffix(" px"));
    });
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_value(&mut g.vertical, false, "先横后竖").changed() {
            g.rows = n.div_ceil(g.columns);
        }
        if ui.selectable_value(&mut g.vertical, true, "先竖后横").changed() {
            g.columns = n.div_ceil(g.rows);
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(key, g));
    ui.button(format!("重排全部 {n} 个画板")).on_hover_text("画板内容随页面移动，保留原页序").clicked().then_some(g)
}
