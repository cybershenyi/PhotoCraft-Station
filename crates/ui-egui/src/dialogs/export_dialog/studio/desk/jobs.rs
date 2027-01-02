//! A task carries its own source, crop and selection. Returning images are
//! never applied to the tab that happened to be active when the service replied.
use super::*;
use photocraft_raster::Surface;

impl Seat {
    fn result_label(&self, index: usize) -> (photocraft_doc::LabelColor, Option<[u8; 3]>) {
        use photocraft_doc::LabelColor::{Blue, Gray, Green, Orange, Red, Seafoam, Violet, Yellow};

        // Plan accounts can occupy any seat, including a custom slot.
        if self.base == ARK_PLAN {
            return (Red, None);
        }
        let colors = [Green, Orange, Blue, Gray, Red, Violet, Yellow, Seafoam];
        let custom = (index == 0 || self.model.starts_with("gpt-image"))
            .then_some(photocraft_engine::layer_label_cmds::CHATGPT_GREEN);
        (colors.get(index).copied().unwrap_or(Gray), custom)
    }
}

#[test]
fn ark_plan_result_label_follows_the_endpoint() {
    use photocraft_doc::LabelColor::{Gray, Red};

    let mut seat = Seat::preset(1);
    seat.base = format!("{ARK_PLAN}/images/generations/");
    seat.normalize_image_endpoint();
    for index in [0, 1, 3, 8] {
        assert_eq!(seat.result_label(index), (Red, None));
    }
    let mut other = Seat::preset(3);
    other.name = "火山Plan".into();
    assert_eq!(other.result_label(3), (Gray, None));
    assert_eq!(Seat::preset(0).result_label(0).1, Some(photocraft_engine::layer_label_cmds::CHATGPT_GREEN));
}

#[derive(Clone)]
pub(super) struct Draft {
    pub directory: Option<PathBuf>,
    pub source_count: usize,
    pub studio_batch: Option<usize>,
    pub target: Option<u64>,
    pub board: Option<board::Board>,
    pub area: Option<Area>,
    pub preserve:Option<photocraft_geom::Rect>,
    pub selection: Option<Surface>,
    pub range: Range,
    pub prompt: String,
    pub mode: usize,
    pub seat: Seat,
    pub index: usize,
    pub base_size: Option<(u32, u32)>,
    pub sources: Vec<Arc<Vec<u8>>>,
    pub mask: Option<Arc<Vec<u8>>>,
    pub attach: bool,
}
pub(super) struct Task {
    pub(super) progress:Arc<std::sync::atomic::AtomicU8>,
    pub id: usize,
    pub draft: Draft,
    pub rx: Option<Receiver<Result<network::Reply, String>>>,
    pub began: Instant,
    pub seconds: f32,
    pub result: String,
    pub success: bool,
    pub images: Vec<PathBuf>,
    pub applied: usize, pub placed:Vec<LayerId>,
    pub usage: Option<u64>,
    pub cost: Option<String>,
    pub dimensions: Option<String>,
    pub ready: bool,
    pub thumbnail: Option<TextureHandle>,
    pub submitted: String,
}
impl Draft {
    fn same_openai_input(&self, other: &Self) -> bool {
        self.seat.base.trim_end_matches('/') == "https://api.openai.com/v1"
            && self.seat.model.starts_with("gpt-image")
            && self.seat.model == other.seat.model
            && self.seat.account(self.index) == other.seat.account(other.index)
            && self.target == other.target && self.mode == other.mode
            && self.prompt == other.prompt && self.sources == other.sources && self.mask == other.mask
    }
    pub(super) fn editable_prompt(&self) -> &str {
        if self.mode == 0 {
            self.prompt.strip_prefix("移除选区内的主体，保留其他区域。补充要求：").unwrap_or("")
        } else {
            &self.prompt
        }
    }
}
impl Task {
    pub(super) fn in_history(&self, studio: bool, inline: bool, document: Option<u64>) -> bool {
        self.draft.studio_batch.is_some() == studio
            && (studio || !inline || self.draft.target == document)
    }
    pub(super) fn payment_uncertain(&self) -> bool {
        !self.success && self.draft.seat.base.trim_end_matches('/') == "https://api.openai.com/v1"
            && matches!(self.progress.load(std::sync::atomic::Ordering::Relaxed),
            network::SUBMITTING | network::RECEIVING | 255)
    }
    pub(super) fn can_retry(&self) -> bool {
        self.draft.source_count == self.draft.sources.len()
    }
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }
    pub fn summary(&self) -> String {
        let mut summary = format!("{:.1} 秒", self.seconds);
        if let Some(n) = self.usage {
            summary.push_str(&format!(" · {n} token"))
        }
        if let Some((w, h)) = self.draft.base_size {
            summary.push_str(&format!("\n底图 {w}×{h} · 附图 {}", self.draft.source_count.saturating_sub(1)));
        } else if self.draft.seat.image && self.draft.mode != 5 {
            summary.push_str(&format!("\n底图 无 · 附图 {}", self.draft.source_count));
        }
        if let Some(d) = &self.dimensions {
            summary.push('\n');
            summary.push_str(d);
        }
        summary
    }
    pub fn cancel(&mut self) {
        self.progress.store(255,std::sync::atomic::Ordering::Relaxed);
        self.rx = None;
        self.result = "已停止接收，服务端仍可能计费".into();
        self.ready = false;
    }
    fn apply(&mut self, app: &mut PhotocraftApp) -> Result<(), String> {
        let Some(area) = self.draft.area else { return Ok(()) };
        let st = app.session.active().ok_or("没有活动文档")?;
        if Some(st.doc.id.0) != self.draft.target {
            return Ok(());
        }
        if st.doc.bounds() != area.canvas {
            return Err("画布尺寸有变，结果已保留为候选".into());
        }
        if let Some(board) = self.draft.board { board.check(&st.doc)?; }
        let mask = area.mask(self.draft.selection.as_ref(), self.draft.range)?;
        while self.applied < self.images.len() {
            let path = &self.images[self.applied];
            let src = image::open(path).map_err(|_| "候选图无法读取")?.to_rgba8();
            let mut src=src;
            let opts=self.draft.range;
            let gpt = self.draft.seat.model.starts_with("gpt-image") && matches!(self.draft.mode,0|1|3);
            if (opts.align || gpt) && let Some(bytes)=self.draft.sources.first() && let Ok(im)=image::load_from_memory(bytes){
                // Register before cropping. The unchanged context is the most
                // reliable anchor, especially if the edit fills the selection.
                let base=im.into_rgba8();
                if opts.align || (gpt && self.draft.selection.is_some() && self.draft.mode!=3) {
                    src=area::register(src,&base,area);
                }
                let original=area.fit(&base);
                if gpt && self.draft.selection.is_some() && black_patch(&original,&area.fit(&src)) {
                    self.success=false;
                    return Err("返图出现大面积黑块，已保留在候选图库，未写入图层。请检查预览或调整参考范围。".into());
                }

            }
            let mut pic=area.fit(&src);
            if let Some(core)=self.draft.preserve{
                for y in core.y0..core.y1{for x in core.x0..core.x1{pic.get_pixel_mut(x as u32,y as u32).0=[0;4];}}
            }
            let i=self.draft.index;
            let prefix = self.draft.seat.layer_prefix(i);
            let label=format!("{prefix}-{}",self.draft.prompt);
            let (color, custom) = self.draft.seat.result_label(i);
            pixels::place_colored(app, area.edit, &pic, &label, mask.clone(), color, custom,
                self.draft.board.map(|b| b.id))?;
            self.applied += 1;
            if let Some(id)=app.session.active().and_then(|s|s.active_layer){self.placed.push(id);}
            if opts.smart {
                app.run("layer.smartObjects.convertToSmartObject",json!({}))?;
                if let Some(id)=app.session.active().and_then(|s|s.active_layer){self.placed.pop();self.placed.push(id);}
                if opts.blur>0{app.run("filter.blur.gaussianBlur",json!({"radius":opts.blur}))?;}
                if opts.usm>0{app.run("filter.sharpen.unsharpMask",json!({"amount":opts.usm,"radius":1,"threshold":0}))?;}
            }
        }
        self.ready = false;
        self.result = format!("已添加 {} 个图层", self.applied);
        Ok(())
    }
}
pub(super) fn key_for(seat: &Seat, i: usize, session: Option<String>) -> Result<String, String> {
    session
        .or_else(|| stored_key(&seat.account(i)))
        .filter(|k| !k.trim().is_empty())
        .or_else(|| seat.is_local().then(String::new))
        .ok_or_else(|| "请在 API 控制台保存当前接口的密钥".into())
}
impl Desk {
    pub(super) fn flip(&mut self) {
        // A seat never changes its key or account when its visual position moves.
        let selected: Vec<_> = (0..self.seats.len()).filter(|i| self.seats[*i].enabled && self.seats[*i].dealer_image()).collect();
        if selected.len() > self.slots {
            self.slots = selected.len().min(8);
        }
        for i in selected {
            if let Some(from) = self.order.iter().position(|n| *n == i)
                && from >= self.slots
                && let Some(to) = (0..self.slots).rev().find(|&n| !self.seats[self.order[n]].enabled || !self.seats[self.order[n]].image)
            {
                self.order.swap(from, to);
            }
        }
        self.persist()
    }
    // Check the whole batch before enqueueing any seat. A second click must
    // never silently resubmit the rest of a partially accepted deal.
    pub(super) fn enqueue(&mut self, drafts: Vec<Draft>) -> Result<(), String> {
        let matches = |prev: &Draft| drafts.iter().any(|next| next.same_openai_input(prev));
        if self.queue.iter().any(&matches) || self.jobs.iter().any(|t| t.busy() && matches(&t.draft)) {
            return Err("相同的 OpenAI 任务正在处理，未重复提交".into());
        }
        if !self.billing_review.is_empty() {
            return Err("请先处理待确认的请求".into());
        }
        if drafts.iter().any(|next| self.jobs.iter()
            .find(|t| next.same_openai_input(&t.draft))
            .is_some_and(Task::payment_uncertain))
        {
            self.billing_review = drafts;
        } else {
            self.queue.extend(drafts);
        }
        Ok(())
    }
    pub(super) fn submit(&mut self, app: &mut PhotocraftApp, indices: Vec<usize>, create: bool) -> Result<(), String> {
        let mut requests = Vec::new();
        for index in indices {
            let seat = &self.seats[index];
            if create {
                for model in &self.studio_models[index] {
                    let mut selected = seat.clone();
                    selected.model.clone_from(model);
                    selected.quantity = self.studio_quantity.clamp(1,4);
                    requests.push((index, selected));
                }
            } else {
                requests.push((index, seat.clone()));
            }
        }
        if requests.is_empty() {
            return Err("请勾选至少一个模型".into());
        }
        if self.jobs.iter().filter(|j| j.busy()).count() + self.queue.len() + requests.len() > 8 {
            return Err("最多同时运行八个模型，请等待一个任务结束".into());
        }
        let mode = if create { 2 } else { self.mode };
        if mode==3 && crate::crop_ui::extending(app) && !crate::crop_ui::apply(app){return Err("无法应用扩图范围".into());}
        let st = app.session.active();
        let preserve=st.filter(|_|mode==3).and_then(|st|app.ctx().data(|d|d.get_temp::<photocraft_geom::Rect>(egui::Id::unique(("expanded-canvas",st.doc.id.0,st.revision)))));
        let mut sources = Vec::new();
        let mut mask = None;
        let mut selection = None;
        let mut area = None;
        let text = if create { &self.studio_prompt } else if mode == 0 { &self.remove_prompt } else { &self.prompt }.trim();
        let prompt = match mode {
            0 if !text.is_empty() => format!("移除选区内的主体，保留其他区域。补充要求：{text}"),
            0 => "移除选区内的主体，依据环境自然补全背景，保留其他区域。".to_owned(),
            1 if text.is_empty() && st.is_some_and(|v| v.doc.selection.is_some()) => "移除选区内容，补全背景。".to_owned(),
            3 if preserve.is_some() => {
                let r=preserve.unwrap();let c=st.unwrap().doc.bounds();
                format!("仅补全画面新增边缘：左{}、上{}、右{}、下{}像素。自然延续原图纹理、透视、光照和色调，保留原图位置、比例与内容。{text}",r.x0,r.y0,c.x1-r.x1,c.y1-r.y1)
            }
            3 => format!("自然延伸画面，填补空白部分并保持原有主体不变。{text}"),
            4 => format!("将此画面处理为连续四帧横向排列的动画分镜，保持所有帧主体一致。{text}"),
            5 if text.is_empty() => "请用中文简洁描述图片中的主体、构图、光线和色彩。".to_owned(),
            _ if text.is_empty() => return Err("请输入提示词，或先框选需要移除的内容".into()),
            _ => text.to_string(),
        };
        if mode == 0 && st.is_none_or(|v| v.doc.selection.is_none()) {
            return Err("请先框选需要移除的区域".into());
        }
        for (i, seat) in &requests {
            if seat.model.to_ascii_lowercase().contains("claude") || !seat.valid() || seat.model.trim().is_empty() {
                self.switch_account(*i);
                return Err(format!("请配置「{}」的地址和模型", seat.title(*i)));
            }
        }
        if mode != 2 || (create && self.studio_ref && st.is_some()) {
            let st = st.ok_or("请先打开文档")?;
            let canvas=st.doc.bounds();
            let a=if preserve.is_some(){Area{canvas,selected:canvas,input:canvas,edit:canvas}}else{Area::from_doc(&st.doc,self.range)?};
            let source = if matches!(mode, 0 | 1 | 3) {
                self.preview.source(&st.doc, st.revision)
            } else {
                st.doc.clone()
            };
            let src = pixels::snapshot(&source, None, a.input)?;
            sources.push(Arc::new(pixels::png(&src)?));
            if let Some(core)=preserve {
                let rgba=image::RgbaImage::from_fn(a.input.width(),a.input.height(),|x,y|{
                    let keep=(core.x0..core.x1).contains(&(x as i32)) && (core.y0..core.y1).contains(&(y as i32));
                    image::Rgba([0,0,0,if keep{255}else{0}])
                });
                mask=Some(Arc::new(pixels::png(&rgba)?));
            }else if mode != 5 && (a.edit != a.input || (st.doc.selection.is_some() && a.edit != a.canvas)) {
                let rgba = image::RgbaImage::from_fn(a.input.width(), a.input.height(), |x, y| {
                    let x = a.input.x0 + x as i32;
                    let y = a.input.y0 + y as i32;
                    let inside = x >= a.edit.x0 && x < a.edit.x1 && y >= a.edit.y0 && y < a.edit.y1;
                    let covered = inside && st.doc.selection.as_ref().is_none_or(|sel| {
                        let sx = a.selected.x0 + (((x-a.edit.x0) as f64+0.5)*f64::from(a.selected.width())/f64::from(a.edit.width())) as i32;
                        let sy = a.selected.y0 + (((y-a.edit.y0) as f64+0.5)*f64::from(a.selected.height())/f64::from(a.edit.height())) as i32;
                        sel.sample_channel(sx,sy,0)>0.
                    });
                    image::Rgba([0, 0, 0, if covered { 0 } else { 255 }])
                });
                mask = Some(Arc::new(pixels::png(&rgba)?));
            }
            area = Some(a);
            if preserve.is_none(){selection=st.doc.selection.clone();}
        } else if mode == 2
            && !create
            && let Some(st) = st
        {
            area = Some(Area::from_doc(&st.doc, Range::default())?);
            selection = st.doc.selection.clone();
        }
        // A create task can have a placement area but no document pixels.
        let base_size = area.filter(|_| !sources.is_empty()).map(|a| (a.input.width(), a.input.height()));
        let refs = if create { &self.studio_reference } else { &self.reference };
        sources.extend(refs.iter().map(|p| p.bytes.clone()));
        if create { self.studio_batch += 1; }
        let target = st.map(|st| st.doc.id.0);
        let board = st.zip(area).and_then(|(st, a)| {
            selection.as_ref()?;
            board::Board::capture(&st.doc, a.selected)
        });
        let mut drafts = Vec::new();
        for (i, mut seat) in requests {
            if !create { seat.create_size=0; seat.create_quality=0; seat.model_sizes.clear(); seat.model_quality.clear(); }
            let attach = !create && mode != 5 && mode != 4 && !self.range.candidate && seat.image;
            let draft = Draft {
                source_count: sources.len(),
                directory: refs.iter().find_map(|r| r.directory.clone()),
                studio_batch: create.then_some(self.studio_batch),
                board,
                target: if create { None } else { target },
                area,
                preserve,
                selection: selection.clone(),
                range: if create { Range { align:false, smart:false, blur:0, usm:0, ..self.range } } else { self.range },
                prompt: prompt.clone(),
                mode,
                index: i,
                base_size,
                sources: sources.clone(),
                mask: if seat.model.starts_with("gpt-image") || area.is_some_and(|a| a.edit != a.input) { mask.clone() } else { None },
                seat,
                attach,
            };
            drafts.push(draft);
        }
        self.enqueue(drafts)?;
        self.persist();
        self.message.clear();
        Ok(())
    }
    pub(in super::super) fn tick(&mut self, app: &mut PhotocraftApp, ctx: &egui::Context) {
        self.sync(app);
        self.preview.follow(app.session.active().map(|st| st.doc.as_ref()));
        if let Some((_, _, rx)) = &self.models_rx {
            ctx.request_repaint_after(Duration::from_millis(200));
            if let Ok(result) = rx.try_recv()
                && let Some((i, account, _)) = self.models_rx.take()
            {
                if self.index == i && self.seats[i].account(i) == account {
                    match result {
                        Ok(_) if self.testing && self.seats[i].base==ARK_PLAN => {
                            self.model_feedback="Agent Plan 已连通，未生成图片，未验证模型额度。".into();
                        }
                        Ok(list) if self.testing => {
                            self.model_feedback=if list.contains(&self.seats[i].model) {"已连通，模型列表包含当前 ID。尚未验证生图权限。"}else{"已连通，列表未找到当前模型 ID，请核对模型及权限。"} .into();
                        }
                        Ok(list) => {
                            self.model_feedback = format!("发现 {} 个模型", list.len());
                            for id in list {if !self.seats[i].alternatives.contains(&id){self.seats[i].alternatives.push(id);}}
                            self.persist();
                        }
                        Err(e) => self.model_feedback = e,
                    }
                }
            }
        }
        for draft in std::mem::take(&mut self.queue) {
            if self.jobs.iter().filter(|j| j.busy()).count() >= 8 {
                self.message = "已有八个任务运行中".into();
                break;
            }
            let mut seat = draft.seat.clone();
            seat.avatar = Some(Self::seat_avatar(&seat, draft.index));
            let i = draft.index;
            let key = self.session_keys.get(&seat.account(i)).cloned();
            let prompt = draft.prompt.clone();
            let sources = draft.sources.clone();
            let studio = draft.studio_batch.is_some();
            let describe = draft.mode == 5;
            let gpt_edit = (seat.model.starts_with("gpt-image") && matches!(draft.mode, 0 | 1 | 3))
                .then_some((draft.mode == 0 && sources.len() == 1, draft.selection.is_some() && draft.range.context == 0));
            let mask = draft.mask.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let context = ctx.clone();
            let progress=Arc::new(std::sync::atomic::AtomicU8::new(0));
            let state=progress.clone();
            std::thread::spawn(move || {
                let result =
                    key_for(&seat, i, key).and_then(|key| network::send(&seat, &key, &prompt, &sources, mask.as_ref().map(|m| m.as_slice()), describe, gpt_edit, studio,&state));
                let _ = tx.send(result);
                context.request_repaint();
            });
            self.serial += 1;
            let submitted = chrono::Local::now().format("%H:%M:%S").to_string();
            self.jobs.insert(
                0,
                Task {
                    progress,
                    id: self.serial,
                    draft,
                    rx: Some(rx),
                    began: Instant::now(),
                    seconds: 0.,
                    result: "等待返图…".into(),
                    success: false,
                    images: vec![],
                    applied: 0, placed:Vec::new(),
                    usage: None, cost: None, dimensions: None,
                    ready: false,
                    thumbnail: None,
                    submitted,
                },
            );
        }
        let mut gallery = vec![];
        for task in &mut self.jobs {
            if let Some(rx) = &task.rx {
                ctx.request_repaint_after(Duration::from_millis(220));
                task.seconds = task.began.elapsed().as_secs_f32();
                if let Some(msg)=match task.progress.load(std::sync::atomic::Ordering::Relaxed){
                    network::SUBMITTING=>Some("正在提交，等待响应…"), network::RECEIVING=>Some("正在接收返图…"),
                    1=>Some("正在上传输入图…"),2=>Some("正在提交生成任务…"),3=>Some("服务商处理中，正在查询进度…"),4=>Some("正在下载返图…"),_=>None
                }{task.result=msg.into();}
                match rx.try_recv() {
                    Ok(Ok(r)) => {
                        task.success = true;
                        task.usage = r.usage;
                        task.cost = r.cost;
                        task.dimensions = r.dimensions;
                        task.images = r.images;
                        task.result = if r.text.is_empty() { format!("返回 {} 张", task.images.len()) } else { r.text };
                        if !task.images.is_empty() {
                            if task.draft.studio_batch.is_some() {
                                gallery.extend(task.images.iter().cloned());
                            }
                            task.thumbnail = Self::image_texture(ctx, &task.images[0], 240).ok();
                            task.ready = task.draft.attach;
                            if task.ready {
                                task.result = "已返回，切回原文档后置入".into();
                            }
                        }
                        task.rx = None;
                    }
                    Ok(Err(e)) => {
                        task.rx = None;
                        task.result = if task.payment_uncertain() { format!("可能已计费，请先核对用量 · {e}") } else { e };
                    }
                    Err(TryRecvError::Disconnected) => {
                        task.rx = None;
                        task.result = "任务已中断".into();
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            if task.ready
                && !app.dialog_open()
                && app.ui.text_edit.is_none()
                && app.delivery.cutout.is_none()
                && app.session.active().is_some_and(|v| Some(v.doc.id.0) == task.draft.target)
                && let Err(e) = task.apply(app)
            {
                task.result = if task.payment_uncertain() { format!("可能已计费，请先核对用量 · {e}") } else { e };
                task.ready = false;
            }
        }
        for p in gallery {
            if let Ok(tex) = Self::image_texture(ctx, &p, 392) {
                self.gallery.retain(|(path, _)| *path != p);
                self.gallery.insert(0, (p, tex));
                self.order_candidates();
                self.gallery.truncate(16);
                self.picked = Some(0);
            }
        }
        // Keep both histories for this session. Limit only the heavyweight retry
        // payloads, never the records, previews or pending document operations.
        let mut retry_bytes = [0usize; 2];
        let mut image_count = 0;
        for task in &mut self.jobs {
            let studio = task.draft.studio_batch.is_some();
            if !studio { image_count += 1; }
            let used = &mut retry_bytes[usize::from(studio)];
            *used += task.draft.sources.iter().map(|b| b.len()).sum::<usize>()
                + task.draft.mask.as_ref().map_or(0, |mask| mask.len());
            if !task.busy() && !task.ready
                && (*used > 256 * 1024 * 1024 || (!studio && image_count > 48))
            {
                task.draft.sources.clear();
                task.draft.mask = None;
                if task.draft.source_count != 0 { task.draft.selection = None; }
            }
        }
    }
}

// Detect a sudden opaque blackout, not transparency or an already dark source.
fn black_patch(original: &image::RgbaImage, result: &image::RgbaImage) -> bool {
    let (w,h)=result.dimensions();
    if original.dimensions()!=(w,h) || w.min(h)<8 { return false; }
    let mut dark=0;
    let mut newly_dark=0;
    for row in 0..64 {
        for col in 0..64 {
            let (x,y)=((2*col+1)*w/128,(2*row+1)*h/128);
            let p=result.get_pixel(x,y);
            let q=original.get_pixel(x,y);
            if p[3]>245 && p.0[..3].iter().all(|&v| v<20) {
                dark+=1;
                if q[3]>200 && q.0[..3].iter().any(|&v|v>52) {newly_dark+=1;}
            }
        }
    }
    dark>2800 && newly_dark>2100
}
#[test]
fn station_detect_black_patch(){
    let pic=|c|image::RgbaImage::from_pixel(130,42,image::Rgba(c));
    let bright=pic([120,150,30,255]);
    let dark=pic([4,4,4,255]);
    assert!(black_patch(&bright,&dark));
    assert!(!black_patch(&dark,&dark));
    assert!(!black_patch(&bright,&pic([0;4])));
}
