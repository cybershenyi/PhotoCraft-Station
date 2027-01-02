//! Offline recognition of a snapshot. Never insert a result into a different revision.
use super::*;
mod hsb;
mod screenshot;
mod results;
mod library;
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::{Arc as ScanArc, OnceLock as ScanResult},
};
fn ios_runs(text: &str, weight: u16, display: bool, wide_date: bool) -> Vec<Value> {
    let mut runs = Vec::new();
    let mut last = None;
    let mut end = 0;
    for c in text.chars() {
        let date_separator = wide_date && c == '-' && matches!(end, 4 | 7);
        let western = !date_separator && (c.is_ascii() || matches!(c, 'À'..='ɏ' | '–' | '—' | '−' | '¥'));
        if last != Some(western) {
            let family = if western { western_family(display) } else { "PingFang SC" };
            runs.push(json!({"start":end, "font":family, "weight":weight}));
            last = Some(western);
        }
        end += 1;
        if let Some(run) = runs.last_mut() {run["end"] = json!(end);}
    }
    runs
}

fn western_family(display: bool) -> &'static str {
    if display { "SF Pro Display" } else { "SF Pro Text" }
}

fn ios_screenshot(w:u32,h:u32, lines:&[Line]) -> bool {
    // Full-size phone captures, or a consistent set of matched system faces.
    let phone = matches!((w.min(h),w.max(h)), (640,1136)|(750,1334)|(828,1792)|(1125,2436)
        |(1242,2208)|(1242,2688)|(1080,2340)|(1170,2532)|(1179,2556)|(1284,2778)
        |(1290,2796)|(1206,2622)|(1320,2868)|(1260,2736));
    let sf = lines.iter().filter_map(|l|l.style.as_ref()).filter(|m|m.font.starts_with("SF Pro")
        && (m.source.contains("样本命中") || m.source.contains("版式推测"))).count();
    sf >= 2 || (phone && (sf>0 || lines.iter().any(|l| {
        let t=l.text.replace('：',":");
        l.y<0.09 && t.chars().take(3).any(|c|c==':') && t.chars().filter(char::is_ascii_digit).count()>=3
    })))
}

fn ios_available(display:bool) -> bool {
    let mut engine = photocraft_text::shared().lock().unwrap_or_else(|e| e.into_inner());
    engine.fonts.has_family("PingFang SC") && engine.fonts.has_family(western_family(display))
}

fn ios_controls(ui:&mut egui::Ui,m:&mut Match)->bool {
    let mut changed=false;
    let available = [ios_available(false),ios_available(true)];
    if !available[m.ios_display as usize] { m.ios_display = available[1]; }
    changed |= ui.add_enabled(available[0] || available[1],egui::Checkbox::new(&mut m.ios_mixed,"iOS 混排")).changed();
    if m.ios_mixed {
        egui::ComboBox::from_id_salt("quick-ios-face").width(68.).selected_text(if m.ios_display{"Display"}else{"Text"}).show_ui(ui,|ui|{
            for (display,label) in [(false,"SF Pro Text"),(true,"SF Pro Display")]{
                if ui.add_enabled(available[display as usize],egui::Button::selectable(m.ios_display==display,label)).clicked(){
                    m.ios_display=display;changed=true;
                }
            }
        });
    }
    changed
}

#[derive(Clone,serde::Deserialize)]
struct Match {
    #[serde(default)] wide_date: bool,
    #[serde(default)] ios_mixed: bool,
    #[serde(default)] ios_display: bool,
    #[serde(default)] align: String,
    font: String,
    #[serde(default)] source: String,
    weight: u16,
    rgb: [u8; 3],
    px: f32,
    #[serde(default)] scale: Option<f32>,
    x: f32,
    baseline: f32,
}
#[derive(Clone,serde::Deserialize)]
struct Line {
    #[serde(default)]
    style: Option<Match>,
    text: String,
    #[serde(default)]
    words: Vec<String>,
    #[serde(default)]
    picked: Vec<bool>,
    confidence: f32,
    x: f32,
    y: f32,
    #[serde(default)]
    width: f32,
    height: f32,

}
#[derive(Default)]
pub(super) struct Ocr {
    pending: Option<ScanArc<ScanResult<Result<Vec<Line>, String>>>>,
    target: (u64, u64),
    popup_at: Option<egui::Pos2>,
    popup_rect: Option<egui::Rect>,
    import_notice: String,
    source_doc: Option<std::sync::Arc<Document>>,
    checked_rev: Option<u64>,
    area: Option<photocraft_geom::Rect>,
    scheduled: Option<(u64, u64, std::time::Instant)>,
    live: std::sync::Arc<()>,
    lines: Vec<Line>,
    status: String,
    editing: Option<usize>,
    batch: std::collections::BTreeMap<usize,String>,
    draft: String,
    focus: bool,
    hide_boxes: bool,
    custom_rects: std::collections::HashMap<usize,DocRect>,
    drawing: bool,
    original_weights: std::collections::HashMap<usize,u16>,
    pinned_anchors: std::collections::HashMap<usize,[f64;2]>,
    manual_weights: std::collections::HashSet<usize>,
    searching: bool,
    font_query:String,
    choice:usize,
    segment: Option<segments::Editor>,
    preview: Option<QuickPreview>,
    written: std::collections::HashMap<usize,(LayerId,photocraft_geom::Rect,String)>,
    composing: bool,
    mode: u8,
    drag: Option<egui::Pos2>,
    burst_at: Option<f64>,
    copied: Option<String>,
    copy_dirty: bool,
}
pub(super) fn suggest(file: &Path) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("recognize");
    let out = Command::new(exe).arg(file).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("无法读取预览".into());
    }
    let positions: Vec<Line> = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    suggest_lines(positions)
}
fn suggest_lines(positions:Vec<Line>)->Result<String,String>{
    let mut lines = positions.into_iter().filter(|l| l.confidence >= 0.45 && l.text.chars().count() > 1).collect::<Vec<_>>();
    let score = |l: &Line| l.height * (1.25 - l.y * 0.5) * l.confidence;
    lines.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let title = lines.first().ok_or("没有识别到标题")?.text.clone();
    let words = lines
        .iter()
        .take(5)
        .skip(1)
        .flat_map(|l| l.words.iter())
        .filter(|w| (2..=10).contains(&w.chars().count()) && !title.contains(w.as_str()) && w.chars().any(char::is_alphabetic))
        .take(2)
        .cloned()
        .collect::<Vec<_>>();
    let label = std::iter::once(title).chain(words).collect::<Vec<_>>().join(" ");
    Ok(label.chars().filter(|c| !c.is_control() && !"/:?!*<>|".contains(*c)).take(42).collect::<String>().trim_matches(['.', ' ']).to_owned())
}
fn run_vision(bytes: Vec<u8>, need_style: bool, original: Option<&Path>,crop:Option<(DocRect,DocRect)>) -> Result<Vec<Line>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("recognize");
    let mut command = Command::new(exe);
    command.env("PCS_OCR_FIELDS",library::path());
    command.env_remove("PCS_OCR_ORIGINAL").env_remove("PCS_OCR_GEOMETRY");
    if let Some((a,c))=crop{command.env("PCS_OCR_GEOMETRY",format!("{},{},{},{}",a.x0,a.y0,c.width(),c.height()));}
    if let Some(path) = original { command.env("PCS_OCR_ORIGINAL", path); }
    let mut job = command.env("PCS_MATCH_FONTS", if need_style { "1" } else { "0" }).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let written = job.stdin.take().ok_or("无法启动识别")?.write_all(&bytes);
    let out = job.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() || written.is_err() {
        return Err("本地识别失败".into());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}
// Only the immutable Vision result is shared. Each panel owns its draft and selection.
impl Ocr {
    fn fresh_view(&self) -> Self {
        Self { target:self.target, area:self.area, mode:1, source_doc:self.source_doc.clone(),
               live:self.live.clone(), pending:self.pending.clone(), ..Self::default() }
    }
}
fn quick_job(app:&mut PhotocraftApp, force:bool) -> Result<Ocr,String> {
    let st=app.session.active().ok_or("请先打开文档")?;
    let key=(st.doc.id.0, st.revision);
    let area=pixels::bounds(&st.doc)?;
    if !force && let Some(job)=&app.delivery.quick_preload
        && job.target==key && job.area==Some(area)
        && !matches!(job.pending.as_ref().and_then(|p|p.get()),Some(Err(_))) {
        return Ok(job.fresh_view());
    }
    let job=scan_mode(app,true)?;
    app.delivery.quick_preload=Some(job.fresh_view());
    Ok(job)
}

pub(crate) fn start(app: &mut PhotocraftApp) -> Result<(), String> {
    app.delivery.ocr = scan_mode(app, false)?;
    Ok(())
}

pub(super) fn warm(app: &mut PhotocraftApp, ctx: &egui::Context, immediate: bool) {
    let Some(st)=app.session.active() else {
        app.delivery.ocr=Ocr::default();
        app.delivery.quick_preload=None;
        return;
    };
    let key=(st.doc.id.0,st.revision);
    // Check the canvas before even inspecting a potentially expensive selection mask.
    let canvas = st.doc.bounds();
    if !immediate && !screenshot::should_preload(canvas.width(), canvas.height()) {
        if app.delivery.ocr.target != key {
            app.delivery.ocr = Ocr::default();
        }
        app.delivery.ocr.scheduled = None;
        if app.delivery.quick_preload.as_ref().is_some_and(|job| job.target != key) {
            app.delivery.quick_preload = None;
        }
        return;
    }
    let area=pixels::bounds(&st.doc).ok();
    if app.delivery.quick_preload.as_ref().is_some_and(|j|j.target!=key || j.area!=area) {
        app.delivery.quick_preload=None;
    }
    let Some(area)=area else {app.delivery.ocr=Ocr::default();return};
    let cache=&mut app.delivery.ocr;
    if cache.target==key && cache.area==Some(area) {cache.scheduled=None;return}
    if !immediate {
        if cache.scheduled.map(|(id,rev,_)|(id,rev))!=Some(key) {
            cache.scheduled=Some((key.0,key.1,std::time::Instant::now()));
        }
        let delay=std::time::Duration::from_millis(450);
        if let Some((_,_,start))=cache.scheduled && start.elapsed()<delay {
            ctx.request_repaint_after(delay.saturating_sub(start.elapsed()));
            return;
        }
    }
    let count=st.doc.layers.len();
    // Copy uses the displayed document. Quick Edit excludes generated cover and text layers.
    if let Ok(job)=quick_job(app,false) && job.source_doc.as_ref().is_some_and(|doc|doc.layers.len()==count) {
        app.delivery.ocr=job;
    } else if let Err(error)=start(app) {
        app.delivery.ocr=Ocr{target:key,area:Some(area),status:error,..Default::default()};
    }
}
fn begin_quick(app:&mut PhotocraftApp,force:bool)->Result<(),String>{
    let job=quick_job(app,force)?;
    super::set_special(app,"studioWords",true);
    app.delivery.quick_edit=Some(job);
    app.delivery.quick_active=true;
    Ok(())
}

// Only the base artwork participates in OCR. Generated layers may be hidden,
// deleted, undone or replaced without invalidating unrelated fields.
fn base_document(doc: &Document) -> Document {
    let mut base = doc.clone();
    base.layers.retain(|l| !((l.is_group() && matches!(l.name.as_str(), QUICK_GROUP | PREVIOUS_GROUP))
        || (l.name == COVER && matches!(l.content, LayerContent::Raster(_)))));
    base
}

fn sync_written_state(app: &mut PhotocraftApp) {
    let (Some(job), Some(st)) = (&mut app.delivery.quick_edit, app.session.active()) else { return };
    if job.target.0 != st.doc.id.0 || job.checked_rev == Some(st.revision) || job.pending.is_some() { return; }
    job.checked_rev = Some(st.revision);
    if job.target.1 != st.revision {
        job.preview = None;
        if job.area != pixels::bounds(&st.doc).ok()
            || !job.source_doc.as_deref().is_some_and(|base| *base == base_document(&st.doc)) { return; }
        job.target.1 = st.revision;
    }
    let origins = &app.delivery.quick_origins;
    let before = job.written.len();
    job.written.clear();
    for group in st.doc.layers.iter().filter(|l| matches!(l.name.as_str(), QUICK_GROUP | PREVIOUS_GROUP)) {
        for layer in group.children().unwrap_or_default() {
            let LayerContent::Text(t) = &layer.content else {continue};
            let Some(rect) = origins.get(&(st.doc.id.0,layer.id)) else {continue};
            if let Some(i) = job.lines.iter().position(|l| field_bounds(l,&st.doc)==*rect) {
                let bounds = layer.surface().map_or(*rect, |s|rect.union(&s.content_bounds()));
                job.written.insert(i,(layer.id,bounds,t.text.clone()));
            }
        }
    }
    if before > job.written.len() {
        job.status = format!("识别到 {} 行", job.lines.len());
    }
}

fn matches_source(app: &PhotocraftApp) -> bool {
    let (Some(job), Some(st)) = (&app.delivery.quick_edit, app.session.active()) else { return false };
    job.target == (st.doc.id.0, st.revision) && job.area == pixels::bounds(&st.doc).ok()
}

pub(super) mod mode;

pub(super) fn panel(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing=egui::vec2(4.,2.);
    ui.spacing_mut().interact_size.y=20.;
    let mut quick = app.delivery.quick_active;
    if quick && app.delivery.quick_edit.is_none(){
        match quick_job(app,false){Ok(job)=>app.delivery.quick_edit=Some(job),Err(e)=>{ui.label(e);}}
    }
    let import = results::tabs(ui, &mut quick);
    if quick != app.delivery.quick_active {
        let dir=super::config();
        let _=std::fs::create_dir_all(&dir);
        let _=std::fs::write(dir.join("words-tab"),if quick{"quick"}else{"copy"});
        if quick && !matches_source(app) {
            if let Err(error) = begin_quick(app,false) {
                ui.label(error);
                return;
            }
        } else {
            // Pause the on-canvas draft when copying, without committing or discarding it.
            app.delivery.quick_active = quick;
        }
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
    if !quick {
        if app.delivery.ocr.copy_panel(ui, app.session.active().map(|s| (s.doc.as_ref(), s.revision))) {
            app.delivery.message = start(app).err().unwrap_or_default();
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
        return;
    }

    sync_written_state(app);
    let current = matches_source(app);
    let Some(job) = &mut app.delivery.quick_edit else { return };
    let retry = job.toolbar(ui, current);
    if import && let Some(result)=library::choose() {
        job.import_notice=match result {
            Ok(info)=>format!("已导入 {} 个样本、{} 个字段，重新识别后生效",info["profiles"],info["fields"]),
            Err(e)=>format!("导入失败 · {e}"),
        };
    }
    if retry {
        if let Err(error) = begin_quick(app,true) { ui.label(error); }
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        return;
    }
    if !current {
        ui.label("文档或选区已变化，以下为上次识别结果。重新识别后可编辑。");
    }
    let write = if job.poll(ui) && !job.lines.is_empty() {
        job.results(ui,current)
    } else {
        if job.pending.is_none() {
            ui.weak(if job.status.is_empty() { "未识别到文字" } else { &job.status });
        }
        false
    };
    if write {
        let mut scan = app.delivery.quick_edit.take().unwrap();
        scan.write_selection(app);
        app.delivery.quick_edit = Some(scan);
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        ui.ctx().request_repaint();
        return;
    }

}

fn scan_mode(app: &PhotocraftApp, need_style: bool) -> Result<Ocr, String> {
    let st = app.session.active().ok_or("请先打开文档")?;
    let area = pixels::bounds(&st.doc)?;
    let canvas = st.doc.bounds();
    let original = if need_style { st.path.clone() } else { None };
    let doc = if need_style { std::sync::Arc::new(base_document(&st.doc)) } else { st.doc.clone() };
    let tx=ScanArc::new(ScanResult::new());
    let rx=tx.clone();
    let scan = Ocr { source_doc: need_style.then(||doc.clone()), mode: 1, area: Some(area), pending: Some(rx), target: (st.doc.id.0, st.revision), ..Default::default() };
    let alive = std::sync::Arc::downgrade(&scan.live);
    struct Completion(ScanArc<ScanResult<Result<Vec<Line>, String>>>);
    impl Drop for Completion {
        fn drop(&mut self) {
            if self.0.get().is_none() { let _ = self.0.set(Err("识别中断".into())); }
        }
    }
    std::thread::spawn(move || {
        let completion = Completion(tx);
        // Limit concurrent Vision jobs while switching documents.
        static WORKER: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = WORKER.lock().unwrap_or_else(|e| e.into_inner());
        if alive.strong_count() == 0 { return; }
        let result = pixels::snapshot(&doc, None, area).and_then(|img| pixels::png(&img)).and_then(|bytes| {
            if alive.strong_count() == 0 { return Err("已取消".into()); }
            run_vision(bytes, need_style, original.as_deref().map(Path::new),Some((area,canvas)))
        }).map(|mut lines| {
            for line in &mut lines {
                if need_style && line.style.is_none(){
                    line.style=Some(Match{wide_date:false,ios_display:false,ios_mixed:false,align:"left".into(),scale:None,font:"PingFang SC".into(),weight:400,source:"需核对".into(),rgb:[0;3],
                        px:line.height*area.height() as f32,x:line.x*area.width() as f32,baseline:line.y*area.height() as f32});
                }
                if let Some(fit) = &mut line.style {
                    if !matches!(fit.align.as_str(), "left" | "center" | "right") {
                        let mid = area.x0 as f32 + (line.x + line.width * 0.5) * area.width() as f32;
                        fit.align = if (mid - canvas.width() as f32 * 0.5).abs() <= line.height * area.height() as f32 * 0.5 {
                            "center"
                        } else { "left" }.into();
                    }
                    fit.x += area.x0 as f32;
                    fit.baseline += area.y0 as f32;
                }
                line.x = (area.x0 as f32 + line.x * area.width() as f32) / canvas.width() as f32;
                line.y = (area.y0 as f32 + line.y * area.height() as f32) / canvas.height() as f32;
                line.width *= area.width() as f32 / canvas.width() as f32;
                line.height *= area.height() as f32 / canvas.height() as f32;
            }
            let wechat = lines.iter().any(|l| ["微信支付", "微信红包", "已存入零钱"].iter().any(|key|l.text.contains(key)));
            if need_style && wechat {
                for line in &mut lines {
                    if let Some(m) = &mut line.style {
                        let lo = *m.rgb.iter().min().unwrap();
                        let hi = *m.rgb.iter().max().unwrap();
                        // Only normalize near-neutral body ink around HSB B=10%.
                        if hi - lo <= 3 && (18..=34).contains(&hi) { m.rgb = [26; 3]; }
                    }
                }
            }
            let ios=ios_screenshot(canvas.width(),canvas.height(),&lines);
            if need_style && (ios || lines.iter().any(|l|l.style.as_ref().is_some_and(|m|m.wide_date))) && ios_available(false) {
                for l in &mut lines {
                    let Some(m)=l.style.as_mut() else {continue};
                    if !ios && !m.wide_date {continue;}
                    m.ios_display=m.wide_date && ios_available(true);
                    m.ios_mixed = !m.font.starts_with("WeChat Sans") && !m.font.contains("Num_Alipay");
                    if m.ios_mixed {
                        m.font=if l.text.is_ascii() {western_family(m.ios_display)} else {"PingFang SC"}.into();
                        m.source="iOS 混排".into();
                        m.scale=None;
                    }
                }
            }
            lines
        });
        let _ = completion.0.set(result);
    });
    Ok(scan)
}
impl Ocr {
    pub(super) fn accept_revision(&mut self, id: u64, rev: u64) {
        if self.target.0 == id {
            self.target.1 = rev;
            self.status = "已原位生成可编辑文字层，原图仍保留".into();
        }
    }
    fn copy_panel(&mut self, ui: &mut egui::Ui, doc: Option<(&Document, u64)>) -> bool {
        let Some((doc, rev)) = doc else {
            ui.label("请先打开文档");
            return false;
        };
        ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
        ui.spacing_mut().button_padding = egui::vec2(5., 2.);
        ui.spacing_mut().interact_size.y = 22.;
        if !self.poll(ui) { return false; }
        let mut action = 0;
        egui::Frame::new().fill(ui.visuals().faint_bg_color).inner_margin(6.).corner_radius(6.).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if ui.button("重新识别").on_hover_text(if doc.selection.is_some() { "本地识别选区" } else { "本地识别当前画布" }).clicked() {
                    action = 6;
                }
                for (mode, name) in [(1, "分词"), (2, "逐字"), (0, "整行")] {
                    if ui.selectable_value(&mut self.mode, mode, name).changed() {
                        self.drag = None;
                        for line in &mut self.lines {line.picked.clear();}
                    }
                }
                ui.separator();
                for (i, name) in ["全选", "反选", "清空", "复制选中", "复制全部"].iter().enumerate() {
                    if ui.selectable_label(false, *name).clicked() { action = i+1; }
                }
            });
        });
        ui.add_space(9.);
        if action == 6 { return true; }
        if self.target != (doc.id.0, rev) || self.area != pixels::bounds(doc).ok() {
            ui.weak("正在更新识别范围…");
            return false;
        }
        if self.lines.is_empty() { ui.weak(&self.status); return false; }
        ui.horizontal(|ui| {
            ui.weak("识别结果");
            ui.separator();
            ui.weak("点按或划选复制 · 右键拆字");
        });
        ui.add_space(5.);
        let now = ui.input(|i| i.time);
        let t = ((now - *self.burst_at.get_or_insert(now)) / 0.25).clamp(0.,1.) as f32;
        let (down,press,release,pos,origin) = ui.input(|i| (i.pointer.primary_down(),i.pointer.primary_pressed(),i.pointer.primary_released(),i.pointer.interact_pos(),i.pointer.press_origin()));
        let mut cells = Vec::new();
        let mut direct = None;
        let mut tapped = None;
        // One wrapping flow for all blocks. Keep line indices for clipboard formatting.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing=egui::vec2(4.,4.);
            ui.spacing_mut().button_padding=egui::vec2(6.,3.);
            ui.spacing_mut().interact_size.y=24.;
        for (i,line) in self.lines.iter_mut().enumerate() {
            let tokens: Vec<_> = match self.mode {
                0 => vec![line.text.clone()],
                1 if !line.words.is_empty() => line.words.clone(),
                _ => line.text.chars().map(|c|c.to_string()).collect(),
            };
            line.picked.resize(tokens.len(),false);
                for (j,token) in tokens.into_iter().enumerate(){
                    let picked=&mut line.picked[j];
                    if !token.trim().is_empty(){
                        match action {1=>*picked=true,2=>*picked=!*picked,3=>*picked=false,_=>{}}
                        let button=egui::Button::new(egui::RichText::new(&token).size(14.)).selected(*picked).sense(egui::Sense::click_and_drag());
                        let r=ui.add(button).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if t<1. && !down {
                            // Fade the initial burst over fixed hit boxes, keeping the first click live.
                            let delay=(cells.len()%7) as f32 * 0.04;
                            let opacity=((1.-t)/(1.-delay)).min(1.);
                            ui.painter().rect_filled(r.rect,4.,ui.visuals().panel_fill.gamma_multiply(opacity*opacity));
                            ui.ctx().request_repaint();
                        }
                        if (r.is_pointer_button_down_on() && press) || r.clicked() || r.drag_started() && self.drag.is_none() {
                            tapped=Some((i,j));
                        }
                        if token.chars().count()>1 {
                            r.context_menu(|ui|{
                                ui.weak("拆字复制");
                                ui.horizontal_wrapped(|ui|{
                                    for ch in token.chars().filter(|c|!c.is_whitespace()){
                                        if ui.button(ch.to_string()).clicked(){direct=Some(ch.to_string());ui.close();}
                                    }
                                });
                            });
                        }
                        cells.push((i,j,token,Some(r.rect.intersect(ui.clip_rect()))));
                    } else {cells.push((i,j,token,None));}
                }
        }
        });
        if let Some((i,j))=tapped {
            let add=ui.input(|i|i.modifiers.command || i.modifiers.shift);
            if !add {for line in &mut self.lines {line.picked.fill(false);}}
            self.lines[i].picked[j]=true;
            self.drag=origin.or(pos);
        }
        let mut auto=tapped.is_some() && !down;
        if let Some(last)=self.drag {
            if let Some(p)=pos {
                let delta=p-last;
                let steps=((delta.length()/3.).ceil() as usize).clamp(1,2048);
                for (i,j,_,rect) in &cells {
                    if let Some(rect)=rect && rect.is_positive() && rect.intersects(egui::Rect::from_two_pos(last,p))
                        && (0..=steps).any(|k|rect.contains(last+delta*(k as f32/steps as f32))) {
                        self.lines[*i].picked[*j]=true;
                    }
                }
                self.drag=Some(p);
            }
            auto |= release;
            if !down {self.drag=None;}
            ui.ctx().request_repaint();
        }
        let mut result=String::new();
        let mut sep=String::new();
        let mut previous=None;
        for (i,j,token,rect) in &cells {
            if rect.is_none() {sep.push_str(token);continue;}
            if self.lines[*i].picked[*j] {
                if let Some(prev)=previous {
                    if prev!=*i { result.push('\n'); }
                    else { result.push_str(&sep); }
                }
                result.push_str(token);
                previous=Some(*i);
            }
            sep.clear();
        }
        if action==5 {direct=Some(self.lines.iter().map(|l|l.text.as_str()).collect::<Vec<_>>().join("\n"));}
        if let Some(text)=direct.or_else(||((auto || action==4) && !result.is_empty()).then_some(result)) {
            ui.ctx().copy_text(text.clone());
            self.status=format!("已复制 {} 字",text.chars().count());
            self.copied=Some(text);
            self.copy_dirty=false;
        }
        ui.separator();
        ui.weak(&self.status);
        if let Some(text) = &mut self.copied {
            ui.label("复制结果 · 校对后移开焦点或按 ⌘ / Ctrl + 回车更新");
            let id=ui.make_persistent_id("ocr-review");
            let submit=ui.memory(|m|m.has_focus(id)) && ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::Enter));
            let edit=ui.add(egui::TextEdit::multiline(text).id(id).desired_rows(3).desired_width(f32::INFINITY));
            self.copy_dirty|=edit.changed();
            if submit || (edit.lost_focus() && self.copy_dirty && self.drag.is_none() && !auto) {
                ui.ctx().copy_text(text.clone());
                self.copy_dirty=false;
                self.status="已更新剪贴板".into();
            }
        }
        false
    }
    fn poll(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(rx) = &self.pending {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            match rx.get() {
                Some(Ok(lines)) => {
                    self.status=format!("识别到 {} 行",lines.len());
                    self.lines=lines.clone();
                }
                Some(Err(e)) => self.status=e.clone(),
                None => {
                    ui.spinner();
                    ui.label("正在本机识别…");
                    return false;
                }
            }
            self.pending = None;
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
        true
    }
    fn params(&self, i: usize, doc: &Document) -> Value {
            let line = &self.lines[i];
            if let Some(m) = &line.style {
                let [r, g, b] = m.rgb;
                let (align,x) = match m.align.as_str() {
                    "center" => ("center", (line.x + line.width*0.5)*doc.size.width as f32),
                    "right" => ("right", (line.x + line.width)*doc.size.width as f32),
                    _ => ("left",m.x),
                };
                return json!({"text":line.text,"font":m.font,"color":format!("#{r:02x}{g:02x}{b:02x}"),"x":x,"y":m.baseline,
                    "weight":m.weight,"align":align,"horizontalScale":m.scale.unwrap_or(100.).clamp(80.,125.),"verticalScale":100.0,"size":(m.px*72./doc.resolution_dpi).clamp(0.1,1296.)});
            }
                json!({"text":line.text,"horizontalScale":100.0,"verticalScale":100.0,"x":line.x*doc.size.width as f32,"y":line.y*doc.size.height as f32,"size":(line.height*doc.size.height as f32*72./doc.resolution_dpi).clamp(1.,1000.)})
    }
}

use photocraft_doc::{Layer,LayerContent};
use photocraft_geom::Rect as DocRect;

mod segments;
const QUICK_GROUP: &str = "大爆炸 · 原位快改";
const PREVIOUS_GROUP: &str = "究极大爆炸 · 原位快改";
const COVER:&str="原字覆盖";
fn install(doc:&mut Document,group:Layer,cover:Layer){
    doc.layers.retain(|l|l.id!=cover.id);
    if let Some(i)=doc.layers.iter().position(|l|l.id==group.id){
        doc.layers[i]=group;
        doc.layers.insert(i,cover);
    }else{doc.layers.extend([cover,group]);}
}
struct QuickPreview {
    segment_bounds: Option<DocRect>,
    group: Layer,
    cover: Layer,
    text: LayerId,
    region: DocRect,
    tex: egui::TextureHandle,
    warning: bool,
}

impl QuickPreview {
    // Preserve the first line's document origin, as in type.setStyle. Once
    // switched, subsequent edits grow around the new point-text anchor.
    fn anchor_for(&self, align: &str, dpi: f32) -> Option<[f64;2]> {
        let layer = self.group.children()?.iter().find(|l|l.id == self.text)?;
        let LayerContent::Text(t) = &layer.content else {return None};
        let mut next = t.clone();
        let attrs = json!({"align":align});
        photocraft_engine::type_cmds::style_paragraphs(&mut next, 0, t.text.len(), &|p| {
            photocraft_engine::type_cmds::apply_para_props(p, &attrs);
        });
        let mut engine = photocraft_text::shared().lock().unwrap_or_else(|e|e.into_inner());
        let (x,y) = engine.layout(t,dpi).lines.first().map(|l|(l.x0,l.baseline))?;
        let (u,v) = engine.layout(&next,dpi).lines.first().map(|l|(l.x0,l.baseline))?;
        let (dx,dy) = (f64::from(x)-f64::from(u), f64::from(y)-f64::from(v));
        let m = &t.transform.m;
        Some([m[4]+m[0]*dx+m[2]*dy, m[5]+m[1]*dx+m[3]*dy])
    }
}

fn is_clock(line:&Line)->bool {
    line.y<0.09 && line.x<0.32 && line.text.split_once(':').is_some_and(|(h,m)|
        (1..=2).contains(&h.len()) && m.len()==2 && h.parse::<u8>().is_ok_and(|v|v<24) && m.parse::<u8>().is_ok_and(|v|v<60))
}
fn field_bounds(l:&Line,doc:&Document)->DocRect {
    let (w,h)=(doc.size.width as f32,doc.size.height as f32);
    DocRect::new((l.x*w).floor() as i32, ((l.y-l.height)*h).floor() as i32,
        ((l.x+l.width)*w).ceil() as i32,(l.y*h).ceil() as i32).intersect(&doc.bounds())
}

// A detached underline or route arrow can share the Vision rectangle with
// the date. Keep the whole decoration below the whitespace out of the repair.
fn text_rows(pic: &image::RgbaImage) -> u32 {
    let (w,h) = pic.dimensions();
    if h < 10 || w < 2*h { return h; }
    let paper: [u8;3] = std::array::from_fn(|k| {
        let mut v: Vec<_> = (0..w).map(|x| pic[(x,0)][k]).collect();
        *v.select_nth_unstable(w as usize/2).1
    });
    let rows: Vec<_> = pic.rows().map(|row| row.filter(|p| p[3]>230 &&
        (0..3).any(|k| p[k].abs_diff(paper[k])>12)).count() as u32).collect();
    let Some(rule) = (h*2/3..h).rev().find(|&y| rows[y as usize]*10 >= w*7) else {return h};
    let Some(gap) = (h/2..rule).rev().find(|&y| rows[y as usize] <= w/200) else {return h};
    if rule-gap>h/4 || rows[..gap as usize].iter().filter(|&&n| n>w/25).count() < (h/3) as usize {return h;}
    gap+1
}

// Fill the entire original field. Only the alignment anchor follows the old ink.
fn repair(pic: &image::RgbaImage, original: DocRect) -> (image::RgbaImage, bool, Option<DocRect>) {
    let (w, h) = pic.dimensions();
    if w == 0 || h == 0 { return (image::RgbaImage::new(w, h), true, None); }
    let mut border = Vec::new();
    for x in 0..w {
        border.push(pic[(x, 0)].0);
        if h > 1 { border.push(pic[(x, h - 1)].0); }
    }
    for y in 1..h - 1 {
        border.push(pic[(0, y)].0);
        if w > 1 { border.push(pic[(w - 1, y)].0); }
    }
    let median = |mut v: Vec<u8>| { let mid = v.len() / 2; *v.select_nth_unstable(mid).1 };
    let paper: [u8; 4] = std::array::from_fn(|k| median(border.iter().map(|p| p[k]).collect()));
    let dist = |p: &[u8; 4]| (0..3).map(|k| p[k].abs_diff(paper[k])).max().unwrap_or(0);
    let complex = w < 3 || h < 3 || paper[3] < 248 || border.iter().filter(|p| dist(p) > 22).count() * 5 > border.len();
    let contrast = pic.pixels().filter(|p|p[3]>230).map(|p|dist(&p.0)).max().unwrap_or(0);
    let threshold = (contrast/6).clamp(4,32);
    let mut ink = None::<DocRect>;
    let mut patch = image::RgbaImage::from_pixel(w, h, image::Rgba(paper));
    for (x, y, p) in pic.enumerate_pixels() {
        if !complex && dist(&p.0) > threshold && p[3] > 230 {
            let (dx, dy) = (original.x0 + x as i32, original.y0 + y as i32);
            let dot = DocRect::new(dx, dy, dx + 1, dy + 1);
            ink = Some(ink.map_or(dot, |r| r.union(&dot)));
        }
        // Retain a gentle background gradient, excluding strokes touching the edges.
        let a = pic[(x, 0)].0;
        let b = pic[(x, h - 1)].0;
        if h > 1 && dist(&a) <= 4 && dist(&b) <= 4 {
            for k in 0..3 {
                patch[(x, y)][k] = ((u64::from(a[k]) * u64::from(h - 1 - y) + u64::from(b[k]) * u64::from(y)) / u64::from(h - 1)) as u8;
            }
        }
    }
    (patch, complex, ink)
}

impl Ocr {
    fn can_write(&self) -> bool {
        if self.drawing {return false;}
        if self.editing.is_none() { return !self.batch.is_empty(); }
        !self.draft.trim().is_empty() && self.segment.as_ref().is_none_or(|s| s.formatted().is_some())
    }

    fn write_selection(&mut self, app: &mut PhotocraftApp) {
        if self.editing.is_none() && let Some(&first) = self.batch.keys().next() {
            self.select(first);
        }
        if let Some(i) = self.editing && self.can_write()
            && let Err(error) = self.commit(app, i) {
            self.status = error;
        }
    }

    fn select(&mut self,i:usize){
        if let Some(old)=self.editing && let Some(saved)=self.batch.get_mut(&old) {
            saved.clone_from(&self.draft);
        }
        self.drawing=false;
        self.popup_rect=None;
        self.popup_at = std::fs::read_to_string(super::config().join("quick-editor-position")).ok()
            .and_then(|s| serde_json::from_str::<[f32; 2]>(&s).ok())
            .filter(|p| p.iter().all(|v| v.is_finite()))
            .map(|[x,y]| egui::pos2(x,y));
        self.editing=Some(i);
        self.searching=false;self.segment=None;self.choice=0;
        self.font_query=self.lines[i].style.as_ref().map(|m|m.font.clone()).unwrap_or_default();
        self.draft=self.batch.get(&i).cloned().or_else(||self.written.get(&i).map(|v|v.2.clone())).unwrap_or_else(||self.lines[i].text.clone());
        self.focus=true;
        self.preview=None;
        self.composing=false;
        self.status.clear();
    }
    fn prepare(&self,app:&PhotocraftApp,ctx:&egui::Context,i:usize)->Result<QuickPreview,String>{
        let state=app.session.active().ok_or("未打开文档")?;
        self.prepare_in(app,ctx,i,state.doc.as_ref().clone(),&self.draft)
    }
    fn prepare_in(&self,app:&PhotocraftApp,ctx:&egui::Context,i:usize,mut doc:Document,draft:&str)->Result<QuickPreview,String>{
        if draft.trim().is_empty(){return Err(format!("第 {} 行为空，请填写或取消勾选",i+1))}
        let original=self.custom_rects.get(&i).copied().unwrap_or_else(||field_bounds(&self.lines[i],&doc));
        if original.is_empty() || u64::from(original.width())*u64::from(original.height())>4_000_000 {return Err("请缩小选区重新识别".into())}
        let mut region=original;
        let mut group=doc.layers.iter().find(|l|l.is_group() && (l.name==QUICK_GROUP || l.name==PREVIOUS_GROUP)).cloned().unwrap_or_else(||{
            let mut g=Layer::group(QUICK_GROUP,vec![]);
            g.blend=photocraft_color::BlendMode::Normal;
            g.effects.items.push(photocraft_doc::Effect::ColorOverlay{
                common:photocraft_doc::FxCommon::new(photocraft_color::BlendMode::Normal,1.0),
                color:photocraft_color::Color::rgb(1.,0.,0.)});
            g
        });
        let mut cover=doc.layers.iter().find(|l|l.name==COVER && matches!(l.content,LayerContent::Raster(_))).cloned().unwrap_or_else(||{
            let mut l=Layer::raster(COVER.to_owned(),doc.pixel_format());l.visible=false;l
        });
        // Estimate the background from the unchanged source, without previous annotations.
        if let Some(g)=doc.layer_mut(group.id){g.visible=false;}
        if let Some(c)=doc.layer_mut(cover.id){c.visible=false;}
        let mut pic = pixels::snapshot(&doc, None, original)?;
        let mut original = original;
        if !self.custom_rects.contains_key(&i) {
            let rows = text_rows(&pic);
            if rows < pic.height() {
                original.y1 = original.y0 + rows as i32;
                pic = image::imageops::crop_imm(&pic, 0, 0, pic.width(), rows).to_image();
            }
        }
        let (patch, warning, source) = repair(&pic, original);
        let patch=pixels::raster(&doc,original,&patch,COVER)?;
        let out=cover.surface_mut().ok_or("无法写入覆盖层")?;
        let n=out.channels();
        let mut data=out.read_region(original);
        let src=patch.surface().ok_or("无法生成覆盖层")?.read_region(original);
        for (dst,p) in data.chunks_exact_mut(n).zip(src.chunks_exact(n)){
            if p[n-1]>0. {dst.copy_from_slice(p);}
        }
        out.write_region(original,&data);
        let mut params=self.params(i,&doc);
        params["text"]=json!(draft);
        if let Some(m) = self.lines[i].style.as_ref().filter(|m| m.ios_mixed) {
            params["runs"] = json!(ios_runs(draft, m.weight, m.ios_display, m.wide_date));
            params["horizontalScale"] = json!(100.);
        }
        let mut t=photocraft_engine::type_cmds::new_text_layer(&app.session,&params,"type.create").map_err(|e|e.to_string())?;
        t.antialias=photocraft_doc::text::AntiAlias::Smooth;
        photocraft_engine::type_cmds::refresh(&doc,&mut t);
        // Anchor the rendered ink rather than side bearings or OCR padding.
        if let Some(&[x,y]) = self.pinned_anchors.get(&i) {
            t.transform.m[4]=x;
            t.transform.m[5]=y;
            photocraft_engine::type_cmds::refresh(&doc,&mut t);
        } else if let Some(src)=source.filter(|r|r.height()*3>=original.height()) {
            let probe=Layer::new(String::new(),LayerContent::Text(t.clone()));
            if let Some(ink)=probe.surface().map(|s|s.content_bounds()).filter(|r|!r.is_empty()) {
                let anchor=|r:DocRect|match self.lines[i].style.as_ref().map(|m|m.align.as_str()){
                    Some("center")=>f64::from(r.x0+r.x1)*0.5,
                    Some("right")=>f64::from(r.x1),
                    _=>f64::from(r.x0),
                };
                t.transform.m[4]+=anchor(src)-anchor(ink);
                let dy=f64::from(src.y0+src.y1-ink.y0-ink.y1)*0.5;
                if dy.abs()<=f64::from(original.height())*0.3{t.transform.m[5]+=dy;}
                photocraft_engine::type_cmds::refresh(&doc,&mut t);
            }
        }
        // The recognition box can include padding or adjacent labels. Use the
        // native glyph advances to avoid clipping the last digit of a segment.
        let segment_bounds=self.segment.as_ref().filter(|_|self.editing==Some(i)).and_then(|segment|{
            let span=segment.span(draft);
            if self.draft.get(span.clone())?.is_empty(){return None;}
            let layout=photocraft_text::shared().lock().unwrap_or_else(|e|e.into_inner()).layout(&t,doc.resolution_dpi);
            let x=|off| t.transform.m[4]+f64::from(layout.caret(off).0);
            let (left,right)=(x(span.start),x(span.end));
            (right>left).then(|| DocRect::new(left.floor() as i32, original.y0, right.ceil() as i32, original.y1))
        });
        let layer=Layer::new(photocraft_engine::type_cmds::layer_name(draft),LayerContent::Text(t));
        let text=layer.id;
        if let Some(s)=layer.surface(){
            let ink=s.content_bounds();
            if !ink.is_empty(){region=region.union(&ink);}
        }
        region=region.inflate(2).intersect(&doc.bounds());
        if let Some((_,r,_))=self.written.get(&i){region=region.union(r);}
        if region.width()>12000 || region.height()>8000 || u64::from(region.width())*u64::from(region.height())>10_000_000{return Err("预览区域过大，请缩短文字".into());}
        let children=group.children_mut().ok_or("文字组不可用")?;
        if let Some((old,_,_))=self.written.get(&i) {
            *children.iter_mut().find(|l|l.id==*old).ok_or("请重新识别")?=layer;
        }else{children.push(layer);}
        install(&mut doc,group.clone(),cover.clone());
        let mut tint=pixels::snapshot(&doc,Some(text),region)?;
        for pixel in tint.pixels_mut(){pixel.0=[255,0,0,pixel[3]];}
        let tex=pixels::texture(ctx,"原位预览",&tint);
        Ok(QuickPreview{group,cover,text,region,tex,warning,segment_bounds})
    }
    fn commit(&mut self,app:&mut PhotocraftApp,i:usize)->Result<(),String>{
        let st=app.session.active().ok_or("文档已关闭")?;
        if self.target!=(st.doc.id.0,st.revision)||self.area!=pixels::bounds(&st.doc).ok(){
            return Err("文档或选区已变化，请重新识别".into());
        }
        let ctx=app.ctx().clone();
        let mut doc=st.doc.as_ref().clone();
        let mut updates=Vec::new();
        let mut last=None;
        for (&idx,value) in self.batch.iter().filter(|(idx,_)|**idx!=i).chain(std::iter::once((&i,&self.draft))){
            let preview=if self.batch.is_empty()&&self.preview.is_some(){
                self.preview.take().unwrap()
            }else{self.prepare_in(app,&ctx,idx,doc.clone(),value)?};
            let QuickPreview{group,cover,region,text,..}=preview;
            updates.push((idx,text,region,value.clone()));
            if idx==i{last=Some((group,cover,text));}else{install(&mut doc,group,cover);}
        }
        let (group,cover,text)=last.ok_or("未选择文字")?;
        app.session.edit("原位快改",move |doc,active|{
            install(doc,group,cover);
            *active=Some(text);
            Ok(())
        }).map_err(|e|e.to_string())?;
        if let Some(st)=app.session.active(){
            self.accept_revision(st.doc.id.0,st.revision);
            self.checked_rev=Some(st.revision);
            for (idx,id,region,value) in updates{
                self.written.insert(idx,(id,region,value));
                app.delivery.quick_origins.insert((st.doc.id.0,id),field_bounds(&self.lines[idx],&st.doc));
            }
            self.area=pixels::bounds(&st.doc).ok();
        }
        self.batch.clear();
        self.preview=None;
        self.editing=None;
        Ok(())
    }
}

fn font_results(ui: &mut egui::Ui, max_height: f32, contents: impl FnOnce(&mut egui::Ui)) {
    let key = egui::Id::unique("station.quick.font-results.height");
    let upper = max_height.max(48.);
    let height = ui.ctx().data(|d| d.get_temp::<f32>(key)).unwrap_or(246.).clamp(48., upper);
    let (slot,_) = ui.allocate_exact_size(egui::vec2(ui.available_width(),height),egui::Sense::hover());
    let mut list=ui.new_child(egui::UiBuilder::new().max_rect(slot).layout(egui::Layout::top_down(egui::Align::Min)));
    list.set_clip_rect(slot.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt("quick-fonts").auto_shrink([false,false]).max_height(height).show(&mut list,contents);
    let (rect, handle) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 14.), egui::Sense::drag());
    let handle = handle.on_hover_cursor(egui::CursorIcon::ResizeVertical);
    let style = ui.style().interact(&handle);
    let grip = egui::Rect::from_center_size(rect.center(), egui::vec2(42., 3.));
    ui.painter().rect_filled(grip, 1.5, style.fg_stroke.color);
    if handle.dragged() {
        let next = (height + handle.drag_delta().y).clamp(48., upper);
        ui.ctx().data_mut(|d| d.insert_temp(key, next));
        ui.ctx().request_repaint();
    }
    handle.on_hover_text("上下拖动调整字体列表高度");
}

// A focused text field normally owns unmodified wheel events, even outside its window.
pub(crate) fn canvas_wheel(app:&mut PhotocraftApp,ctx:&egui::Context,raw:&mut egui::RawInput){
    if ctx.viewport_id()!=egui::ViewportId::ROOT || !app.delivery.words_open || !app.delivery.quick_active
        || app.dialog_open() || ctx.any_popup_open() {return;}
    let Some(job)=app.delivery.quick_edit.as_ref().filter(|j|j.editing.is_some()) else{return};
    let (Some(panel),Some(space),Some(idx))=(job.popup_rect,crate::canvas::active_view(app),app.session.active_index()) else{return};
    let Some(view)=app.ui.views.get_mut(idx) else{return};
    let mut pointer=ctx.pointer_hover_pos();
    raw.events.retain(|event|{
        match *event{
            egui::Event::PointerMoved(p)=>pointer=Some(p),
            egui::Event::PointerGone=>pointer=None,
            egui::Event::MouseWheel{unit,delta,modifiers,..} if !modifiers.any() && delta.y!=0. =>
                if let Some(pos)=pointer.filter(|p|space.rect.contains(*p)&&!panel.contains(*p)) {
                    let points=delta.y*match unit{egui::MouseWheelUnit::Point=>1.,egui::MouseWheelUnit::Line=>ctx.options(|o|o.input_options.line_scroll_speed),_=>space.rect.height()};
                    let old=view.zoom;
                    if old<=0.{return true;}
                    let next=(old*(points*0.003).clamp(-1.,1.).exp()).clamp(0.001,128.);
                    let anchor=space.to_doc(pos);
                    view.center[0]+=(anchor.x as f32-view.center[0])*(1.-old/next);
                    view.center[1]+=(anchor.y as f32-view.center[1])*(1.-old/next);
                    view.zoom=next;
                    view.zoom_from=None;
                    view.zoom_animating=false;
                    ctx.request_repaint();
                    return false;
                },
            _=>{}
        }
        true
    });
}

pub(crate) fn editing(app:&PhotocraftApp)->bool {
    app.delivery.words_open && app.delivery.quick_active && app.delivery.quick_edit.as_ref().is_some_and(|j|j.editing.is_some())
}
// A native tool window can take focus between the down and up events. Keep
// the press tied to the same visible button, not the movable area behind it.
fn editor_click(response: egui::Response) -> bool {
    let ctx = &response.ctx;
    let key = response.id.with("quick-press");
    let rect = response.interact_rect;
    let mut clicked = response.clicked();
    let enabled = response.enabled() && !ctx.any_popup_open();
    let mut origin = ctx.data(|d| d.get_temp::<egui::Pos2>(key));
    ctx.input(|input| {
        for event in &input.raw.events {
            match *event {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } => {
                    if pressed {
                        origin = (enabled && rect.contains(pos) && response.contains_pointer()).then_some(pos);
                    } else if let Some(start) = origin.take() {
                        clicked |= enabled && rect.contains(pos) && rect.contains(start) && start.distance(pos) <= 6.;
                    }
                }
                egui::Event::PointerMoved(pos) if origin.is_some_and(|start| start.distance(pos) > 6.) => origin = None,
                egui::Event::WindowFocused(false) | egui::Event::PointerGone => origin = None,
                _ => {}
            }
        }
    });
    ctx.data_mut(|d| {
        if let Some(start) = origin { d.insert_temp(key, start); }
        else { d.remove::<egui::Pos2>(key); }
    });
    clicked
}

pub(crate) fn overlay(app:&mut PhotocraftApp,ui:&mut egui::Ui){
    if !app.delivery.words_open {
        ui.ctx().data_mut(|d| d.remove::<f64>(egui::Id::unique("bang-rim-start")));
        return;
    }
    if let Some(canvas) = app.drop_canvas_rect {
        mode::rim(ui, canvas);
    }
    if !app.delivery.quick_active || app.dialog_open() || app.ui.text_edit.is_some() { return; }
    // Host input can be injected after raw_input_hook. Native wheel events
    // handled there have already been removed. Consume each remaining turn once.
    if editing(app) && ui.ctx().cumulative_pass_nr() != ui.ctx().data(|d|d.get_temp::<u64>(egui::Id::unique("quick-wheel-pass"))).unwrap_or(u64::MAX) {
        let ctx=ui.ctx();
        let pass=ctx.cumulative_pass_nr();
        let mut raw=egui::RawInput::default();
        raw.events=ctx.input(|i|i.raw.events.iter().filter(|e|matches!(e,egui::Event::MouseWheel{..})).cloned().collect());
        if !raw.events.is_empty() {
            ctx.data_mut(|d|d.insert_temp(egui::Id::unique("quick-wheel-pass"),pass));
            canvas_wheel(app,ctx,&mut raw);
        }
    }
    sync_written_state(app);
    let (Some(view),Some(canvas),Some(st))=(crate::canvas::active_view(app),app.drop_canvas_rect,app.session.active()) else{return};
    let Some(mut scan)=app.delivery.quick_edit.take() else{return};
    let ctx=ui.ctx().clone();
    let doc=&st.doc;
    let quick_dpi=doc.resolution_dpi;
    let current=scan.target==(doc.id.0,st.revision) && scan.area==pixels::bounds(doc).ok();
    let point=|x:i32,y:i32|view.to_screen(craft::behavior::kurbo::Point::new(f64::from(x),f64::from(y)));
    let screen=|r:DocRect|egui::Rect::from_two_pos(point(r.x0,r.y0),point(r.x1,r.y1));
    let (mut close,mut apply,mut original,mut cancel)=(false,false,false,false);
    let mut pick=None;
    let mut fraction=None;
    let mut anchor=None;
    let mut commit_key=false;
    let mut changed=false;
    for event in ctx.input(|s|s.events.clone()){
        if let egui::Event::Ime(e)=event {
            scan.composing=matches!(e,egui::ImeEvent::Preedit { text: ref s, .. } if !s.is_empty());
            if matches!(e,egui::ImeEvent::Commit(_)){scan.composing=true;}
        }
    }
    let ime=scan.composing;
    if ctx.input(|s|s.events.iter().any(|e|matches!(e,egui::Event::Ime(egui::ImeEvent::Commit(_))))){scan.composing=false;}
    if !ime && crate::window_keys::take_escape(&ctx){
        if scan.drawing{scan.drawing=false;}else if scan.searching{scan.searching=false;scan.font_query=scan.editing.and_then(|i|scan.lines[i].style.as_ref()).map(|m|m.font.clone()).unwrap_or_default();}
        else if scan.editing.is_some(){cancel=true;}else{close=true;}
    }
    if current && scan.drawing && let Some(i)=scan.editing {
        egui::Area::new(egui::Id::unique("quick-cover-select")).fixed_pos(canvas.min)
            .order(egui::Order::Foreground).movable(false).constrain(false).fade_in(false).show(&ctx,|ui|{
            let (_,r)=ui.allocate_exact_size(canvas.size(),egui::Sense::drag());
            let r=r.on_hover_cursor(egui::CursorIcon::Crosshair);
            let guide=egui::Rect::from_center_size(canvas.center_top()+egui::vec2(0.,24.),egui::vec2(260.,30.));
            ui.painter().rect_filled(guide,6.,ui.visuals().window_fill);
            ui.painter().text(guide.center(),egui::Align2::CENTER_CENTER,"拖出原字覆盖范围 · Esc 取消",egui::FontId::proportional(13.),ui.visuals().text_color());
            let key=r.id.with(("origin",i));
            if r.drag_started() && let Some(at)=ctx.input(|s|s.pointer.press_origin().or_else(||s.pointer.interact_pos())){
                ctx.data_mut(|d|d.insert_temp(key,at));
            }
            if (r.dragged()||r.drag_stopped()) && let (Some(start),Some(end))=(ctx.data(|d|d.get_temp::<egui::Pos2>(key)),ctx.input(|s|s.pointer.interact_pos())){
                let area=egui::Rect::from_two_pos(start,end).intersect(canvas);
                ui.painter().rect_stroke(area,1.,(2.,ui.visuals().hyperlink_color),egui::StrokeKind::Inside);
                if r.drag_stopped() && area.is_positive() {
                    let a=view.to_doc(area.min);
                    let b=view.to_doc(area.max);
                    let rect=DocRect::new(a.x.min(b.x).floor() as i32,a.y.min(b.y).floor() as i32,
                        a.x.max(b.x).ceil() as i32,a.y.max(b.y).ceil() as i32).intersect(&scan.area.unwrap_or(doc.bounds()));
                    if !rect.is_empty() && !rect.intersect(&field_bounds(&scan.lines[i],doc)).is_empty()
                        && u64::from(rect.width())*u64::from(rect.height())<=4_000_000 {
                        scan.custom_rects.insert(i,rect);
                        scan.preview=None;
                        scan.status.clear();
                    } else {scan.status="请框选当前文字所在区域".into();}
                    scan.drawing=false;
                    ctx.request_repaint();
                }
            }
        });
        app.delivery.quick_edit=Some(scan);
        return;
    }
    if current && scan.pending.is_none(){
        for (i,line) in scan.lines.iter().enumerate(){

            let bounds=scan.custom_rects.get(&i).copied().unwrap_or_else(||field_bounds(line,doc));
            let rect=screen(bounds).expand(2.).intersect(canvas);
            if !rect.is_positive(){continue}
            if scan.editing==Some(i){anchor=Some(rect);}
            if scan.hide_boxes && !scan.custom_rects.contains_key(&i) {continue}
            egui::Area::new(egui::Id::unique("words-line").with(i)).fixed_pos(rect.min).movable(false).constrain(false).show(&ctx,|ui|{
                let (r,response)=ui.allocate_exact_size(rect.size(),egui::Sense::click());
                let selected = scan.editing==Some(i)||scan.batch.contains_key(&i);
                if scan.editing==Some(i) && scan.segment.is_some(){
                    if response.clicked(){pick=Some(i);fraction=response.interact_pointer_pos().map(|p|(p.x-r.left())/r.width());}
                    return;
                }
                let active=response.hovered()||selected;
                let color=if active{ui.visuals().hyperlink_color}else if scan.written.contains_key(&i){ui.visuals().hyperlink_color}else if line.confidence<0.4{ui.visuals().warn_fg_color}else{egui::Color32::from_rgb(40,154,240)};
                if active{ui.painter().rect_filled(r,2.,color.gamma_multiply(0.12));}
                ui.painter().rect_stroke(r,2.,egui::Stroke::new(if active{2.}else{1.},color),egui::StrokeKind::Inside);
                response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,&line.text));
                if response.clicked(){pick=Some(i);fraction=response.interact_pointer_pos().map(|p|(p.x-r.left())/r.width());}
                response.on_hover_cursor(egui::CursorIcon::Text);
            });
        }
    }
    if let Some(i)=pick {
        if ctx.input(|s|s.modifiers.command||s.modifiers.shift) {
            if let Some(old)=scan.editing {scan.batch.insert(old,scan.draft.clone());}
            scan.batch.entry(i).or_insert_with(||scan.written.get(&i).map_or_else(||scan.lines[i].text.clone(),|v|v.2.clone()));
        }
        scan.select(i);
        if !is_clock(&scan.lines[i]) {scan.segment=fraction.and_then(|x|segments::Editor::detect(&scan.draft,x));}
        ctx.request_repaint();
    }
    if current && let Some(i)=scan.editing{
        let mut rect=anchor.unwrap_or_else(||screen(field_bounds(&scan.lines[i],doc)));
        if let Some(seg)=&scan.segment{
            let (estimate,name)=seg.highlight(rect);
            let part=scan.preview.as_ref().and_then(|p|p.segment_bounds)
                .map(|bounds|screen(bounds).expand(1.).intersect(canvas)).unwrap_or(estimate);
            rect=part;
            let painter=ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground,egui::Id::unique("quick-segment")));
            let accent=ui.visuals().hyperlink_color;
            painter.rect_stroke(part,1.,egui::Stroke::new(2.,accent),egui::StrokeKind::Inside);
            let label=egui::Rect::from_min_size(part.left_top()-egui::vec2(0.,21.),egui::vec2(58.,20.));
            painter.rect_filled(label,3.,ui.visuals().panel_fill);
            painter.text(label.center(),egui::Align2::CENTER_CENTER,name,egui::FontId::proportional(12.),ui.visuals().text_color());
        }
        let width=(canvas.width()-32.).clamp(248.,328.);
        let x=if rect.right()+width+35.<canvas.right(){rect.right()+18.}else if rect.left()-width-35.>canvas.left(){rect.left()-width-32.}else{canvas.right()-width-26.};
        let y=if x<rect.right() && x+width>rect.left(){if rect.bottom()+210.<canvas.bottom(){rect.bottom()+12.}else{rect.top()-209.}}else{rect.center().y-52.};
        let editor_size = egui::vec2(width + 30., 366.);
        let pos = if scan.segment.is_some() {
            let below = rect.bottom() + 7.;
            let above = rect.top() - editor_size.y - 7.;
            let y = if below + editor_size.y <= canvas.bottom() || above < canvas.top() { below } else { above };
            egui::pos2(rect.center().x - editor_size.x / 2., y)
        } else {
            egui::pos2(x.max(canvas.left()), y.min(canvas.bottom() - 205.).max(canvas.top() + 60.))
        };
        let (doc_w, doc_h) = (doc.size.width as f32, doc.size.height as f32);
        let mut editor = egui::Area::new(egui::Id::unique(("words-edit",doc.id.0,i))).order(egui::Order::Foreground).fade_in(false).default_size(editor_size).default_pos(pos).movable(true).constrain_to(canvas);
        if let Some(at)=scan.popup_at.take(){editor=editor.current_pos(at);}
        let panel=editor.show(&ctx,|ui|{
            egui::Frame::popup(ui.style()).corner_radius(13.).inner_margin(14.).show(ui,|ui|{
                ui.set_width(width);
                ui.spacing_mut().item_spacing=egui::vec2(6.,8.);
                ui.spacing_mut().interact_size.y=28.;
                ui.spacing_mut().button_padding=egui::vec2(6.,4.);
                ui.set_max_height((canvas.height()-22.).max(140.));
                ui.horizontal_wrapped(|ui| {
                    let (icon,_)=ui.allocate_exact_size(egui::vec2(16.,16.),egui::Sense::hover());
                    let pen=egui::Stroke::new(1.5,ui.visuals().hyperlink_color);
                    ui.painter().add(egui::Shape::closed_line([(1.,15.),(2.,10.),(12.,0.),(16.,4.),(6.,14.)].map(|(x,y)|icon.min+egui::vec2(x,y)).to_vec(),pen));
                    ui.painter().line_segment([icon.min+egui::vec2(9.,3.),icon.min+egui::vec2(13.,7.)],pen);
                    ui.add(egui::Label::new(egui::RichText::new("原位快改").size(15.).strong()).selectable(false).sense(egui::Sense::hover())).on_hover_text("拖动标题移动窗口");
                    if scan.segment.is_some() && ui.button("整行").clicked() {
                        scan.segment = None;
                        scan.focus = true;
                        scan.searching = false;
                        changed = true;
                    }
                    if scan.lines[i].confidence < 0.4 { ui.colored_label(ui.visuals().warn_fg_color,"需核对"); }
                    else if scan.segment.is_none() {
                        let x=ui.min_rect().left()+width*0.5;
                        for n in 0..4 {ui.painter().circle_filled(egui::pos2(x-9.+6.*n as f32,icon.center().y),1.5,ui.visuals().weak_text_color());}
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        cancel |= ui.add(egui::Button::new("×").frame(false)).on_hover_text("关闭").clicked();
                        if ui.add(egui::Button::new("还原").frame(false)).clicked(){
                            scan.draft=scan.lines[i].text.clone();
                            scan.segment=None;scan.searching=false;changed=true;
                        }
                    });
                });
                if let Some(segment) = &mut scan.segment {
                    let action = segment.show(ui, &mut scan.draft, &mut scan.focus, !scan.searching && !ime);
                    changed |= action.changed;
                    commit_key = action.apply;
                } else {
                    let id=ui.make_persistent_id(("quick-input",i));
                    if !ime&&ui.memory(|m|m.has_focus(id)){commit_key=ui.input_mut(|s|s.consume_key(egui::Modifiers::NONE,egui::Key::Enter));}
                    let input=ui.add(egui::TextEdit::singleline(&mut scan.draft).font(egui::FontId::proportional(17.)).margin(7).id(id).desired_width(f32::INFINITY).char_limit(500));
                    ui.ctx().accesskit_node_builder(input.id, |node| node.set_label("原位快改文字"));
                    if scan.focus{
                        input.request_focus();
                        if let Some(mut state)=egui::TextEdit::load_state(&ctx,id){
                            use egui::text::{CCursor,CCursorRange};
                            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0),CCursor::new(scan.draft.chars().count()))));
                            state.store(&ctx,id);
                        }
                        scan.focus=false;
                    }
                    changed|=input.changed();
                }
                if scan.segment.as_ref().is_some_and(|s| s.formatted().is_none()) {
                    ui.colored_label(ui.visuals().warn_fg_color, "请检查日期或时间");
                } else {
                    ui.add(egui::Label::new(egui::RichText::new(format!("原文  {}", scan.lines[i].text)).weak()).truncate());
                }
                if scan.lines[i].style.is_none() {
                    let line=&scan.lines[i];
                    let (x,baseline,px)=(line.x*doc_w,line.y*doc_h,line.height*doc_h);
                    scan.lines[i].style=Some(Match{wide_date:false,ios_display:false,ios_mixed:false,align:"left".into(),font:String::new(),source:"默认".into(),weight:400,rgb:[0;3],px,scale:None,x,baseline});
                }
                if let Some(m)=&mut scan.lines[i].style{
                    let detected=*scan.original_weights.entry(i).or_insert(m.weight);
                    let font_width=width-158.;
                    ui.horizontal(|ui|{
                        ui.add_sized([font_width+34.,16.],egui::Label::new(egui::RichText::new("字体").weak()).halign(egui::Align::Min));
                        ui.add_sized([72.,16.],egui::Label::new(egui::RichText::new("字号").weak()).halign(egui::Align::Min));
                        ui.weak("颜色");
                    });
                    let mut nav=false;
                    let mut choose=false;
                    if scan.searching&&!ime {
                        ui.input_mut(|input|{
                            if input.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown){scan.choice+=1;nav=true;}
                            if input.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp){scan.choice=scan.choice.saturating_sub(1);nav=true;}
                            choose=input.consume_key(egui::Modifiers::NONE,egui::Key::Enter);
                        });
                    }
                    ui.horizontal(|ui|{

                        let search=ui.add(egui::TextEdit::singleline(&mut scan.font_query).desired_width(font_width));
                        ui.ctx().accesskit_node_builder(search.id, |n| n.set_label("搜索字体"));
                        if search.clicked()||search.changed(){scan.searching=true;scan.choice=0;}
                        if search.gained_focus(){
                            if let Some(mut state)=egui::TextEdit::load_state(&ctx,search.id){
                                use egui::text::{CCursor,CCursorRange};
                                state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0),CCursor::new(scan.font_query.chars().count()))));
                                state.store(&ctx,search.id);
                            }
                        }
                        if search.has_focus(){ctx.data_mut(|d|d.insert_temp(egui::Id::unique("station.font-search.focus"),search.id));}
                        let arrow = ui.add_sized([24., 24.], egui::Button::new(""));
                        ui.ctx().accesskit_node_builder(arrow.id, |n| n.set_label(if scan.searching { "收起字体列表" } else { "展开字体列表" }));
                        let center = arrow.rect.center();
                        let dy = if scan.searching { -2. } else { 2. };
                        let stroke = egui::Stroke::new(1.5, ui.style().interact(&arrow).fg_stroke.color);
                        for dx in [-4.,4.] {
                            ui.painter().line_segment([center+egui::vec2(dx,-dy),center+egui::vec2(0.,dy)],stroke);
                        }
                        if arrow.clicked(){scan.searching=!scan.searching;scan.font_query=m.font.clone();scan.choice=0;}
                        changed|=ui.add_sized([72.,28.],egui::DragValue::new(&mut m.px).speed(0.1).range(1.0..=1200.).suffix(" px")).changed();
                        changed|=hsb::button(ui,&mut m.rgb);
                    });
                    if scan.searching{
                        let fonts=crate::type_tool::families();
                        let query: String = scan.font_query.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
                        let all=scan.font_query==m.font;
                        use crate::type_tool::fonts::{rank,display_family};
                        let search = crate::type_tool::fonts::FamilySearch::new(ui.ctx(), if all { "" } else { &query });
                        let mut matches:Vec<_>=fonts.iter().filter(|f|search.matches(f)).collect();
                        let recents=&app.ui.recent_fonts;
                        matches.sort_by_cached_key(|f| (recents.iter().position(|n| n==*f).unwrap_or(usize::MAX),if all {0} else {rank(f,&query)}));
                        let n_recent=matches.iter().take_while(|f|recents.contains(**f)).count();
                        scan.choice=scan.choice.min(matches.len().saturating_sub(1));
                        let occupied = ui.cursor().top() - ui.min_rect().top();
                        let reserve = 260.;
                        font_results(ui, canvas.height() - occupied - reserve, |ui|{
                            if matches.is_empty(){ui.weak("没有匹配的本机字体，保留当前字体");}
                            for (n,font) in matches.into_iter().enumerate(){
                                if n_recent>0 && n==0 {ui.weak("最近使用");}
                                if n_recent>0 && n==n_recent {ui.separator();}
                                let item=ui.selectable_label(if all&&!nav{**font==m.font}else{n==scan.choice},display_family(font,false));
                                if n==scan.choice&&nav{item.scroll_to_me(None);}
                                if item.clicked()||choose&&n==scan.choice {
                                    crate::type_tool::fonts::recent(app,font);m.ios_mixed=false;m.scale=None;m.font=font.clone();scan.manual_weights.remove(&i);scan.font_query=font.clone();scan.searching=false;changed=true;
                                    m.source="手动选择".into();break;
                                }
                            }
                        });
                    }
                    ui.horizontal(|ui|{
                        ui.label("字重");
                        let auto=!scan.manual_weights.contains(&i);
                        let labels=[(100,"Thin"),(200,"ExtraLight"),(300,"Light"),(400,"Regular"),(500,"Medium"),(600,"Semibold"),(700,"Bold"),(800,"ExtraBold"),(900,"Black")];
                        let faces=photocraft_text::shared().lock().unwrap_or_else(|e|e.into_inner()).fonts.faces(&m.font);
                        let nearest=|wanted:u16|faces.iter().filter(|f|!f.italic).map(|f|{
                            f.axes.iter().find(|a|a.0=="wght").map_or(f.weight,|a|(wanted as f32).clamp(a.1,a.3)).round() as u16
                        }).min_by_key(|w|w.abs_diff(wanted)).unwrap_or(wanted);
                        if auto&&m.weight!=nearest(detected){m.weight=nearest(detected);changed=true;}
                        let supported=|w:u16|faces.is_empty() || faces.iter().any(|f|f.weight.round() as u16==w || f.axes.iter().any(|a|a.0=="wght" && a.1<=w as f32 && a.3>=w as f32));
                        let label=labels.iter().find(|(w,_)|*w==m.weight).map_or("",|v|v.1);
                        egui::ComboBox::from_id_salt(("quick-weight",i)).width(width-126.).selected_text(format!("{}  {label}",m.weight)).show_ui(ui,|ui|{
                            for (weight,name) in labels{
                                if ui.add_enabled(supported(weight),egui::Button::selectable(weight==m.weight,format!("{weight}   {name}"))).clicked(){
                                    m.weight=weight;scan.manual_weights.insert(i);changed=true;
                                }
                            }
                        });
                        if ui.add_sized([76.,28.],egui::Button::selectable(auto,"自动匹配")).on_hover_text("恢复识别出的字重").clicked(){
                            m.weight=nearest(detected);scan.manual_weights.remove(&i);changed=true;
                        }
                    });
                    ui.horizontal_wrapped(|ui|{
                        ui.label("对齐");
                        for (key, tip, edge) in [("left","左对齐",-1.),("center","居中对齐",0.),("right","右对齐",1.)] {
                            let selected = m.align == key;
                            let btn = ui.add_sized([29.,27.], egui::Button::selectable(selected, "")).on_hover_text(tip);
                            btn.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, tip));
                            let color = ui.style().interact_selectable(&btn, selected).fg_stroke.color;
                            for (row, half) in [7.,4.,7.,5.].into_iter().enumerate() {
                                let center = btn.rect.center() + egui::vec2(edge*(7.-half), row as f32*3.5-5.25);
                                ui.painter().hline(center.x-half..=center.x+half, center.y, (1.6,color));
                            }
                            if btn.clicked() && !selected {
                                if let Some(anchor)=scan.preview.as_ref().and_then(|p|p.anchor_for(key,quick_dpi)) {
                                    scan.pinned_anchors.insert(i,anchor);
                                } else { scan.pinned_anchors.remove(&i); }
                                m.align=key.into();
                                changed=true;
                            }
                        }
                        if ios_controls(ui,m){
                            changed=true;
                            if m.ios_mixed {
                                m.font=if scan.draft.is_ascii(){western_family(m.ios_display)}else{"PingFang SC"}.into();
                                m.scale=None; scan.font_query=m.font.clone();scan.searching=false;
                            }
                        }
                    });
                }
                ui.separator();
                let clock=is_clock(&scan.lines[i]);
                let manual=scan.custom_rects.contains_key(&i);
                ui.horizontal_wrapped(|ui|{
                    ui.label("原字覆盖");
                    if ui.selectable_label(!manual,if clock{"仅时间"}else{"原文范围"}).clicked(){
                        scan.custom_rects.remove(&i);changed=true;
                    }
                    if ui.selectable_label(manual,"手动框选").clicked(){scan.drawing=true;scan.searching=false;ctx.request_repaint();}
                });
                if clock&&!manual {ui.weak("仅覆盖数字和冒号，保留定位图标");}
                if scan.preview.as_ref().is_some_and(|v|v.warning){ui.colored_label(ui.visuals().warn_fg_color,"背景复杂，请检查修复效果");}
                if !scan.status.is_empty(){ui.label(&scan.status);}
                ui.horizontal(|ui|{
                    original=ui.add(egui::Button::new("按住看原图").frame(false)).is_pointer_button_down_on();
                    ui.add_space((width-252.).max(0.));
                    cancel|=editor_click(ui.add_sized([54.,32.],egui::Button::new("取消").corner_radius(7.)));
                    let count=scan.batch.len()+usize::from(!scan.batch.contains_key(&i));
                    let label=if count>1{format!("写入 {count} 个图层")}else{"写入图层".into()};
                    let ready = scan.can_write();
                    let button = egui::Button::new(egui::RichText::new(label).strong().color(egui::Color32::WHITE)).min_size(egui::vec2(96.,32.)).corner_radius(7.).fill(egui::Color32::from_rgb(6,111,225));
                    apply |= editor_click(ui.add_enabled(ready, button)) || (ready && commit_key);
                });
            });
        }).response;
        if panel.drag_stopped() {
            let dir = super::config();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("quick-editor-position"), serde_json::json!([panel.rect.min.x,panel.rect.min.y]).to_string());
        }
        let panel = panel.rect;
        scan.popup_rect=Some(panel);
        if changed{scan.preview=None;scan.status.clear();}
        if !cancel && !close && !scan.draft.trim().is_empty(){
            if scan.preview.is_none()&&(scan.status.is_empty()||apply){
                match scan.prepare(app,&ctx,i){Ok(p)=>scan.preview=Some(p),Err(e)=>scan.status=e}
                ctx.request_repaint();
            }
            if let Some(p)=&scan.preview && !original {
                // Only the active date/time segment should be tinted during editing.
                let clip=if scan.segment.is_some(){
                    p.segment_bounds.map(|b|screen(b).expand(1.)).unwrap_or(rect).intersect(canvas)
                }else{canvas};
                let painter=ctx.layer_painter(egui::LayerId::new(egui::Order::Middle,egui::Id::unique("words-line").with(i))).with_clip_rect(clip);
                let r=screen(p.region);
                painter.image(p.tex.id(),r,egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),egui::Color32::WHITE);
            }
        }
        if !rect.intersects(panel) && !original {
            let edge=panel.clamp(rect.center());
            ui.painter().with_clip_rect(canvas).line_segment([rect.clamp(edge),edge],egui::Stroke::new(1.,ui.visuals().hyperlink_color));
        }
    }
    if close {
        super::set_special(app, "studioWords", false);
        ctx.request_repaint();
        return;
    }
    if cancel{if let Some(i)=scan.editing{scan.batch.remove(&i);}scan.editing=None;scan.preview=None;scan.status.clear();ctx.request_repaint();}
    else if apply && current {
        scan.write_selection(app);
        ctx.request_repaint();
    }
    app.delivery.quick_edit=Some(scan);
}

#[test]
fn date_excludes_route_arrow_and_noise() {
    for bg in [0u8,255] {
        let mut pic=image::RgbaImage::from_pixel(160,36,image::Rgba([bg,bg,bg,255]));
        let v=bg.abs_diff(150);
        for x in (5..155).filter(|x| x%10<6) {
            for y in 4..25 {pic[(x,y)]=image::Rgba([v,v,v,255]);}
        }
        assert_eq!(text_rows(&pic),36);
        for x in 0..160 { pic[(x,32)]=image::Rgba([v,v,v,255]); }
        for y in 28..32 {pic[(152+y-28,y)]=image::Rgba([v,v,v,255]);}
        let n=text_rows(&pic);
        assert_eq!(n,28);
        let noise=bg.abs_diff(9);
        pic[(1,1)]=image::Rgba([noise,noise,noise,255]);
        let crop=image::imageops::crop_imm(&pic,0,0,160,n).to_image();
        assert_eq!(repair(&crop,DocRect::new(0,0,160,28)).2,Some(DocRect::new(5,4,155,25)));
    }
}

#[test]
fn rectangular_cover_keeps_ink_anchor() {
    let paper = image::Rgba([245, 246, 247, 255]);
    let mut pic = image::RgbaImage::from_pixel(36, 19, paper);
    for x in [8, 25] {
        for y in 3..16 { pic[(x, y)] = image::Rgba([0, 0, 0, 255]); }
    }
    let (patch, complex, ink) = repair(&pic, DocRect::new(100, 40, 136, 59));
    assert!(!complex);
    assert_eq!(patch.dimensions(), (36, 19));
    assert!(patch.pixels().all(|&p| p == paper));
    assert_eq!(ink, Some(DocRect::new(108, 43, 126, 56)));
}

#[test]
fn rectangular_cover_handles_dark_and_clipped_fields() {
    let paper = image::Rgba([18, 19, 20, 255]);
    for (w, h) in [(1, 1), (10, 1), (1, 10), (20, 12)] {
        let mut pic = image::RgbaImage::from_pixel(w, h, paper);
        if h > 1 && w > 1 { pic[(5, 0)] = image::Rgba([255; 4]); }
        let (patch, _, _) = repair(&pic, DocRect::new(0, 0, w as i32, h as i32));
        assert_eq!(patch.dimensions(), (w, h));
        assert!(patch.pixels().all(|&p| p == paper));
    }
}

// Called through the existing authenticated GUI bridge (MCP control_call).
pub(crate) fn control(app:&mut PhotocraftApp,ctx:&egui::Context,method:&str,p:&Value)->Result<Value,String>{
    if method=="studio.quick.import" {
        if p["confirm"]!=true {return Err("请确认导入训练库".into())}
        return library::import(&p["library"],&library::path());
    }
    if method=="studio.quick.start"{
        begin_quick(app,false)?;
        ctx.request_repaint();
        return Ok(json!({"pending":true}))
    }
    if !app.delivery.quick_active { return Err("请先切换到原位快改".into()); }
    sync_written_state(app);
    let mut job=app.delivery.quick_edit.take().ok_or("请先启动原位快改")?;
    let result=(||{
        let st=app.session.active().ok_or("请先打开文档")?;
        if (st.doc.id.0,st.revision)!=job.target||pixels::bounds(&st.doc).ok()!=job.area{return Err("文档或选区已变化，请重新识别".into());}
        if method=="studio.quick.window"{
            if let Some(h)=p["height"].as_f64(){
                let size=app.delivery.words_size.get_or_insert(egui::vec2(414.,600.));
                size.y=(h as f32).clamp(200.,ctx.content_rect().height().max(200.));
            }
            if let Some(pos)=p["position"].as_array(){
                let coords=|k:usize|pos.get(k).and_then(Value::as_f64).filter(|n|n.abs()<100000.).map(|n|n as f32).ok_or("位置需为 [x,y]");
                job.popup_at=Some(egui::pos2(coords(0)?,coords(1)?));
            }
            return Ok(json!({"updated":true}));
        }
        if method=="studio.quick.state"{
            let fields=job.lines.iter().enumerate().map(|(i,l)|{
                let r=job.custom_rects.get(&i).copied().unwrap_or_else(||field_bounds(l,&st.doc));
                json!({"index":i,"weight":l.style.as_ref().map(|m|m.weight),"original":l.text,"iosVariant":if l.style.as_ref().is_some_and(|m|m.ios_display){"display"}else{"text"},"iosMixed":l.style.as_ref().is_some_and(|m|m.ios_mixed),"align":l.style.as_ref().map(|m|&m.align),"hsb":l.style.as_ref().map(|m|hsb::components(m.rgb)),"px":l.style.as_ref().map(|m|m.px),"layer":job.written.get(&i).map(|v|v.0.0),"bounds":[r.x0,r.y0,r.x1,r.y1],"written":job.written.get(&i).map(|v|&v.2),"font":l.style.as_ref().map(|m|&m.font),"source":l.style.as_ref().map(|m|&m.source),"review":l.confidence<0.4})
            }).collect::<Vec<_>>();
            return Ok(json!({"doc":job.target.0,"revision":job.target.1,"pending":job.pending.is_some(),"fields":fields,
                "recentFonts":app.ui.recent_fonts,"position":job.popup_rect.map(|r|[r.left(),r.top()]),"height":app.delivery.words_size.map(|s|s.y),"editing":job.editing,"draft":job.editing.map(|_|&job.draft),"preview":job.preview.is_some(),"status":job.status}));
        }
        if job.pending.is_some()||app.dialog_open()||app.ui.text_edit.is_some(){return Err("当前无法编辑".into());}
        let i=p["index"].as_u64().and_then(|v|usize::try_from(v).ok()).filter(|&i|i<job.lines.len()).ok_or("请选择有效字段")?;
        if p["doc"]!=job.target.0 || p["revision"]!=job.target.1{return Err("请核对文档和修订号".into());}
        if method=="studio.quick.select"{
            job.select(i);
            return Ok(json!({"index":i,"draft":job.draft}));
        }
        let text=p["text"].as_str().filter(|s|!s.trim().is_empty()&&s.chars().count()<=500&&!s.chars().any(char::is_control)).ok_or("请输入单行文字")?;
        if method=="studio.quick.preview"{
            let mut style=job.lines[i].style.clone().ok_or("未识别样式")?;
            if let Some(v)=p.get("align"){
                let align=v.as_str().filter(|s|matches!(*s,"left"|"center"|"right")).ok_or("对齐方式无效")?.to_owned();
                if align != style.align {
                    if job.editing==Some(i) && let Some(preview)=&job.preview
                        && let Some(anchor)=preview.anchor_for(&align,app.session.active().ok_or("文档已关闭")?.doc.resolution_dpi) {
                        job.pinned_anchors.insert(i,anchor);
                    } else { job.pinned_anchors.remove(&i); }
                    style.align=align;
                }
            }
            if let Some(v)=p.get("hsb"){style.rgb=hsb::parse(v)?;}
            if let Some(v)=p.get("font"){
                style.font=v.as_str().filter(|s|crate::type_tool::families().iter().any(|f|f==s)).ok_or("本机缺少该字体")?.to_owned();
                style.ios_mixed=false;
                style.scale=None;
                crate::type_tool::fonts::recent(app,&style.font);
            }
            if let Some(v)=p.get("iosVariant"){
                style.ios_display=match v.as_str(){Some("text")=>false,Some("display")=>true,_=>return Err("请选择 text 或 display".into())};
                style.ios_mixed=true;
            }
            if let Some(v)=p.get("iosMixed"){
                style.ios_mixed=v.as_bool().ok_or("iosMixed 需要布尔值")?;
            }
            if style.ios_mixed && !ios_available(style.ios_display){return Err(format!("需安装苹方和 {}",western_family(style.ios_display)))}
            if style.ios_mixed {style.font=if text.is_ascii(){western_family(style.ios_display)}else{"PingFang SC"}.into();}
            if let Some(v)=p.get("px"){style.px=v.as_f64().filter(|n|(1.0..=1200.0).contains(n)).ok_or("字号无效")? as f32;}
            job.lines[i].style=Some(style);
            job.select(i);job.draft=text.to_owned();
            let preview=job.prepare(app,ctx,i)?;
            let warning=preview.warning;
            job.preview=Some(preview);
            return Ok(json!({"preview":true,"complexBackground":warning}));
        }
        if !job.batch.is_empty(){return Err("请先在编辑器完成多选写入".into());}
        if method!="studio.quick.commit"||job.editing!=Some(i)||job.draft!=text||job.preview.is_none()||p["confirm"]!=true{
            return Err("请先预览相同内容并明确确认".into());
        }
        job.commit(app,i)?;
        Ok(json!({"revision":job.target.1,"written":true}))
    })();
    app.delivery.quick_edit=Some(job);
    ctx.request_repaint();
    result
}

#[test]
fn words_modes_keep_draft_until_closed() {
    use egui_kittest::{Harness, kittest::Queryable};
    use crate::i18n::station;
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width":320,"height":240})).unwrap();
    let st = app.session.active().unwrap();
    let job = || Ocr {
        target: (st.doc.id.0, st.revision),
        area: Some(pixels::bounds(&st.doc).unwrap()),
        lines: serde_json::from_value(json!([{"text":"Test 123","confidence":0.99,"x":0.1,"y":0.3,"width":0.5,"height":0.1}])).unwrap(),
        ..Default::default()
    };
    app.delivery.ocr = job();
    app.delivery.quick_edit = Some(job());
    app.delivery.words_open = true;
    let ctx = app.ctx().clone();
    let mut h = Harness::builder().allow_missing_glyphs().with_context(ctx.clone()).with_size(egui::vec2(420.,320.))
        .build_ui_state(|ui, app: &mut Box<PhotocraftApp>| panel(app, ui), app);
    for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
        ctx.set_visuals(visuals);
        h.run_steps(3);
        h.get_by_label(station("原位快改")).click();
        h.run_steps(3);
        assert!(h.state().delivery.quick_active);
        h.get_by_label("01   Test 123").click();
        h.run_steps(3);
        let quick = h.state_mut().delivery.quick_edit.as_mut().unwrap();
        assert_eq!(quick.editing, Some(0));
        quick.draft = "Draft".into();
        h.get_by_label(station("识字复制")).click();
        h.run_steps(3);
        assert!(!h.state().delivery.quick_active);
        assert_eq!(h.state().delivery.quick_edit.as_ref().unwrap().draft, "Draft");
    }
    super::set_special(h.state_mut(), "studioWords", false);
    assert!(!h.state().delivery.words_open && h.state().delivery.quick_edit.is_none());
}

#[test]
fn quick_continuous_write_and_controls() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.run("file.new",json!({"width":400,"height":240})).unwrap();
    let ctx=app.ctx().clone();
    let st=app.session.active().unwrap();
    let bg=st.doc.layers[0].id;
    let id=st.doc.id.0;
    let lines:Vec<Line>=serde_json::from_value(json!([
        {"text":"First","confidence":1.0,"x":0.25,"y":0.3,"width":0.5,"height":0.1,
        "style":{"font":"Inter","align":"center","weight":400,"rgb":[5,6,7],"x":100,"baseline":72,"px":20}},
        {"text":"Second","confidence":1.0,"x":0.25,"y":0.6,"width":0.5,"height":0.1,
        "style":{"font":"Inter","align":"left","weight":400,"rgb":[5,6,7],"x":100,"baseline":144,"px":20}}
    ])).unwrap();
    let job=Ocr{source_doc:Some(st.doc.clone()),target:(id,st.revision),area:Some(st.doc.bounds()),lines,..Default::default()};
    assert_eq!(job.params(0,&st.doc)["x"],200.);
    app.delivery.quick_edit=Some(job);
    app.delivery.quick_active=true;
    app.delivery.words_open=true;
    for (i,align,anchor) in [(0,"center",200.),(1,"right",300.),(0,"left",100.)] {
        let state=control(&mut app,&ctx,"studio.quick.state",&json!({})).unwrap();
        let mut p=json!({"doc":id,"revision":state["revision"],"index":i,"text":format!("Title {i}"),"align":align,"hsb":[210,80,100]});
        control(&mut app,&ctx,"studio.quick.select",&p).unwrap();
        control(&mut app,&ctx,"studio.quick.preview",&p).unwrap();
        if i == 0 && align == "center" {
            let bounds = |app:&PhotocraftApp| {
                let v=app.delivery.quick_edit.as_ref().unwrap().preview.as_ref().unwrap();
                v.group.children().unwrap().iter().find(|l|l.id==v.text).unwrap().surface().unwrap().content_bounds()
            };
            let start=bounds(&app);
            for next in ["left","right","center","right","left","center"] {
                p["align"]=json!(next);
                control(&mut app,&ctx,"studio.quick.preview",&p).unwrap();
                assert_eq!(bounds(&app),start);
            }
        }
        assert!(control(&mut app,&ctx,"studio.quick.commit",&p).is_err());
        p["confirm"]=json!(true);
        control(&mut app,&ctx,"studio.quick.commit",&p).unwrap();
        let layer=app.delivery.quick_edit.as_ref().unwrap().written[&i].0;
        let LayerContent::Text(t)=&app.session.active().unwrap().doc.layer(layer).unwrap().content else {panic!()};
        assert_eq!(t.transform.m[4],anchor);
        app.session.select_layer(bg).unwrap();
        sync_written_state(&mut app);
        assert!(matches_source(&app));
    }
    assert!(hsb::parse(&json!([361,20,10])).is_err());
    assert_eq!(hsb::parse(&json!([120,100,100])).unwrap(),[0,255,0]);
    assert!(app.session.undo());
    sync_written_state(&mut app);
    assert!(matches_source(&app));
    let deleted = app.delivery.quick_edit.as_ref().unwrap().written[&0].0;
    app.session.select_layer(deleted).unwrap();
    app.run("layer.delete",json!({})).unwrap();
    sync_written_state(&mut app);
    assert!(matches_source(&app));
    let written = &app.delivery.quick_edit.as_ref().unwrap().written;
    assert!(!written.contains_key(&0) && written.contains_key(&1));
    for i in [0,1] {
        let state=control(&mut app,&ctx,"studio.quick.state",&json!({})).unwrap();
        let p=json!({"doc":id,"revision":state["revision"],"index":i,"text":"Chapter","confirm":true});
        control(&mut app,&ctx,"studio.quick.preview",&p).unwrap();
        control(&mut app,&ctx,"studio.quick.commit",&p).unwrap();
        let st = app.session.active().unwrap();
        let group_id = st.doc.layers.iter().find(|l|l.name==QUICK_GROUP).unwrap().id;
        if i==0 {
            app.session.select_layer(group_id).unwrap();
            app.session.execute("layer.delete",json!({"layer":group_id.0})).unwrap();
            assert!(app.session.active().unwrap().doc.layer(group_id).is_none());
            sync_written_state(&mut app);
            assert!(matches_source(&app));
            assert!(app.delivery.quick_edit.as_ref().unwrap().written.is_empty());
        }
    }
    let root=app.session.active().unwrap().doc.layers.first().unwrap().id;
    app.session.select_layer(root).unwrap();
    app.session.execute("layer.new.layer",json!({"name":"Unrelated"})).unwrap();
    sync_written_state(&mut app);
    assert!(!matches_source(&app));
    app.run("file.new",json!({"width":400,"height":240})).unwrap();
    sync_written_state(&mut app);
    assert!(!matches_source(&app));
}

#[test]
fn quick_list_theme_and_hsb() {
    use egui_kittest::{Harness, kittest::Queryable};
    for theme in [egui::Theme::Light,egui::Theme::Dark] {
        let mut app=PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
        app.run("file.new",json!({"width":400,"height":240})).unwrap();
        let st=app.session.active().unwrap();
        let lines:Vec<Line>=serde_json::from_value(json!([
            {"text":"Title","confidence":1.0,"x":0.25,"y":0.3,"width":0.5,"height":0.1},
            {"text":"Second line","confidence":1.0,"x":0.25,"y":0.6,"width":0.5,"height":0.1}
        ])).unwrap();
        let mut job=Ocr{checked_rev:Some(st.revision),target:(st.doc.id.0,st.revision),area:Some(st.doc.bounds()),lines,..Default::default()};
        job.written.insert(0,(st.doc.layers[0].id,st.doc.bounds(),"Heading".into()));
        app.delivery.quick_edit=Some(job);
        app.delivery.words_open=true;
        app.delivery.quick_active=true;
        let mut h=Harness::builder().allow_missing_glyphs().with_theme(theme).with_size(egui::vec2(410.,480.))
            .build_ui_state(|ui,app:&mut Box<PhotocraftApp>|panel(app,ui),app);
        h.run_steps(4);
        for removed in ["‹", "›", "0 / 2"] {
            assert!(h.query_by_label(removed).is_none());
        }
        h.get_by_label("02   Second line").click();
        h.run_steps(3);
        assert_eq!(h.state().delivery.quick_edit.as_ref().unwrap().editing,Some(1));
        if let Ok(dir)=std::env::var("PCS_SCREENSHOTS"){
            h.render().unwrap().save(format!("{dir}/quick-{theme:?}.png")).unwrap();
        }
        let style:Match=serde_json::from_value(json!({"font":"PingFang SC","weight":400,"rgb":[5,6,7],"x":100,"baseline":72,"px":20})).unwrap();
        let mut pair=Harness::builder().allow_missing_glyphs().with_theme(theme).with_size(egui::vec2(320.,96.))
            .build_ui_state(|ui,m:&mut Match|{ios_controls(ui,m);},style);
        pair.run_steps(3);
        if ios_available(true) {
            pair.get_by_label("苹方 + SF Pro Display").click();
            pair.run_steps(3);
            assert!(pair.state().ios_mixed && pair.state().ios_display);
        }
        if let Ok(dir)=std::env::var("PCS_SCREENSHOTS"){
            pair.render().unwrap().save(format!("{dir}/pairs-{theme:?}.png")).unwrap();
        }
        let mut picker=Harness::builder().allow_missing_glyphs().with_theme(theme).with_size(egui::vec2(340.,400.))
            .build_ui_state(|ui,v:&mut [u8;3]|{hsb::button(ui,v);},[117,80,200]);
        picker.run_steps(4);
        let pos=egui::pos2(16.,16.);
        picker.event(egui::Event::PointerMoved(pos));
        picker.step();
        for pressed in [true,false]{
            picker.event(egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE});
            picker.step();
        }
        picker.run_steps(5);
        picker.get_by_label("H");
        assert_eq!(*picker.state(),[117,80,200]);
        if let Ok(dir)=std::env::var("PCS_SCREENSHOTS"){
            picker.render().unwrap().save(format!("{dir}/hsb-{theme:?}.png")).unwrap();
        }
    }
}

#[cfg(test)]
#[test]
fn ios_pair_variants() {
    let lines:Vec<Line>=serde_json::from_value(json!([{"text":"09:41","confidence":1.0,"x":0.1,"y":0.04,"width":0.12,"height":0.03}])).unwrap();
    assert!(ios_screenshot(1170,2532,&lines));
    assert!(!ios_screenshot(1920,1080,&lines));
    for display in [false,true] {
        let runs=ios_runs("第12章 A:3",500,display,false);
        assert_eq!(runs.len(),4);
        assert_eq!(runs[0]["font"],"PingFang SC");
        assert_eq!(runs[1]["font"],western_family(display));
        assert_eq!(runs[3]["end"],8);
    }
}

#[test]
fn quick_batch_is_atomic_and_preserves_drafts() {
    let mut app=PhotocraftApp::new(photocraft_engine::Session::new(),crate::Services::default());
    app.run("file.new",json!({"width":500,"height":300})).unwrap();
    let st=app.session.active().unwrap();
    let lines:Vec<Line>=serde_json::from_value(json!([
        {"text":"First","confidence":1.0,"x":0.1,"y":0.3,"width":0.6,"height":0.12},
        {"text":"Second","confidence":1.0,"x":0.1,"y":0.7,"width":0.6,"height":0.12}
    ])).unwrap();
    let mut job=Ocr{source_doc:Some(st.doc.clone()),target:(st.doc.id.0,st.revision),area:Some(st.doc.bounds()),lines,..Default::default()};
    let before=st.doc.layers.len();
    job.select(0);
    job.batch.insert(0,String::new());
    job.draft="Blue".into();
    job.select(1);
    assert_eq!(job.batch[&0],"Blue");
    job.draft.clear();
    assert!(job.commit(&mut app,1).is_err());
    assert_eq!(app.session.active().unwrap().doc.layers.len(),before);
    job.draft="Green".into();
    job.commit(&mut app,1).unwrap();
    assert_eq!(job.written.len(),2);
    assert_eq!(job.written[&0].2,"Blue");
    assert_eq!(job.written[&1].2,"Green");
    assert!(app.session.undo());
    assert_eq!(app.session.active().unwrap().doc.layers.len(),before);
}
