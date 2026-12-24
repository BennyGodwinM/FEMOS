//! File > Preferences. Edits a copy; Apply or OK makes it take effect.

use crate::panes::analysis_manager::date;
use crate::settings::{Settings, SolverEntry, Startup};
use crate::solve::setup;
use crate::state::AppState;
use crate::theme::tokens::{RADII, S400};
use crate::theme::{space, Density, FontChoice, Neutral, Overrides, Palette, Primary, ThemeChoice};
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

/// One editable colour; a change is kept as laid over the theme.
fn swatch(ui: &mut egui::Ui, key: &str, label: &str, c: [u8; 3], changed: &mut Overrides) {
    ui.horizontal(|ui| {
        let mut value = c;
        if ui.color_edit_button_srgb(&mut value).changed() {
            changed.insert(key.to_string(), value);
        }
        ui.label(label);
    });
}

fn choice<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    salt: &str,
    value: &mut T,
    all: &[T],
    label: impl Fn(T) -> &'static str,
) {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(label(*value))
        .width(200.0)
        .show_ui(ui, |ui| {
            for &v in all {
                ui.selectable_value(value, v, label(v));
            }
        });
}

fn appearance(ui: &mut egui::Ui, d: &mut Settings) {
    egui::Grid::new("appearance")
        .num_columns(2)
        .spacing([space::L, space::S])
        .show(ui, |ui| {
            ui.label("Theme");
            ui.horizontal(|ui| {
                let look = &mut d.appearance;
                for (theme, name) in [(ThemeChoice::Dark, "Dark"), (ThemeChoice::Light, "Light")] {
                    let on = !look.follow_system && d.theme == theme;
                    if crate::theme::radio(ui, on, name).clicked() {
                        look.follow_system = false;
                        d.theme = theme;
                    }
                }
                if crate::theme::radio(ui, look.follow_system, "System").clicked() {
                    look.follow_system = true;
                }
            });
            ui.end_row();
            ui.label("Primary colour");
            ui.horizontal(|ui| {
                let look = &mut d.appearance;
                choice(
                    ui,
                    "primary",
                    &mut look.primary,
                    Primary::ALL,
                    Primary::label,
                );
                let dot = ui.spacing().icon_width;
                let (rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(dot), egui::Sense::hover());
                let shown = crate::theme::tokens::srgb(look.primary.scale()[S400]);
                ui.painter()
                    .circle_filled(rect.center(), dot / 2.0, crate::theme::rgb(shown));
            });
            ui.end_row();
            ui.label("Neutral colour");
            let look = &mut d.appearance;
            choice(
                ui,
                "neutral",
                &mut look.neutral,
                Neutral::ALL,
                Neutral::label,
            );
            ui.end_row();
            ui.label("Corner radius");
            ui.horizontal(|ui| {
                for r in RADII {
                    ui.selectable_value(&mut d.appearance.radius, r, format!("{r}"));
                }
            });
            ui.end_row();
            ui.label("Density");
            ui.horizontal(|ui| {
                for v in Density::ALL {
                    ui.selectable_value(&mut d.appearance.density, v, v.label());
                }
            });
            ui.end_row();
            ui.label("Font");
            let look = &mut d.appearance;
            choice(
                ui,
                "font",
                &mut look.font,
                &FontChoice::ALL,
                FontChoice::label,
            );
            ui.end_row();
            ui.label("UI scale");
            ui.horizontal(|ui| {
                ui.add(
                    crate::numbers::slider(ui, &mut d.ui_scale, 0.6..=2.5)
                        .step_by(0.05)
                        .custom_formatter(|v, _| format!("{} %", crate::numbers::percent_text(v)))
                        .custom_parser(|t| {
                            let t = t.trim().trim_end_matches('%').trim();
                            t.parse::<f64>().ok().map(|v| v / 100.0)
                        })
                        .update_while_editing(false),
                );
                let system = (d.ui_scale - 1.0).abs() < 0.001;
                if crate::theme::radio(ui, system, "Follow system").clicked() {
                    d.ui_scale = 1.0;
                }
            });
            ui.end_row();
            ui.label("Font size");
            ui.add(crate::numbers::slider(ui, &mut d.font_size, 9.0..=22.0).step_by(0.5));
            ui.end_row();
        });
    ui.add_space(space::M);
    let look = d.appearance;
    ui.columns(2, |cols| {
        for (ui, (title, dark, changed)) in cols.iter_mut().zip([
            ("Dark theme colours", true, &mut d.dark_overrides),
            ("Light theme colours", false, &mut d.light_overrides),
        ]) {
            crate::theme::card(ui, title, |ui| {
                ui.set_width(ui.available_width());
                ui.push_id(title, |ui| {
                    let shown = Palette::make(dark, &look).with(changed);
                    for (key, label, c) in shown.entries() {
                        swatch(ui, key, label, c, changed);
                    }
                    ui.add_space(space::XS);
                    if ui.button("Restore defaults").clicked() {
                        changed.clear();
                    }
                });
            });
        }
    });
}

fn general(ui: &mut egui::Ui, d: &mut Settings) {
    egui::Grid::new("general")
        .num_columns(2)
        .spacing([space::L, 6.0])
        .show(ui, |ui| {
            ui.label("Undo levels");
            ui.add(crate::numbers::drag(ui, &mut d.undo_levels).range(0..=1000));
            ui.end_row();
            ui.label("Recent files kept");
            ui.add(crate::numbers::drag(ui, &mut d.recent_count).range(0..=30));
            ui.end_row();
            ui.label("When FEMOS starts");
            ui.vertical(|ui| {
                for s in Startup::ALL {
                    crate::theme::radio_value(ui, &mut d.startup, s, s.label());
                }
            });
            ui.end_row();
            ui.label("Unsaved imports");
            crate::theme::checkbox(
                ui,
                &mut d.ask_save_imported,
                "Ask to save imported models that were not edited",
            );
            ui.end_row();
            ui.label("After an analysis");
            crate::theme::checkbox(
                ui,
                &mut d.post.show_results_after_analyze,
                "Show the new results deformed and contoured",
            );
            ui.end_row();
            ui.label("Default contour vector");
            field(ui, &mut d.post.default_contour_vector, 220.0, "vector name");
            ui.end_row();
            ui.label("Default deformation vector");
            field(ui, &mut d.post.default_deform_vector, 220.0, "vector name");
            ui.end_row();
        });
    crate::update::preferences(ui, &mut d.update);
    ui.add_space(space::S);
    if ui.button("Restore defaults").clicked() {
        let company = Settings::company();
        d.undo_levels = company.undo_levels;
        d.recent_count = company.recent_count;
        d.startup = company.startup;
        d.ask_save_imported = company.ask_save_imported;
        d.update = company.update;
        d.tools = company.tools;
        d.post.show_results_after_analyze = company.post.show_results_after_analyze;
        d.post.default_contour_vector = company.post.default_contour_vector;
        d.post.default_deform_vector = company.post.default_deform_vector;
    }
    tool_defaults(ui, &mut d.tools);
}

/// The guide address and the defaults of the Connect and Fastener dialogs.
fn tool_defaults(ui: &mut egui::Ui, t: &mut crate::tools::settings::ToolSettings) {
    ui.add_space(space::S);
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
                    ui.add(crate::numbers::drag(ui, v).speed(0.01).range(0.0..=1e15));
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
                ui.add(crate::numbers::drag(ui, &mut t.hex_layers).range(1..=1000));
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
    ui.horizontal(|ui| {
        ui.strong(def.name);
        if let Some(badge) = def.maturity.badge() {
            let mark = egui::RichText::new(badge)
                .small()
                .color(ui.visuals().warn_fg_color);
            crate::solve::optional::explained(ui.label(mark), def.maturity);
        }
    });
    let found = setup::locate(d, &s.solve.solver_dirs, def);
    egui::Grid::new(("solver", def.key))
        .num_columns(2)
        .spacing([space::L, 3.0])
        .show(ui, |ui| {
            let entry = &mut d.solvers[i];
            ui.label("Executable");
            ui.horizontal(|ui| {
                field(ui, &mut entry.path, 400.0, "empty: search for it");
                if ui.button("Browse...").clicked() {
                    if let Some(p) = crate::filedialog::FileDialog::new()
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
    ui.add_space(space::S);
}

fn solvers(ui: &mut egui::Ui, d: &mut Settings, s: &mut AppState, forget: &mut Vec<String>) {
    let keys: Vec<&str> = s.solve.registry.iter().map(|x| x.key).collect();
    for key in keys {
        if sf_solve::optional_solver(key).is_none() {
            solver_block(ui, d, s, key, forget);
        }
    }
    for solver in s.solve.registry.optional() {
        crate::solve::optional::block(ui, d, s, solver, forget);
    }
    crate::gmsh::prefs::solver_block(ui, d, s, forget);
    ui.separator();
    ui.strong("Running analyses");
    // What the solver list is judged by, apart from what is being edited.
    let draft = d.clone();
    let a = &mut d.analysis;
    egui::Grid::new("analysis-settings")
        .num_columns(2)
        .spacing([space::L, 4.0])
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
                    if let Some(p) = crate::filedialog::FileDialog::new().pick_folder() {
                        a.scratch_folder = p.display().to_string();
                    }
                }
            });
            ui.end_row();
            ui.label("Job folders kept");
            ui.add(
                crate::numbers::drag(ui, &mut a.keep_jobs).custom_formatter(|v, _| {
                    if v == 0.0 {
                        "all".into()
                    } else {
                        format!("{v:.0}")
                    }
                }),
            );
            ui.end_row();
            ui.label("Jobs running at once");
            ui.add(crate::numbers::drag(ui, &mut a.parallel_jobs).range(1..=64));
            ui.end_row();
            ui.label("Time limit per job");
            ui.add(
                crate::numbers::drag(ui, &mut a.timeout_seconds).custom_formatter(|v, _| {
                    if v == 0.0 {
                        "none".into()
                    } else {
                        format!("{v:.0} s")
                    }
                }),
            );
            ui.end_row();
            ui.label("Solver of a new analysis");
            let maturity = s
                .solve
                .registry
                .get(&a.default_solver)
                .map_or(sf_solve::Maturity::Established, |x| x.def().maturity);
            let shown = crate::solve::optional::badged(ui, &a.default_solver, maturity);
            let combo = egui::ComboBox::from_id_salt("default-solver")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    crate::solve::optional::choices(ui, &draft, s, &mut a.default_solver);
                });
            crate::solve::optional::explained(combo.response, maturity);
            ui.end_row();
            ui.label("Solver log lines shown");
            ui.add(
                crate::numbers::drag(ui, &mut a.log_lines)
                    .speed(100.0)
                    .range(100..=2_000_000),
            );
            ui.end_row();
            ui.label("Solver working files");
            crate::theme::checkbox(
                ui,
                &mut a.keep_solver_files,
                "Keep them in the job folder after a good run",
            );
            ui.end_row();
            ui.label("Warnings");
            crate::theme::checkbox(
                ui,
                &mut a.ask_on_warnings,
                "Ask before running when the check warns",
            );
            ui.end_row();
            ui.label("Solver search");
            crate::theme::checkbox(
                ui,
                &mut a.search_elsewhere,
                "Also search parent folders and PATH",
            );
            ui.end_row();
            ui.label("New CalculiX analyses");
            crate::theme::checkbox(
                ui,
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
            crate::theme::checkbox(
                ui,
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
                        crate::numbers::drag(ui, &mut checks.calculix_min_buckling_modes)
                            .range(range),
                    );
                });
                crate::theme::checkbox(
                    ui,
                    &mut checks.calculix_request_min_modes,
                    "Request that many and report the lowest",
                );
                crate::theme::checkbox(
                    ui,
                    &mut checks.calculix_few_buckling_modes,
                    "Otherwise warn when fewer are asked for",
                );
            });
            ui.end_row();
            ui.label("Applied load versus reactions");
            ui.horizontal(|ui| {
                ui.label("Flag above");
                ui.add(
                    crate::numbers::drag(ui, &mut a.checks.equilibrium_tolerance_ppm)
                        .range(0..=1_000_000)
                        .suffix(" ppm"),
                )
                .on_hover_text("1000 ppm is 0.1 %; 0 turns the check off");
            });
            ui.end_row();
            ui.label("Closing with jobs running");
            crate::theme::checkbox(
                ui,
                &mut a.ask_before_closing_with_jobs,
                "Ask before cancelling them",
            );
            ui.end_row();
        });
    ui.weak("Off: only the paths above and the solvers folder beside FEMOS. On: a program planted in another folder could be found.");
    ui.add_space(space::XS);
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
    // One under the other: side by side they are wider than the dialog.
    ui.strong("Toolbars");
    crate::toolbars::preferences(ui, &mut d.toolbars);
    ui.add_space(space::M);
    ui.strong("Panes");
    crate::panes::chrome::preferences(ui, &mut d.chrome);
}

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    let Some(mut prefs) = s.prefs.take() else {
        return;
    };
    let (mut apply, mut close) = (false, false);
    let mut forget = Vec::new();
    let height = (ctx.content_rect().height() - 130.0).clamp(200.0, 470.0);
    let modal = crate::theme::modal(ctx, egui::Id::unique("preferences")).show(ctx, |ui| {
        ui.set_width((ui.ctx().content_rect().width() - 4.0 * space::XL).min(720.0));
        ui.heading("Preferences");
        ui.add_space(space::XS);
        crate::theme::tabs(
            ui,
            &mut prefs.tab,
            Tab::ALL.into_iter().map(|t| (t, t.label().to_string())),
        );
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
                if crate::theme::primary(ui, "OK").clicked() {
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
        if new.theme != s.settings.theme
            || new.appearance.follow_system != s.settings.appearance.follow_system
        {
            s.theme_override = None;
        }
        s.doc.undo_levels = new.undo_levels;
        new.safety.sanitise();
        let old = s.settings.clone();
        crate::script::record::preferences(s, "", &old, &new);
        s.settings = new;
        s.save_settings();
        s.apply_safety_settings();
        s.log.info("Preferences applied.");
    }
    if !(close || modal.should_close()) {
        s.prefs = Some(prefs);
    }
}
