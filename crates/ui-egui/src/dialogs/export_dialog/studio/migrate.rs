//! A portable Studio profile. Only explicitly selected settings can travel.
//! Never serialize the session, integrations, account data, or recent paths.
use super::*;
use photocraft_engine::actions_cmds::{ActionList, ActionsExt, ActionsFile};
use photocraft_engine::prefs::Preferences;
const SECTIONS: [&str; 4] = ["工作区与面板", "快捷键", "动作", "工具设置"];
#[derive(Default)]
pub(super) struct Migration {
    pub open: bool,
    choices: Option<[bool; 4]>,
    pending: Option<Value>,
    message: String,
    undo: Option<Value>,
    snapshots: Option<Vec<PathBuf>>,
}
fn capture(app: &PhotocraftApp, on: [bool; 4]) -> Result<Value, String> {
    let p = app.session.prefs();
    let mut data = json!({"format":"photocraft.studio.settings/1"});
    if on[0] {
        data["layout"] = json!({"panelLayout":crate::dock::snapshot(app),"workspaceSet":p.workspace_set,"workspaces":p.workspaces,"workspaceLocked":p.workspace_locked,"workspaceExtras":p.workspace_extras});
    }
    if on[1] {
        data["keys"] = json!({"shortcuts":p.shortcuts,"alternateShortcuts":p.alternate_shortcuts,"shortcutSets":p.shortcut_sets,"shortcutSet":p.shortcut_set});
    }
    if on[2] {
        data["actions"] = Value::String(app.session.actions().list.to_file().to_json().map_err(|e| e.to_string())?);
    }
    if on[3] {
        data["tools"] =
            json!({"toolbar":p.toolbar,"toolOptions":p.tool_options,"toolBrushes":p.tool_brushes,"groupTools":p.group_tools,"selectedTool":p.selected_tool});
    }
    Ok(data)
}
fn parse(data: &Value, on: [bool; 4]) -> Result<(Preferences, Option<ActionList>), String> {
    if data["format"] != "photocraft.studio.settings/1" {
        return Err("请选择由 PhotoCraft Station 导出的设置".into());
    }
    let mut map = Map::new();
    for (i, section, keys) in [
        (0, "layout", &["panelLayout", "workspaceSet", "workspaces", "workspaceLocked", "workspaceExtras"][..]),
        (1, "keys", &["shortcuts", "alternateShortcuts", "shortcutSets", "shortcutSet"][..]),
        (3, "tools", &["toolbar", "toolOptions", "toolBrushes", "groupTools", "selectedTool"][..]),
    ] {
        if on[i] {
            for key in keys {
                map.insert(key.to_string(), data[section].get(*key).ok_or_else(|| format!("设置内容不完整 · {key}"))?.clone());
            }
        }
    }
    if on[0]
        && !map
            .get("panelLayout")
            .is_some_and(|v| serde_json::from_value::<crate::panel_docking::Workspace>(v["docking"].clone()).is_ok_and(|w| w.validate().is_ok()))
    {
        return Err("工作区格式不正确".into());
    }
    let actions = if on[2] {
        Some(ActionList::from_file(ActionsFile::from_json(data["actions"].as_str().ok_or("动作数据不完整")?).map_err(|_| "无法读取动作列表")?))
    } else {
        None
    };
    let prefs = serde_json::from_value(Value::Object(map)).map_err(|e| format!("设置格式不匹配 · {e}"))?;
    Ok((prefs, actions))
}
fn apply(app: &mut PhotocraftApp, data: &Value, on: [bool; 4]) -> Result<(), String> {
    if app.session.recording.target.is_some() {
        return Err("请先停止动作录制".into());
    }
    let (values, actions) = parse(data, on)?;
    let dock = values.panel_layout.clone();
    app.session.prefs.edit(|p| {
        if on[0] {
            p.panel_layout = values.panel_layout;
            p.workspace_set = values.workspace_set;
            p.workspaces = values.workspaces;
            p.workspace_locked = values.workspace_locked;
            p.workspace_extras = values.workspace_extras;
        }
        if on[1] {
            p.shortcuts = values.shortcuts;
            p.alternate_shortcuts = values.alternate_shortcuts;
            p.shortcut_sets = values.shortcut_sets;
            p.shortcut_set = values.shortcut_set;
        }
        if on[3] {
            p.toolbar = values.toolbar;
            p.tool_options = values.tool_options;
            p.tool_brushes = values.tool_brushes;
            p.group_tools = values.group_tools;
            p.selected_tool = values.selected_tool;
        }
    });
    if let Some(list) = actions {
        app.session.actions_mut().list.replace(list);
        app.ui.actions.panel = Default::default();
    }
    if on[3] {
        crate::tool_memory::restore(app);
    }
    if on[0] {
        crate::workspace_ui::load(app);
        crate::dock::apply(app, &dock);
    }
    Ok(())
}
fn sections(data: &Value) -> [bool; 4] {
    ["layout", "keys", "actions", "tools"].map(|key| data.get(key).is_some())
}
const MAX: u64 = 24 * 1024 * 1024;
fn read(path: &Path) -> Result<Value, String> {
    let mut b = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(MAX + 1).read_to_end(&mut b)).map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX {
        return Err("设置文件超过 24 MB".into());
    }
    let data: Value = serde_json::from_slice(&b).map_err(|_| "不是有效的设置文件")?;
    parse(&data, sections(&data))?;
    Ok(data)
}
fn write(path: &Path, data: &Value) -> Result<(), String> {
    use std::io::Write;
    let b = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX {
        return Err("内容过多，请分开导出".into());
    }
    let mut f = std::fs::File::create_new(path).map_err(|e| format!("请使用新文件名 · {e}"))?;
    f.write_all(&b).and_then(|_| f.sync_all()).map_err(|e| e.to_string())
}
impl Migration {
    fn window(&mut self, app: &mut PhotocraftApp, ui: &mut egui::Ui) -> Result<(), String> {
        ui.label("按需迁移到另一台 Mac。只导入自己信任的设置文件。");
        ui.weak("不包含服务账号和密钥。动作可能记录操作参数和文件路径。");
        ui.add_space(6.);
        if let Some(data) = &self.pending {
            ui.strong("即将替换下列设置");
            if let Some(text) = data["actions"].as_str()
                && let Ok(file) = ActionsFile::from_json(text)
            {
                ui.label(format!("包含 {} 条动作", ActionList::from_file(file).actions().len()));
            }
        }
        let available = self.pending.as_ref().map(sections).unwrap_or([true; 4]);
        let flags = self.choices.get_or_insert(available);
        ui.horizontal_wrapped(|ui| {
            for (i, name) in SECTIONS.iter().enumerate() {
                ui.add_enabled(available[i], egui::Checkbox::new(&mut flags[i], *name));
            }
        });
        let on = *flags;
        let any = on.contains(&true);
        ui.separator();
        if let Some(data) = &self.pending {
            if ui.add_enabled(any, egui::Button::new("确认导入所选项")).clicked() {
                let previous = capture(app, on)?;
                apply(app, data, on)?;
                self.undo = Some(previous);
                self.message = "已应用。可在本次运行中撤回导入。".into();
                self.pending = None;
                self.choices = None;
            } else if ui.button("取消导入").clicked() {
                self.pending = None;
                self.choices = None;
                self.message.clear();
            }
        } else {
            if ui.add_enabled(any, egui::Button::new("导出所选项…")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("PhotoCraft Station 设置", &["json"]).set_file_name("PhotoCraft Station.json").save_file()
            {
                let data = capture(app, on)?;
                parse(&data, on)?;
                write(&path, &data)?;
                self.message = format!("已导出至 {}", path.display());
            }
            if ui.button("从文件导入…").clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("PhotoCraft Station 设置", &["json"]).pick_file()
            {
                self.pending = Some(read(&path)?);
                self.choices = None;
                self.message = path.display().to_string();
            }
            ui.separator();
            let dir = config().join("Workspace backups");
            if ui.add_enabled(any, egui::Button::new("保存本机快照")).on_hover_text("保存已勾选的设置，不覆盖已有快照").clicked() {
                let data = capture(app, on)?;
                parse(&data, on)?;
                let label = chrono::Local::now().format("%Y-%m-%d·%H-%M-%S").to_string();
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let target = dir.join(format!("{label}.json"));
                write(&target, &data)?;
                self.message = format!("本机快照已保存  {label}");
                self.snapshots = None;
            }
            let paths = self.snapshots.get_or_insert_with(|| {
                let mut paths: Vec<_> = std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|p| p.file_type().is_ok_and(|f| f.is_file()))
                    .map(|p| p.path())
                    .filter(|p| p.extension().is_some_and(|s| s == "json"))
                    .collect();
                paths.sort_unstable_by(|a, b| b.cmp(a));
                paths
            });
            if !paths.is_empty() {
                let mut pick = None;
                ui.menu_button(format!("从本机快照恢复…  ({})", paths.len()), |ui| {
                    egui::ScrollArea::vertical().max_height(228.).show(ui, |ui| {
                        for p in paths.iter() {
                            if let Some(l) = p.file_stem()
                                && ui.button(l.to_string_lossy().as_ref()).clicked()
                            {
                                pick = Some(p.clone());
                                ui.close();
                            }
                        }
                    });
                });
                if let Some(path) = pick {
                    self.pending = Some(read(&path)?);
                    self.choices = None;
                    self.message = path.display().to_string();
                }
            }
            if let Some(data) = &self.undo
                && ui.button("撤回上次导入").clicked()
            {
                apply(app, data, sections(data))?;
                self.undo = None;
                self.message = "已恢复导入前的设置".into();
            }
        }
        Ok(())
    }
}
pub(super) fn show(app: &mut PhotocraftApp, ctx: &egui::Context) {
    if !app.delivery.migration.open {
        return;
    }
    let mut model = std::mem::take(&mut app.delivery.migration);
    let mut keep = true;
    egui::Window::new("备份与迁移").default_width(420.).collapsible(false).open(&mut keep).show(ctx, |ui| {
            crate::export_dialog::studio::utility_escape(ui);
        if let Err(e) = model.window(app, ui) {
            model.message = e;
        }
        if !model.message.is_empty() {
            ui.label(&model.message);
        }
    });
    if !keep {
        model.snapshots = None;
    }
    model.open = keep;
    app.delivery.migration = model;
}
