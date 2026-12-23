//! File > Preferences. Edits a copy; Apply or OK makes it take effect.

use crate::panes::analysis_manager::date;
use crate::settings::{Settings, SolverEntry, Startup};
use crate::solve::setup;
use crate::state::AppState;
use crate::theme::{Palette, ThemeChoice};
use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Appearance,
    General,
    Solvers,
    Meshing,
    Graphics,
    Layout,
    Safety,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Appearance,
        Tab::General,
        Tab::Solvers,
        Tab::Meshing,
        Tab::Graphics,
        Tab::Layout,
        Tab::Safety,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Tab::Appearance => "Appearance",
            Tab::General => "General",
            Tab::Solvers => "Solvers",
            Tab::Meshing => "Meshing",
            Tab::Graphics => "Graphics",
            Tab::Layout => "Layout",
            Tab::Safety => "Safety",
        }
    }
    pub fn from_key(s: &str) -> Option<Tab> {
        Tab::ALL
            .into_iter()
            .find(|t| t.label().eq_ignore_ascii_case(s))
    }
}

pub struct Preferences {
    pub tab: Tab,
    draft: Settings,
}

impl Preferences {
    pub fn new(settings: &Settings) -> Self {
        Preferences {
            tab: Tab::default(),
            draft: settings.clone(),
        }
    }
}

fn swatch(ui: &mut egui::Ui, label: &str, c: &mut [u8; 3]) {
    ui.horizontal(|ui| {
        ui.color_edit_button_srgb(c);
        ui.label(label);
    });
}

fn appearance(ui: &mut egui::Ui, d: &mut Settings) {
    egui::Grid::new("appearance")
        .num_columns(2)
        .spacing([12.0, 5.0])
        .show(ui, |ui| {
            ui.label("Theme");
            ui.horizontal(|ui| {
                ui.radio_value(&mut d.theme, ThemeChoice::Dark, "Dark");
                ui.radio_value(&mut d.theme, ThemeChoice::Light, "Light");
            });
            ui.end_row();
            ui.label("UI scale");
            ui.add(
                egui::Slider::new(&mut d.ui_scale, 0.6..=2.5)
                    .step_by(0.05)
                    .update_while_editing(false),
            );
            ui.end_row();
            ui.label("Font size");
            ui.add(egui::Slider::new(&mut d.font_size, 9.0..=22.0).step_by(0.5));
            ui.end_row();
        });
    ui.add_space(8.0);
    ui.columns(2, |cols| {
        for (ui, (title, palette, reset)) in cols.iter_mut().zip([
            ("Dark theme colours", &mut d.dark, Palette::dark()),
            ("Light theme colours", &mut d.light, Palette::light()),
        ]) {
            ui.strong(title);
            ui.add_space(2.0);
            ui.push_id(title, |ui| {
                for (label, c) in palette.colors_mut() {
                    swatch(ui, label, c);
                }
                ui.add_space(4.0);
                if ui.button("Restore defaults").clicked() {
                    *palette = reset;
                }
            });
        }
    });
}

fn general(ui: &mut egui::Ui, d: &mut Settings) {
    egui::Grid::new("general")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            ui.label("Undo levels");
            ui.add(egui::DragValue::new(&mut d.undo_levels).range(0..=1000));
            ui.end_row();
            ui.label("Recent files kept");
            ui.add(egui::DragValue::new(&mut d.recent_count).range(0..=30));
            ui.end_row();
            ui.label("When Stressfield starts");
            ui.vertical(|ui| {
                for s in Startup::ALL {
                    ui.radio_value(&mut d.startup, s, s.label());
                }
            });
            ui.end_row();
            ui.label("Unsaved imports");
            ui.checkbox(
                &mut d.ask_save_imported,
                "Ask to save imported models that were not edited",
            );
            ui.end_row();
        });
    crate::update::preferences(ui, &mut d.update);
    ui.add_space(6.0);
    if ui.button("Restore defaults").clicked() {
        let company = Settings::company();
        d.undo_levels = company.undo_levels;
        d.recent_count = company.recent_count;
        d.startup = company.startup;
        d.ask_save_imported = company.ask_save_imported;
        d.update = company.update;
        d.tools = company.tools;
    }
    tool_defaults(ui, &mut d.tools);
}

/// The guide address and the defaults of the Connect and Fastener dialogs.
fn tool_defaults(ui: &mut egui::Ui, t: &mut crate::tools::settings::ToolSettings) {
    ui.add_space(6.0);
    ui.collapsing("Help, Connect and solid mesh defaults", |ui| {
        egui::Grid::new("tool-defaults")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("User guide address");
                field(
                    ui,
                    &mut t.guide_url,
                    320.0,
                    crate::tools::settings::GUIDE_URL,
                );
                ui.end_row();
                let number = |ui: &mut egui::Ui, label: &str, v: &mut f64| {
                    ui.label(label);
                    ui.add(egui::DragValue::new(v).speed(0.01).range(0.0..=1e15));
                    ui.end_row();
                };
                number(ui, "Connection tolerance", &mut t.connect_tolerance);
                for (i, k) in t.spring_stiffness.iter_mut().enumerate() {
                    number(ui, &format!("Spring stiffness K{}", i + 1), k);
                }
                number(ui, "Fastener diameter", &mut t.fastener_diameter);
                number(ui, "Spider radius / half diameter", &mut t.spider_factor);
                for (i, k) in t.fastener_stiffness.iter_mut().enumerate() {
                    number(ui, &format!("Fastener stiffness {}", i + 1), k);
                }
                number(ui, "Hex mesh element size", &mut t.hex_size);
                ui.label("Hex mesh layers");
                ui.add(egui::DragValue::new(&mut t.hex_layers).range(1..=1000));
                ui.end_row();
            });
    });
}

/// A text box of a set width, which a grid cell would otherwise shrink.
fn field(ui: &mut egui::Ui, value: &mut String, width: f32, hint: &str) {
    let size = egui::vec2(width, ui.spacing().interact_size.y);
    ui.add_sized(size, egui::TextEdit::singleline(value).hint_text(hint));
}

/// One solver: its path, what would be run, and what is known about it.
fn solver_block(
    ui: &mut egui::Ui,
    d: &mut Settings,
    s: &mut AppState,
    key: &str,
    forget: &mut Vec<String>,
) {
    let Some(solver) = s.solve.registry.get(key) else {
        return;
    };
    let def = solver.def();
    let i = d
        .solvers
        .iter()
        .position(|e| e.key == key)
        .unwrap_or_else(|| {
            d.solvers.push(SolverEntry {
                key: key.into(),
                name: def.name.into(),
                ..SolverEntry::default()
            });
            d.solvers.len() - 1
        });
    ui.strong(def.name);
    let found = setup::locate(d, &s.solve.solver_dirs, def);
    egui::Grid::new(("solver", def.key))
        .num_columns(2)
        .spacing([10.0, 3.0])
        .show(ui, |ui| {
            let entry = &mut d.solvers[i];
            ui.label("Executable");
            ui.horizontal(|ui| {
                field(ui, &mut entry.path, 400.0, "empty: search for it");
                if ui.button("Browse...").clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Programs", &["exe", "bat", "cmd"])
                        .pick_file()
                    {
                        entry.path = p.display().to_string();
                    }
                }
                if ui
                    .button("Detect")
                    .on_hover_text("Forget the path set here and search again")
                    .clicked()
                {
                    entry.path.clear();
                }
            });
            ui.end_row();
            ui.label("Extra arguments");
            field(
                ui,
                &mut entry.extra_args,
                400.0,
                "added after the command line",
            );
            ui.end_row();
            match &found {
                Ok(f) => {
                    ui.label("Will run");
                    ui.add(egui::Label::new(f.path.display().to_string()).wrap());
                    ui.end_row();
                    ui.label("Found by");
                    ui.label(f.how.text());
                    ui.end_row();
                    ui.label("Version");
                    let file = format!("{} bytes, changed {}", f.size, date(f.modified));
                    ui.label(match crate::solve::version_of(s, key, f) {
                        Some(v) => format!("{v} ({file})"),
                        None => format!("not known until it has run; {file}"),
                    });
                    ui.end_row();
                    ui.label("Allowed to run");
                    ui.horizontal(|ui| {
                        let path = f.path.display().to_string();
                        let trusted = setup::is_trusted(&s.settings.analysis.trusted, f)
                            && !forget.contains(&path);
                        ui.label(if trusted {
                            "yes"
                        } else {
                            "not yet: you are asked before the first run"
                        });
                        if trusted && ui.small_button("Forget").clicked() {
                            forget.push(path);
                        }
                    });
                    ui.end_row();
                }
                Err(e) => {
                    ui.label("Will run");
                    ui.add(
                        egui::Label::new(egui::RichText::new(e).color(ui.visuals().warn_fg_color))
                            .wrap(),
                    );
                    ui.end_row();
                }
            }
        });
    ui.add_space(6.0);
}

fn solvers(ui: &mut egui::Ui, d: &mut Settings, s: &mut AppState, forget: &mut Vec<String>) {
    let keys: Vec<&str> = s.solve.registry.iter().map(|x| x.key).collect();
    for key in keys {
        solver_block(ui, d, s, key, forget);
    }
    crate::gmsh::prefs::solver_block(ui, d, s, forget);
    ui.separator();
    ui.strong("Running analyses");
    let a = &mut d.analysis;
    egui::Grid::new("analysis-settings")
        .num_columns(2)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            ui.label("Scratch folder for jobs");
            ui.horizontal(|ui| {
                field(
                    ui,
                    &mut a.scratch_folder,
                    400.0,
                    "empty: <model>.jobs beside the model",
                );
                if ui.button("Browse...").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        a.scratch_folder = p.display().to_string();
                    }
                }
            });
            ui.end_row();
            ui.label("Job folders kept");
            ui.add(
                egui::DragValue::new(&mut a.keep_jobs).custom_formatter(|v, _| {
                    if v == 0.0 {
                        "all".into()
                    } else {
                        format!("{v:.0}")
                    }
                }),
            );
            ui.end_row();
            ui.label("Jobs running at once");
            ui.add(egui::DragValue::new(&mut a.parallel_jobs).range(1..=64));
            ui.end_row();
            ui.label("Time limit per job");
            ui.add(
                egui::DragValue::new(&mut a.timeout_seconds).custom_formatter(|v, _| {
                    if v == 0.0 {
                        "none".into()
                    } else {
                        format!("{v:.0} s")
                    }
                }),
            );
            ui.end_row();
            ui.label("Solver of a new analysis");
            egui::ComboBox::from_id_salt("default-solver")
                .selected_text(a.default_solver.clone())
                .show_ui(ui, |ui| {
                    for def in s.solve.registry.iter() {
                        ui.selectable_value(&mut a.default_solver, def.key.to_string(), def.name);
                    }
                });
            ui.end_row();
            ui.label("Solver log lines shown");
            ui.add(
                egui::DragValue::new(&mut a.log_lines)
                    .speed(100.0)
                    .range(100..=2_000_000),
            );
            ui.end_row();
            ui.label("Solver working files");
            ui.checkbox(
                &mut a.keep_solver_files,
                "Keep them in the job folder after a good run",
            );
            ui.end_row();
            ui.label("Warnings");
            ui.checkbox(
                &mut a.ask_on_warnings,
                "Ask before running when the check warns",
            );
            ui.end_row();
            ui.label("Solver search");
            ui.checkbox(
                &mut a.search_elsewhere,
                "Also search parent folders and PATH",
            );
            ui.end_row();
            ui.label("New CalculiX analyses");
            ui.checkbox(
                &mut a.quadratic_shells,
                "Solve linear shells as quadratic (S8R, S6)",
            );
            ui.end_row();
            for (solver, name) in [("calculix", "CalculiX"), ("mystran", "MYSTRAN")] {
                ui.label(format!("New {name} analyses"));
                ui.vertical(|ui| {
                    ui.label("Element formulation");
                    crate::solve::formulation::choices(ui, solver, &mut a.formulations, |_| true);
                });
                ui.end_row();
            }
            ui.label("MYSTRAN buckling");
            ui.checkbox(
                &mut a.checks.mystran_solid_buckling,
                "Warn when solid elements are buckled",
            );
            ui.end_row();
            ui.label("CalculiX buckling");
            ui.vertical(|ui| {
                let checks = &mut a.checks;
                ui.horizontal(|ui| {
                    ui.label("Fewest modes to ask for");
                    let range = 1..=1000;
                    ui.add(
                        egui::DragValue::new(&mut checks.calculix_min_buckling_modes).range(range),
                    );
                });
                ui.checkbox(
                    &mut checks.calculix_request_min_modes,
                    "Request that many and report the lowest",
                );
                ui.checkbox(
                    &mut checks.calculix_few_buckling_modes,
                    "Otherwise warn when fewer are asked for",
                );
            });
            ui.end_row();
            ui.label("Applied load versus reactions");
            ui.horizontal(|ui| {
                ui.label("Flag above");
                ui.add(
                    egui::DragValue::new(&mut a.checks.equilibrium_tolerance_ppm)
                        .range(0..=1_000_000)
                        .suffix(" ppm"),
                )
                .on_hover_text("1000 ppm is 0.1 %; 0 turns the check off");
            });
            ui.end_row();
            ui.label("Closing with jobs running");
            ui.checkbox(
                &mut a.ask_before_closing_with_jobs,
                "Ask before cancelling them",
            );
            ui.end_row();
        });
    ui.weak("Off: only the paths above and the solvers folder beside Stressfield. On: a program planted in another folder could be found.");
    ui.add_space(4.0);
    if ui.button("Restore defaults").clicked() {
        let company = Settings::company();
        let trusted = std::mem::take(&mut a.trusted);
        *a = company.analysis;
        a.trusted = trusted;
        d.solvers = company.solvers;
    }
}

fn graphics(ui: &mut egui::Ui, d: &mut Settings) {
    crate::gfx::prefs::show(ui, &mut d.graphics);
}

/// Toolbars, caption bars, tree and property grid.
fn layout(ui: &mut egui::Ui, d: &mut Settings) {
    ui.columns(2, |cols| {
        cols[0].strong("Toolbars");
        crate::toolbars::preferences(&mut cols[0], &mut d.toolbars);
        cols[1].strong("Panes");
        crate::panes::chrome::preferences(&mut cols[1], &mut d.chrome);
    });
}

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    let Some(mut prefs) = s.prefs.take() else {
        return;
    };
    let (mut apply, mut close) = (false, false);
    let mut forget = Vec::new();
    let height = (ctx.content_rect().height() - 130.0).clamp(200.0, 470.0);
    let modal = egui::Modal::new(egui::Id::unique("preferences")).show(ctx, |ui| {
        ui.set_width(720.0);
        ui.heading("Preferences");
        ui.horizontal(|ui| {
            for t in Tab::ALL {
                ui.selectable_value(&mut prefs.tab, t, t.label());
            }
        });
        ui.separator();
        egui::ScrollArea::both()
            .id_salt(prefs.tab.label())
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| match prefs.tab {
                Tab::Appearance => appearance(ui, &mut prefs.draft),
                Tab::General => general(ui, &mut prefs.draft),
                Tab::Solvers => solvers(ui, &mut prefs.draft, s, &mut forget),
                Tab::Meshing => crate::gmsh::prefs::meshing(ui, &mut prefs.draft, s),
                Tab::Graphics => graphics(ui, &mut prefs.draft),
                Tab::Layout => layout(ui, &mut prefs.draft),
                Tab::Safety => crate::dialogs::recovery::preferences(ui, &mut prefs.draft.safety),
            });
        ui.separator();
        egui::Sides::new().show(
            ui,
            |ui| {
                let note = match &s.settings_path {
                    Some(p) => p.display().to_string(),
                    None => "Settings are not being saved in this run.".into(),
                };
                ui.weak(note);
            },
            |ui| {
                if ui.button("Cancel").clicked() {
                    close = true;
                }
                if ui.button("Apply").clicked() {
                    apply = true;
                }
                if ui.button("OK").clicked() {
                    apply = true;
                    close = true;
                }
            },
        );
    });
    // Takes effect at once, like the confirmation it withdraws.
    if !forget.is_empty() {
        s.settings
            .analysis
            .trusted
            .retain(|t| !forget.contains(&t.path));
        s.save_settings();
    }
    if apply {
        // Layout and recent files may have changed since the copy was made.
        let mut new = prefs.draft.clone();
        new.layout = s.settings.layout.clone();
        new.recent = s.settings.recent.clone();
        new.export = s.settings.export.clone();
        new.analysis.trusted = s.settings.analysis.trusted.clone();
        new.recent.truncate(new.recent_count);
        new.sanitise();
        if new.theme != s.settings.theme {
            s.theme_override = None;
        }
        s.doc.undo_levels = new.undo_levels;
        new.safety.sanitise();
        s.settings = new;
        s.save_settings();
        s.apply_safety_settings();
        s.log.info("Preferences applied.");
    }
    if !(close || modal.should_close()) {
        s.prefs = Some(prefs);
    }
}
