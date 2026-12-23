//! Provider accounts and credentials. A change of endpoint never reuses the
//! key from the previous host, even when the account label is unchanged.
use super::*;
#[cfg(target_os = "macos")]
fn paste_secret(key: &mut String, message: &mut String, supplied: Option<String>) {
    let text = supplied.filter(|s| !s.trim().is_empty()).or_else(|| {
        arboard::Clipboard::new().ok()?.get_text().ok()
    });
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
fn field_paste(ui:&mut Ui,field:egui::Id)->Option<Option<String>> {
        if ui.memory(|m| m.has_focus(field)) {
            // A native menu can absorb the key-down. Handle its release only if
            // this field has not already received the paste or the key-down.
            let seen = field.with("paste-seen");
            let mut handled = ui.ctx().data(|d| d.get_temp::<bool>(seen).unwrap_or(false));
            // The secondary window's shortcut handler may have consumed ⌘V
            // before this TextEdit. Only inspect this viewport's focused field.
            let mut request = ui.input(|input| input.focused && input.raw.events.iter().any(|event| {
                matches!(event, egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. }
                    if modifiers.command && !modifiers.alt)
                    || matches!(event, egui::Event::Paste(_))
            }));
            let mut supplied = None;
            ui.input_mut(|input| input.events.retain(|event| match event {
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
            }));
            ui.ctx().data_mut(|d| d.insert_temp(seen, handled));
            if request {
                return Some(supplied);
            }
        }
    None
}
fn paste_model(model:&mut String, message:&mut String, supplied:Option<String>) {
    let text=supplied.or_else(||arboard::Clipboard::new().ok()?.get_text().ok()).unwrap_or_default();
    let id=text.trim();
    if id.is_empty() || id.len()>256 || id.chars().any(char::is_whitespace) || id.starts_with("ark-") || id.starts_with("sk-") {
        *message="请复制单个模型 ID，请勿粘贴密钥。".into();
    } else {
        *model=id.into(); message.clear();
    }
}

impl Desk {
    pub(super) fn switch_account(&mut self, i: usize) {
        self.configured.clear(); self.key_status=None;
        self.index = i;
        self.key.clear();
        self.confirm = false;
        self.remember = cfg!(target_os="macos") && !self.session_keys.contains_key(&self.seats[i].account(i));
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
            #[cfg(target_os="macos")]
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
        }
        self.configured.clear(); self.key_status=None;
        self.message.clear();self.persist();if !self.message.is_empty(){return Err(self.message.clone());}Ok(())
    }
    pub(super) fn accounts(&mut self, ui: &mut Ui) {
        let mut pick = None;
        ui.heading(crate::i18n::station("服务与账户"));
        ui.horizontal_wrapped(|ui| {
            for i in 0..8 {
                if ui.selectable_label(i == self.index, self.seats[i].title(i)).clicked() {
                    pick = Some(i)
                }
            }
        });
        if let Some(i) = pick {
            self.switch_account(i)
        }
        ui.separator();
        let i = self.index;
        let icons:[&[u8];8]=[include_bytes!("openai.webp"),include_bytes!("seed.webp"),include_bytes!("qwen.webp"),include_bytes!("relay.webp"),include_bytes!("grok.webp"),include_bytes!("gemini.webp"),include_bytes!("flux.webp"),include_bytes!("hunyuan.webp")];
        let avatar=self.seats[i].avatar.filter(|&v|v<8).unwrap_or(i);
        let tex=self.textures.entry(100+avatar).or_insert_with(||{
            let img=image::load_from_memory(icons[avatar]).unwrap_or_default().resize_to_fill(100,100,image::imageops::FilterType::Lanczos3).to_rgba8();
            pixels::texture(ui.ctx(),"account-avatar",&img)
        }).clone();
        let s = &mut self.seats[i];
        ui.horizontal_wrapped(|ui| {
            { let t=tex;
                let button=ui.add(egui::Button::image(egui::Image::new((t.id(), vec2(42.,42.))).corner_radius(21.)).frame(false)).on_hover_text("选择头像");
                egui::Popup::menu(&button).show(|ui| {
                    egui::Grid::new("account-avatar-grid").show(ui, |ui| {
                        for (j,bytes) in icons.iter().enumerate() {
                            let icon=self.textures.entry(100+j).or_insert_with(||{
                                let img=image::load_from_memory(bytes).unwrap_or_default().resize_to_fill(100,100,image::imageops::FilterType::Lanczos3).to_rgba8();
                                pixels::texture(ui.ctx(),"account-avatar",&img)
                            });
                            if ui.add(egui::Button::image(egui::Image::new((icon.id(),vec2(36.,36.))).corner_radius(18.)).selected(avatar==j)).clicked() {
                                s.avatar=Some(j); ui.close();
                            }
                            if j%4==3 {ui.end_row();}
                        }
                    });
                });
            }
            ui.add(egui::TextEdit::singleline(&mut s.name).hint_text(crate::i18n::station("账户名称")).desired_width(140.));
            ui.weak(crate::i18n::station("图像模型"));
        });
        ui.horizontal_wrapped(|ui|{
            let links=match i{
                0=>("OpenAI","https://platform.openai.com/","https://platform.openai.com/api-keys","https://platform.openai.com/usage","https://platform.openai.com/settings/organization/billing/overview","https://platform.openai.com/docs/models","https://openai.com/api/pricing/"),
                1=>(crate::i18n::station("火山方舟"),"https://www.volcengine.com/product/ark","https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey","https://console.volcengine.com/ark/","https://console.volcengine.com/finance/","https://www.volcengine.com/docs/82379","https://www.volcengine.com/pricing"),
                2=>(crate::i18n::station("阿里云百炼"),"https://bailian.console.aliyun.com/","https://bailian.console.aliyun.com/?tab=model#/api-key","https://bailian.console.aliyun.com/","https://usercenter2.aliyun.com/","https://help.aliyun.com/zh/model-studio/","https://help.aliyun.com/zh/model-studio/model-pricing"),
                4=>("xAI","https://x.ai/","https://console.x.ai/","https://console.x.ai/","https://console.x.ai/","https://docs.x.ai/","https://x.ai/api"),
                _=>(crate::i18n::station("OpenRouter 中转"),"https://openrouter.ai/","https://openrouter.ai/settings/keys","https://openrouter.ai/activity","https://openrouter.ai/settings/credits","https://openrouter.ai/models","https://openrouter.ai/pricing"),
            };
            if s.plan() {
                let (label,url)=if s.base==ARK_PLAN {(crate::i18n::station("火山方舟 Agent Plan"),"https://docs.volcengine.com/docs/ark/agent-plan-personal-visual-models?lang=zh")} else {(crate::i18n::station("百炼 Token Plan"),"https://help.aliyun.com/zh/model-studio/token-plan-image-generation")};
                ui.hyperlink_to(label,url);
                ui.weak(crate::i18n::station("请用套餐专属密钥，仅限套餐允许的交互使用"));
            } else if i!=3 && s.base==Seat::preset(i).base{
                ui.hyperlink_to(links.0,links.1);
                for (title,url) in [(crate::i18n::station("申请密钥"),links.2),(crate::i18n::station("用量"),links.3),(crate::i18n::station("余额与账单"),links.4),(crate::i18n::station("模型文档"),links.5),(crate::i18n::station("价格"),links.6)]{ui.hyperlink_to(title,url);}
            }else{ui.weak(crate::i18n::station("自定义接口 · 密钥和余额由中转服务商管理"));}
        });
        let old=s.account(i);
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::station("接口地址"));
            ui.menu_button(crate::i18n::station("选择接口与模型"), |ui| {
                for (j,label) in ["OpenAI","豆包","千问","自定义","Grok","Gemini","FLUX","腾讯混元"].iter().enumerate() {
                    if j==3 || (i!=3 && i!=j) { continue; }
                    let preset=Seat::preset(j);
                    let mut choices=vec![("API",preset.base.as_str(),preset.model.as_str())];
                    match j {
                        0 => for m in &preset.alternatives { if m!=&preset.model {choices.push(("API",&preset.base,m));} },
                        1 => for m in SEED_PLAN_MODELS { choices.push(("Agent Plan",ARK_PLAN,m)); },
                        2 => {
                            choices.push(("API",&preset.base,QWEN_PLAN_MODEL));
                            choices.push(("Token Plan",QWEN_PLAN,QWEN_PLAN_MODEL));
                            for m in ["qwen-image-2.0-pro","qwen-image-2.0"] {choices.push(("Token Plan 团队版",QWEN_PLAN,m));}
                        },
                        _=>{}
                    }
                    for (mode,base,model) in choices {
                        if ui.selectable_label(s.base==base && s.model==model,format!("{label} · {mode} · {model}")).clicked() {
                            s.protocol=preset.protocol;
                            s.base=base.into();
                            s.model=model.into();
                            s.normalize_image_endpoint();
                            ui.close();
                        }
                    }
                }
            });
        });
        if ui.add(egui::TextEdit::singleline(&mut s.base).desired_width(f32::INFINITY).hint_text("https://…/v1")).changed() {
            s.normalize_image_endpoint();
        }
        if old!=s.account(i) {
            self.key_status=None; self.configured.clear();
            self.key.clear();
            self.confirm = false;
            self.message.clear();
        }
        if s.plan() {
            ui.small(if s.base==ARK_PLAN {crate::i18n::station("连接测试仅验证套餐接口与密钥，不生成图片。")}else{crate::i18n::station("套餐不查询模型列表，首次生图时验证密钥与额度。")});
        } else if s.image {
            ui.horizontal_wrapped(|ui| {
                for (idx, text) in [crate::i18n::station("OpenAI 兼容"), crate::i18n::station("火山方舟"), crate::i18n::station("千问原生")].into_iter().enumerate() {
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
        let saved_len = session.map_or_else(
            || self.key_status.as_ref().filter(|(id, _)| id == &account).map_or(0, |(_, count)| *count),
            |key| key.chars().count(),
        );
        let state = if session.is_some() {
            crate::i18n::station("仅本次会话")
        } else if saved_len > 0 {
            crate::i18n::station("已存入系统钥匙串")
        } else { "" };
        ui.label(format!("{}   {}",crate::i18n::station("API 密钥"),if state.is_empty() {crate::i18n::station("未配置或无法读取")}else{state}));
        let field = ui.scope_id().with(("api-secret", &account));
        #[cfg(target_os = "macos")]
        if let Some(data)=field_paste(ui,field) { paste_secret(&mut self.key,&mut self.message,data); }
        #[cfg(not(target_os = "macos"))]
        if ui.memory(|m|m.has_focus(field)) && ui.input(|i|!i.events.iter().any(|e|matches!(e,egui::Event::Paste(_)))) && ui.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::V)){
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        // Render a saved value as a hint. Its stars never enter the buffer,
        // clipboard or request. Keep password protection for newly typed text.
        let hint = if saved_len == 0 {
            crate::i18n::station("输入 API 密钥").to_owned()
        } else {
            "*".repeat(saved_len)
        };
        let mut mask = |ui: &Ui, text: &dyn egui::TextBuffer, _: f32| {
            ui.painter().layout_no_wrap(
                "*".repeat(text.as_str().chars().count()),
                egui::TextStyle::Body.resolve(ui.style()),
                ui.visuals().text_color(),
            )
        };
        let mut editor = egui::TextEdit::singleline(&mut self.key)
            .id(field)
            .password(!self.confirm)
            .desired_width(f32::INFINITY)
            .hint_text(hint);
        if !self.confirm {
            editor = editor.layouter(&mut mask);
        }
        let response = ui.add(editor);
        if saved_len > 0 && self.key.is_empty() {
            response.on_hover_text("留空沿用已保存的密钥");
        }
        ui.horizontal_wrapped(|ui| {
            #[cfg(windows)]
            ui.label(crate::i18n::station("密钥仅在本次会话中使用"));
            #[cfg(target_os="macos")]
            ui.checkbox(&mut self.remember, crate::i18n::station("记住新密钥 · 系统钥匙串"));
            ui.checkbox(&mut self.confirm, crate::i18n::station("显示"));
            #[cfg(target_os="macos")]
            if ui.button(crate::i18n::station("粘贴")).clicked() {
                paste_secret(&mut self.key, &mut self.message, None);
                ui.memory_mut(|m| m.request_focus(field));
                ui.ctx().request_repaint();
            }
            ui.menu_button(crate::i18n::station("清除密钥"), |ui| {
                if ui.button(crate::i18n::station("忘记此地址的密钥")).clicked() {
                    let id = s.account(i);
                    self.session_keys.remove(&id);
                    self.key.clear();
                    self.configured.clear(); self.key_status=None;
                    self.message = forget(&id).err().unwrap_or_else(|| crate::i18n::station("此地址的密钥已移除").into());
                    ui.close();
                }
            });
        });
        let model_field=ui.scope_id().with(("model-id",&account));
        #[cfg(target_os = "macos")]
        if let Some(data)=field_paste(ui,model_field) {paste_model(&mut s.model,&mut self.message,data);}
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::station("默认模型 ID"));
            ui.menu_button(crate::i18n::station("选择模型"),|ui| {
                let mut ids:Vec<String>=vec![];
                if s.base==ARK_PLAN {ids.extend(SEED_PLAN_MODELS.map(String::from));}
                else if s.base==QWEN_PLAN {ids.extend([QWEN_PLAN_MODEL,"qwen-image-2.0-pro","qwen-image-2.0"].map(String::from));}
                else {
                    for j in [0,1,2,4,5,6,7] {
                        let preset=Seat::preset(j);
                        if s.base==preset.base || (i==3 && s.base!=Seat::preset(1).base && s.base!=Seat::preset(2).base) {
                            ids.push(preset.model); ids.extend(preset.alternatives);
                            if j==2 {ids.push(QWEN_PLAN_MODEL.into());}
                        }
                    }
                    ids.extend(s.alternatives.clone());
                }
                let mut seen=std::collections::HashSet::new();
                for id in ids {
                    if seen.insert(id.clone()) && ui.selectable_label(s.model==id,&id).clicked() {s.model=id;ui.close();}
                }
            });
            if ui.button(crate::i18n::station("粘贴模型 ID")).clicked() {paste_model(&mut s.model,&mut self.message,None);}
            if matches!(s.protocol,1|2) {ui.checkbox(&mut s.watermark,crate::i18n::station("添加水印"));}
        });
        ui.add(egui::TextEdit::singleline(&mut s.model).id(model_field).desired_width(f32::INFINITY).hint_text(crate::i18n::station("模型名称或接入点 ID")));
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::i18n::station("添加到备选")).clicked() && !s.model.is_empty() && !s.alternatives.contains(&s.model) {
                s.alternatives.push(s.model.clone());
            }
            let ready=!s.plan() && s.valid() && self.models_rx.is_none();
            let test=ui.add_enabled(ready || (s.base==ARK_PLAN && self.models_rx.is_none()),Button::new(crate::i18n::station("连通性测试"))).on_hover_text(crate::i18n::station("检查接口，不发起付费生图")).clicked();
            if ui.add_enabled(ready, Button::new(crate::i18n::station("读取模型列表"))).clicked() || test {
                self.testing=test;
                self.message="正在连接…".into();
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
            if self.models_rx.is_some() {
                ui.spinner();
            }
            if s.image && !s.plan() {
                ui.label(crate::i18n::station("参考单价 ¥ / 张"));
                ui.add(egui::DragValue::new(&mut s.price).range(0.0..=10000.0).speed(0.01).max_decimals(4));
            }
        });
        if !s.alternatives.is_empty() {
            egui::ScrollArea::vertical().id_salt(("model-list", i)).max_height(80.).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12., 3.);
                    ui.strong(format!("{} · {}", crate::i18n::station("备选模型"), s.alternatives.len()));
                    for label in &s.alternatives {
                        let mut chosen = s.model == *label;
                        if ui.checkbox(&mut chosen, label.as_str()).clicked() {
                            s.model = label.clone();
                        }
                    }
                });
            });
        }
        if s.protocol==0 {ui.weak("此接口未提供统一的水印开关，返图以服务商为准。");}
    }
    pub(super) fn account_actions(&mut self, ui: &mut Ui) {
        let i = self.index;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.add(chrome::primary(crate::i18n::station("保存配置"), crate::theme::Tokens::get(ui.ctx()).dark)).clicked() {
                self.message.clear();
                if let Err(e) = self.store() {
                    self.message = e;
                } else if self.message.is_empty() {
                    self.message = crate::i18n::station("配置已保存 · 尚未验证接口").into();
                }
            }
            ui.menu_button(crate::i18n::station("恢复预设"), |ui| {
                if ui.button(crate::i18n::station("重置此账户的地址与模型")).clicked() {
                    self.seats[i] = Seat::preset(i);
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
fn forget(_: &str) -> Result<(), String> {Ok(())}
#[cfg(target_os="macos")]
fn forget(account: &str) -> Result<(), String> {
    match delete_generic_password(SERVICE, account) {
        Ok(()) => Ok(()),
        Err(e) if e.code() == -25300 => Ok(()),
        Err(_) => Err(crate::i18n::station("无法移除钥匙串中的密钥").into()),
    }
}
