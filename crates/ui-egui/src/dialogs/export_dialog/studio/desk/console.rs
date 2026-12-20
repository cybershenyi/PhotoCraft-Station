//! Provider accounts and credentials. A change of endpoint never reuses the
//! key from the previous host, even when the account label is unchanged.
use super::*;
impl Desk {
    pub(super) fn switch_account(&mut self, i: usize) {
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
            return Err("请填写完整的 HTTPS 服务根地址".into());
        }
        if s.model.trim().is_empty() {
            return Err("请填写模型 ID".into());
        }
        let id = s.account(i);
        let secret = self.key.trim();
        if !secret.is_empty() {
            #[cfg(target_os="macos")]
            if self.remember {
                set_generic_password(SERVICE, &id, secret.as_bytes()).map_err(|_| "无法写入系统钥匙串，请检查访问权限")?;
                self.session_keys.remove(&id);
            } else {
                forget(&id)?;
                self.session_keys.insert(id, secret.into());
            }
            #[cfg(windows)]
            self.session_keys.insert(id, secret.into());
            self.key.clear();
        }
        self.persist();
        Ok(())
    }
    pub(super) fn accounts(&mut self, ui: &mut Ui) {
        let mut pick = None;
        ui.heading("服务与账户");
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
        let tex = self.picture(ui.ctx(), self.seats[i].role);
        let s = &mut self.seats[i];
        ui.horizontal_wrapped(|ui| {
            if let Some(t) = tex {
                ui.add(egui::Image::new((t.id(), vec2(34., 46.))).corner_radius(5.));
            }
            ui.add(egui::TextEdit::singleline(&mut s.name).hint_text("账户名称").desired_width(140.));
            if ui.selectable_value(&mut s.image, true, "图像模型").changed() {
                s.enabled = false;
            }
            if ui.selectable_value(&mut s.image, false, "问答模型").changed() {
                s.enabled = false;
            }
        });
        ui.label("接口地址");
        if ui.add(egui::TextEdit::singleline(&mut s.base).desired_width(f32::INFINITY).hint_text("https://…/v1")).changed() {
            self.key.clear();
            self.confirm = false;
            self.message.clear();
        }
        if s.image {
            ui.horizontal_wrapped(|ui| {
                for (idx, text) in ["OpenAI 兼容", "火山方舟", "千问原生"].into_iter().enumerate() {
                    ui.selectable_value(&mut s.protocol, idx as u8, text);
                }
            });
        } else {
            ui.small("使用兼容 OpenAI 的对话接口");
        }
        ui.label("API 密钥");
        ui.add(egui::TextEdit::singleline(&mut self.key).password(!self.confirm).desired_width(f32::INFINITY).hint_text("留空沿用此地址的密钥"));
        ui.horizontal_wrapped(|ui| {
            #[cfg(windows)]
            ui.label("密钥仅在本次会话中使用");
            #[cfg(target_os="macos")]
            ui.checkbox(&mut self.remember, "记住新密钥 · 系统钥匙串");
            ui.checkbox(&mut self.confirm, "显示");
            #[cfg(target_os="macos")]
            if ui.button("粘贴").clicked() {
                if let Ok(o) = std::process::Command::new("/usr/bin/pbpaste").output()
                    && o.stdout.len() <= 8192
                {
                    self.key = String::from_utf8_lossy(&o.stdout).trim().to_string();
                }
            }
            ui.menu_button("清除密钥", |ui| {
                if ui.button("忘记此地址的密钥").clicked() {
                    let id = s.account(i);
                    self.session_keys.remove(&id);
                    self.key.clear();
                    self.message = forget(&id).err().unwrap_or_else(|| "此地址的密钥已移除".into());
                    ui.close();
                }
            });
        });
        ui.label("默认模型 ID");
        ui.add(egui::TextEdit::singleline(&mut s.model).desired_width(f32::INFINITY).hint_text("模型名称或接入点 ID"));
        ui.horizontal_wrapped(|ui| {
            if ui.button("添加到备选").clicked() && !s.model.is_empty() && !s.alternatives.contains(&s.model) {
                s.alternatives.push(s.model.clone());
            }
            if ui.add_enabled(s.valid() && self.models_rx.is_none(), Button::new("读取模型列表")).clicked() {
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
            if s.image {
                ui.label("参考单价 ¥ / 张");
                ui.add(egui::DragValue::new(&mut s.price).range(0.0..=10000.0).speed(0.01).max_decimals(4));
            }
        });
        if !s.alternatives.is_empty() {
            let mut remove = None;
            ui.collapsing(format!("备选模型 · {}", s.alternatives.len()), |ui| {
                for (j, label) in s.alternatives.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("×").on_hover_text("移除备选").clicked() {
                            remove = Some(j);
                        }
                        if ui.selectable_label(s.model == *label, label).clicked() {
                            s.model = label.clone();
                        }
                    });
                }
            });
            if let Some(j) = remove {
                s.alternatives.remove(j);
            }
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.add(chrome::primary("保存配置", crate::theme::Tokens::get(ui.ctx()).dark)).clicked() {
                self.message.clear();
                if let Err(e) = self.store() {
                    self.message = e;
                } else if self.message.is_empty() {
                    self.message = "配置已保存".into();
                }
            }
            ui.menu_button("恢复预设", |ui| {
                if ui.button("重置此账户的地址与模型").clicked() {
                    self.seats[i] = Seat::preset(i);
                    self.switch_account(i);
                    self.persist();
                    ui.close();
                }
            });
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
        Err(_) => Err("无法移除钥匙串中的密钥".into()),
    }
}
