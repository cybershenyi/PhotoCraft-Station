use crate::i18n::station;
use egui::{Align, Button, Color32, Layout, Rect, RichText, StrokeKind, Ui, vec2};

pub(crate) const FOOTER: f32 = 48.;

pub(crate) fn footer(ui: &mut Ui) -> bool {
    ui.separator();
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.set_height(34.);
        let title = station("完成并退出");
        let button =
            Button::new(RichText::new(title).strong().color(Color32::WHITE)).min_size(vec2(108., 34.)).fill(Color32::from_rgb(5, 98, 194)).corner_radius(6.);
        let response = ui.add(button);
        if response.hovered() || response.has_focus() {
            ui.painter().rect_stroke(response.rect.shrink(2.), 5., (1., Color32::WHITE), StrokeKind::Inside);
        }
        ui.add(egui::Label::new(station("退出后可使用其他工具")).wrap());
        response.clicked()
    })
    .inner
}

pub(crate) fn rim(ui: &Ui, canvas: Rect) {
    if canvas.width() < 16. || canvas.height() < 16. {
        return;
    }
    let now = ui.input(|i| i.time);
    let start = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(egui::Id::unique("bang-rim-start"), || now));
    let t = (now - start) as f32;
    let spread = (t / 0.6).min(1.).sqrt() * (canvas.width().min(canvas.height()) / 160.).min(1.);
    let painter = ui.painter().with_clip_rect(canvas);
    let mut mesh = egui::Mesh::default();
    let corners = [canvas.left_top(), canvas.right_top(), canvas.right_bottom(), canvas.left_bottom()];
    let stops = [(0., 170), (1.8, 242), (3., 122), (7., 76), (13., 32), (14., 70), (15., 29), (23., 14), (24., 36), (25., 12), (40., 0)];
    let n = stops.len() as u32;
    for i in 0..=384 {
        let side = i / 96 % 4;
        let u = (i % 96) as f32 / 96.;
        let phase = i as f32 * std::f32::consts::TAU / 384.;
        let crest = (phase * 3. - t * 1.9).cos();
        let scale = spread * (0.78 + 0.26 * crest + 0.15 * (phase * 5. + t).sin());
        let color = |a| Color32::from_rgba_unmultiplied((40. - 30. * crest) as u8, (147. + 68. * crest) as u8, 255, a);
        let offset = mesh.vertices.len() as u32;
        for (j, &(distance, alpha)) in stops.iter().enumerate() {
            let inset = distance * scale;
            let position = corners[side].lerp(corners[(side + 1) % 4], u);
            let ratio = (position - canvas.min) / canvas.size();
            mesh.colored_vertex(canvas.shrink(inset).min + ratio * canvas.shrink(inset).size(), color(alpha));
            if i > 0 && j > 0 {
                let k = offset + j as u32;
                mesh.add_triangle(k - n - 1, k - n, k);
                mesh.add_triangle(k - n - 1, k, k - 1);
            }
        }
    }
    painter.add(mesh);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}
