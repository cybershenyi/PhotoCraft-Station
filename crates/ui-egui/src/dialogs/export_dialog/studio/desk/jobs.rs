//! A task carries its own source, crop and selection. Returning images are
//! never applied to the tab that happened to be active when the service replied.
use super::*;
use photocraft_raster::Surface;

#[derive(Clone)]
pub(super) struct Draft {
    pub target: Option<u64>,
    pub area: Option<Area>,
    pub selection: Option<Surface>,
    pub range: Range,
    pub prompt: String,
    pub mode: usize,
    pub seat: Seat,
    pub index: usize,
    pub sources: Vec<Arc<Vec<u8>>>,
    pub mask: Option<Arc<Vec<u8>>>,
    pub attach: bool,
}
pub(super) struct Task {
    pub id: usize,
    pub draft: Draft,
    pub rx: Option<Receiver<Result<network::Reply, String>>>,
    pub began: Instant,
    pub seconds: f32,
    pub result: String,
    pub success: bool,
    pub images: Vec<PathBuf>,
    pub applied: usize,
    pub usage: Option<u64>,
    pub ready: bool,
    pub thumbnail: Option<TextureHandle>,
    pub submitted: String,
}
impl Task {
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }
    pub fn summary(&self) -> String {
        let mut summary = format!("{:.1} 秒", self.seconds);
        if let Some(n) = self.usage {
            summary.push_str(&format!(" · {n} token"))
        }
        let price = self.draft.seat.price;
        if !self.images.is_empty() && price > 0. {
            summary.push_str(&format!(" · 约 ¥{:.3}", price * self.images.len() as f32));
        }
        summary
    }
    pub fn cancel(&mut self) {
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
        let mask = area.mask(self.draft.selection.as_ref(), self.draft.range)?;
        while self.applied < self.images.len() {
            let path = &self.images[self.applied];
            let src = image::open(path).map_err(|_| "候选图无法读取")?.to_rgba8();
            let pic = area.fit(&src);
            let label =
                format!("{} · {} · {}", self.draft.seat.title(self.draft.index), self.draft.prompt.chars().take(18).collect::<String>(), self.applied + 1);
            pixels::place(app, area.edit, &pic, &label, mask.clone())?;
            self.applied += 1;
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
        let selected: Vec<_> = (0..8).filter(|i| self.seats[*i].enabled && self.seats[*i].image).collect();
        if selected.len() > self.slots {
            self.slots = if selected.len() > 6 { 8 } else { 6 };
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
    pub(super) fn submit(&mut self, app: &mut PhotocraftApp, indices: Vec<usize>, create: bool) -> Result<(), String> {
        if indices.is_empty() {
            return Err("请勾选至少一个模型".into());
        }
        if self.jobs.iter().filter(|j| j.busy()).count() + indices.len() > 8 {
            return Err("最多同时运行八个模型，请等待一个任务结束".into());
        }
        let mode = if create { 2 } else { self.mode };
        let st = app.session.active();
        let mut sources = Vec::new();
        let mut mask = None;
        let mut selection = None;
        let mut area = None;
        let text = if create { &self.studio_prompt } else { &self.prompt }.trim();
        let prompt = match mode {
            0 => "移除选区内的主体，依据环境自然补全背景，保留其他区域。".to_owned(),
            1 if text.is_empty() && st.is_some_and(|v| v.doc.selection.is_some()) => "移除选区内容，补全背景。".to_owned(),
            3 => format!("自然延伸画面，填补空白部分并保持原有主体不变。{text}"),
            4 => format!("将此画面处理为连续四帧横向排列的动画分镜，保持所有帧主体一致。{text}"),
            5 if text.is_empty() => "请用中文简洁描述图片中的主体、构图、光线和色彩。".to_owned(),
            _ if text.is_empty() => return Err("请输入提示词，或先框选需要移除的内容".into()),
            _ => text.to_string(),
        };
        if mode == 0 && st.is_none_or(|v| v.doc.selection.is_none()) {
            return Err("请先框选需要移除的区域".into());
        }
        for i in &indices {
            let seat = &self.seats[*i];
            if !seat.valid() || seat.model.trim().is_empty() {
                self.index = *i;
                return Err(format!("请配置「{}」的地址和模型", seat.title(*i)));
            }
        }
        if mode != 2 || (create && self.studio_ref) {
            let st = st.ok_or("请先打开文档")?;
            let a = Area::from_doc(&st.doc, self.range)?;
            let src = pixels::snapshot(&st.doc, None, a.input)?;
            sources.push(Arc::new(pixels::png(&src)?));
            if mode != 5 && a.edit != a.input {
                let rgba = image::RgbaImage::from_fn(a.input.width(), a.input.height(), |x, y| {
                    let x = a.input.x0 + x as i32;
                    let y = a.input.y0 + y as i32;
                    let inside = x >= a.edit.x0 && x < a.edit.x1 && y >= a.edit.y0 && y < a.edit.y1;
                    image::Rgba([0, 0, 0, if inside { 0 } else { 255 }])
                });
                mask = Some(Arc::new(pixels::png(&rgba)?));
            }
            area = Some(a);
            selection = st.doc.selection.clone();
        } else if mode == 2
            && !create
            && let Some(st) = st
        {
            area = Some(Area::from_doc(&st.doc, Range::default())?);
            selection = st.doc.selection.clone();
        }
        sources.extend(self.reference.iter().map(|p| p.bytes.clone()));
        let target = st.map(|st| st.doc.id.0);
        for i in indices {
            let seat = self.seats[i].clone();
            let attach = !create && mode != 5 && mode != 4 && !self.range.candidate && seat.image;
            let draft = Draft {
                target,
                area,
                selection: selection.clone(),
                range: self.range,
                prompt: prompt.clone(),
                mode,
                seat,
                index: i,
                sources: sources.clone(),
                mask: mask.clone(),
                attach,
            };
            self.queue.push(draft);
        }
        self.persist();
        self.message.clear();
        Ok(())
    }
    pub(in super::super) fn tick(&mut self, app: &mut PhotocraftApp, ctx: &egui::Context) {
        self.sync(app);
        if let Some((_, _, rx)) = &self.models_rx {
            ctx.request_repaint_after(Duration::from_millis(200));
            if let Ok(result) = rx.try_recv()
                && let Some((i, account, _)) = self.models_rx.take()
            {
                if self.seats[i].account(i) == account {
                    match result {
                        Ok(list) => {
                            self.message = format!("发现 {} 个模型", list.len());
                            self.seats[i].alternatives = list;
                            self.persist();
                        }
                        Err(e) => self.message = e,
                    }
                }
            }
        }
        for draft in std::mem::take(&mut self.queue) {
            if self.jobs.iter().filter(|j| j.busy()).count() >= 8 {
                self.message = "已有八个任务运行中".into();
                break;
            }
            let seat = draft.seat.clone();
            let i = draft.index;
            let key = self.session_keys.get(&seat.account(i)).cloned();
            let prompt = draft.prompt.clone();
            let sources = draft.sources.clone();
            let describe = draft.mode == 5;
            let mask = draft.mask.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let context = ctx.clone();
            std::thread::spawn(move || {
                let result =
                    key_for(&seat, i, key).and_then(|key| network::send(&seat, &key, &prompt, &sources, mask.as_ref().map(|m| m.as_slice()), describe));
                let _ = tx.send(result);
                context.request_repaint();
            });
            self.serial += 1;
            let submitted = chrono::Local::now().format("%H:%M:%S").to_string();
            self.jobs.insert(
                0,
                Task {
                    id: self.serial,
                    draft,
                    rx: Some(rx),
                    began: Instant::now(),
                    seconds: 0.,
                    result: "等待返图…".into(),
                    success: false,
                    images: vec![],
                    applied: 0,
                    usage: None,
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
                match rx.try_recv() {
                    Ok(Ok(r)) => {
                        task.success = true;
                        task.usage = r.usage;
                        task.images = r.images;
                        task.result = if r.text.is_empty() { format!("返回 {} 张", task.images.len()) } else { r.text };
                        if !task.images.is_empty() {
                            gallery.extend(task.images.iter().cloned());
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
                        task.result = e;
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
                task.result = e;
                task.ready = false;
            }
        }
        for p in gallery {
            if let Ok(tex) = Self::image_texture(ctx, &p, 392) {
                self.gallery.insert(0, (p, tex));
                self.gallery.truncate(16);
                self.picked = Some(0);
            }
        }
        let mut bytes = 0;
        let mut n = 0;
        self.jobs.retain(|t| {
            n += 1;
            bytes += t.draft.sources.iter().map(|s| s.len()).sum::<usize>();
            t.busy() || t.ready || (n <= 48 && bytes <= 256 * 1024 * 1024)
        });
    }
}
