//! Provider accounts and credentials. A change of endpoint never reuses the
//! key from the previous host, even when the account label is unchanged.
use super::*;
mod setup;
use setup::{SETUP, setup_provider};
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
    if id.is_empty() || id.len() > 256 || id.chars().any(char::is_whitespace) || suspect_key(id) {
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
        self.key_pending=false; self.model_query.clear(); self.edit_model=None;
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
        if self.key_pending && !self.key.is_empty(){return Err("请确认将新密钥用于当前地址".into())}
        if suspect_key(&s.model)||(!self.key.is_empty() && s.model.trim()==self.key.trim()){return Err("模型 ID 疑似密钥，请更正".into())}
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
        self.avatar_crop = None;
        self.avatar_to_delete = None;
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

    const ACCOUNT_ICONS: [&'static [u8]; 30] = [
        include_bytes!("openai.webp"),
        include_bytes!("seed.webp"),
        include_bytes!("qwen.webp"),
        include_bytes!("relay.webp"),
        include_bytes!("grok.webp"),
        include_bytes!("gemini.webp"),
        include_bytes!("flux.webp"),
        include_bytes!("hunyuan.webp"),
        include_bytes!("deepseek.webp"),
        include_bytes!("claude.webp"),
        include_bytes!("kimi.webp"),
        include_bytes!("glm.webp"),
        include_bytes!("baidu.webp"),
        include_bytes!("mimo.webp"),
        include_bytes!("minimax.webp"),
        include_bytes!("appicon-baidu.png"),
        include_bytes!("appicon-claude.png"),
        include_bytes!("appicon-deepseek.png"),
        include_bytes!("icon-flux.png"),
        include_bytes!("appicon-gemini.png"),
        include_bytes!("appicon-glm.png"),
        include_bytes!("appicon-grok.png"),
        include_bytes!("appicon-hunyuan.png"),
        include_bytes!("appicon-kimi.png"),
        include_bytes!("icon-mimo.png"),
        include_bytes!("appicon-minimax.png"),
        include_bytes!("appicon-openai.png"),
        include_bytes!("appicon-qwen.png"),
        include_bytes!("../icons/ai-studio.png"),
        include_bytes!("appicon-seed.png"),
    ];

    pub(super) fn avatar_index(&self, i: usize) -> usize {
        Self::seat_avatar(&self.seats[i],i)
    }
    pub(super) fn seat_avatar(seat:&Seat,i:usize)->usize {
        let count = Self::ACCOUNT_ICONS.len();
        seat.avatar.map(|v| if matches!(v,30|31){29}else{v}).filter(|&v| v < count || (10000..=2_000_000_000).contains(&v)).unwrap_or_else(|| {
            // Preserve saved avatar IDs. Resolve defaults from the endpoint, including plan accounts.
            let provider = setup_provider(&seat.base);
            let index = if provider == 3 && i < 8 { i } else { provider };
            [26, 29, 27, 3, 21, 19, 18, 22, 29, 27][index]
        })
    }

    pub(super) fn account_avatar(&mut self, ctx: &egui::Context, index: usize) -> TextureHandle {
        let index = if matches!(index,30|31) {29} else {index};
        let index = if index < Self::ACCOUNT_ICONS.len() || (10000..=2_000_000_000).contains(&index) { index } else { 3 };
        self.textures.entry(100 + index).or_insert_with(|| {
            let mut img = Self::ACCOUNT_ICONS.get(index).and_then(|bytes| image::load_from_memory(bytes).ok())
                .or_else(|| image::open(config().join("Avatars").join(format!("{index}.png"))).ok())
                .unwrap_or_else(|| image::load_from_memory(Self::ACCOUNT_ICONS[3]).unwrap_or_default())
                .resize_to_fill(100, 100, image::imageops::FilterType::Lanczos3).to_rgba8();
            if matches!(index,18|24) {
                let tint = if index == 18 { [25,25,25] } else { [255,105,0] };
                for p in img.pixels_mut() {
                    for k in 0..3 { p[k] = (255 - (255-tint[k]) * i32::from(p[3]) / 255) as u8; }
                    p[3] = 255;
                }
            }
            pixels::texture(ctx, "account-avatar", &img)
        }).clone()
    }

    pub(super) fn accounts(&mut self, ui: &mut Ui, open: Option<&crate::services::OpenUrlFn>) {
        self.load();
        let library = self.avatar_library.get_or_insert_with(|| uploaded_ids(&config().join("Avatars"))).clone();
        let textures: Vec<_> = (0..Self::ACCOUNT_ICONS.len()).filter(|&id| id != 28).chain(library)
            .map(|j| (j, self.account_avatar(ui.ctx(), j))).collect();
        let mut pick = None;
        let mut add = false;
        let ids=self.tabs();
        let mut moved=None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = vec2(7., 5.);
            for (pos,&i) in ids.iter().enumerate() {
                let icon=self.account_avatar(ui.ctx(),self.avatar_index(i));
                let seat=&self.seats[i];
                let image = egui::Image::new((icon.id(), vec2(25., 25.))).corner_radius(13.);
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
                self.credentials(&mut cols[0], &textures, open);
                self.model_settings(&mut cols[1],bottom);
            });
            ui.painter().vline(x, top..=ui.cursor().top(), ui.visuals().widgets.noninteractive.bg_stroke);
        } else {
            self.credentials(ui, &textures, open);
            ui.separator();
            self.model_settings(ui,bottom);
        }
        if let Some(mut crop) = self.avatar_crop.take() {
            let mut apply = false;
            let mut cancel = false;
            let dialog = egui::Modal::new(ui.make_persistent_id("avatar-crop")).show(ui.ctx(), |ui| {
                crop.show(ui);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::station("重置")).clicked() {
                        crop.zoom = 1.;
                        crop.center = egui::vec2(0.5,0.5);
                    }
                    cancel = ui.button(crate::i18n::station("取消")).clicked();
                    apply = ui.button(crate::i18n::station("确定")).clicked();
                });
                if let Some(e) = &crop.error { ui.colored_label(ui.visuals().error_fg_color,e); }
            });
            if apply {
                match crop.save(&config().join("Avatars")) {
                    Ok(id) => {
                        if let Some(seat) = self.seats.get_mut(crop.account) { seat.avatar = Some(id); }
                        self.avatar_library = None;
                        ui.ctx().request_repaint();
                    }
                    Err(e) => { crop.error = Some(e); self.avatar_crop = Some(crop); }
                }
            } else if !cancel && !dialog.should_close() {
                self.avatar_crop = Some(crop);
            }
        }
    }
    fn credentials(&mut self, ui: &mut Ui, textures: &[(usize,TextureHandle)], open: Option<&crate::services::OpenUrlFn>) {
        let i = self.index;
        let mut delete_avatar = None;
        let avatar = self.avatar_index(i);
        let tex = &self.account_avatar(ui.ctx(),avatar);
        let s = &mut self.seats[i];
        ui.horizontal_wrapped(|ui| {
            {
                let t = tex;
                let button = ui.add(egui::Button::image(egui::Image::new((t.id(), vec2(42., 42.))).corner_radius(21.)).frame(false)).accessible_name("选择头像").on_hover_text("选择头像");
                egui::Popup::menu(&button).show(|ui| {
                    egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height()-140.).clamp(90.,340.)).show(ui, |ui| {
                    egui::Grid::new("account-avatar-grid").show(ui, |ui| {
                        for (pos, &(j, ref icon)) in textures.iter().enumerate() {
                            let name = ["OpenAI","Seed","Qwen","Relay","Grok","Gemini","FLUX","Hunyuan","DeepSeek","Claude","Kimi","GLM","Baidu","MiMo","MiniMax","Baidu","Claude","DeepSeek","FLUX","Gemini","GLM","Grok","Hunyuan","Kimi","MiMo","MiniMax","OpenAI","Qwen","Relay","豆包 App"].get(j).copied().unwrap_or(crate::i18n::station("上传头像"));
                            ui.vertical(|ui| {
                                ui.set_width(44.);
                                let choice = ui.add(egui::Button::image(egui::Image::new((icon.id(), vec2(36., 36.))).corner_radius(if (15..30).contains(&j) {8.} else {18.})).selected(avatar == j)).on_hover_text(name);
                                if j >= 10000 && (choice.secondary_clicked() ||
                                    ui.small_button(if crate::i18n::current().code().starts_with("zh") { "删除" } else { "Delete" }).clicked()) {
                                    delete_avatar = Some(j);
                                    ui.close();
                                } else if choice.clicked() {
                                    s.avatar = Some(j);
                                    ui.close();
                                }
                            });
                            if pos % 6 == 5 {
                                ui.end_row();
                            }
                        }
                    });
                    });
                    ui.horizontal(|ui| {
                        if avatar >= 10000 && ui.button(if crate::i18n::current().code().starts_with("zh") { "删除当前头像" } else { "Delete current avatar" }).clicked() {
                            delete_avatar = Some(avatar);
                            ui.close();
                        }
                        if ui.button(crate::i18n::station("上传头像")).clicked() {
                            if let Some(path) = rfd::FileDialog::new().add_filter("Image", &["jpg","jpeg","png","webp"]).pick_file() {
                                match AvatarCrop::read(&path, i, ui.ctx()) {
                                    Ok(crop) => self.avatar_crop = Some(crop),
                                    Err(e) => self.message = e,
                                }
                            }
                            ui.close();
                        }
                        if ui.button(crate::i18n::station("恢复默认头像")).clicked() {
                            s.avatar = None;
                            ui.close();
                        }
                    });
                });
            }
            ui.add(egui::TextEdit::singleline(&mut s.name).vertical_align(egui::Align::Center).hint_text(crate::i18n::station("账户名称")).desired_width(140.));
            ui.weak(if !s.valid() || s.model.is_empty() {
                "待配置"
            } else if self.session_keys.contains_key(&s.account(i)) || self.key_status.as_ref().is_some_and(|(id, n)| *id == s.account(i) && *n > 0) {
                "已配置"
            } else {
                "未配置密钥"
            });
        });
        if i==3 || i>=8 {
        ui.small("接口预设");
        let mut change = None;
        let button_width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
        ui.horizontal_wrapped(|ui| {
            if ui.add(Button::new("HiAPI").selected(s.base.trim_end_matches('/')=="https://api.hiapi.sh/v1").min_size(vec2(0.,32.))).clicked(){change=Some(("https://api.hiapi.sh/v1".to_owned(),"grok-imagine-image-2.0/image-to-image".to_owned(),0));}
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
                    1 => (if crate::i18n::current().code().starts_with("zh") {"火山引擎 Agent Plan"} else {"Volcengine Agent Plan"}, ARK_PLAN, SEED_PLAN_MODELS[0]),
                    2 => (if crate::i18n::current().code().starts_with("zh") {"阿里云百炼 Token Plan"} else {"Alibaba Cloud Token Plan"}, QWEN_PLAN, QWEN_DEFAULT),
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
            self.models_rx=None; self.model_feedback.clear(); self.model_query.clear(); self.edit_model=None;
            self.revealed=None; self.key_status=None; self.configured.clear(); self.confirm=false;
            self.key_pending=!self.key.is_empty();
            ui.ctx().request_repaint();
        }
        }
        let provider = setup_provider(&s.base);
        let mut link = |ui: &mut Ui, name: &str, url: &str| {
            let response = ui.link(name).on_hover_text(url);
            response.context_menu(|ui| {
                if ui.button(if crate::i18n::current().code().starts_with("zh") {"复制链接"} else {"Copy link"}).clicked() {
                    ui.ctx().copy_text(url.to_owned());
                    ui.close();
                }
            });
            if response.clicked() {
                if let Some(open) = open {
                    if open(url).is_err() {
                        self.message = format!("{} {url}", if crate::i18n::current().code().starts_with("zh") {"无法打开浏览器，请右键复制链接"} else {"Could not open browser. Right-click to copy link"});
                    }
                } else {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
        };
        ui.horizontal_wrapped(|ui| {
            if provider == 3 {
                ui.weak("自定义接口 · 请使用对应服务商的密钥");
                return;
            }
            let links = match provider {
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
                    "https://ark.volcengine.com/region:cn-beijing/apiKey",
                    "https://console.volcengine.com/ark/",
                    "https://console.volcengine.com/finance/",
                    "https://docs.volcengine.com/docs/ark/seedream-5-5?lang=zh",
                    "https://docs.volcengine.com/docs/ark/model-pricing?lang=zh",
                ),
                2 => (
                    crate::i18n::station("阿里云百炼"),
                    "https://bailian.console.aliyun.com/",
                    "https://bailian.console.aliyun.com/cn-beijing/model/settings/api-key",
                    "https://bailian.console.aliyun.com/",
                    "https://usercenter2.aliyun.com/",
                    "https://help.aliyun.com/zh/model-studio/",
                    "https://help.aliyun.com/zh/model-studio/model-pricing",
                ),
                4 => (
                    "xAI",
                    "https://x.ai/",
                    "https://console.x.ai/team/default/api-keys",
                    "https://console.x.ai/",
                    "https://console.x.ai/",
                    "https://docs.x.ai/",
                    "https://x.ai/api",
                ),
                5..=7 if !s.plan() => {
                    let (name, url) = match provider {
                        5 => ("Google AI Studio", "https://aistudio.google.com/"),
                        6 => ("Black Forest Labs", "https://docs.bfl.ai/"),
                        _ => ("腾讯混元", "https://cloud.tencent.com/product/hunyuan"),
                    };
                    link(ui, name, url);
                    link(ui, crate::i18n::station("申请密钥"), match provider {
                        5 => "https://aistudio.google.com/api-keys",
                        6 => "https://dashboard.bfl.ai/",
                        _ => "https://console.cloud.tencent.com/tokenhub/apikey?regionId=1",
                    });
                    link(ui, crate::i18n::station("模型文档"),match provider {5=>"https://ai.google.dev/gemini-api/docs/image-generation",6=>"https://docs.bfl.ai/flux_2/flux2_image_editing",_=>"https://cloud.tencent.com/document/product/1823/135745"});
                    return;
                }
                _ => ("", "", "", "", "", "", ""),
            };
            if provider >= 8 {
                let (label, url) = if provider == 8 {
                    (crate::i18n::station("火山方舟 Agent Plan"), "https://docs.volcengine.com/docs/ark/agent-plan-personal-visual-models?lang=zh")
                } else {
                    (crate::i18n::station("百炼 Token Plan"), "https://help.aliyun.com/zh/model-studio/token-plan-image-generation")
                };
                link(ui, label, url);
                link(ui, crate::i18n::station("申请密钥"), if provider == 8 {"https://ark.volcengine.com/region:cn-beijing/subscription/agent-plan"} else {"https://bailian.console.aliyun.com/cn-beijing/subscription/token-plan/personal"});
                if provider == 9 {
                    link(ui, if crate::i18n::current().code().starts_with("zh") {"团队成员管理"} else {"Team members"}, "https://bailian.console.aliyun.com/cn-beijing/subscription/uac-admin/organization/members/list");
                }
                ui.weak(crate::i18n::station("请用套餐专属密钥，仅限套餐允许的交互使用"));
            } else {
                link(ui, links.0, links.1);
                for (title, url) in [("申请密钥", links.2), ("用量", links.3), ("余额与账单", links.4), ("模型文档", links.5), ("价格", links.6)]
                {
                    link(ui, crate::i18n::station(title), url);
                }
            }
        });
        ui.separator();
        let old = s.account(i);
        ui.strong(crate::i18n::station("接口地址"));
        if ui.add(egui::TextEdit::singleline(&mut s.base).vertical_align(egui::Align::Center).desired_width(f32::INFINITY).hint_text("https://…/v1")).changed() {
            s.normalize_image_endpoint();
        }
        if old != s.account(i) {
            self.revealed = None;
            self.models_rx = None; self.model_feedback.clear();
            self.studio_models[i].clear();
            self.studio_providers.remove(&i);
            s.alternatives.clear();
            s.normalize_image_endpoint();
            self.key_status = None;
            self.configured.clear();
            self.key_pending=!self.key.is_empty();
            self.edit_model=None; self.model_query.clear();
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
                    ["智能兼容","火山方舟","千问原生","异步任务","Chat 生图","Gemini 原生","OpenAI 兼容"].into_iter().enumerate()
                {
                    if i==3||i>=8 {ui.selectable_value(&mut s.protocol, idx as u8, text);}
                    else if idx==0 {ui.weak("按厂商协议连接");}
                }
            });
        } else {
            ui.small(crate::i18n::station("使用兼容 OpenAI 的对话接口"));
        }
        let account = s.account(i);
        if i==3||i>=8 {
            ui.small("使用自定义接口时，建议尽量使用 1:1 的正方形选区。");
        }
        if s.tasks_api(){ui.small("异步任务 · 底图和参考图将上传至服务商临时公开链接，HiAPI 保留 24 小时。");}
        if self.key.is_empty(){self.key_pending=false}
        if self.key_pending {
            ui.label(format!("地址已变化，待确认：{}",s.base));
            if ui.button("确认将刚输入的密钥用于此地址").clicked(){self.key_pending=false;}
        }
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
        if saved_len == 0 && self.key.trim().is_empty() {
            let zh = crate::i18n::current().code().starts_with("zh");
            egui::CollapsingHeader::new(if zh {"如何申请和填写 API 密钥？"} else {"How to get and enter an API key"})
                .id_salt(("key-help", provider)).default_open(true).show(ui, |ui| {
                    let (cn,en) = SETUP[provider];
                    ui.spacing_mut().item_spacing.y = 4.;
                    for step in (if zh { cn } else { en }).lines() { ui.label(step); }
                    ui.label(if zh {"③ 将密钥粘贴到下方，核对模型 ID，点「保存配置」。"} else {"③ Paste the key below, check the model ID and save settings."});
                });
        }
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
        let hint = if saved_len == 0 { crate::i18n::station("输入 API 密钥").to_owned() } else { "•".repeat(saved_len) };
        let mut mask = |ui: &Ui, text: &dyn egui::TextBuffer, _: f32| {
            ui.painter().layout_no_wrap("•".repeat(text.as_str().chars().count()), egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color())
        };
        if self.confirm && self.key.is_empty() && saved_len > 0 {
            if self.revealed.is_none() {
                self.revealed = session.cloned().or_else(|| stored_key(&account));
            }
            let mut value = self.revealed.as_deref().unwrap_or("");
            ui.add(egui::TextEdit::singleline(&mut value).vertical_align(egui::Align::Center).id(field.with("saved")).desired_width(f32::INFINITY)).accessible_name("已保存的 API 密钥");
        } else {
            self.revealed = None;
            let mut editor = egui::TextEdit::singleline(&mut self.key).vertical_align(egui::Align::Center).id(field).password(!self.confirm).desired_width(f32::INFINITY).hint_text(hint);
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
        let enabled = self.models_rx.is_none() && s.valid() && !matches!(s.base.trim_end_matches('/'), QWEN_PLAN|BFL);
        let test = ui.horizontal(|ui| {
            ui.add_enabled(enabled, Button::new(crate::i18n::station("连通性测试")))
                .on_hover_text("检查接口，不发起付费生图")
                .clicked()
        }).inner;
        if self.testing && !self.model_feedback.is_empty() {
            ui.weak(crate::i18n::station(&self.model_feedback));
        }
        if let Some(id) = delete_avatar {
            self.avatar_to_delete = Some(id);
            ui.ctx().request_repaint();
        } else if let Some(id) = self.avatar_to_delete {
            let zh = crate::i18n::current().code().starts_with("zh");
            let icon = self.account_avatar(ui.ctx(), id);
            let mut remove = false;
            let mut cancel = false;
            let dialog = egui::Modal::new(ui.make_persistent_id("delete-upload")).show(ui.ctx(), |ui| {
                ui.set_max_width(300.);
                ui.horizontal(|ui| {
                    ui.image((icon.id(), vec2(48., 48.)));
                    ui.label(if zh { "删除这个头像？使用它的账户将恢复默认头像，原图会保留。" } else { "Delete this avatar? Accounts using it will revert to their defaults. The original file is kept." });
                });
                ui.horizontal(|ui| {
                    cancel = ui.button(crate::i18n::station("取消")).clicked();
                    remove = ui.button(if zh { "删除头像" } else { "Delete avatar" }).clicked();
                });
            });
            if remove || cancel || dialog.should_close() { self.avatar_to_delete = None; }
            if remove {
                match self.delete_upload(&config().join("Avatars"), id) {
                    Ok(()) => self.persist(),
                    Err(error) => self.message = error.to_string(),
                }
                ui.ctx().request_repaint();
            }
        }
        if test {
            self.query_models(true);
        }
    }
    fn delete_upload(&mut self, dir: &Path, id: usize) -> std::io::Result<()> {
        if !(10000..=2_000_000_000).contains(&id) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        std::fs::remove_file(dir.join(format!("{id}.png")))?;
        for seat in &mut self.seats {
            if seat.avatar == Some(id) { seat.avatar = None; }
        }
        self.textures.remove(&(100 + id));
        self.avatar_library = None;
        Ok(())
    }

    fn query_models(&mut self, test: bool) {
        let i = self.index;
        let s = &self.seats[i];
        if self.key_pending && !self.key.is_empty(){self.message="请先确认新密钥的目标地址".into();return}
        self.testing = test;
        self.model_feedback = "正在连接…".into();
        let endpoint = s.base.clone();
        let account = s.account(i);
        let session = if self.key.trim().is_empty() { self.session_keys.get(&account).cloned() } else { Some(self.key.trim().to_owned()) };
        let seat = s.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.models_rx = Some((i, account, rx));
        std::thread::spawn(move || {
            if endpoint.trim_end_matches('/') == BFL {
                let _ = tx.send(network::models(BFL, "", false));
                return;
            }
            let _ = tx.send(jobs::key_for(&seat, i, session).and_then(|k| network::models(&endpoint, &k, seat.protocol==5)));
        });
    }
    fn model_settings(&mut self, ui: &mut Ui,bottom:f32) {
        let i = self.index;
        let s = &mut self.seats[i];
        let mut read = false;
        ui.horizontal_wrapped(|ui| {
            ui.heading("接口与模型");
            read = ui.add_enabled(!s.plan() && s.valid() && self.models_rx.is_none(), Button::new(crate::i18n::station("读取模型列表"))).clicked();
            if self.models_rx.is_some() {
                ui.spinner();
            }
        });
        if !self.testing && !self.model_feedback.is_empty() {
            ui.weak(crate::i18n::station(&self.model_feedback));
        }
        let mut ids = s.model_choices(i);
        ui.add(egui::TextEdit::singleline(&mut self.model_query).vertical_align(egui::Align::Center).hint_text("搜索模型").desired_width(f32::INFINITY)).accessible_name("搜索模型");
        let filter=self.model_query.trim().to_lowercase();
        ids.retain(|id| id.to_lowercase().contains(&filter));
        let mut remove=None;
        let mut replace=None;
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
                let custom=s.alternatives.contains(&id)||selected;
                let hidden=suspect_key(&id);
                ui.horizontal(|ui|{
                    let action = 46.;
                    let w = (ui.available_width() - 2. * (action + ui.spacing().item_spacing.x)).max(50.);
                    if self.edit_model.as_ref().is_some_and(|(old,_)|old==&id){
                        if let Some((_,draft))=&mut self.edit_model{
                            ui.add(egui::TextEdit::singleline(draft).vertical_align(egui::Align::Center).desired_width(w)).accessible_name("修改模型 ID");
                            if ui.add_sized([action,32.], Button::new("确定")).clicked(){
                                if draft.trim().is_empty()||suspect_key(draft)||draft.trim()==self.key.trim()||draft.contains(char::is_whitespace){self.message="请输入有效模型 ID，不能使用密钥".into();}
                                else{replace=Some((id.clone(),draft.trim().to_owned()));}
                            }
                        }
                        if ui.add_sized([action,32.], Button::new("取消")).clicked(){self.edit_model=None;}
                        return;
                    }
                    let label=if hidden{"疑似密钥，建议删除".to_owned()}else if selected{format!("✓  {id}   ·   默认模型")}else{id.clone()};

                    let r=ui.add_sized([w,32.],Button::new(&label).selected(selected).truncate()).on_hover_text(label.clone());
                    if r.clicked()&&!hidden{s.model=id.clone();}
                    if custom{
                        if ui.add_sized([action,32.], Button::new("编辑")).clicked(){self.edit_model=Some((id.clone(),if hidden{String::new()}else{id.clone()}));}
                        if ui.add_sized([action,32.], Button::new("删除")).clicked(){remove=Some(id.clone());}
                    }
                });
            }
        });
        ui.separator();
        let account = s.account(i);
        if remove.is_some() || replace.is_some(){
            let (old,new)=replace.unwrap_or_else(||(remove.unwrap_or_default(),String::new()));
            s.alternatives.retain(|m|m!=&old);
            if !new.is_empty()&&!s.alternatives.contains(&new){s.alternatives.push(new.clone());}
            if s.model==old{s.model=new;}
            self.studio_models[i].retain(|m|m!=&old);
            self.models_rx=None; self.edit_model=None; self.model_query.clear();
            self.persist();
        }
        let s=&mut self.seats[i];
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
        let previous=s.model.clone();
        ui.add(egui::TextEdit::singleline(&mut s.model).vertical_align(egui::Align::Center).password(suspect_key(&previous)).id(model_field).desired_width(f32::INFINITY).hint_text(crate::i18n::station("模型名称或接入点 ID")));
        if previous!=s.model && (suspect_key(&s.model)||(!self.key.is_empty()&&s.model.trim()==self.key.trim())){
            s.model=previous; self.message="疑似密钥，已阻止填入模型 ID".into();
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::i18n::station("添加到备选")).clicked() && !s.model.is_empty() && !suspect_key(&s.model) && !s.alternatives.contains(&s.model) {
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
    fn station_tests_qwen_rows() {
        use egui_kittest::kittest::Queryable;
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let mut d = demo();
            d.index = 2;
            d.seats[2] = Seat::preset(2);
            let mut h = egui_kittest::Harness::builder().allow_missing_glyphs()
                .with_size(vec2(540., 550.)).with_theme(theme)
                .with_context_setup(crate::theme::install_fonts)
                .build_ui_state(|ui, d: &mut Desk| d.model_settings(ui, 540.), d);
            h.run_steps(4);
            let a = h.get_by_label("qwen-image-2.1-turbo").rect();
            let b = h.get_by_label("✓  qwen-image-3.5   ·   默认模型").rect();
            assert_eq!(a.x_range(), b.x_range());
            if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
                h.render().unwrap().save(format!("{dir}/qwen-{theme:?}.png")).unwrap();
            }
        }
    }

    #[test]
    fn upload_delete_dialog() {
        use egui_kittest::kittest::Queryable;
        let mut desk = demo();
        desk.avatar_library = Some(vec![123456]);
        desk.seats[1].avatar = Some(123456);
        let mut h = egui_kittest::Harness::builder().allow_missing_glyphs()
            .with_size(vec2(1064., 700.)).with_context_setup(crate::theme::install_fonts)
            .build_ui_state(|ui, d: &mut Desk| d.accounts(ui, None), desk);
        let zh = crate::i18n::current().code().starts_with("zh");
        h.run_steps(4);
        h.get_by_label("选择头像").click();
        h.run_steps(5);
        h.get_by_label(if zh { "删除当前头像" } else { "Delete current avatar" }).click();
        h.run_steps(5);
        assert_eq!(h.state().avatar_to_delete, Some(123456));
        h.get_by_label(crate::i18n::station("取消")).click();
        h.run_steps(3);
        assert_eq!(h.state().avatar_to_delete, None);
        assert_eq!(h.state().avatar_index(1), 123456);
    }

    #[test]
    fn station_gateway_themes() {
        crate::i18n::set_current(crate::i18n::Lang::from_code("zh-hans").unwrap_or(crate::i18n::Lang::EN));
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let mut d = demo();
            d.add_account();
            d.seats[8].base = "https://api.hiapi.sh/v1".into();
            d.seats[8].model = "grok-imagine-image-2.0/image-to-image".into();
            d.seats[8].protocol = 0;
            d.key = "example".into();
            d.key_pending = true;
            assert!(d.store().is_err());
            let mut h = egui_kittest::Harness::builder()
                .allow_missing_glyphs()
                .with_size(vec2(1064., 690.))
                .with_theme(theme)
                .with_context_setup(crate::theme::install_fonts)
                .build_ui_state(|ui, d: &mut Desk| d.accounts(ui, None), d);
            h.run_steps(4);
            if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
                h.render().unwrap().save(format!("{dir}/gateway-{theme:?}.png")).unwrap();
            }
        }
    }

    #[test]
    fn account_ui_themes() {
        crate::i18n::set_current(crate::i18n::Lang::from_code("zh-hans").unwrap_or(crate::i18n::Lang::EN));
        for (name, theme, width) in [("dark", egui::Theme::Dark, 1064.), ("light", egui::Theme::Light, 1064.), ("small", egui::Theme::Dark, 460.)] {
            let opened = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
            let captured = opened.clone();
            let open: crate::services::OpenUrlFn = Box::new(move |url| { *captured.borrow_mut() = url.into(); Ok(()) });
            let mut h = egui_kittest::Harness::builder()
                .allow_missing_glyphs()
                .with_size(vec2(width, 620.))
                .with_theme(theme)
                .with_context_setup(crate::theme::install_fonts)
                .build_ui_state(
                    |ui, d: &mut Desk| {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(550.).show(ui, |ui| {
                            d.accounts(ui, Some(&open));
                        });
                        d.account_actions(ui);
                    },
                    demo(),
                );
            h.run_steps(3);
            if let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
                h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
            }
            if width > 760. && let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
                use egui_kittest::kittest::Queryable;
                h.get_by_label("选择头像").click();
                h.run_steps(4);
                h.render().unwrap().save(format!("{dir}/library-{name}.png")).unwrap();
                h.key_press(egui::Key::Escape);
                h.run_steps(3);
                let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/dialogs/export_dialog/studio/desk/appicon-seed.png");
                let crop=super::AvatarCrop::read(&path,0,&h.ctx).unwrap();
                h.state_mut().avatar_crop=Some(crop);
                h.run_steps(4);
                h.render().unwrap().save(format!("{dir}/crop-{name}.png")).unwrap();
                h.state_mut().avatar_crop=None;
                h.run_steps(3);
            }
            assert!(h.state().revealed.is_none());
            h.state_mut().confirm = true;
            h.run_steps(2);
            assert_eq!(h.state().revealed.as_deref(), Some("demo-key"));
            if width > 760. {
                use egui_kittest::kittest::Queryable;
                h.get_by_label(crate::i18n::station("申请密钥")).click();
                h.run_steps(3);
                assert!(opened.borrow().as_str()=="https://ark.volcengine.com/region:cn-beijing/apiKey");
                h.get_by_label("复制").click();
                let copied = (0..5).any(|_| {
                    h.step();
                    h.output().platform_output.commands.iter().any(|c| matches!(c,egui::OutputCommand::CopyText(v) if v=="demo-key"))
                });
                assert!(copied);
            }
            if width > 760. && let Ok(dir) = std::env::var("PCS_SCREENSHOTS") {
                let desk=h.state_mut();
                desk.session_keys.clear();
                desk.key_status=Some((desk.seats[1].account(1),0));
                desk.hide_secret();
                h.run_steps(4);
                h.render().unwrap().save(format!("{dir}/guide-{name}.png")).unwrap();
            }
            h.state_mut().switch_account(3);
            h.run_steps(2);
            assert!(h.state().revealed.is_none());
        }
    }
}

fn uploaded_ids(dir: &Path) -> Vec<usize> {
    let mut ids = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|entry| {
        if !entry.file_type().ok()?.is_file() { return None; }
        let path = entry.path();
        if path.extension()?.to_str()? != "png" { return None; }
        let id = path.file_stem()?.to_str()?.parse::<usize>().ok()?;
        (10000..=2_000_000_000).contains(&id).then_some(id)
    }).collect::<Vec<_>>();
    ids.sort_unstable_by(|a,b| b.cmp(a));
    ids
}

pub(super) struct AvatarCrop {
    account: usize,
    image: image::DynamicImage,
    texture: TextureHandle,
    center: egui::Vec2,
    zoom: f32,
    error: Option<String>,
}

impl AvatarCrop {
    fn read(path: &Path, account: usize, ctx: &egui::Context) -> Result<Self,String> {
        let (w,h) = image::image_dimensions(path).map_err(|e|e.to_string())?;
        if w == 0 || h == 0 || u64::from(w)*u64::from(h)>36_000_000 { return Err("头像尺寸无效或过大".into()); }
        let image = image::open(path).map_err(|e|e.to_string())?;
        let texture = pixels::texture(ctx,"crop-avatar",&image.thumbnail(1024,1024).to_rgba8());
        Ok(Self {account,image,texture,center:vec2(0.5,0.5), zoom:1.,error:None})
    }

    fn bounds(&self) -> (u32,u32,u32) {
        let (w,h) = (self.image.width(),self.image.height());
        let side = ((w.min(h) as f32 / self.zoom).round() as u32).max(1);
        let offset = |v:f32, length:u32| ((v*length as f32-side as f32/2.).round() as u32).min(length-side);
        (offset(self.center.x,w), offset(self.center.y,h),side)
    }

    fn show(&mut self, ui: &mut Ui) {
        let zh = crate::i18n::current().code().starts_with("zh");
        ui.strong(if zh {"裁切头像"} else {"Crop avatar"});
        ui.small(if zh {"拖动图片调整位置"} else {"Drag to reposition"});
        let edge = (ui.ctx().content_rect().height()-200.).clamp(100.,240.);
        let (rect, drag) = ui.allocate_exact_size(vec2(edge,edge),egui::Sense::drag());
        ui.add(egui::Slider::new(&mut self.zoom,1.0..=5.0).text(if zh {"缩放"} else {"Zoom"}));
        let dim = vec2(self.image.width() as f32,self.image.height() as f32);
        let fraction = egui::Vec2::splat(self.bounds().2 as f32)/dim;
        let half = fraction*0.5;
        if drag.dragged() { self.center -= drag.drag_delta()/edge * fraction; }
        self.center = self.center.max(half).min(egui::Vec2::splat(1.)-half);
        drag.on_hover_cursor(egui::CursorIcon::Grab);
        let (x,y,_) = self.bounds();
        let uv = egui::Rect::from_min_size((vec2(x as f32,y as f32)/dim).to_pos2(),fraction);
        egui::Image::new((self.texture.id(),rect.size())).uv(uv).corner_radius(edge/2.).paint_at(ui,rect);
    }

    fn save(&self, dir: &Path) -> Result<usize,String> {
        let (x,y,side) = self.bounds();
        let avatar = self.image.crop_imm(x,y,side,side).resize_exact(192,192,image::imageops::FilterType::Lanczos3);
        save_avatar(avatar,dir)
    }
}

fn save_avatar(avatar: image::DynamicImage, dir: &Path) -> Result<usize,String> {
    std::fs::create_dir_all(dir).map_err(|e|e.to_string())?;
    let mut data=std::io::Cursor::new(Vec::new());
    avatar.write_to(&mut data,image::ImageFormat::Png).map_err(|e|e.to_string())?;
    for id in uploaded_ids(dir) {
        if std::fs::read(dir.join(format!("{id}.png"))).is_ok_and(|bytes| bytes == *data.get_ref()) { return Ok(id); }
    }
    let mut id = 10000 + (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().as_millis()%1_999_980_000) as usize;
    loop {
        let file=dir.join(format!("{id}.png"));
        match std::fs::File::create_new(&file) {
            Ok(mut f) => {
                std::io::Write::write_all(&mut f,data.get_ref()).map_err(|e|e.to_string())?;
                return Ok(id);
            }
            Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists => id+=1,
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[test]
fn custom_portrait_round_trip() {
    let dir = std::env::temp_dir().join(format!("pcs-avatars-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("demo.png");
    image::RgbaImage::from_pixel(400, 260, image::Rgba([24, 95, 176, 255])).save(&path).unwrap();
    let mut crop = AvatarCrop::read(&path, 0, &egui::Context::default()).unwrap();
    assert_eq!(crop.bounds(), (70,0,260));
    crop.zoom = 2.;
    crop.center = vec2(1.,0.);
    assert_eq!(crop.bounds(), (270,0,130));
    let id = crop.save(&dir).unwrap();
    assert_eq!(crop.save(&dir).unwrap(), id);
    assert_eq!(uploaded_ids(&dir),vec![id]);
    let file = dir.join(format!("{id}.png"));
    assert_eq!(image::image_dimensions(&file).unwrap(), (192, 192));
    let mut seat = Seat::preset(0);
    seat.avatar = Some(id);
    let saved = serde_json::to_vec(&seat).unwrap();
    assert_eq!(Desk::seat_avatar(&serde_json::from_slice(&saved).unwrap(), 0), id);
    for (i, icon) in [26,29,27,3,21,19,18,22].into_iter().enumerate() {
        assert_eq!(Desk::seat_avatar(&Seat::preset(i), i), icon);
    }
    for (base, icon) in [(ARK_PLAN,29),(QWEN_PLAN,27)] {
        let mut custom = Seat::preset(8);
        custom.base = base.into();
        assert_eq!(Desk::seat_avatar(&custom, 8), icon);
    }
    for bytes in Desk::ACCOUNT_ICONS { assert!(image::load_from_memory(bytes).is_ok()); }
    let mut desk = Desk::default();
    desk.seats = vec![seat, Seat::preset(1)];
    desk.seats[1].avatar = Some(id);
    assert!(desk.delete_upload(&dir, 28).is_err());
    desk.delete_upload(&dir, id).unwrap();
    assert!(desk.seats.iter().all(|s| s.avatar.is_none()));
    assert!(uploaded_ids(&dir).is_empty() && path.exists());
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
