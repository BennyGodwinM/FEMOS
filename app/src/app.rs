//! The window: lays out the bars, docks and dialogs, and turns keys into commands.

use crate::commands::{self, Command};
use crate::dock;
use crate::panes::chrome;
use crate::settings::Pane;
use crate::shot::Shot;
use crate::state::AppState;
use crate::theme::{self, rgb, space, stroke};
use crate::{dialogs, icons, menus, panes, toolbars};
use eframe::egui::{self, Frame, Key, KeyboardShortcut, Margin, Modifiers, Panel, Stroke};

pub struct App {
    pub state: AppState,
    pub shot: Option<Shot>,
    /// Menu held open for `--show menu:<name>`.
    pub force_menu: Option<String>,
    applied: Option<(theme::Wanted, f32)>,
    /// The font loaded at start-up.
    font: theme::FontChoice,
    title: String,
    closing: bool,
    /// `--crash-test`, for the tests only.
    pub crash_test: Option<crate::crash::Test>,
    frames: u32,
    /// A field had the keyboard at the end of the last frame.
    typing: bool,
    /// Time of the last key press, so autosave waits for a pause in typing.
    typed_at: f64,
    had_focus: bool,
}

/// Keys and the commands they run. Longer chords come first.
fn shortcuts() -> [(KeyboardShortcut, Command); 15] {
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
        (
            KeyboardShortcut::new(Modifiers::SHIFT, Key::F6),
            Command::ViewOptions,
        ),
        (plain(Key::F6), Command::Window(dock::Action::NextPane)),
        (
            plain(Key::F1),
            Command::Tool(crate::tools::Action::Help(None)),
        ),
        (plain(Key::Delete), Command::DeleteSelected),
        (plain(Key::Escape), Command::ClearSelection),
    ]
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        state: AppState,
        shot: Option<Shot>,
        force_menu: Option<String>,
    ) -> Self {
        Self::with_context(&cc.egui_ctx, state, shot, force_menu)
    }

    /// The same without a window, for the test harness.
    pub fn with_context(
        egui_ctx: &egui::Context,
        mut state: AppState,
        shot: Option<Shot>,
        force_menu: Option<String>,
    ) -> Self {
        crate::input::install(egui_ctx);
        let font = state.settings.appearance.font;
        state.icons = theme::load_fonts(egui_ctx, font);
        if !state.icons {
            state
                .log
                .warn("No Windows icon font found; menu ticks show as text.");
        }
        // Picture runs read at once, so the picture cannot catch a half-loaded model.
        state.background = shot.is_none();
        let wake = egui_ctx.clone();
        crate::crash::set_waker(move || wake.request_repaint());
        App {
            state,
            shot,
            force_menu,
            applied: None,
            font,
            title: String::new(),
            closing: false,
            crash_test: None,
            frames: 0,
            typing: false,
            typed_at: f64::NEG_INFINITY,
            had_focus: true,
        }
    }

    /// Ctrl+plus, minus and 0 change the UI scale, over dialogs too.
    fn zoom_keys(&mut self, ctx: &egui::Context) {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        let now = self.state.settings.ui_scale;
        let next = if pressed(Key::Plus) || pressed(Key::Equals) {
            now + 0.1
        } else if pressed(Key::Minus) {
            now - 0.1
        } else if pressed(Key::Num0) {
            1.0
        } else {
            return;
        };
        let next = ((next * 100.0).round() / 100.0).clamp(0.6, 2.5);
        self.state.settings.ui_scale = next;
        self.state
            .log
            .info(format!("UI scale {:.0} %.", next * 100.0));
        self.state.save_settings();
    }

    fn keyboard(&mut self, ctx: &egui::Context) -> Option<Command> {
        self.zoom_keys(ctx);
        // Esc ends a drag, and nothing else is done with that press.
        if self.state.dock.drag.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            if let Some(drag) = self.state.dock.drag.take() {
                dock::ui::cancel(&mut self.state, &drag);
            }
            return None;
        }
        // Ctrl+Tab cycles the views, wherever the keyboard is.
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Tab)) {
            return Some(Command::Window(dock::Action::NextView));
        }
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
            || s.dock.naming.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            return None;
        }
        // Esc has already taken the keyboard from a field by now; that press
        // was the field's, and must not also clear the selection.
        let left_a_field = self.typing && ctx.input(|i| i.key_pressed(Key::Escape));
        if ctx.egui_wants_keyboard_input() || left_a_field {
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
            theme::modal(ctx, egui::Id::unique("job")).show(ctx, |ui| {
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
        if let Some(system) = ctx.input(|i| i.raw.system_theme) {
            self.state.system_dark = system == egui::Theme::Dark;
        }
        let s = &self.state;
        let wanted = (
            theme::Wanted {
                choice: s.theme(),
                palette: s.palette(),
                look: s.settings.appearance,
                font_size: s.settings.font_size,
                scale: s.settings.ui_scale,
                striped: s.settings.chrome.row_tint,
            },
            s.settings.toolbars.disabled_strength,
        );
        if self.applied != Some(wanted) {
            // The fonts were loaded at start-up; only another choice reloads them.
            let font = wanted.0.look.font;
            if self.applied.map_or(self.font, |a| a.0.look.font) != font {
                theme::load_fonts(ctx, font);
            }
            theme::apply(ctx, &wanted.0);
            icons::set_look(ctx, &wanted.0.palette, wanted.1);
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

    fn frame(&self, fill: [u8; 3], margin: Margin) -> Frame {
        Frame::new()
            .fill(rgb(fill))
            .inner_margin(margin)
            .stroke(Stroke::new(stroke::THIN, rgb(self.state.palette().border)))
    }

    fn layout(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let p = self.state.palette();
        dock::report_damage(&mut self.state);

        let force = self.force_menu.clone();
        Panel::top("menu")
            .resizable(false)
            .frame(self.frame(p.bar, Margin::symmetric(space::XS as i8, space::XXS as i8)))
            .show(ui, |ui| {
                commands.extend(menus::bar(ui, &self.state, force.as_deref()));
            });
        Panel::bottom("status")
            .resizable(false)
            .frame(self.frame(p.bar, Margin::symmetric(space::S as i8, space::XS as i8)))
            .show(ui, |ui| {
                commands.extend(chrome::status_bar(ui, &self.state));
            });
        let list = force.as_deref() == Some("toolbars");
        commands.extend(toolbars::show(ui, &mut self.state, list));
        egui::CentralPanel::default_margins()
            .frame(Frame::new())
            .show(ui, |ui| dock::ui::show(ui, &mut self.state, &mut commands));
        commands
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if crate::crash::guard(|| self.draw(ui)).is_none() {
            self.fail();
        }
        crate::update::show(
            ui.ctx(),
            &self.state.settings.update,
            &mut self.state.log,
            self.shot.is_none(),
        );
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
    pub(crate) fn safety(&mut self, ctx: &egui::Context) {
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

    pub(crate) fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        let key = self.keyboard(&ctx);

        let mut queued = if self.force_menu.as_deref() == Some("components") {
            theme::gallery::show(ui);
            Vec::new()
        } else if self.force_menu.as_deref() == Some("icons") {
            icons::sheet(ui);
            Vec::new()
        } else {
            self.layout(ui)
        };
        queued.extend(key);
        for c in queued {
            commands::dispatch(&mut self.state, c);
        }

        for c in dock::customize::windows(&ctx, &mut self.state) {
            commands::dispatch(&mut self.state, c);
        }
        crate::geometry::form::window(&ctx, &mut self.state);
        crate::gmsh::windows(&ctx, &mut self.state);
        crate::tools::window(&ctx, &mut self.state);
        panes::analysis_manager::show(&ctx, &mut self.state);
        dialogs::preferences::show(&ctx, &mut self.state);
        dialogs::about::show(&ctx, &mut self.state);
        dialogs::confirm::show(&ctx, &mut self.state);
        dialogs::export::show(&ctx, &mut self.state);
        dialogs::recovery::show(&ctx, &mut self.state);
        self.files(&ctx);
        theme::focus_ring(&ctx);

        if let Some(url) = self.state.open_url.take() {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        if let Some(text) = self.state.clipboard.take() {
            ctx.copy_text(text);
        }
        // A drag or a visit to a field has ended, so the next edit is a new undo step.
        if !ctx.input(|i| i.pointer.any_down()) && ctx.memory(|m| m.focused()).is_none() {
            self.state.doc.end_group();
            crate::script::record::flush(&mut self.state);
        }
        self.typing = ctx.egui_wants_keyboard_input();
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
