//! One coordinate system for sampling, overlays, the request, and the returned layer.
use super::*;
use egui::{Color32, Stroke, Ui, pos2, vec2};
use image::RgbaImage;
use photocraft_geom::Rect;
use photocraft_raster::Surface;
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Range {
    pub expand: u8,
    pub context: u8,
    pub edge: u8,
    pub deep: u8,
    pub candidate: bool,
    pub align: bool, pub smart: bool, pub blur:u8, pub usm:u8,
}
impl Range {
    pub(super) fn sanitize(mut self) -> Self {
        self.blur=self.blur.min(32);self.usm=self.usm.min(200); self.expand = self.expand.min(2);
        self.context = self.context.min(3);
        self.edge = self.edge.min(100);
        self.deep = self.deep.min(100);
        self
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub selected: Rect,
    pub edit: Rect,
    pub input: Rect,
    pub canvas: Rect,
}
fn enlarge(r: Rect, ratio: f64, canvas: Rect) -> Rect {
    let dx = ((ratio.sqrt() - 1.) * f64::from(r.width()) / 2.).round() as i32;
    let dy = ((ratio.sqrt() - 1.) * f64::from(r.height()) / 2.).round() as i32;
    Rect::new(r.x0.saturating_sub(dx), r.y0.saturating_sub(dy), r.x1.saturating_add(dx), r.y1.saturating_add(dy)).intersect(&canvas)
}
impl Area {
    fn new(selected: Rect, canvas: Rect, range: Range) -> Self {
        let edit = enlarge(
            selected,
            match range.expand {
                1 => 1.2,
                2 => 1.5,
                _ => 1.,
            },
            canvas,
        );
        let input = match range.context {
            3 => canvas,
            2 => enlarge(edit, 2., canvas),
            1 => enlarge(edit, 1.5, canvas),
            _ => edit,
        };
        Self { selected, edit, input, canvas }
    }
    pub(super) fn from_doc(doc: &Document, range: Range) -> Result<Self, String> {
        Ok(Self::new(pixels::bounds(doc)?, doc.bounds(), range))
    }
    fn padded(self) -> Rect {
        enlarge(self.input, 1.44, self.canvas)
    }
    pub(super) fn fit(self, pic: &RgbaImage) -> RgbaImage {
        let scale = |n: i32, dim: u32, full: u32| (n as f64 * dim as f64 / full as f64).round() as u32;
        let x = |v: i32| scale(v - self.input.x0, pic.width(), self.input.width());
        let y = |v: i32| scale(v - self.input.y0, pic.height(), self.input.height());
        let left = x(self.edit.x0).min(pic.width() - 1);
        let top = y(self.edit.y0).min(pic.height() - 1);
        let tile = image::imageops::crop_imm(pic, left, top, (x(self.edit.x1) - left).max(1), (y(self.edit.y1) - top).max(1)).to_image();
        if tile.dimensions() == (self.edit.width(), self.edit.height()) {
            tile
        } else {
            image::imageops::resize(&tile, self.edit.width(), self.edit.height(), image::imageops::FilterType::Lanczos3)
        }
    }
    pub(super) fn mask(self, sel: Option<&Surface>, range: Range) -> Result<Option<Surface>, String> {
        self.blend_mask(sel,range,false)
    }
    pub(super) fn blend_mask(self, sel: Option<&Surface>, range: Range, keep_mask: bool) -> Result<Option<Surface>, String> {
        let r = self.edit;
        let min = r.width().min(r.height()) as f32;
        let edge = f32::from(range.edge) * min * 0.0009;
        let deep = f32::from(range.deep) * min * 0.0028;
        let mut m = vec![255u8; r.width() as usize * r.height() as usize];
        let coverage = |x: i32, y: i32| sel.map_or(1., |s| s.sample_channel(x, y, 0));
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let dx = (x - r.x0).min(r.x1 - x - 1) as f32 + 0.5;
                let dy = (y - r.y0).min(r.y1 - y - 1) as f32 + 0.5;
                let d = dx.min(dy);
                let ramp = |width: f32| {
                    let v = (d / width.max(0.01)).clamp(0., 1.);
                    v * v * (3. - 2. * v)
                };
                // Scale the actual selection shape into the expanded box, including
                // fractional pixels and holes in a non-rectangular selection.
                let sx = self.selected.x0 + (((x - r.x0) as f64 + 0.5) * f64::from(self.selected.width()) / f64::from(r.width())) as i32;
                let sy = self.selected.y0 + (((y - r.y0) as f64 + 0.5) * f64::from(self.selected.height()) / f64::from(r.height())) as i32;
                let a = coverage(sx, sy) * ramp(edge) * (0.34 + 0.66 * ramp(deep));
                m[(y - r.y0) as usize * r.width() as usize + (x - r.x0) as usize] = (a * 255.).round() as u8;
            }
        }
        if !keep_mask && m.iter().all(|n| *n == 255) { Ok(None) } else { pixels::coverage(r, &m).map(Some) }
    }
}
#[derive(Default)]
pub(super) struct Preview {
    // Share the pre-edit document with the preview and subsequent requests.
    original: Option<(Arc<Document>, u64)>,
    ready: Option<((u64, u64, Area), egui::TextureHandle)>,
    pending: Option<((u64, u64, Area), std::sync::mpsc::Receiver<RgbaImage>)>,
}
impl Preview {
    pub(super) fn follow(&mut self, current: Option<&Document>) {
        if let Some((original, _)) = &self.original
            && !current.is_some_and(|doc| doc.id == original.id
                && doc.bounds() == original.bounds()
                && doc.selection.as_ref().map(|s| s.generation()) == original.selection.as_ref().map(|s| s.generation()))
        {
            *self = Self::default();
        }
    }
    pub(super) fn source(&mut self, doc: &Arc<Document>, rev: u64) -> Arc<Document> {
        self.follow(Some(doc));
        if doc.selection.is_none() {
            return doc.clone();
        }
        self.original.get_or_insert_with(|| (doc.clone(), rev)).0.clone()
    }
    pub(super) fn pinned(&self) -> bool {
        self.original.is_some()
    }

    pub(super) fn ensure(&mut self, ctx: &egui::Context, doc: Arc<Document>, rev: u64, area: Area) {
        self.follow(Some(&doc));
        let (doc, rev) = self.original.clone().unwrap_or((doc, rev));
        let key = (doc.id.0, rev, area);
        if self.ready.as_ref().is_some_and(|r| r.0 != key) {
            self.ready = None;
        }
        if let Some((stamp, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(pic) => {
                    if *stamp == key {
                        self.ready = Some((key, pixels::texture(ctx, "Selection", &pic)));
                    }
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.pending = None,
                _ => return,
            }
        }
        if self.ready.as_ref().is_some_and(|r| r.0 == key) {
            return;
        }
        self.ready = None;
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some((key, rx));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let b = area.padded();
            let ratio = (1024. / (b.width().max(b.height()) as f64)).min(1.);
            let dims = [b.width(), b.height()].map(|n| (n as f64 * ratio).round().max(1.) as u32);
            let pic = photocraft_compose::render_reduced_rect(&doc, b, dims[0], dims[1]).to_rgba8();
            if let Some(img) = RgbaImage::from_raw(pic.width, pic.height, pic.pixels) {
                let _ = tx.send(img);
            }
            ctx.request_repaint();
        });
    }
    pub(super) fn draw(&self, ui: &mut Ui, size: egui::Vec2, a: Area) -> bool {
        let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "查看选区与参考范围"));
        let painter = ui.painter_at(r);
        painter.rect_filled(r, 4., ui.visuals().extreme_bg_color);
        if let Some(((_, _, key), tex)) = &self.ready
            && *key == a
        {
            let box_ = a.padded();
            let factor = ((size.x - 8.) / box_.width() as f32).min((size.y - 8.) / box_.height() as f32);
            let target = egui::Rect::from_center_size(r.center(), vec2(box_.width() as f32, box_.height() as f32) * factor);
            painter.image(tex.id(), target, egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
            for (idx, rect) in [a.input, a.edit, a.selected].into_iter().enumerate() {
                if idx == 0 && a.input == a.edit || idx == 1 && a.edit == a.selected {
                    continue;
                }
                let tl = target.min + vec2((rect.x0 - box_.x0) as f32, (rect.y0 - box_.y0) as f32) * factor;
                let b = egui::Rect::from_min_size(tl, vec2(rect.width() as f32, rect.height() as f32) * factor);
                let c = [Color32::from_rgb(0, 193, 255), Color32::from_rgb(255, 211, 33), Color32::WHITE][idx];
                let pts = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
                for pair in pts.windows(2) {
                    let d = pair[1] - pair[0];
                    let length = d.length();
                    let dash = [7., 2., length + 1.][idx];
                    let mut offset = 0.;
                    while offset < length {
                        let points = [pair[0] + d.normalized() * offset, pair[0] + d.normalized() * (offset + dash).min(length)];
                        painter.line_segment(points, Stroke::new(2.8, Color32::from_black_alpha(130)));
                        painter.line_segment(points, Stroke::new(1.4, c));
                        offset += dash + 3.;
                    }
                }
            }
        } else {
            painter.text(r.center(), egui::Align2::CENTER_CENTER, "取样中…", egui::TextStyle::Small.resolve(ui.style()), ui.visuals().text_color());
        }
        resp.on_hover_text("放大预览").clicked()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_never_enlarges_output() {
        let c = Rect::new(0, 0, 100, 80);
        let s = Rect::new(0, 20, 20, 40);
        let area = Area::new(s, c, Range { context: 3, ..Range::default() });
        assert_eq!(area.input, c);
        assert_eq!(area.edit, s);
        let img = RgbaImage::from_fn(100, 80, |x, y| image::Rgba([x as u8, y as u8, 12, 255]));
        assert_eq!(area.fit(&img).get_pixel(19, 19).0, [19, 39, 12, 255]);
    }
    #[test]
    fn independent_blend_levels() -> Result<(),String>{
        let r=Rect::new(0,0,100,100);
        let a=Area::new(r,r,Range::default());
        for edge in [true,false] {
            let mut previous=1.01;
            for level in [0,50,100]{
                let mut range=Range::default();
                if edge {range.edge=level;} else {range.deep=level;}
                let mask=a.mask(None,range)?;
                if level==0 {
                    let hard=a.blend_mask(None,range,true)?.ok_or("lost mask at zero")?;
                    assert_eq!(hard.sample_channel(0,50,0),1.);
                }
                let alpha=mask.as_ref().map_or(1.,|m|m.sample_channel(2,50,0));
                assert!(alpha<previous);
                assert!(mask.is_none_or(|m|m.sample_channel(50,50,0)>0.99));
                previous=alpha;
            }
        }
        Ok(())
    }
    #[test]
    fn none_is_exact_and_blending_preserves_center() -> Result<(), String> {
        let c = Rect::new(0, 0, 48, 48);
        let s = Rect::new(9, 6, 39, 36);
        let a = Area::new(s, c, Range::default());
        assert_eq!(a.input, s);
        assert_eq!(a.edit, s);
        let m = a.mask(None, Range { edge: 100, deep: 100, ..Range::default() })?.ok_or("missing mask")?;
        assert!(m.sample_channel(9, 6, 0) < 0.2);
        assert!(m.sample_channel(24, 21, 0) > 0.99);
        Ok(())
    }
}

mod strip;

// Register against the immutable input. Score only textured pixels along
// the perimeter so replacement content in the centre cannot drive the fit.
pub(super) fn register(pic:RgbaImage, reference:&RgbaImage,area:Area)->RgbaImage {
    let (w,h)=reference.dimensions();
    let (rw,rh)=pic.dimensions();
    if w.min(h).min(rw).min(rh)<40 || (rw as f64*h as f64/(rh as f64*w as f64)-1.).abs()>0.03{return pic;}
    // Estimate alignment on the source grid. Preserve the original candidate
    // until confidence is sufficient, then sample it directly in one pass.
    let scaled;
    let probe=if (rw,rh)==(w,h){&pic}else{
        scaled=if rw%w==0 && rh%h==0 {
            image::imageops::thumbnail(&pic,w,h)
        } else {
            image::imageops::resize(&pic,w,h,image::imageops::FilterType::Triangle)
        };
        &scaled
    };
    if let Some(restored) = strip::correct(reference,probe,&pic) {
        return restored;
    }
    let grey=|im:&RgbaImage,x:i32,y:i32|{let p=im.get_pixel(x as u32,y as u32);(p[0] as i32+2*p[1] as i32+p[2] as i32)/4};
    let mut samples=Vec::new();
    let (cx,cy)=(w as i32/2,h as i32/2);
    // A sparse regular grid often falls between the strokes of text
    // or misses all the texture in a narrow context band.
    let grid = 96.min(w.min(h) as i32);
    for j in 1..grid {for i in 1..grid {
        let (x,y)=((i*w as i32/grid).min(w as i32-2),(j*h as i32/grid).min(h as i32-2));
        if area.input!=area.edit{
            let (u,v)=(x+area.input.x0,y+area.input.y0);
            if (area.edit.x0..area.edit.x1).contains(&u)&&(area.edit.y0..area.edit.y1).contains(&v){continue;}
        }else if (grid/5..grid-grid/5).contains(&j)&&(grid/5..grid-grid/5).contains(&i){continue;}
        let v=grey(reference,x,y);
        if (v-grey(reference,x+1,y)).abs()+(v-grey(reference,x,y+1)).abs()>9 && reference.get_pixel(x as _,y as _)[3]>180 {
            samples.push((x,y,v,usize::from(x>=cx)+2*usize::from(y>=cy)));
        }
    }}
    if samples.len()<36{return pic;}
    let step = samples.len().div_ceil(1000);
    let samples:Vec<_> = samples.into_iter().step_by(step).collect();
    let score=|zx:i32,zy:i32,dx:i32,dy:i32|{
        let mut q=[0i32;4];
        for &(x,y,v,k) in &samples{
            let (a,b)=(x+((x-cx)*zx+((x-cx)*zx).signum()*500)/1000+dx,y+((y-cy)*zy+((y-cy)*zy).signum()*500)/1000+dy);
            q[k]+=if a<0||b<0||a>=w as i32||b>=h as i32{60}else{(v-grey(probe,a,b)).abs().min(60)};
        }
        (q.iter().sum::<i32>(),q)
    };
    let (baseline,before)=score(0,0,0,0);
    if baseline<samples.len() as i32*3{return pic;}
    let mut best=(baseline,0,0,0);
    let radius=(w.max(h) as i32/64).clamp(9,18);
    for z in [0,-5,5,-10,10,-15,15,-20,20] {for dy in -radius..=radius {for dx in -radius..=radius {
        let n=score(z,z,dx,dy).0;
        if n<best.0{best=(n,z,dx,dy);}
    }}}
    // Refine scale in 0.1% steps: half-percent quantization is several
    // pixels at the edges of a 4K frame.
    let (_,coarse,x0,y0)=best;
    for z in coarse-4..=coarse+4 {for dy in y0-2..=y0+2 {for dx in x0-2..=x0+2 {
        let n=score(z,z,dx,dy).0;
        if n<best.0{best=(n,z,dx,dy);}
    }}}
    // Model output may drift by different amounts along the two axes.
    // Fit each axis separately, retaining a common scale unless the
    // independent fit reduces the error by a meaningful amount.
    let (initial,z,dx,dy)=best;
    let mut fit=(initial,z,z,dx,dy);
    for stride in [5,1] {
        for horizontal in [true,false] {
            let (_,zx,zy,tx,ty)=fit;
            for offset in -4..=4 {for delta in -3..=3 {
                let (a,b,x,y)=if horizontal {
                    (zx+offset*stride,zy,tx+delta,ty)
                } else {
                    (zx,zy+offset*stride,tx,ty+delta)
                };
                if a.abs().max(b.abs())>35 {continue;}
                let error=score(a,b,x,y).0;
                if error<fit.0 {fit=(error,a,b,x,y);}
            }}
        }
    }
    let (n,zx,zy,dx,dy)=if fit.0*10<initial*9 {fit} else {(initial,z,z,dx,dy)};
    let (_,after)=score(zx,zy,dx,dy);
    // Reject ambiguous evidence (a single changed object, flat gradients, repeated textures).
    if n*4>=baseline*3||n>20*samples.len() as i32||
        (0..4).filter(|&k|after[k]*5<before[k]*4).count()<3{return pic;}
    for sy in -radius..=radius {for sx in -radius..=radius {
        if (sx-dx).abs().max((sy-dy).abs())>2 && score(zx,zy,sx,sy).0 <= n + samples.len() as i32 {return pic;}
    }}
    RgbaImage::from_fn(w,h,|x,y|{
        let a=x as f32+(x as f32-cx as f32)*zx as f32/1000.+dx as f32;
        let b=y as f32+(y as f32-cy as f32)*zy as f32/1000.+dy as f32;
        let a=(a+0.5)*rw as f32/w as f32-0.5;
        let b=(b+0.5)*rh as f32/h as f32-0.5;
        image::imageops::interpolate_bilinear(&pic,a,b).unwrap_or_else(||*reference.get_pixel(x,y))
    })
}

#[test]
fn register_before_selection_crop(){
    let base=RgbaImage::from_fn(140,100,|x,y|image::Rgba([((x*137+y*57+x*y)%251) as u8,((x^y)*79%251)as u8,13,255]));
    let shifted=RgbaImage::from_fn(140,100,|x,y|*base.get_pixel(x.saturating_sub(5),(y+3).min(99)));
    let canvas=Rect::new(0,0,140,100);
    for edit in [Rect::new(52,40,70,55),Rect::new(0,20,22,59),canvas]{
        let a=Area{input:canvas,canvas,edit,selected:edit};
        let large=image::imageops::resize(&shifted,280,200,image::imageops::FilterType::Nearest);
        assert_eq!(a.fit(&register(large,&base,a)),a.fit(&base));
        assert_eq!(a.fit(&register(shifted.clone(),&base,a)),a.fit(&base));
        assert_eq!(register(base.clone(),&base,a),base);
    }
}


#[test]
fn register_independent_axis_drift() {
    let canvas = Rect::new(0,0,400,300);
    let edit = Rect::new(90,70,310,230);
    let area = Area { canvas, edit, input:canvas, selected:edit };
    let pattern = |x:f32,y:f32| {
        let v = (127. + 55.*(x*0.31+y*0.17).sin() + 40.*(y*0.43-x*0.09).cos() + 26.*(x*y*0.002).sin()) as u8;
        image::Rgba([v,v,v,255])
    };
    let base=RgbaImage::from_fn(400,300,|x,y|pattern(x as f32,y as f32));
    let shifted=RgbaImage::from_fn(400,300,|x,y|pattern((x as f32-204.)/1.018+200., (y as f32-147.)/0.986+150.));
    let restored=area.fit(&register(shifted,&base,area));
    let expected=area.fit(&base);
    let error:u64=restored.pixels().zip(expected.pixels()).map(|(a,b)|u64::from(a[0].abs_diff(b[0]))).sum();
    assert!(error<5*220*160,"mean error {}",error/35200);
}
