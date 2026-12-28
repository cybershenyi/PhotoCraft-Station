use egui::ecolor::Hsva;
use egui::{Color32, Rect, Sense, Ui, pos2, vec2};

// HSB percentages in the display RGB space, not linear light.
fn rgb(hsb: Hsva) -> [u8; 3] {
    hsb.to_rgb().map(|v| (255.0 * v).round() as u8)
}
fn color(hsb: Hsva) -> Color32 {
    let [r, g, b] = rgb(hsb);
    Color32::from_rgb(r, g, b)
}
fn gradient(ui: &Ui, rect: Rect, corners: [Color32; 4]) {
    let mut mesh = egui::epaint::Mesh::default();
    for (p, c) in [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].into_iter().zip(corners) {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 3, 0);
    ui.painter().add(mesh);
}
pub(super) fn button(ui: &mut Ui, value: &mut [u8; 3]) -> bool {
    let original = *value;
    let [r, g, b] = original;
    let response = ui.add_sized([34., 26.], egui::Button::new("").fill(Color32::from_rgb(r, g, b))).on_hover_text("HSB");
    let edge = ui.visuals().text_color().gamma_multiply(if response.hovered() { 0.95 } else { 0.52 });
    ui.painter().rect_stroke(response.rect, ui.style().interact(&response).corner_radius, (1., edge), egui::StrokeKind::Inside);
    let id = response.id.with("hsb");
    egui::Popup::from_toggle_button_response(&response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(234.);
        let mut c = ui.data(|d| d.get_temp::<Hsva>(id)).filter(|c| rgb(*c) == original).unwrap_or_else(|| Hsva::from_rgb(original.map(|v| v as f32 / 255.)));
        ui.horizontal(|ui| {
            for (label, v, max, suffix) in [("H", &mut c.h, 360.0, "°"), ("S", &mut c.s, 100.0, "%"), ("B", &mut c.v, 100.0, "%")] {
                ui.label(label);
                let mut n = *v * max;
                if ui.add(egui::DragValue::new(&mut n).range(0.0..=max).fixed_decimals(0).suffix(suffix)).changed() {
                    *v = n / max;
                }
            }
        });
        let (sv, pick) = ui.allocate_exact_size(vec2(234., 190.), Sense::click_and_drag());
        if let Some(p) = pick.interact_pointer_pos() {
            c.s = ((p.x - sv.left()) / sv.width()).clamp(0., 1.);
            c.v = ((sv.bottom() - p.y) / sv.height()).clamp(0., 1.);
        }
        let (bar, hue) = ui.allocate_exact_size(vec2(234., 14.), Sense::click_and_drag());
        if let Some(p) = hue.interact_pointer_pos() {
            c.h = ((p.x - bar.left()) / bar.width()).clamp(0., 1.);
        }
        let pure = |h| color(Hsva::new(h, 1., 1., 1.));
        gradient(ui, sv, [Color32::WHITE, pure(c.h), pure(c.h), Color32::WHITE]);
        gradient(ui, sv, [Color32::TRANSPARENT, Color32::TRANSPARENT, Color32::BLACK, Color32::BLACK]);
        for i in 0..6 {
            let (a, b) = (i as f32 / 6., (i + 1) as f32 / 6.);
            let slice = Rect::from_min_max(pos2(bar.left() + a * bar.width(), bar.top()), pos2(bar.left() + b * bar.width(), bar.bottom()));
            gradient(ui, slice, [pure(a), pure(b), pure(b), pure(a)]);
        }
        for p in [pos2(sv.left() + c.s * sv.width(), sv.bottom() - c.v * sv.height()), pos2(bar.left() + c.h * bar.width(), bar.center().y)] {
            ui.painter().circle_stroke(p, 4.5, (2.5, Color32::BLACK));
            ui.painter().circle_stroke(p, 4.5, (1.25, Color32::WHITE));
        }
        ui.data_mut(|d| d.insert_temp(id, c));
        *value = rgb(c);
    });
    *value != original
}
pub(super) fn components(value: [u8; 3]) -> [f32; 3] {
    let c = Hsva::from_rgb(value.map(|v| v as f32 / 255.));
    [c.h * 360., c.s * 100., c.v * 100.]
}
pub(super) fn parse(value: &serde_json::Value) -> Result<[u8; 3], String> {
    let a = value.as_array().filter(|a| a.len() == 3).ok_or("HSB 需要三个数值")?;
    let read = |i: usize, max: f64| a[i].as_f64().filter(|v| (0.0..=max).contains(v)).map(|v| (v / max) as f32).ok_or("HSB 数值越界");
    Ok(rgb(Hsva::new(read(0, 360.)?, read(1, 100.)?, read(2, 100.)?, 1.)))
}
