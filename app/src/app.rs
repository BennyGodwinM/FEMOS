//! The window: lays out the bars, docks and dialogs, and turns keys into commands.

use crate::commands::{self, Command, Stage};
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
    applied: Option<(ThemeChoice, Palette, f32, f32)>,
    title: String,
    closing: bool,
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
        (ctrl(Key::A), Command::Planned("Autoscale", Stage::Viewport)),
        (plain(Key::F5), Command::Planned("View Select...", Stage::Viewport)),
        (plain(Key::F6), Command::Planned("View Options...", Stage::Viewport)),
        (plain(Key::F1), Command::Planned("User Guide", Stage::Release)),
        (plain(Key::Delete), Command::DeleteSelected),
        (plain(Key::Escape), Command::ClearSelection),
    ]
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut state: AppState, shot: Option<Shot>, force_menu: Option<String>) -> Self {
        state.icons = theme::load_fonts(&cc.egui_ctx);
        if !state.icons {
            state.log.warn("No Windows icon font found; toolbar buttons show text instead.");
        }
        App { state, shot, force_menu, applied: None, title: String::new(), closing: false }
    }

    fn keyboard(&mut self, ctx: &egui::Context) -> Option<Command> {
        let s = &self.state;
        // Dialogs and text fields keep their own keys.
        if s.prefs.is_some() || s.about_open || s.pending.is_some() || egui::Popup::is_any_open(ctx) {
            return None;
        }
        if ctx.egui_wants_keyboard_input() {
            return None;
        }
        shortcuts().into_iter().find(|(k, _)| ctx.input_mut(|i| i.consume_shortcut(k))).map(|(_, c)| c)
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let s = &self.state;
        let wanted = (s.theme(), s.palette(), s.settings.font_size, s.settings.ui_scale);
        if self.applied != Some(wanted) {
            theme::apply(ctx, wanted.0, &wanted.1, wanted.2, wanted.3);
            self.applied = Some(wanted);
        }
    }

    fn window_events(&mut self, ctx: &egui::Context) {
        let mark = if self.state.doc.dirty() { " *" } else { "" };
        let title = format!("{}{mark} - Stressfield", self.state.doc.file_name());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            if self.state.doc.dirty() && self.shot.is_none() {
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
        let (size, maximised) = ctx.input(|i| (i.viewport().inner_rect.map(|r| r.size()), i.viewport().maximized));
        if let Some(size) = size.filter(|_| maximised != Some(true)) {
            let zoom = ctx.zoom_factor();
            self.state.settings.layout.window = [size.x * zoom, size.y * zoom];
        }
        self.state.save_settings();
    }

    fn frame(&self, fill: [u8; 3], margin: Margin) -> Frame {
        Frame::new().fill(rgb(fill)).inner_margin(margin).stroke(Stroke::new(1.0, rgb(self.state.palette().border)))
    }

    /// A dock's header: one tab per pane and a button closing the active one.
    fn dock_header(&self, ui: &mut egui::Ui, tabs: &[Pane], active: Pane) -> (Option<Pane>, Option<Command>) {
        let p = self.state.palette();
        let (mut picked, mut command) = (None, None);
        Frame::new().fill(rgb(p.header)).inner_margin(Margin::symmetric(4, 2)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &pane in tabs {
                    let on = pane == active;
                    let mut text = egui::RichText::new(pane.label());
                    text = if on { text.strong() } else { text.color(rgb(p.weak)) };
                    let r = ui.add(egui::Button::new(text).frame(false));
                    if on {
                        let y = r.rect.bottom() + 1.0;
                        ui.painter().hline(r.rect.x_range(), y, Stroke::new(2.0, rgb(p.accent)));
                    }
                    if r.clicked() {
                        picked = Some(pane);
                    }
                    ui.add_space(6.0);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = format!("Close {}", active.label());
                    let r = icons::button(ui, icons::CLOSE, self.state.icons, &label, true);
                    if r.on_hover_text(label).clicked() {
                        command = Some(Command::TogglePane(active));
                    }
                });
            });
        });
        (picked, command)
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        use crate::entity::{self, Kind};
        let s = &self.state;
        let mut command = None;
        ui.horizontal_wrapped(|ui| {
            let m = &s.doc.model;
            ui.label(format!("Nodes {}", m.nodes.len()));
            ui.separator();
            ui.label(format!("Elements {}", m.elements.len()));
            let a = s.doc.active;
            let trays = [
                ("Property", Kind::Property, a.property),
                ("Load Set", Kind::LoadSet, a.load_set),
                ("Constraint Set", Kind::ConstraintSet, a.constraint_set),
                ("Group", Kind::Group, a.group),
                ("Output Set", Kind::OutputSet, a.output_set),
            ];
            for (name, kind, active) in trays {
                ui.separator();
                let shown = match active {
                    Some(id) => {
                        let title = entity::title(&s.doc, entity::EntityRef::new(kind, id));
                        let short: String = title.chars().take(22).collect();
                        let cut = if short.len() < title.len() { "..." } else { "" };
                        format!("{name}: {id}..{short}{cut}")
                    }
                    None => format!("{name}: none"),
                };
                ui.menu_button(shown, |ui| {
                    ui.set_min_width(180.0);
                    let all = entity::all_of(&s.doc, kind);
                    if all.is_empty() {
                        ui.weak("None in the model");
                    }
                    for r in all {
                        let text = format!("{}..{}", r.id, entity::title(&s.doc, r));
                        if ui.selectable_label(active == Some(r.id), text).clicked() {
                            command = Some(Command::Activate(r));
                            ui.close();
                        }
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                ui.weak("No job running");
            });
        });
        command
    }

    fn view_tabs(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        let p = self.state.palette();
        let mut command = None;
        Frame::new().fill(rgb(p.header)).inner_margin(Margin::symmetric(4, 2)).show(ui, |ui| {
            ui.horizontal(|ui| {
                for i in 0..self.state.views.len() {
                    let on = i == self.state.active_view;
                    let mut text = egui::RichText::new(format!("Graphics {}", self.state.views[i].number));
                    text = if on { text.strong() } else { text.color(rgb(p.weak)) };
                    let r = ui.add(egui::Button::new(text).frame(false));
                    if on {
                        ui.painter().hline(r.rect.x_range(), r.rect.bottom() + 1.0, Stroke::new(2.0, rgb(p.accent)));
                    }
                    if r.clicked() {
                        self.state.active_view = i;
                    }
                    ui.add_space(6.0);
                }
                if ui.add(egui::Button::new("+").frame(false)).on_hover_text("New View").clicked() {
                    command = Some(Command::NewView);
                }
                if self.state.views.len() > 1 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let r = icons::button(ui, icons::CLOSE, self.state.icons, "Close View", true);
                        if r.on_hover_text("Close View").clicked() {
                            command = Some(Command::CloseView);
                        }
                    });
                }
            });
        });
        command
    }

    fn layout(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let p = self.state.palette();
        let none = Margin::ZERO;

        let force = self.force_menu.clone();
        Panel::top("menu").resizable(false).frame(self.frame(p.bar, Margin::symmetric(4, 2))).show(ui, |ui| {
            commands.extend(menus::bar(ui, &self.state, force.as_deref()));
        });
        Panel::top("toolbars").resizable(false).frame(self.frame(p.bar, Margin::symmetric(4, 2))).show(ui, |ui| {
            commands.extend(toolbars::show(ui, &self.state));
        });
        Panel::bottom("status").resizable(false).frame(self.frame(p.bar, Margin::symmetric(8, 2))).show(ui, |ui| {
            commands.extend(self.status_bar(ui));
        });

        let layout = self.state.settings.layout.clone();
        if layout.shows(Pane::ModelInfo) {
            let r = Panel::left("left-dock")
                .resizable(true)
                .default_size(layout.left_width)
                .size_range(160.0..=700.0)
                .frame(self.frame(p.panel, none))
                .show(ui, |ui| {
                    commands.extend(self.dock_header(ui, &[Pane::ModelInfo], Pane::ModelInfo).1);
                    commands.extend(panes::model_info::show(ui, &mut self.state));
                    ui.take_available_space();
                });
            self.state.settings.layout.left_width = r.response.rect.width();
        }

        let right: Vec<Pane> = [Pane::EntityEditor, Pane::MeshingToolbox].into_iter().filter(|x| layout.shows(*x)).collect();
        if let Some(&first) = right.first() {
            let active = if right.contains(&layout.right_tab) { layout.right_tab } else { first };
            let r = Panel::right("right-dock")
                .resizable(true)
                .default_size(layout.right_width)
                .size_range(220.0..=800.0)
                .frame(self.frame(p.panel, none))
                .show(ui, |ui| {
                    let (picked, close) = self.dock_header(ui, &right, active);
                    commands.extend(close);
                    if let Some(t) = picked {
                        self.state.settings.layout.right_tab = t;
                    }
                    if active == Pane::EntityEditor {
                        panes::entity_editor::show(ui, &mut self.state.doc);
                    } else {
                        panes::meshing_toolbox::show(ui);
                    }
                    ui.take_available_space();
                });
            self.state.settings.layout.right_width = r.response.rect.width();
        }

        let bottom: Vec<Pane> = [Pane::Messages, Pane::DataTable].into_iter().filter(|x| layout.shows(*x)).collect();
        if let Some(&first) = bottom.first() {
            let active = if bottom.contains(&layout.bottom_tab) { layout.bottom_tab } else { first };
            let r = Panel::bottom("bottom-dock")
                .resizable(true)
                .default_size(layout.bottom_height)
                .size_range(80.0..=600.0)
                .frame(self.frame(p.panel, none))
                .show(ui, |ui| {
                    let (picked, close) = self.dock_header(ui, &bottom, active);
                    commands.extend(close);
                    if let Some(t) = picked {
                        self.state.settings.layout.bottom_tab = t;
                    }
                    if active == Pane::Messages {
                        commands.extend(panes::messages::show(ui, &mut self.state));
                    } else {
                        commands.extend(panes::data_table::show(ui, &mut self.state));
                    }
                    ui.take_available_space();
                });
            self.state.settings.layout.bottom_height = r.response.rect.height();
        }

        egui::CentralPanel::default_margins().frame(self.frame(p.bar, none)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            commands.extend(self.view_tabs(ui));
            let theme = self.state.theme();
            let s = &mut self.state;
            let i = s.active_view.min(s.views.len().saturating_sub(1));
            if let Some(view) = s.views.get_mut(i) {
                view.viewport.ui(ui, &mut s.doc, &s.settings.graphics, theme, &p);
            }
        });
        commands
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        let key = self.keyboard(&ctx);

        let mut queued = self.layout(ui);
        queued.extend(key);
        for c in queued {
            commands::dispatch(&mut self.state, c);
        }

        dialogs::preferences::show(&ctx, &mut self.state);
        dialogs::about::show(&ctx, &mut self.state);
        dialogs::confirm::show(&ctx, &mut self.state);

        if let Some(text) = self.state.clipboard.take() {
            ctx.copy_text(text);
        }
        // A drag or a visit to a field has ended, so the next edit is a new undo step.
        if !ctx.input(|i| i.pointer.any_down()) && ctx.memory(|m| m.focused()).is_none() {
            self.state.doc.end_group();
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

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let [r, g, b] = self.state.palette().bar;
        [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0]
    }
}
