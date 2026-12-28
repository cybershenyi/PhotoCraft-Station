use super::services::{ExportSettings, FormatChoices, SAVE_OPTIONS_OPEN, SaveKind, Services, plain_raster, saved_revision_after_write};
use super::{
    DocId, Document, HashMap, PhotocraftApp, Session, UiState, Value, actions, canvas, delete_layer_prompt, discard_ui, file_open, gpu_canvas, gpu_status,
    histogram_panel, i18n, jobs_ui, json, kys_import, last_brush, layers_panel_ui, mask_thumbs_ui, mask_trash_prompt, monitor_status, native_menu, notices,
    open_prompt, paint_mouse, panel_docking, panels, prefs_ui, preset_files_ui, screen_picker, shortcuts, smart_svg_ui, state, stroke_trace, stylus, theme,
    tool_memory, transform_tool, type_tool, type_transform, updates_ui, vector_ui, view_cmds,
};

mod clipboard;
mod commands;
pub(crate) use commands::{refusal_status, translated_refusal};
#[cfg(not(target_arch = "wasm32"))]
mod control;
pub(crate) mod doc_queries;
mod files;
pub(crate) use files::ensure_memory_to_save;
mod frame;
pub(crate) mod framework;
mod gpu;
mod prefs;
mod targets;
pub(crate) mod thumbs;
mod view;

pub(crate) use targets::adjustment_layer_active;
pub(crate) use thumbs::{layer_thumb_area, layer_thumb_frame, thumb_aspect_of};

impl PhotocraftApp {
    /// Creates the application state without a window: it makes the one context it runs on,
    /// installs the framework on it ([`Self::setup_context`], the default theme) and keeps it. The
    /// desktop and web apps build theirs with [`Self::with_context`].
    pub fn new(session: Session, services: Services) -> Box<Self> {
        let ctx = egui::Context::default();
        Self::setup_context(&ctx, theme::AppTheme::default());
        Self::with_context(ctx, session, services)
    }

    /// Creates the application state on `ctx`, the window's context (eframe's `cc.egui_ctx`),
    /// managing the engine session and UI services. It installs nothing: the caller has run
    /// [`Self::setup_window`] on `ctx`. The app keeps `ctx` for its whole life. The
    /// session keeps the services' automation policy as the gate actions automation wrote play
    /// under.
    pub fn with_context(ctx: egui::Context, mut session: Session, services: Services) -> Box<Self> {
        // Actions automation wrote keep this gate when the user plays them. Batch and droplets
        // copy steps instead of the action, so they do not keep the gate yet.
        session.automation_gate = session.automation_gate.or(services.automation_authorize);
        // PLAN: dialogs-w59 adds `Services::files` (assumed `Option<Arc<dyn craft::host::Files>>`).
        let framework = framework::Framework::new(services.files.clone());
        let pen_feed = stylus::StylusFeed::of(&ctx);
        let mut app = Self {
            #[cfg(any(target_os = "macos", windows))]
            delivery: Default::default(),
            session,
            ui: UiState::default(),
            services,
            canvases: HashMap::new(),
            raster_logs: HashMap::new(),
            navigator_textures: HashMap::new(),
            display_memo: HashMap::new(),
            navigator_gpu: HashMap::new(),
            navigator_plain: std::collections::HashSet::new(),
            streams: HashMap::new(),
            info_samplers: None,
            monitors: Default::default(),
            thumbnail_cache: std::sync::Arc::new(std::sync::Mutex::new(crate::home_recent_ui::ThumbnailCache::default())),
            canvas_tools: Default::default(),
            live_stroke: None,
            committed_stroke: None,
            retouch_from_live: false,
            trail: None,
            selection_brush_preview: None,
            remove_pending: Vec::new(),
            remove_pending_target: None,
            remove_trail: None,
            texture_serials: Default::default(),
            menu_model: None,
            toolbar_slots: Default::default(),
            dock_model: Default::default(),
            preset_art: Default::default(),
            move_preview: None,
            move_drop: None,
            move_hover: None,
            move_boundary: None,
            move_distance: None,
            object_finder: None,
            object_finder_kept: None,
            blend_preview: None,
            adjust_previous: None,
            reorder_preview: None,
            reorder_preview_hit: false,
            patch_preview: None,
            cam_preview: None,
            cam_drag: None,
            data_set_preview: Default::default(),
            held_erase: false,
            standard_maximized: false,
            last_stroke_end: None,
            pencil_auto_erase_chain: None,
            brush_resize: Default::default(),
            move_pick: None,
            caps_lock: false,
            opacity_keys: craft::behavior::DigitKeys::default(),
            #[cfg(not(target_arch = "wasm32"))]
            control: None,
            live_adjust: None,
            #[cfg(test)]
            preview_test_area_multiplier: 1,
            frame: 0,
            notices_live: notices::Live::default(),
            low_memory: crate::memory_warning::Watch::default(),
            last_canvas_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)),
            last_canvas_layer: egui::LayerId::background(),
            document_arrange_area: None,
            pending_float_placement: Vec::new(),
            ppp: 1.0,
            drop_canvas_rect: None,
            dock_drop_rect: None,
            ctx,
            frame_preview: None,
            drop_places: Default::default(),
            view_docs: Vec::new(),
            path_document: None,
            fps: 0.0,
            last_frame_time: 0.0,
            bounds_cache: HashMap::new(),
            proxy: None,
            proxy_uploaded: None,
            guide_edit: None,
            filter_preview: None,
            filter_live: craft::imaging::ui::LivePreview::new(craft::imaging::ui::PreviewLane::Dialog),
            adjust_open: None,
            adjust_session: None,
            properties_hidden: 0,
            dialog_dropper: None,
            dialog_dropper_tool: None,
            layer_style_child: None,
            color_targets: HashMap::new(),
            color_answers: Vec::new(),
            system_picks: Default::default(),
            screen_pick: Default::default(),
            caf: None,
            liquify: None,
            gallery: None,
            vanishing: None,
            layer_style_target: None,
            select_mask_target: None,
            guide_layout_doc: None,
            export_open: None,
            pending_reveal: None,
            pattern_fill: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            filter_preview_worker: Default::default(),
            redraws: Default::default(),
            redraw_landed: 0,
            kept: Default::default(),
            color_range: None,
            adjust_preview: None,
            live_adjust_preview: None,
            levels_clipping: None,
            #[cfg(not(target_arch = "wasm32"))]
            input_queued_for: None,
            automation_input: false,
            programmatic_playback: false,
            run_depth: 0,
            paused_playbacks: Default::default(),
            type_layout: None,
            type_path_preview: None,
            type_transform_preview: None,
            type_path_damage: None,
            type_box_preview: None,
            type_font_preview: None,
            color_picker_preview: None,
            layer_box: None,
            finished_pens: Vec::new(),
            hover_doc: None,
            commands_run: 0,
            hover_layer: None,
            layers_rename: None,
            layers_rows_clicked: false,
            layers_rows_focus: None,
            layers_held_arrows: Default::default(),
            smart_filter_picks: HashMap::new(),
            find_layers_focus: false,
            canvas_hover_layer: None,
            clone_preview: None,
            info_sample: None,
            info_cmyk_sample: None,
            os_clip_sig: None,
            os_clip_svg: None,
            clip_unmirrored: true,
            os_clip_export: None,
            os_clip_export_again: false,
            clip_external: false,
            clip_read_for_paste: false,
            smart_svg: Default::default(),
            transform_preview: None,
            transform_area: None,
            transform_preparing: None,
            held_notice: None,
            placed_box_memo: None,
            move_mods: Default::default(),
            nudge_bundle: Default::default(),
            style_preview: None,
            text_style_preview: None,
            solid_fill_preview: None,
            shape_fill_preview: None,
            distort: Default::default(),
            gradient: Default::default(),
            raw: None,
            raw_reply: None,
            raw_shelf: Vec::new(),
            raw_redevelop: Vec::new(),
            raw_save: None,
            wide_angle: None,
            color_picker_live: Vec::new(),
            after_transform_commit: None,
            raw_options_check: None,
            tone_hist: None,
            doc_hist: None,
            doc_hist_preview: None,
            hist_job: None,
            hist_uncached: None,
            hist_sel_key: None,
            gpu: None,
            window_device: None,
            window_lost: false,
            window_recovery_retry: None,
            gpu_panic_recovery: None,
            gpu_panic_attempts: 0,
            gpu_render_state: None,
            gpu_fault: None,
            gpu_oom_retries: 0,
            started: None,
            perf: Default::default(),
            stroke_trace: stroke_trace::StrokeTrace::from_env(),
            render_path: Default::default(),
            slow_frames: Default::default(),
            prefs_rt: Default::default(),
            updates_rt: Default::default(),
            discard: None,
            close_request_active: None,
            parked_save: None,
            save_dirs: HashMap::new(),
            disk_stamps: HashMap::new(),
            held_opens: Default::default(),
            held_memory_prompts: Default::default(),
            prompt_order: Default::default(),
            held_record_again: None,
            held_insert_menu: None,
            allow_close: false,
            framework,
            file_dialog: None,
            tiff_remembered: Default::default(),
            brush_tip: None,
            tip_cell: None,
            ring_backdrop: Default::default(),
            snap_cache: Default::default(),
            doc_queries: Default::default(),
            workspaces: Default::default(),
            // Off until `prefs_ui::load` sets the saved interval.
            autosave: craft::platform::autosave::Autosave::new(None),
            // The feed the runtime was installed with: each pointer the canvas takes carries the pen's reading.
            stylus: stylus::Stylus::over(pen_feed),
            background_jobs: false,
            min_frame_ms: None,
            last_frame_start_ms: 0.0,
            jobs: Default::default(),
            #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
            live_tokens: theme::live::LiveTokens::from_env(),
        };
        #[cfg(all(test, not(target_arch = "wasm32")))]
        photocraft_raster::spill::use_test_volume_space();
        // Saved preferences are in place before the first frame; recovery starts in upkeep.
        prefs_ui::load(&mut app);
        paint_mouse::initialize_new_brush(&mut app);
        // The workspace set reads the loaded preferences (and moves the earlier saves into it).
        crate::workspace_ui::load(&mut app);
        layers_panel_ui::restore_options(&mut app);
        histogram_panel::restore_options(&mut app);
        // The dialogs' last-used values the preferences still hold move to the framework's saved
        // memory before the first frame.
        app.framework.move_memories(&mut app.session);
        // After the saved preferences, which say whether the set was already offered.
        kys_import::offer(&mut app);
        // File › Scripts › Script Events Manager: "Start Application".
        photocraft_engine::automate_cmds::fire_event(&mut app.session, "startApplication");
        Box::new(app)
    }

    /// The window's egui context: the one every pass of the app runs on. SAVED-tier reads and
    /// writes and code that holds no context of its own use it.
    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }
}

impl eframe::App for PhotocraftApp {
    fn on_exit(&mut self) {
        if let Err(err) = tool_memory::save_on_exit(self) {
            log::warn!("Preferences: could not save the final tool state: {err}");
        }
        // The window placements the frames write on a thread of their own, and the last one the write interval held
        // back, reach the file before the process ends (#20682).
        craft::ui::runtime::windows::finish_placement_writes(&self.ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.close_control();
        if let Some(at_exit) = self.services.at_exit.take() {
            at_exit();
        }
    }

    /// eframe has just put the window's state in `storage`; the desktop app takes full screen out of it (#19901).
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Some(save_window) = self.services.save_window.as_mut() {
            save_window(storage, self.standard_maximized);
        }
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.logic_frame(ctx, frame);
    }

    /// Drain the platform's tablet reader (WinTab, Wayland) before the frame's input is processed.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // Claim the wheel before either the dock or canvas sees it, even at list boundaries.
        let wheel=egui::Id::unique("station.model-wheel");
        if let Some((popup,rect))=ctx.data(|d|d.get_temp::<(egui::Id,egui::Rect)>(wheel))
            && egui::Popup::is_id_open(ctx,popup) {
            let mut pos=ctx.pointer_hover_pos();
            let mut amount=0.;
            raw_input.events.retain(|e|{
                match e{
                    egui::Event::PointerMoved(p)=>pos=Some(*p),
                    egui::Event::PointerGone=>pos=None,
                    egui::Event::MouseWheel{unit,delta,..} if pos.is_some_and(|p|rect.contains(p))=>{
                        amount+=delta.y*match unit{egui::MouseWheelUnit::Point=>1.,egui::MouseWheelUnit::Line=>32.,_=>rect.height()};
                        return false;
                    }
                    _=>{}
                }
                true
            });
            if amount!=0. {ctx.data_mut(|d|d.insert_temp(popup.with("scroll"),amount));ctx.request_repaint();}
        }
        // A click that reactivates a Type canvas must not start an insertion.
        if ctx.viewport_id()==egui::ViewportId::ROOT {
            let guard=egui::Id::unique("station.type-reactivation");
            if !matches!(self.ui.tool,crate::state::Tool::Type|crate::state::Tool::VerticalType) || self.ui.text_edit.is_some(){
                ctx.data_mut(|d|d.remove::<bool>(guard));
            } else if !self.dialog_open() && !ctx.any_popup_open() &&
                raw_input.events.iter().any(|e|matches!(e,egui::Event::WindowFocused(false))) {
                ctx.data_mut(|d|d.insert_temp(guard,true));
            }
        }
        let frame_start = gpu_canvas::now_ms();
        // Keep physical-wheel motion on one smoothing path across the 8pt cutoff.
        // Preserve the total distance and leave touch phases and panel scrolling alone.
        #[cfg(target_os="macos")]
        if !self.dialog_open() && !ctx.any_popup_open() && ctx.viewport_id()==egui::ViewportId::ROOT
            && let Some(rect)=self.drop_canvas_rect
            && ctx.pointer_hover_pos().is_some_and(|p|rect.contains(p)) {
            let line=ctx.options(|o|o.input_options.line_scroll_speed);
            if line>0. {
                for event in &mut raw_input.events {
                    if let egui::Event::MouseWheel{unit,delta,source:egui::MouseWheelSource::Wheel,modifiers,..}=event
                        && *unit==egui::MouseWheelUnit::Point && !modifiers.any() {
                        *unit=egui::MouseWheelUnit::Line;
                        *delta/=line;
                    }
                }
            }
        }
        // The dock restores its own focus at the end of a pass. Give the live
        // prompt keyboard ownership before the canvas shortcuts are routed.
        #[cfg(any(target_os = "macos", windows))]
        {
            let id = egui::Id::unique("station.image-tools.prompt");
            let pass = ctx.cumulative_pass_nr();
            let active = ctx.data_mut(|d| {
                if d.get_temp::<u64>(id.with("pass")).is_none_or(|last| last + 1 < pass) {
                    d.remove::<bool>(id.with("active"));
                }
                d.get_temp::<bool>(id.with("active")).unwrap_or(false)
            });
            if active && !self.dialog_open() && !ctx.any_popup_open() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        #[cfg(any(target_os = "macos", windows))]
        if let Some(input) = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique("station.font-search.focus")))
            && ctx.memory(|m| m.has_focus(input))
        {
            // Native IME candidates stay in the system window. Only committed
            // text enters the search buffer, so preedit cannot replace a previous commit.
            raw_input.events.retain_mut(|event| match event {
                egui::Event::Ime(egui::ImeEvent::Commit(text)) if !text.is_empty()=>{
                    *event=egui::Event::Text(std::mem::take(text)); true
                }
                egui::Event::Ime(_)=>false,
                _=>true,
            });
            // Printable input arrives separately as Text or Ime. Do not let its
            // physical key press switch canvas tools while filtering fonts.
            raw_input.events.retain(|event| !matches!(event,
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !modifiers.command && !modifiers.ctrl && !modifiers.alt
                    && (key.name().len() == 1 || *key == egui::Key::Space)
            ));
        }
        #[cfg(any(target_os = "macos", windows))]
        {
            crate::export_dialog::studio::ocr::canvas_wheel(self,ctx,raw_input);
            crate::export_dialog::studio::keys(self, ctx, raw_input);
        }

        crate::canvas::document_display::transform_pan(self, ctx, raw_input);
        let brush_repeats = crate::shortcut_dispatch::brush_shortcut_repeats(self, raw_input);
        self.framework_before_input_with_repeat(ctx, brush_repeats);
        #[cfg(not(target_arch = "wasm32"))]
        crate::text::installed_fonts::on_input(raw_input);
        if let Some(tablet_poll) = self.services.tablet_poll.as_mut() {
            tablet_poll(ctx, raw_input);
        }
        // An undecorated window gets its caption back when the toolkit changes its flags
        // (maximize, restore, …): take it off again before the frame is laid out (#2246).
        if let Some(window_frame) = self.services.window_frame.as_mut() {
            window_frame();
        }
        // Native menu clicks become the commands they fire (see `native_menu`).
        native_menu::poll(self, ctx);
        // Arrows on Layers panel rows a click focused move the layers, as on the canvas.
        crate::panels::layers_arrows_to_tool(self, ctx, raw_input);
        shortcuts::clipboard_keys(ctx, ctx.text_edit_focused() || self.ui.text_edit.is_some(), raw_input);
        #[cfg(not(target_arch = "wasm32"))]
        self.withdraw_stale_input(ctx);
        // A pen held still is no touch screen's press-and-hold right click (stylus.rs).
        let pen_down = self.stylus.pen_contacts.observe(&raw_input.events);
        stylus::pen_hold_is_no_right_click(ctx, pen_down);
        // The OS's moves.
        let moves = raw_input.events.iter().filter(|e| matches!(e, egui::Event::PointerMoved(_))).count();
        self.perf.stage.start(frame_start, moves);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Hands the runtime the native window (on Windows it answers the window's hit test) and
        // maximizes a window bigger than its display (1440 × 900 on 1366 × 768) once (#315).
        #[cfg(not(target_arch = "wasm32"))]
        craft::ui::shell::embed::before_ui(ui.ctx(), frame);
        #[cfg(test)]
        if let Some(mut body) = self.framework.test_body.take() {
            body(ui, self);
            crate::shortcuts::escape_keys(self, &ui.ctx().clone());
            self.framework.test_body = Some(body);
            return;
        }
        photocraft_compose::discard_unreadable_pixel_caches();
        // Announce a capacity pause once, not on every retry or redraw.
        let notice = egui::Id::unique("scratch-capacity-notice");
        let now = ui.input(|i| i.time);
        let seen = ui.ctx().data(|d|d.get_temp::<(String,f64,String)>(notice));
        if let Some((_,start,text))=&seen && now-start >= 6. && &self.ui.status==text {
            self.ui.status.clear();
            self.ui.status_error=false;
        }
        if let Err(error) = photocraft_raster::spill::check_integrity() {
            self.ui.status = error;
            self.ui.status_error = true;
        } else if let Some(error) = photocraft_raster::spill::last_error() {
            if let Some((cause,_))=error.split_once("; spilling is paused")
                && cause.starts_with("scratch disk ") && cause.ends_with("low on free space") {
                if !seen.as_ref().is_some_and(|(previous,_,_)|previous==cause) && !self.ui.status_error {
                    let text = if crate::i18n::current().code().starts_with("zh") {
                        if cause.contains("size limit") {"暂存盘达到容量限制，暂用内存，稍后自动重试"}
                        else {"暂存盘可用空间低于预留值，暂用内存，稍后自动重试"}
                    } else {"Scratch space reserved or limited. Using memory until automatic retry."};
                    self.ui.status=text.into();
                    self.ui.status_error=true;
                    ui.ctx().data_mut(|d|d.insert_temp(notice,(cause.to_owned(),now,text.to_owned())));
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs(6));
                }
            } else {
                self.ui.status=error;
                self.ui.status_error=true;
            }
        } else if let Some((_,_,text))=seen {
            if self.ui.status==text {self.ui.status.clear();self.ui.status_error=false;}
            ui.ctx().data_mut(|d|d.remove::<(String,f64,String)>(notice));
        }
        self.ui_frame(ui, frame);
        // The framework releases deferred plain copies at the end of the UI pass.
        crate::type_tool::rich_clipboard::flush(self);
        #[cfg(any(target_os = "macos", windows))]
        crate::export_dialog::studio::show(self, ui.ctx());
    }
}

/// The boxed app is what the test harness holds: the 85 KiB app lives in one heap allocation, not in
/// every frame between the test and the harness's first pass.
impl eframe::App for Box<PhotocraftApp> {
    fn on_exit(&mut self) {
        (**self).on_exit();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        (**self).save(storage);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        (**self).logic(ctx, frame);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        (**self).raw_input_hook(ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        (**self).ui(ui, frame);
    }
}

#[cfg(test)]
mod clipboard_tests;

#[cfg(test)]
mod apply_data_set_alert_tests;

#[cfg(test)]
mod apply_data_set_missing_file_tests;

#[cfg(test)]
mod exit_hook_tests;
