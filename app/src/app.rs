//! The window: lays out the bars, docks and dialogs, and turns keys into commands.

use crate::commands::{self, Command, Stage};
use crate::panes::chrome::{self, Dock};
use crate::settings::Pane;
use crate::shot::Shot;
use crate::state::AppState;
use crate::theme::{self, rgb, Palette, ThemeChoice};
use crate::{dialogs, icons, menus, panes, toolbars};
use eframe::egui::{self, Frame, Key, KeyboardShortcut, Margin, Modifiers, Panel, Stroke};

pub struct App {
    pub state: AppState,
    pub shot: Option<Shot>,
    /// Menu held open for `--show menu:<name>`.
    pub force_menu: Option<String>,
    applied: Option<(ThemeChoice, Palette, f32, f32, f32)>,
    title: String,
    closing: bool,
    /// `--crash-test`, for the tests only.
    pub crash_test: Option<crate::crash::Test>,
    frames: u32,
    /// Time of the last key press, so autosave waits for a pause in typing.
    typed_at: f64,
    had_focus: bool,
}

/// Keys and the commands they run. Longer chords come first.
fn shortcuts() -> [(KeyboardShortcut, Command); 14] {
    let ctrl = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
    let plain = |k| KeyboardShortcut::new(Modifiers::NONE, k);
    let ctrl_shift = |k| KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), k);
    [
        (ctrl_shift(Key::S), Command::SaveAs),
        (ctrl_shift(Key::Z), Command::Redo),
        (ctrl(Key::N), Command::New),
        (ctrl(Key::O), Command::Open),
        (ctrl(Key::S), Command::Save),
        (ctrl(Key::Z), Command::Undo),
        (ctrl(Key::Y), Command::Redo),
        (ctrl(Key::D), Command::CopySelected),
        (ctrl(Key::A), Command::Autoscale),
        (plain(Key::F5), Command::ViewSelect),
        (plain(Key::F6), Command::ViewOptions),
        (
            plain(Key::F1),
            Command::Planned("User Guide", Stage::Release),
        ),
        (plain(Key::Delete), Command::DeleteSelected),
        (plain(Key::Escape), Command::ClearSelection),
    ]
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut state: AppState,
        shot: Option<Shot>,
        force_menu: Option<String>,
    ) -> Self {
        state.icons = theme::load_fonts(&cc.egui_ctx);
        if !state.icons {
            state
                .log
                .warn("No Windows icon font found; menu ticks show as text.");
        }
        // Picture runs read at once, so the picture cannot catch a half-loaded model.
        state.background = shot.is_none();
        let wake = cc.egui_ctx.clone();
        crate::crash::set_waker(move || wake.request_repaint());
        App {
            state,
            shot,
            force_menu,
            applied: None,
            title: String::new(),
            closing: false,
            crash_test: None,
            frames: 0,
            typed_at: f64::NEG_INFINITY,
            had_focus: true,
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) -> Option<Command> {
        let s = &self.state;
        // Dialogs and text fields keep their own keys.
        let recovering = s.recovery.as_ref().is_some_and(|r| r.dialog);
        if s.export.is_some()
            || s.job.is_some()
            || s.prefs.is_some()
            || s.about_open
            || s.pending.is_some()
            || recovering
            || s.solve.asking()
            || s.script.running()
            || egui::Popup::is_any_open(ctx)
        {
            return None;
        }
        if ctx.egui_wants_keyboard_input() {
            return None;
        }
        shortcuts()
            .into_iter()
            .find(|(k, _)| ctx.input_mut(|i| i.consume_shortcut(k)))
            .map(|(_, c)| c)
    }

    /// Files dropped on the window, and the wait for a file being read.
    fn files(&mut self, ctx: &egui::Context) {
        let s = &mut self.state;
        crate::interop::poll_job(s);
        crate::panes::strength::poll(s, ctx);
        crate::script::poll(s, ctx);
        if let Some(job) = &s.job {
            egui::Modal::new(egui::Id::unique("job")).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&job.label);
                });
            });
            return;
        }
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if dropped.is_empty() || s.pending.is_some() || s.prefs.is_some() || s.export.is_some() {
            return;
        }
        // One model at a time; several result files may be dropped together.
        let (results, models): (Vec<_>, Vec<_>) = dropped
            .into_iter()
            .map(commands::command_for)
            .partition(|c| matches!(c, Command::LoadResults(_)));
        if models.is_empty() {
            // Read one after another, so without a thread.
            let background = std::mem::replace(&mut s.background, false);
            for c in results {
                commands::dispatch(s, c);
            }
            s.background = background;
            return;
        }
        if models.len() + results.len() > 1 {
            s.log.warn(
                "Only one model can be opened at a time; the other dropped files were ignored.",
            );
        }
        if let Some(first) = models.into_iter().next() {
            commands::dispatch(s, first);
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let s = &self.state;
        let wanted = (
            s.theme(),
            s.palette(),
            s.settings.font_size,
            s.settings.ui_scale,
            s.settings.toolbars.disabled_strength,
        );
        if self.applied != Some(wanted) {
            theme::apply(ctx, wanted.0, &wanted.1, wanted.2, wanted.3);
            icons::set_look(ctx, &wanted.1, wanted.4);
            self.applied = Some(wanted);
        }
    }

    fn window_events(&mut self, ctx: &egui::Context) {
        let mark = if self.state.needs_saving() { " *" } else { "" };
        let title = format!("{}{mark} - Stressfield", self.state.doc.file_name());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        // A running script has the document: stop it first.
        if ctx.input(|i| i.viewport().close_requested())
            && self.state.script.running()
            && !self.closing
        {
            crate::script::run::stop(&mut self.state);
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            if self.shot.is_none() && crate::solve::hold_for_jobs(&mut self.state, &Command::Exit) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if self.state.needs_saving() && self.shot.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.state.pending = Some(Command::Exit);
            } else {
                self.closing = true;
                self.remember_window(ctx);
            }
        }
        if self.state.quit && !self.closing {
            self.closing = true;
            self.remember_window(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn remember_window(&mut self, ctx: &egui::Context) {
        let (size, maximised) = ctx.input(|i| {
            (
                i.viewport().inner_rect.map(|r| r.size()),
                i.viewport().maximized,
            )
        });
        if let Some(size) = size.filter(|_| maximised != Some(true)) {
            let zoom = ctx.zoom_factor();
            self.state.settings.layout.window = [size.x * zoom, size.y * zoom];
        }
        self.state.save_settings();
    }

    /// A docked pane's frame: a border, and half a splitter around it.
    fn dock_frame(&self) -> Frame {
        let half = (self.state.settings.chrome.splitter_width / 2.0).round() as i8;
        self.frame(self.state.palette().panel, Margin::ZERO)
            .outer_margin(Margin::same(half))
    }

    fn frame(&self, fill: [u8; 3], margin: Margin) -> Frame {
        Frame::new()
            .fill(rgb(fill))
            .inner_margin(margin)
            .stroke(Stroke::new(1.0, rgb(self.state.palette().border)))
    }

    fn show_pane(&mut self, ui: &mut egui::Ui, pane: Pane, commands: &mut Vec<Command>) {
        match pane {
            Pane::ModelInfo => commands.extend(panes::model_info::show(ui, &mut self.state)),
            Pane::EntityEditor => {
                panes::entity_editor::show(ui, &mut self.state);
            }
            Pane::MeshingToolbox => {
                commands.extend(panes::meshing_toolbox::show(ui, &mut self.state))
            }
            Pane::PostProcessing => panes::postprocessing::show(ui, &mut self.state),
            Pane::Messages => commands.extend(panes::messages::show(ui, &mut self.state)),
            Pane::DataTable => commands.extend(panes::data_table::show(ui, &mut self.state)),
            Pane::StrengthChecks => panes::strength::show(ui, &mut self.state),
            Pane::Script => commands.extend(panes::script::show(ui, &mut self.state)),
        }
    }

    /// One dock: caption bar, the active pane, and tabs along the bottom when
    /// it holds more than one. Unpinned it is a strip of names.
    fn dock(&mut self, ui: &mut egui::Ui, dock: Dock, all: &[Pane], commands: &mut Vec<Command>) {
        let layout = self.state.settings.layout.clone();
        let shown: Vec<Pane> = all.iter().copied().filter(|x| layout.shows(*x)).collect();
        let Some(&first) = shown.first() else { return };
        let wanted = match dock {
            Dock::Left => first,
            Dock::Right => layout.right_tab,
            Dock::Bottom => layout.bottom_tab,
        };
        let active = if shown.contains(&wanted) {
            wanted
        } else {
            first
        };
        let p = self.state.palette();
        let name = ["left", "right", "bottom"][dock as usize];
        let new_panel = |id: String| match dock {
            Dock::Left => Panel::left(id),
            Dock::Right => Panel::right(id),
            Dock::Bottom => Panel::bottom(id),
        };

        if !self.state.settings.chrome.pinned(dock) {
            let upright = dock != Dock::Bottom;
            let mut picked = None;
            new_panel(format!("{name}-strip"))
                .resizable(false)
                .exact_size(chrome::STRIP + 2.0)
                .show_separator_line(false)
                .frame(self.frame(p.tab_strip, Margin::ZERO))
                .show(ui, |ui| picked = chrome::strip(ui, &p, &shown, upright));
            if let Some(pane) = picked {
                self.state.settings.chrome.set_pinned(dock, true);
                self.state.settings.layout.activate(pane);
                self.state.save_settings();
            }
            return;
        }

        let (size, range) = match dock {
            Dock::Left => (layout.left_width, 160.0..=700.0),
            Dock::Right => (layout.right_width, 220.0..=800.0),
            Dock::Bottom => (layout.bottom_height, 80.0..=600.0),
        };
        let r = new_panel(format!("{name}-dock"))
            .resizable(true)
            .default_size(size)
            .size_range(range)
            .show_separator_line(false)
            .frame(self.dock_frame())
            .show(ui, |ui| {
                let height = self.state.settings.chrome.caption_height;
                let spacing = ui.spacing().item_spacing.y;
                ui.spacing_mut().item_spacing.y = 0.0;
                let lit = chrome::active_pane(ui.ctx()) == active;
                let click = chrome::caption(ui, &p, active, height, lit, true);
                if click.close {
                    commands.push(Command::TogglePane(active));
                }
                if click.pin {
                    self.state.settings.chrome.set_pinned(dock, false);
                    self.state.save_settings();
                }
                if shown.len() > 1 {
                    let mut picked = None;
                    Panel::bottom(format!("{name}-tabs"))
                        .resizable(false)
                        .show_separator_line(false)
                        .frame(Frame::new().fill(rgb(p.tab_strip)))
                        .show(ui, |ui| picked = chrome::tabs(ui, &p, &shown, active));
                    match (picked, dock) {
                        (Some(t), Dock::Right) => self.state.settings.layout.right_tab = t,
                        (Some(t), Dock::Bottom) => self.state.settings.layout.bottom_tab = t,
                        _ => {}
                    }
                }
                ui.spacing_mut().item_spacing.y = spacing;
                self.show_pane(ui, active, commands);
                ui.take_available_space();
            });
        chrome::track(ui.ctx(), r.response.rect, active);
        let layout = &mut self.state.settings.layout;
        match dock {
            Dock::Left => layout.left_width = r.response.rect.width(),
            Dock::Right => layout.right_width = r.response.rect.width(),
            Dock::Bottom => layout.bottom_height = r.response.rect.height(),
        }
    }

    fn layout(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let p = self.state.palette();

        let force = self.force_menu.clone();
        Panel::top("menu")
            .resizable(false)
            .frame(self.frame(p.bar, Margin::symmetric(4, 2)))
            .show(ui, |ui| {
                commands.extend(menus::bar(ui, &self.state, force.as_deref()));
            });
        Panel::top("toolbars")
            .resizable(false)
            .frame(self.frame(p.bar, Margin::symmetric(3, 3)))
            .show(ui, |ui| {
                commands.extend(toolbars::show(
                    ui,
                    &self.state,
                    force.as_deref() == Some("toolbars"),
                ));
                commands.extend(crate::script::toolbar(ui, &self.state));
            });
        Panel::bottom("status")
            .resizable(false)
            .frame(self.frame(p.bar, Margin::symmetric(6, 3)))
            .show(ui, |ui| {
                commands.extend(chrome::status_bar(ui, &self.state));
            });

        self.dock(ui, Dock::Left, &[Pane::ModelInfo], &mut commands);
        self.dock(
            ui,
            Dock::Right,
            &[
                Pane::EntityEditor,
                Pane::MeshingToolbox,
                Pane::PostProcessing,
                Pane::StrengthChecks,
                Pane::Script,
            ],
            &mut commands,
        );
        self.dock(
            ui,
            Dock::Bottom,
            &[Pane::Messages, Pane::DataTable],
            &mut commands,
        );

        egui::CentralPanel::default_margins()
            .frame(self.dock_frame())
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                commands.extend(chrome::view_tabs(ui, &mut self.state));
                // Where scripts' pictures of the graphics window are cut from.
                self.state.script.view_rect = Some(ui.available_rect_before_wrap());
                let theme = self.state.theme();
                let s = &mut self.state;
                let i = s.active_view.min(s.views.len().saturating_sub(1));
                if let Some(view) = s.views.get_mut(i) {
                    let picked = view.viewport.ui(
                        ui,
                        &mut s.doc,
                        &mut s.settings.graphics,
                        theme,
                        &s.settings.post,
                        &p,
                        &mut s.log,
                    );
                    if let Some(r) = picked {
                        s.tree.reveal(&s.doc, r);
                    }
                }
            });
        commands
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if crate::crash::guard(|| self.draw(ui)).is_none() {
            self.fail();
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if crate::crash::guard(|| self.safety(ctx)).is_none() {
            self.fail();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.state.log.info("Stressfield closed.");
        // Anything but a close the user was asked about keeps the recovery copy.
        // No solver outlives the window.
        crate::solve::shutdown(&mut self.state);
        crate::script::run::stop(&mut self.state);
        if let Some(mut r) = self.state.recovery.take() {
            r.close(self.closing);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // What shows between the docks is the splitter.
        let [r, g, b] = self.state.palette().splitter;
        [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            1.0,
        ]
    }
}

impl App {
    /// A panic was caught: save what is unsaved and end.
    fn fail(&mut self) -> ! {
        let state = &mut self.state;
        let saved = crate::crash::guard(|| {
            state
                .recovery
                .as_mut()
                .and_then(|r| r.emergency(&state.doc))
        });
        crate::crash::die(saved.flatten())
    }

    /// Autosave, background failures and the hidden crash test.
    fn safety(&mut self, ctx: &egui::Context) {
        crate::solve::poll(&mut self.state);
        if self.state.solve.active() > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let s = &mut self.state;
        crate::crash::set_open_file(s.doc.path.as_deref().or(s.doc.source.as_deref()));
        for message in crate::crash::take_worker_failures() {
            s.log.error(message);
            s.settings.layout.activate(Pane::Messages);
        }
        let (now, typed, busy, focused) = ctx.input(|i| {
            let typed = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
            (i.time, typed, i.pointer.any_down(), i.focused)
        });
        if typed {
            self.typed_at = now;
        }
        let left = std::mem::replace(&mut self.had_focus, focused) && !focused;
        if let Some(r) = &mut s.recovery {
            if !self.closing {
                let typing = busy || now - self.typed_at < 1.0;
                let busy = s.job.is_some() || s.script.running();
                let next = r.tick(&s.doc, &s.settings.safety, busy, typing, left, &mut s.log);
                if let Some(after) = next {
                    ctx.request_repaint_after(after);
                }
            }
        }
        if let Some(test) = self.crash_test {
            self.frames += 1;
            ctx.request_repaint();
            if self.frames == 10 {
                self.crash_test = test.run(&mut self.state);
            }
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        let key = self.keyboard(&ctx);

        let mut queued = if self.force_menu.as_deref() == Some("icons") {
            icons::sheet(ui);
            Vec::new()
        } else {
            self.layout(ui)
        };
        queued.extend(key);
        for c in queued {
            commands::dispatch(&mut self.state, c);
        }

        crate::geometry::form::window(&ctx, &mut self.state);
        panes::analysis_manager::show(&ctx, &mut self.state);
        dialogs::preferences::show(&ctx, &mut self.state);
        dialogs::about::show(&ctx, &mut self.state);
        dialogs::confirm::show(&ctx, &mut self.state);
        dialogs::export::show(&ctx, &mut self.state);
        dialogs::recovery::show(&ctx, &mut self.state);
        self.files(&ctx);

        if let Some(text) = self.state.clipboard.take() {
            ctx.copy_text(text);
        }
        // A drag or a visit to a field has ended, so the next edit is a new undo step.
        if !ctx.input(|i| i.pointer.any_down()) && ctx.memory(|m| m.focused()).is_none() {
            self.state.doc.end_group();
            crate::script::record::flush(&mut self.state);
        }
        self.window_events(&ctx);
        if let Some(shot) = &mut self.shot {
            if shot.step(&ctx) {
                self.shot = None;
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}
