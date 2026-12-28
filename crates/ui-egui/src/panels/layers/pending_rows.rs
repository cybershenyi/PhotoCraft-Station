use egui::{Align, Layout, Rect, Sense, Ui, UiBuilder, vec2};

pub(super) fn show(ui: &mut Ui, statuses: &[String]) {
    if statuses.is_empty() {
        return;
    }
    let row = ui.text_style_height(&egui::TextStyle::Body).max(ui.spacing().interact_size.y).max(17.) + 8.;
    let gap = 3.;
    let room = ui.available_height();
    let visible = ((room * 0.45 + gap) / (row + gap)).floor().clamp(1., 3.).min(statuses.len() as f32);
    let height = (visible * (row + gap) - gap).min(room);
    if height <= 0. || ui.available_width() <= 0. {
        return;
    }

    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let mut area = ui.new_child(UiBuilder::new().id_salt("pending-layers").max_rect(rect).layout(Layout::top_down(Align::Min)));
    area.shrink_clip_rect(rect);
    area.spacing_mut().item_spacing.y = gap;
    egui::ScrollArea::vertical().max_height(height).min_scrolled_height(0.).auto_shrink([false, false]).show(&mut area, |ui| {
        let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.28);
        for status in statuses {
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
            if !ui.is_rect_visible(line) {
                continue;
            }
            ui.painter().rect_filled(line, 0., fill);
            let spinner = Rect::from_center_size(egui::pos2(line.left() + 13., line.center().y), vec2(17., 17.));
            egui::Spinner::new().paint_at(ui, spinner);
            let mut label = line.shrink2(vec2(5., 0.));
            label.min.x = spinner.right() + 5.;
            if label.is_positive() {
                let mut text = ui.new_child(UiBuilder::new().max_rect(label).layout(Layout::left_to_right(Align::Center)));
                text.shrink_clip_rect(label);
                text.add(egui::Label::new(status.as_str()).truncate()).on_hover_text(status);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_rows_reserve_space_and_release_it_immediately() {
        let ctx = egui::Context::default();
        for dark in [true, false] {
            ctx.set_visuals(if dark { egui::Visuals::dark() } else { egui::Visuals::light() });
            for count in [0, 1, 2, 3, 9, 2, 0] {
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(210., 360.))), ..Default::default() };
                let _ = ctx.run_ui(input, |ui| {
                    let statuses = vec!["#7 OpenAI · 生成中   5 秒".to_owned(); count];
                    let start = ui.cursor().top();
                    let line = ui.text_style_height(&egui::TextStyle::Body).max(ui.spacing().interact_size.y).max(17.) + 8.;
                    show(ui, &statuses);
                    let (layer, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
                    let height = layer.top() - start;
                    if count == 0 {
                        assert_eq!(height, 0.);
                    } else {
                        let n = count.min(3) as f32;
                        assert!(height >= n * line + (n - 1.) * 3.);
                        assert!(height < n * line + n * 3. + ui.spacing().item_spacing.y + 1.);
                    }
                });
            }
        }
    }
}
