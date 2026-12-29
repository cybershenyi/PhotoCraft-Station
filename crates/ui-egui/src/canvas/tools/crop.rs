//! The Crop family's adapter: the canvas body shows the frame (`show_frame`), the framework's `CropToolPass` over what
//! the body reported is the host's tool, and `finish` hands its output to the one `image.crop` mapping. The tool itself
//! lives at `app.canvas_tools.crop.tool` (`CropHost`); this module keeps no state.

use craft::draw::ui::crop::{CropOutput, CropShown, CropTool, CropToolPass};

use crate::PhotocraftApp;
use crate::crop_ui::CropRun;

/// The tool for one pass of the host: `tool` over this pass's `run`, with what the canvas body's frame reported in the
/// same pass (`shown`, from [`show_frame`]).
pub(crate) fn pass<'a>(tool: &'a mut CropTool, run: &'a CropRun, ctx: &'a egui::Context, shown: Option<CropShown>) -> CropToolPass<'a> {
    tool.pass(run.input(ctx), shown)
}

/// Shows the Crop tool's frame in the canvas body at `rect`. What it reported goes to the host's pass of this canvas
/// (`tools::run`), which hands its snap lines and autoscroll to the host and its events to [`finish`]. While a Blur Gallery
/// dialog is open the canvas's presses are its pins': the frame, which covers the whole canvas above them, is not shown
/// (#26778).
pub(crate) fn show_frame(app: &mut PhotocraftApp, ui: &mut egui::Ui, rect: egui::Rect) -> Option<CropShown> {
    if crate::blur_pins::gallery_open(app) {
        return None;
    }
    let run = CropRun::of(app)?;
    let ctx = ui.ctx().clone();
    let shown=app.canvas_tools.crop.tool.show_frame(ui, rect, &run.input(&ctx));
    if let (Some(frame),Some(view))=(crate::crop_ui::frame(app),crate::type_transform::view_of(ui)) {
        let corners=frame.corners().map(|p|view.to_screen(p));
        let painter=ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        for (color,pad) in [(egui::Color32::from_black_alpha(190),2.),(egui::Color32::WHITE,0.)] {
            for i in 0..4 {
                let (a,b)=(corners[i],corners[(i+1)%4]);
                let len=a.distance(b);
                if len<1. {continue;}
                let d=(b-a)/len;
                let arm=d*(len*0.21).min(15.);
                let mid=a.lerp(b,0.5);
                painter.line_segment([a,b],(1.3+pad,color));
                for line in [[a,a+arm],[b-arm,b],[mid-arm*0.53,mid+arm*0.53]]{
                    painter.line_segment(line,(3.8+pad,color));
                }
            }
        }
    }
    Some(shown)
}

/// Applies what the pass reported while the live Crop tool is still held by the canvas rig.
pub(crate) fn finish(app: &mut PhotocraftApp, tool: &mut CropTool, output: CropOutput) {
    crate::crop_ui::finish(app, tool, output);
}
