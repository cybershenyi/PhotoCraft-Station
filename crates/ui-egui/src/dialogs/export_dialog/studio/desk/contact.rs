//! Local, explicitly reviewed images for the layer naming assistant.
//! The exact PNG bytes behind each preview are sent only via the second button.
use super::*;

type Stamp = (u64, u64, Vec<LayerId>);
type Raw = Vec<(u64, image::RgbaImage)>;
#[derive(Default)]
pub(super) struct Contact {
    stamp: Option<Stamp>,
    pending: Option<Receiver<Result<Raw, String>>>,
    ready: Vec<(u64, TextureHandle, Arc<Vec<u8>>)>,
    error: String,
}
fn sample(doc: Arc<Document>, layers: &[LayerId]) -> Result<Raw, String> {
    let mut output = Vec::new();
    for &id in layers {
        let layer = doc.layer(id).ok_or("所选图层已移除")?;
        if doc.effective_locks(id).all {
            return Err("请取消选择锁定图层后重试".into());
        }
        let b = layer.surface().map_or_else(|| doc.bounds(), |s| s.content_bounds().intersect(&doc.bounds()));
        let rendered = pixels::snapshot(&doc, Some(id), b)?;
        let small = image::DynamicImage::ImageRgba8(rendered).thumbnail(256, 256).to_rgba8();
        if small.pixels().all(|p| p[3] == 0) {
            return Err(format!("「{}」没有可见内容，请取消选择后重试", layer.name));
        }
        output.push((id.0, small));
    }
    Ok(output)
}
impl Contact {
    pub(super) fn panel(&mut self, ui: &mut egui::Ui, doc: &Arc<Document>, revision: u64, ids: &[LayerId], enabled: bool) -> Vec<(u64, Arc<Vec<u8>>)> {
        let current = (doc.id.0, revision, ids.to_vec());
        if self.stamp.as_ref().is_some_and(|old| old != &current) && self.pending.is_none() {
            *self = Self::default();
        }
        if self.pending.is_none() && self.ready.is_empty() {
            let valid = (1..=8).contains(&ids.len());
            if ui.add_enabled(valid, Button::new("预览选中图层 · 按画面拟名")).clicked() {
                let (tx, rx) = std::sync::mpsc::channel();
                self.stamp = Some(current.clone());
                self.pending = Some(rx);
                self.error.clear();
                let doc = Arc::clone(doc);
                let layers = ids.to_vec();
                std::thread::spawn(move || {
                    let _ = tx.send(sample(doc, &layers));
                });
            }
            if !valid {
                ui.weak("请选中 1 至 8 个图层");
            }
        }
        if let Some(rx) = &self.pending {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => {
                    ui.spinner();
                    return Vec::new();
                }
                Err(TryRecvError::Disconnected) => Err("缩略图生成中断".into()),
            };
            self.pending = None;
            if self.stamp.as_ref() != Some(&current) {
                *self = Self::default();
                return Vec::new();
            }
            match result.and_then(|items| {
                items
                    .into_iter()
                    .map(|(id, img)| {
                        let png = Arc::new(pixels::png(&img)?);
                        Ok((id, pixels::texture(ui.ctx(), "图层拟名", &img), png))
                    })
                    .collect::<Result<Vec<_>, String>>()
            }) {
                Ok(items) => self.ready = items,
                Err(e) => self.error = e,
            }
        }
        if !self.error.is_empty() {
            ui.label(&self.error);
        }
        if self.ready.is_empty() {
            return Vec::new();
        }
        ui.weak("仅向上方服务发送以下缩略图及对应名称、类型、编号。");
        ui.horizontal_wrapped(|ui| {
            for (id, texture, _) in &self.ready {
                let size = texture.size_vec2();
                let label = doc.layer(LayerId(*id)).map(|l| l.name.as_str()).unwrap_or("");
                ui.image((texture.id(), size * (70. / size.max_elem()))).on_hover_text(label);
            }
        });
        if ui.add_enabled(enabled, Button::new(format!("发送 {} 张缩略图并拟名", self.ready.len()))).clicked() {
            let ready = std::mem::take(&mut self.ready);
            return ready.into_iter().map(|(id, _, bytes)| (id, bytes)).collect();
        }
        if ui.button("收起预览").clicked() {
            *self = Self::default();
        }
        Vec::new()
    }
}
