//! Provider accounts and credentials. A change of endpoint never reuses the
//! key from the previous host, even when the account label is unchanged.
use super::*;
fn paste_secret(key: &mut String, message: &mut String, supplied: Option<String>) {
    let text = supplied.filter(|s| !s.trim().is_empty()).or_else(|| arboard::Clipboard::new().ok()?.get_text().ok());
    let text = text.as_deref().unwrap_or_default().trim();
    if text.is_empty() {
        *message = "未读到剪贴板文字，请复制完整的 API 密钥后重试。".into();
    } else if text.len() > 8192 || text.contains(['\r', '\n']) {
        *message = "请只复制一行 API 密钥。".into();
    } else {
        *key = text.to_owned();
        *message = "已粘贴新密钥，请保存配置。".into();
    }
}

#[cfg(target_os = "macos")]
fn field_paste(ui: &mut Ui, field: egui::Id) -> Option<Option<String>> {
    if ui.memory(|m| m.has_focus(field)) {
        // A native menu can absorb the key-down. Handle its release only if
        // this field has not already received the paste or the key-down.
        let seen = field.with("paste-seen");
        let mut handled = ui.ctx().data(|d| d.get_temp::<bool>(seen).unwrap_or(false));
        // The secondary window's shortcut handler may have consumed ⌘V
        // before this TextEdit. Only inspect this viewport's focused field.
        let mut request = ui.input(|input| {
            input.focused
                && input.raw.events.iter().any(|event| {
                    matches!(event, egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. }
                    if modifiers.command && !modifiers.alt)
                        || matches!(event, egui::Event::Paste(_))
                })
        });
        let mut supplied = None;
        ui.input_mut(|input| {
            input.events.retain(|event| match event {
                egui::Event::Paste(text) => {
                    supplied = Some(text.clone());
                    handled = true;
                    request = true;
                    false
                }
                egui::Event::Key { key: egui::Key::V, pressed, modifiers, .. } => {
                    let shortcut = modifiers.command && !modifiers.alt;
                    request |= shortcut && (*pressed || !handled);
                    handled = *pressed && shortcut;
                    !shortcut
                }
                _ => true,
            })
        });
        ui.ctx().data_mut(|d| d.insert_temp(seen, handled));
        if request {
            return Some(supplied);
        }
    }
    None
}
fn paste_model(model: &mut String, message: &mut String, supplied: Option<String>) {
    let text = supplied.or_else(|| arboard::Clipboard::new().ok()?.get_text().ok()).unwrap_or_default();
    let id = text.trim();
    if id.is_empty() || id.len() > 256 || id.chars().any(char::is_whitespace) || id.starts_with("ark-") || id.starts_with("sk-") {
        *message = "请复制单个模型 ID，请勿粘贴密钥。".into();
    } else {
        *model = id.into();
        message.clear();
    }
}

impl Desk {
    pub(super) fn switch_account(&mut self, i: usize) {
        self.configured.clear();
        self.key_status = None;
        self.models_rx = None; self.model_feedback.clear();
        self.index = i;
        self.key.clear();
        self.confirm = false;
        self.revealed = None;
        self.remember = cfg!(target_os = "macos") && !self.session_keys.contains_key(&self.seats[i].account(i));
        self.message.clear();
    }
    fn store(&mut self) -> Result<(), String> {
        let i = self.index;
        let s = &self.seats[i];
        if !s.valid() {
            return Err(crate::i18n::station("请填写完整的 HTTPS 服务根地址").into());
        }
        if s.model.trim().is_empty() {
            return Err(crate::i18n::station("请填写模型 ID").into());
        }
        let id = s.account(i);
        let secret = self.key.trim();
        if !secret.is_empty() {
            #[cfg(target_os = "macos")]
            if self.remember {
                set_generic_password(SERVICE, &id, secret.as_bytes()).map_err(|_| crate::i18n::station("无法写入系统钥匙串，请检查访问权限"))?;
                self.session_keys.remove(&id);
            } else {
                self.session_keys.insert(id, secret.into());
            }
            #[cfg(windows)]
            self.session_keys.insert(id, secret.into());
            self.key.clear();
            self.confirm = false;
            self.revealed = None;
        }
        self.configured.clear();
        self.key_status = None;
        self.confirm = false;
        self.revealed = None;
        self.message.clear();
        self.persist();
        if !self.message.is_empty() {
            return Err(self.message.clone());
        }
        Ok(())
    }
    pub(in super::super) fn hide_secret(&mut self) {
        self.confirm = false;
        self.revealed = None;
    }
    // The seat index is part of Keychain identity, preset choice and queued jobs.
    // Reorder only presentation. Never shift the remaining seat indices.
    pub(super) fn tabs(&self)->Vec<usize>{
        let mut ids:Vec<_>=(0..self.seats.len()).filter(|&i|!self.seats[i].deleted).collect();
        ids.sort_by_key(|&i|self.seats[i].tab_position.unwrap_or(i));
        ids
    }
    fn move_tab(&mut self, from:usize,to:usize){
        let mut ids=self.tabs();
        let Some(pos)=ids.iter().position(|&i|i==from) else{return};
        ids.remove(pos);
        ids.insert(to.min(ids.len()),from);
        for (n,i) in ids.into_iter().enumerate(){self.seats[i].tab_position=Some(n);}
    }
    fn remove_tab(&mut self,i:usize){
        let ids=self.tabs();
        let Some(n)=ids.iter().position(|&v|v==i) else{return};
        let id=self.seats[i].account(i);
        self.session_keys.remove(&id);
        self.configured.remove(&id);
        self.seats[i]=Seat{deleted:true,..Default::default()};
        self.studio_models[i].clear();
        self.studio_providers.remove(&i);
        if self.index==i {
            if ids.len()==1 {self.add_account();}
            else {self.switch_account(ids.get(n+1).copied().unwrap_or(ids[n.saturating_sub(1)]));}
        }
    }
    fn add_account(&mut self) {
        let i = self.seats.len();
        let mut seat = Seat::preset(i);
        seat.name = format!("自定义 {}", i - 6);
        self.seats.push(seat);
        self.order.push(i);
        self.studio_models.push(Vec::new());
        self.switch_account(i);
    }

    const ACCOUNT_ICONS: [&'static [u8]; 8] = [
        include_bytes!("openai.webp"),
        include_bytes!("seed.webp"),
        include_bytes!("qwen.webp"),
        include_bytes!("relay.webp"),
        include_bytes!("grok.webp"),
        include_bytes!("gemini.webp"),
        include_bytes!("flux.webp"),
        include_bytes!("hunyuan.webp"),
    ];

    pub(super) fn avatar_index(&self, i: usize) -> usize {
        Self::seat_avatar(&self.seats[i],i)
    }
    pub(super) fn seat_avatar(seat:&Seat,i:usize)->usize {
        let count = Self::ACCOUNT_ICONS.len();
        seat.avatar.filter(|&v| v < count).unwrap_or(if i < count { i } else { 3 })
    }

    pub(super) fn account_avatar(&mut self, ctx: &egui::Context, index: usize) -> TextureHandle {
        let index = if index < Self::ACCOUNT_ICONS.len() { index } else { 3 };
        self.textures.entry(100 + index).or_insert_with(|| {
            let img = image::load_from_memory(Self::ACCOUNT_ICONS[index]).unwrap_or_default()
                .resize_to_fill(100, 100, image::imageops::FilterType::Lanczos3).to_rgba8();
            pixels::texture(ctx, "account-avatar", &img)
        }).clone()
    }

    pub(super) fn accounts(&mut self, ui: &mut Ui) {
        self.load();
        let textures: Vec<_> = (0..Self::ACCOUNT_ICONS.len()).map(|j| self.account_avatar(ui.ctx(), j)).collect();
        let mut pick = None;
        let mut add = false;
        let ids=self.tabs();
        let mut moved=None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = vec2(7., 5.);
            for (pos,&i) in ids.iter().enumerate() {
                let seat=&self.seats[i];
                let image = egui::Image::new((textures[self.avatar_index(i)].id(), vec2(25., 25.))).corner_radius(13.);
                let mut label = seat.title(i);
                if label.chars().count() > 16 {
                    label = format!("{}…", label.chars().take(15).collect::<String>());
                }
                // Let the row wrap whole tabs, even when only a few pixels remain.
                let r = ui.add(
                    Button::image_and_text(image, label)
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .selected(i == self.index)
                        .frame_when_inactive(false)
                        .sense(egui::Sense::click_and_drag()),
                );
                r.dnd_set_drag_payload(("account-tab".to_owned(),i));
                if let Some(payload)=r.dnd_hover_payload::<(String,usize)>() && payload.0=="account-tab" && payload.1!=i {
                    let after=ui.input(|s|s.pointer.hover_pos().is_some_and(|p|p.x>r.rect.center().x));
                    ui.painter().vline(if after{r.rect.right()}else{r.rect.left()},r.rect.y_range(),egui::Stroke::new(3.,ui.visuals().hyperlink_color));
                    if r.dnd_release_payload::<(String,usize)>().is_some(){
                        let slot=pos+usize::from(after);
                        moved=Some((payload.1,slot-usize::from(ids[..slot].contains(&payload.1))));
                    }
                }
                r.context_menu(|ui|{
                    if ui.add_enabled(pos>0,Button::new("向左移")).clicked(){moved=Some((i,pos.saturating_sub(1)));ui.close();}
                    if ui.add_enabled(pos+1<ids.len(),Button::new("向右移")).clicked(){moved=Some((i,pos+1));ui.close();}
                    ui.separator();
                    if ui.button("删除账户…").clicked(){self.delete_tab=Some(i);ui.close();}
                });
                if r.clicked() {
                    pick = Some(i);
                }
                if i == self.index {
                    ui.painter().hline(r.rect.x_range(), r.rect.bottom(), egui::Stroke::new(2., ui.visuals().hyperlink_color));
                }
            }
            add = ui.add(Button::new("＋ 添加自定义接口").wrap_mode(egui::TextWrapMode::Extend)).on_hover_text("新建 OpenAI 兼容账户").clicked();
        });
        if let Some((from,to))=moved {self.move_tab(from,to);self.persist();}
        if let Some(i)=self.delete_tab {
            let mut remove=false;
            let modal=egui::Modal::new(ui.make_persistent_id("delete-api-tab")).show(ui.ctx(),|ui|{
                ui.heading("删除账户");
                ui.label(format!("删除「{}」的本地配置？",self.seats[i].title(i)));
                ui.weak("不会注销服务商账户，系统钥匙串中的密钥保留。");
                ui.horizontal(|ui|{
                    if ui.button("取消").clicked(){ui.close();}
                    remove=ui.button("确认删除").clicked();
                });
            });
            if modal.should_close()||remove {self.delete_tab=None;}
            if remove {self.remove_tab(i);self.persist();}
        }
        if add {
            self.add_account();
        } else if let Some(i) = pick {
            self.switch_account(i);
        }
        ui.separator();
        ui.add_space(5.);
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        ui.spacing_mut().interact_size.y = 26.;
        let bottom=ui.clip_rect().bottom().min(ui.ctx().content_rect().bottom());
        if ui.available_width() >= 760. {
            let x = ui.available_rect_before_wrap().center().x;
            let top = ui.cursor().top();
            ui.spacing_mut().item_spacing.x = 32.;
            ui.columns(2, |cols| {
                for col in cols.iter_mut() {
                    col.spacing_mut().item_spacing.x = 7.;
                }
                self.credentials(&mut cols[0], &textures);
                self.model_settings(&mut cols[1],bottom);
            });
            ui.painter().vline(x, top..=ui.cursor().top(), ui.visuals().widgets.noninteractive.bg_stroke);
        } else {
            self.credentials(ui, &textures);
            ui.separator();
            self.model_settings(ui,bottom);
        }
    }
    fn credentials(&mut self, ui: &mut Ui, textures: &[TextureHandle]) {
        let i = self.index;
        let avatar = self.avatar_index(i);
        let tex = &textures[avatar];
        let s = &mut self.seats[i];
        ui.horizontal_wrapped(|ui| {
            {
                let t = tex;
                let button = ui.add(egui::Button::image(egui::Image::new((t.id(), vec2(42., 42.))).corner_radius(21.)).frame(false)).on_hover_text("选择头像");
                egui::Popup::menu(&button).show(|ui| {
                    egui::Grid::new("account-avatar-grid").show(ui, |ui| {
                        for (j, icon) in textures.iter().enumerate() {
                            if ui.add(egui::Button::image(egui::Image::new((icon.id(), vec2(36., 36.))).corner_radius(18.)).selected(avatar == j)).clicked() {
                                s.avatar = Some(j);
                                ui.close();
                            }
                            if j % 4 == 3 {
                                ui.end_row();
                            }
                        }
                    });
                });
            }
            ui.add(egui::TextEdit::singleline(&mut s.name).hint_text(crate::i18n::station("账户名称")).desired_width(140.));
            ui.weak(if !s.valid() || s.model.is_empty() {
                "待配置"
            } else if self.session_keys.contains_key(&s.account(i)) || self.key_status.as_ref().is_some_and(|(id, n)| *id == s.account(i) && *n > 0) {
                "已配置"
            } else {
                "未配置密钥"
            });
        });
        ui.horizontal_wrapped(|ui| {
            if !s.plan() && (i == 3 || i >= 8 || (!s.base.is_empty() && s.base != Seat::preset(i).base)) {
                ui.weak("自定义接口 · 请使用对应服务商的密钥");
                return;
            }
            let links = match i {
                0 => (
                    "OpenAI",
                    "https://platform.openai.com/",
                    "https://platform.openai.com/api-keys",
                    "https://platform.openai.com/usage",
                    "https://platform.openai.com/settings/organization/billing/overview",
                    "https://platform.openai.com/docs/models",
                    "https://openai.com/api/pricing/",
                ),
                1 => (
                    crate::i18n::station("火山方舟"),
                    "https://www.volcengine.com/product/ark",
                    "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey",
                    "https://console.volcengine.com/ark/",
                    "https://console.volcengine.com/finance/",
                    "https://www.volcengine.com/docs/82379",
                    "https://www.volcengine.com/pricing",
                ),
                2 => (
                    crate::i18n::station("阿里云百炼"),
                    "https://bailian.console.aliyun.com/",
                    "https://bailian.console.aliyun.com/?tab=model#/api-key",
                    "https://bailian.console.aliyun.com/",
                    "https://usercenter2.aliyun.com/",
                    "https://help.aliyun.com/zh/model-studio/",
                    "https://help.aliyun.com/zh/model-studio/model-pricing",
                ),
                4 => (
                    "xAI",
                    "https://x.ai/",
                    "https://console.x.ai/",
                    "https://console.x.ai/",
                    "https://console.x.ai/",
                    "https://docs.x.ai/",
                    "https://x.ai/api",
                ),
                5..=7 if !s.plan() => {
                    let (name, url) = match i {
                        5 => ("Google AI Studio", "https://aistudio.google.com/"),
                        6 => ("Black Forest Labs", "https://docs.bfl.ai/"),
                        _ => ("腾讯混元", "https://cloud.tencent.com/product/hunyuan"),
                    };
                    ui.hyperlink_to(name, url);
                    ui.hyperlink_to("模型文档",match i {5=>"https://ai.google.dev/gemini-api/docs/image-generation",6=>"https://docs.bfl.ai/flux_2/flux2_image_editing",_=>"https://cloud.tencent.com/document/product/1823/135745"});
                    return;
                }
                _ => ("", "", "", "", "", "", ""),
            };
            if s.plan() {
                let (label, url) = if s.base == ARK_PLAN {
                    (crate::i18n::station("火山方舟 Agent Plan"), "https://docs.volcengine.com/docs/ark/agent-plan-personal-visual-models?lang=zh")
                } else {
                    (crate::i18n::station("百炼 Token Plan"), "https://help.aliyun.com/zh/model-studio/token-plan-image-generation")
                };
                ui.hyperlink_to(label, url);
                ui.weak(crate::i18n::station("请用套餐专属密钥，仅限套餐允许的交互使用"));
            } else if i != 3 && s.base == Seat::preset(i).base {
                ui.hyperlink_to(links.0, links.1);
                for (title, url) in [("申请密钥", links.2), ("用量", links.3), ("余额与账单", links.4), ("模型文档", links.5), ("价格", links.6)]
                {
                    ui.hyperlink_to(crate::i18n::station(title), url);
                }
            }
        });
        ui.separator();
        let old = s.account(i);
        ui.strong(crate::i18n::station("接口地址"));
        if ui.add(egui::TextEdit::singleline(&mut s.base).desired_width(f32::INFINITY).hint_text("https://…/v1")).changed() {
            s.normalize_image_endpoint();
        }
        if old != s.account(i) {
            self.revealed = None;
            self.models_rx = None; self.model_feedback.clear();
            self.studio_models[i].clear();
            self.studio_providers.remove(&i);
            s.alternatives.clear();
            self.key_status = None;
            self.configured.clear();
            self.key.clear();
            self.confirm = false;
            self.message.clear();
        }
        if s.plan() {
            ui.small(if s.base == ARK_PLAN {
                crate::i18n::station("连接测试仅验证套餐接口与密钥，不生成图片。")
            } else {
                crate::i18n::station("套餐不查询模型列表，首次生图时验证密钥与额度。")
            });
        } else if let Some(label)=match s.base.trim_end_matches('/') {
            GEMINI=>Some("Google Gemini 官方直连"),BFL=>Some("Black Forest Labs 官方直连 · 首次生成时验证权限"),HY=>Some("腾讯云 TokenHub 官方直连 · 首次生成时验证权限"),GROK|XAI=>Some("Grok 官方直连"),_=>None
        } {ui.small(label);
        } else if s.image {
            ui.horizontal_wrapped(|ui| {
                for (idx, text) in
                    [crate::i18n::station("OpenAI 兼容"), crate::i18n::station("火山方舟"), crate::i18n::station("千问原生")].into_iter().enumerate()
                {
                    ui.selectable_value(&mut s.protocol, idx as u8, text);
                }
            });
        } else {
            ui.small(crate::i18n::station("使用兼容 OpenAI 的对话接口"));
        }
        let account = s.account(i);
        let session = self.session_keys.get(&account);
        if session.is_none()
            && self.key_status.as_ref().is_none_or(|(id, _)| id != &account)
            && s.valid()
            && !ui.input(|input| input.events.iter().any(|e| matches!(e, egui::Event::Text(_))))
        {
            let count = stored_key(&account).map_or(0, |key| key.chars().count());
            self.key_status = Some((account.clone(), count));
        }
        let saved_len =
            session.map_or_else(|| self.key_status.as_ref().filter(|(id, _)| id == &account).map_or(0, |(_, count)| *count), |key| key.chars().count());
        let state = if session.is_some() {
            crate::i18n::station("仅本次会话")
        } else if saved_len > 0 {
            crate::i18n::station("已存入系统钥匙串")
        } else {
            ""
        };
        ui.label(format!("{}   {}", crate::i18n::station("API 密钥"), if state.is_empty() { crate::i18n::station("未配置或无法读取") } else { state }));
        let field = ui.scope_id().with(("api-secret", &account));
        #[cfg(target_os = "macos")]
        if let Some(data) = field_paste(ui, field) {
            self.models_rx = None; self.model_feedback.clear();
            paste_secret(&mut self.key, &mut self.message, data);
        }
        #[cfg(not(target_os = "macos"))]
        if ui.memory(|m| m.has_focus(field))
            && ui.input(|i| !i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::V))
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        let hint = if saved_len == 0 { crate::i18n::station("输入 API 密钥").to_owned() } else { "*".repeat(saved_len) };
        let mut mask = |ui: &Ui, text: &dyn egui::TextBuffer, _: f32| {
            ui.painter().layout_no_wrap("*".repeat(text.as_str().chars().count()), egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color())
        };
        if self.confirm && self.key.is_empty() && saved_len > 0 {
            if self.revealed.is_none() {
                self.revealed = session.cloned().or_else(|| stored_key(&account));
            }
            let mut value = self.revealed.as_deref().unwrap_or("");
            ui.add(egui::TextEdit::singleline(&mut value).id(field.with("saved")).desired_width(f32::INFINITY)).accessible_name("已保存的 API 密钥");
        } else {
            self.revealed = None;
            let mut editor = egui::TextEdit::singleline(&mut self.key).id(field).password(!self.confirm).desired_width(f32::INFINITY).hint_text(hint);
            if !self.confirm {
                editor = editor.layouter(&mut mask);
            }
            let response = ui.add(editor).accessible_name("API 密钥");
            if response.changed() { self.models_rx = None; self.model_feedback.clear(); }
            if saved_len > 0 && self.key.is_empty() {
                response.on_hover_text("留空沿用已保存的密钥");
            }
        }
        ui.horizontal_wrapped(|ui| {
            #[cfg(windows)]
            ui.label(crate::i18n::station("密钥仅在本次会话中使用"));
            #[cfg(target_os = "macos")]
            crate::export_dialog::studio::station_check(ui, &mut self.remember, crate::i18n::station("记住新密钥 · 系统钥匙串"));
            if crate::export_dialog::studio::station_check(ui, &mut self.confirm, crate::i18n::station("显示")).changed() {
                self.revealed = None;
            }
            if self.confirm {
                let value = self.revealed.as_deref().unwrap_or(&self.key);
                if ui.add_enabled(!value.is_empty(), Button::new("复制")).clicked() {
                    ui.ctx().copy_text(value.to_owned());
                }
            }
            if ui.button(crate::i18n::station("粘贴")).clicked() {
                self.models_rx = None; self.model_feedback.clear();
            paste_secret(&mut self.key, &mut self.message, None);
                ui.memory_mut(|m| m.request_focus(field));
                ui.ctx().request_repaint();
            }
            ui.menu_button(crate::i18n::station("清除密钥"), |ui| {
                if ui.button(crate::i18n::station("忘记此地址的密钥")).clicked() {
                    let id = s.account(i);
                    self.session_keys.remove(&id);
                    self.confirm = false;
                    self.revealed = None;
                    self.key.clear();
                    self.configured.clear();
                    self.key_status = None;
                    self.models_rx = None; self.model_feedback.clear();
                    self.message = forget(&id).err().unwrap_or_else(|| crate::i18n::station("此地址的密钥已移除").into());
                    ui.close();
                }
            });
        });
        let enabled = self.models_rx.is_none() && s.valid() && !matches!(s.base.trim_end_matches('/'), QWEN_PLAN|BFL|HY);
        let test = ui.horizontal(|ui| {
            ui.add_enabled(enabled, Button::new(crate::i18n::station("连通性测试")))
                .on_hover_text("检查接口，不发起付费生图")
                .clicked()
        }).inner;
        if self.testing && !self.model_feedback.is_empty() {
            ui.weak(crate::i18n::station(&self.model_feedback));
        }
        if test {
            self.query_models(true);
        }
    }
    fn query_models(&mut self, test: bool) {
        let i = self.index;
        let s = &self.seats[i];
        self.testing = test;
        self.model_feedback = "正在连接…".into();
        let endpoint = s.base.clone();
        let account = s.account(i);
        let session = if self.key.trim().is_empty() { self.session_keys.get(&account).cloned() } else { Some(self.key.trim().to_owned()) };
        let seat = s.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.models_rx = Some((i, account, rx));
        std::thread::spawn(move || {
            let _ = tx.send(jobs::key_for(&seat, i, session).and_then(|k| network::models(&endpoint, &k)));
        });
    }
    fn model_settings(&mut self, ui: &mut Ui,bottom:f32) {
        let i = self.index;
        let s = &mut self.seats[i];
        let mut read = false;
        ui.horizontal_wrapped(|ui| {
            ui.heading("接口与模型");
            read = ui.add_enabled(!s.plan() && s.valid() && !matches!(s.base.trim_end_matches('/'),BFL|HY) && self.models_rx.is_none(), Button::new(crate::i18n::station("读取模型列表"))).clicked();
            if self.models_rx.is_some() {
                ui.spinner();
            }
        });
        if !self.testing && !self.model_feedback.is_empty() {
            ui.weak(crate::i18n::station(&self.model_feedback));
        }
        let mut change = None;
        let button_width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
        ui.horizontal_wrapped(|ui| {
            for j in [0, 1, 2, 4, 5, 6, 7] {
                if i != j && i != 3 && i < 8 {
                    continue;
                }
                let preset = Seat::preset(j);
                let name = if i==j && i>=4 {format!("{} 官方直连",preset.title(j))} else if i == j { "按量付费 API".to_owned() } else { preset.title(j) };
                if ui.add(Button::new(name).selected(s.base == preset.base).min_size(vec2(if i == j { button_width } else { 0. }, 32.))).clicked() {
                    change = Some((preset.base, preset.model, preset.protocol));
                }
                let (label, url, model) = match j {
                    1 => ("Agent Plan 套餐", ARK_PLAN, SEED_PLAN_MODELS[0]),
                    2 => ("Token Plan 套餐", QWEN_PLAN, QWEN_PLAN_MODEL),
                    _ => continue,
                };
                if ui.add(Button::new(label).selected(s.base == url).min_size(vec2(if i == j { button_width } else { 0. }, 32.))).clicked() {
                    change = Some((url.into(), model.into(), preset.protocol));
                }
            }
        });
        if let Some((url, model, protocol)) = change
            && s.base != url
        {
            s.base = url;
            s.model = model;
            s.protocol = protocol;
            s.alternatives.clear();
            s.normalize_image_endpoint();
            self.studio_models[i].clear();
            self.studio_providers.remove(&i);
            self.switch_account(i);
            ui.ctx().request_repaint();
        }
        let s = &mut self.seats[i];
        let mut ids = Vec::new();
        if s.base == ARK_PLAN {
            ids.extend(SEED_PLAN_MODELS.map(String::from));
        } else if s.base == QWEN_PLAN {
            ids.extend([QWEN_PLAN_MODEL, "qwen-image-2.0-pro", "qwen-image-2.0"].map(String::from));
        } else if let Some(preset) = [0, 1, 2, 4].into_iter().map(Seat::preset).find(|p| p.base == s.base) {
            ids.push(preset.model);
            ids.extend(preset.alternatives);
            if s.protocol == 2 {
                ids.push(QWEN_PLAN_MODEL.into());
            }
        }
        ids.extend(s.alternatives.iter().cloned());
        ids.push(s.model.clone());
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| !id.is_empty() && seen.insert(id.clone()));
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("可用模型  {}", ids.len()));
            if !ids.is_empty() {
                ui.weak("点击设为默认");
            }
        });
        egui::ScrollArea::vertical().id_salt(("model-list", i)).max_height((bottom-ui.cursor().top()-if matches!(s.protocol,1|2){166.}else{132.}).max(112.)).show(ui, |ui| {
            if ids.is_empty() {
                ui.weak("填写接口后读取列表，或直接输入模型 ID");
            }
            for id in ids {
                let selected = s.model == id;
                let label = if selected { format!("✓  {id}   ·   默认模型") } else { id.clone() };
                if ui.add_sized([ui.available_width(), 36.], Button::new(label).selected(selected).truncate()).on_hover_text(&id).clicked() {
                    s.model = id;
                }
            }
        });
        ui.separator();
        let account = s.account(i);
        let model_field = ui.scope_id().with(("model-id", &account));
        #[cfg(target_os = "macos")]
        if let Some(data) = field_paste(ui, model_field) {
            paste_model(&mut s.model, &mut self.message, data);
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(crate::i18n::station("默认模型 ID"));
            if ui.button(crate::i18n::station("粘贴模型 ID")).clicked() {
                paste_model(&mut s.model, &mut self.message, None);
            }
        });
        ui.add(egui::TextEdit::singleline(&mut s.model).id(model_field).desired_width(f32::INFINITY).hint_text(crate::i18n::station("模型名称或接入点 ID")));
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::i18n::station("添加到备选")).clicked() && !s.model.is_empty() && !s.alternatives.contains(&s.model) {
                s.alternatives.push(s.model.clone());
            }
            if s.image && !s.plan() {
                let price = ui.label(crate::i18n::station("参考单价 ¥ / 张"));
                ui.add(egui::DragValue::new(&mut s.price).range(0.0..=10000.0).speed(0.01).max_decimals(4)).labelled_by(price.id);
            }
        });
        if matches!(s.protocol, 1 | 2) {
            crate::export_dialog::studio::station_check(ui, &mut s.watermark, crate::i18n::station("添加水印"));
        }
        if read {
            self.query_models(false);
        }
    }
    pub(super) fn account_actions(&mut self, ui: &mut Ui) {
        let i = self.index;
        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(chrome::primary(crate::i18n::station("保存配置"), crate::theme::Tokens::get(ui.ctx()).dark)).clicked() {
                self.message.clear();
                if let Err(e) = self.store() {
                    self.message = e;
                } else if self.message.is_empty() {
                    self.message = crate::i18n::station("配置已保存").into();
                }
            }
            ui.menu_button(crate::i18n::station("恢复预设"), |ui| {
                if ui.button(crate::i18n::station("重置此账户的地址与模型")).clicked() {
                    self.seats[i] = Seat{tab_position:self.seats[i].tab_position,..Seat::preset(i)};
                    self.studio_models[i].clear();
                    self.studio_providers.remove(&i);
                    self.switch_account(i);
                    self.persist();
                    ui.close();
                }
            });
            if !self.message.is_empty() {
                ui.add(egui::Label::new(&self.message).truncate()).on_hover_text(&self.message);
            }
        });
    }
}
#[cfg(windows)]
fn forget(_: &str) -> Result<(), String> {
    Ok(())
}
#[cfg(target_os = "macos")]
fn forget(account: &str) -> Result<(), String> {
    match delete_generic_password(SERVICE, account) {
        Ok(()) => Ok(()),
        Err(e) if e.code() == -25300 => Ok(()),
        Err(_) => Err(crate::i18n::station("无法移除钥匙串中的密钥").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn demo() -> Desk {
        let mut desk = Desk::default();
        desk.loaded = true;
        desk.seats = (0..8).map(Seat::preset).collect();
        desk.order = (0..8).collect();
        desk.studio_models = vec![Vec::new(); 8];
        desk.switch_account(1);
        desk.session_keys.insert(desk.seats[1].account(1), "demo-key".into());
        desk
    }

    #[test]
    fn account_ui_order_does_not_rekey(){
        let mut d=demo();
        let id=d.seats[1].account(1);
        d.move_tab(1,5);
        d.remove_tab(2);
        assert_eq!(d.tabs(),[0,3,4,5,1,6,7]);
        assert_eq!(d.index,1);
        assert_eq!(d.seats[1].account(1),id);
        assert!(d.session_keys.contains_key(&id));
        d.seats=serde_json::from_value(json!(d.seats)).unwrap();
        assert_eq!(d.tabs(),[0,3,4,5,1,6,7]);
        d.remove_tab(1);
        assert_eq!(d.index,6);
        assert!(!d.seats[1].dealer_image());
    }

    #[test]
    fn account_ui_new_account_isolated() {
        let mut d = demo();
        d.confirm = true;
        d.key = "draft".into();
        d.revealed = Some("demo-key".into());
        d.add_account();
        assert_eq!(d.index, 8);
        assert_eq!(d.order[8], 8);
        assert!(d.studio_models[8].is_empty());
        assert!(d.key.is_empty() && d.revealed.is_none() && !d.confirm);
        d.seats[8].base = d.seats[1].base.clone();
        assert!(!d.session_keys.contains_key(&d.seats[8].account(8)));
        let seats: Vec<Seat> = serde_json::from_value(json!(d.seats)).unwrap();
        assert_eq!(seats[8].account(8), d.seats[8].account(8));
        assert!(seats.iter().all(|s| !s.base.contains("openrouter")));
    }

    #[test]
    fn account_ui_themes() {
        for (name, theme, width) in [("dark", egui::Theme::Dark, 1064.), ("light", egui::Theme::Light, 1064.), ("small", egui::Theme::Dark, 460.)] {
            let mut h = egui_kittest::Harness::builder()
                .allow_missing_glyphs()
                .with_size(vec2(width, 620.))
                .with_theme(theme)
                .with_context_setup(crate::theme::install_fonts)
                .build_ui_state(
                    |ui, d: &mut Desk| {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(550.).show(ui, |ui| {
                            d.accounts(ui);
                        });
                        d.account_actions(ui);
                    },
                    demo(),
                );
            h.run_steps(3);
            if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
                h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
            }
            assert!(h.state().revealed.is_none());
            h.state_mut().confirm = true;
            h.run_steps(2);
            assert_eq!(h.state().revealed.as_deref(), Some("demo-key"));
            if width > 760. {
                use egui_kittest::kittest::Queryable;
                h.get_by_label("复制").click();
                let copied = (0..5).any(|_| {
                    h.step();
                    h.output().platform_output.commands.iter().any(|c| matches!(c,egui::OutputCommand::CopyText(v) if v=="demo-key"))
                });
                assert!(copied);
            }
            h.state_mut().switch_account(3);
            h.run_steps(2);
            assert!(h.state().revealed.is_none());
        }
    }
}
