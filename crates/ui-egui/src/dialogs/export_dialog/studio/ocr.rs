//! Offline recognition of a snapshot. Never insert a result into a different revision.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{Receiver, TryRecvError, channel},
};
#[derive(serde::Deserialize)]
struct Line {
    text: String,
    confidence: f32,
    x: f32,
    y: f32,
    height: f32,
    #[serde(default)]
    selected: bool,
}
#[derive(Default)]
pub(super) struct Ocr {
    pending: Option<Receiver<Result<Vec<Line>, String>>>,
    target: (u64, u64),
    lines: Vec<Line>,
    status: String,
}
fn recognize(bytes: Vec<u8>) -> Result<Vec<Line>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("recognize");
    let mut job = Command::new(exe).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let written = job.stdin.take().ok_or("无法启动识别")?.write_all(&bytes);
    let out = job.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() || written.is_err() {
        return Err("本地识别失败".into());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}
pub(super) fn start(app: &mut PhotocraftApp) -> Result<(), String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let fields = json!({"format":"png","metadata":"none","profile":"srgb","scale":100});
    let fields = fields.as_object().ok_or("缺少参数")?;
    let src = effective_source_profile(app, &st.doc);
    let out = export_for_encoding(&st.doc, fields, None, &src)?;
    let (bytes, _) = app.services.export.as_ref().ok_or("缺少编码器")?(&out, "snapshot.png", &settings(fields))?;
    let (tx, rx) = channel();
    app.delivery.ocr = Ocr { pending: Some(rx), target: (st.doc.id.0, st.revision), ..Default::default() };
    std::thread::spawn(move || {
        let _ = tx.send(recognize(bytes));
    });
    Ok(())
}
impl Ocr {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, doc: Option<(&Document, u64)>) -> Option<Value> {
        let Some((doc, rev)) = doc else {
            ui.label("请先打开文档");
            return None;
        };
        if let Some(rx) = &self.pending {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
            match rx.try_recv() {
                Ok(Ok(lines)) => {
                    self.status = format!("识别到 {} 行", lines.len());
                    self.lines = lines;
                }
                Ok(Err(e)) => self.status = e,
                Err(TryRecvError::Disconnected) => self.status = "识别中断".into(),
                _ => {
                    ui.spinner();
                    ui.label("正在本机识别…");
                    return None;
                }
            }
            self.pending = None;
        }
        if ui.button("本地识别当前画布").clicked() {
            return Some(Value::Null);
        }
        ui.label(&self.status);
        if !self.lines.is_empty() && self.target != (doc.id.0, rev) {
            ui.label("画布已变更，请重新识别");
            return None;
        }
        if self.lines.is_empty() {
            return None;
        }
        ui.horizontal(|ui| {
            if ui.button("全选").clicked() {
                for line in &mut self.lines {
                    line.selected = true;
                }
            }
            if ui.button("反选").clicked() {
                for line in &mut self.lines {
                    line.selected = !line.selected;
                }
            }
            if ui.button("复制全部").clicked() {
                ui.ctx().copy_text(self.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n"));
                self.status = "已复制全部文字".into();
            }
            ui.weak(format!("已选 {} / {} 行", self.lines.iter().filter(|l| l.selected).count(), self.lines.len()));
        });
        if ui.button("复制选中行").clicked() {
            let text = self.lines.iter().filter(|l| l.selected).map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
            if !text.is_empty() {
                ui.ctx().copy_text(text);
                self.status = "已复制".into();
            }
        }
        for (i, line) in self.lines.iter_mut().enumerate() {
            let r = ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut line.selected, format!("{:.0}%", line.confidence * 100.));
                    ui.text_edit_singleline(&mut line.text);
                    ui.button("创建文字层").clicked()
                })
                .inner
            });
            if r.inner {
                return Some(
                    json!({"text":line.text,"x":line.x*doc.size.width as f32,"y":line.y*doc.size.height as f32,"size":(line.height*doc.size.height as f32*72./doc.resolution_dpi).clamp(1.,1000.)}),
                );
            }
        }
        None
    }
}
