//! Gmsh in Preferences: its entry under Solvers, and the Meshing tab.

use super::{locate, Engine, GmshSettings};
use crate::settings::Settings;
use crate::solve::setup;
use crate::state::AppState;
use crate::theme::space;
use eframe::egui;
use sf_gmsh::{Options, ALGORITHMS_2D, ALGORITHMS_3D, RECOMBINATIONS};

/// Gmsh beside the solvers: its path, what would be run, and its state.
pub fn solver_block(
    ui: &mut egui::Ui,
    d: &mut Settings,
    s: &mut AppState,
    forget: &mut Vec<String>,
) {
    ui.strong("Gmsh (mesher and CAD import)");
    let found = locate(d, &s.solve.solver_dirs);
    egui::Grid::new("gmsh-program")
        .num_columns(2)
        .spacing([space::L, 3.0])
        .show(ui, |ui| {
            ui.label("Executable");
            ui.horizontal(|ui| {
                let size = egui::vec2(400.0, ui.spacing().interact_size.y);
                let edit = egui::TextEdit::singleline(&mut d.gmsh.executable)
                    .hint_text("empty: search for it");
                ui.add_sized(size, edit);
                if ui.button("Browse...").clicked() {
                    if let Some(p) = crate::filedialog::FileDialog::new()
                        .add_filter("Programs", &["exe"])
                        .pick_file()
                    {
                        d.gmsh.executable = p.display().to_string();
                    }
                }
                if ui
                    .button("Detect")
                    .on_hover_text("Forget the path set here and search again")
                    .clicked()
                {
                    d.gmsh.executable.clear();
                }
            });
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
                    ui.label(match super::version_of(s, f) {
                        Some(v) => format!("{v} ({} bytes)", f.size),
                        None => format!("not known until it is allowed; {} bytes", f.size),
                    });
                    ui.end_row();
                    ui.label("Allowed to run");
                    ui.horizontal(|ui| {
                        let path = f.path.display().to_string();
                        let allowed = setup::is_trusted(&s.settings.analysis.trusted, f)
                            && !forget.contains(&path);
                        ui.label(if allowed {
                            "yes"
                        } else if f.how.named_by_caller() {
                            "yes: its folder was named for this run"
                        } else {
                            "not yet: you are asked before the first run"
                        });
                        if allowed && ui.small_button("Forget").clicked() {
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

/// A choice whose first entry leaves it to Gmsh.
fn choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<T>,
    all: &[(T, &str)],
) {
    ui.label(label);
    let shown = value
        .and_then(|v| all.iter().find(|a| a.0 == v))
        .map_or("Gmsh default", |a| a.1);
    egui::ComboBox::from_id_salt(("gmsh", label))
        .width(220.0)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "Gmsh default");
            for &(v, name) in all {
                ui.selectable_value(value, Some(v), name);
            }
        });
    ui.end_row();
}

fn number(ui: &mut egui::Ui, label: &str, value: &mut Option<f64>, start: f64) {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut set = value.is_some();
        if crate::theme::checkbox(ui, &mut set, "set").changed() {
            *value = set.then_some(start);
        }
        match value {
            Some(v) => {
                ui.add(crate::numbers::drag(ui, v).speed(0.05).range(0.0..=1e12));
            }
            None => {
                ui.weak("Gmsh default");
            }
        }
    });
    ui.end_row();
}

fn count(ui: &mut egui::Ui, label: &str, value: &mut Option<u32>, start: u32) {
    let mut v = value.map(f64::from);
    number(ui, label, &mut v, f64::from(start));
    // Whole numbers only; a negative one cannot be typed.
    *value = v.map(|x| x.round() as u32);
}

fn mesh_options(ui: &mut egui::Ui, o: &mut Options) {
    let yes_no = [(true, "Yes"), (false, "No")];
    egui::Grid::new("gmsh-options")
        .num_columns(2)
        .spacing([space::L, 4.0])
        .show(ui, |ui| {
            choose(
                ui,
                "2D algorithm, triangles",
                &mut o.algorithm_tri,
                &ALGORITHMS_2D,
            );
            choose(
                ui,
                "2D algorithm, quadrilaterals",
                &mut o.algorithm_quad,
                &ALGORITHMS_2D,
            );
            choose(ui, "3D algorithm", &mut o.algorithm_3d, &ALGORITHMS_3D);
            choose(ui, "Recombination", &mut o.recombination, &RECOMBINATIONS);
            ui.label("Element order");
            crate::theme::checkbox(ui, &mut o.parabolic, "Parabolic (native surfaces)");
            ui.end_row();
            choose(
                ui,
                "Parabolic quadrilaterals and bricks",
                &mut o.serendipity,
                &[
                    (true, "Serendipity (8, 20 nodes)"),
                    (false, "Complete (9, 27 nodes)"),
                ],
            );
            number(ui, "Smallest size", &mut o.size_min, 1.0);
            number(ui, "Largest size", &mut o.size_max, 10.0);
            count(
                ui,
                "Elements per turn of curvature",
                &mut o.from_curvature,
                16,
            );
            number(ui, "Size growth ratio", &mut o.growth, 1.3);
            choose(ui, "Optimise tetrahedra", &mut o.optimize, &yes_no);
            choose(ui, "Optimise with Netgen", &mut o.optimize_netgen, &yes_no);
            count(ui, "Smoothing steps", &mut o.smoothing, 1);
            count(ui, "Threads", &mut o.threads, 4);
        });
    ui.label("Extra .geo lines, added to every script as written:");
    ui.add(
        egui::TextEdit::multiline(&mut o.extra_lines)
            .code_editor()
            .desired_rows(2)
            .desired_width(f32::INFINITY),
    );
}

fn healing(ui: &mut egui::Ui, g: &mut GmshSettings) {
    let h = &mut g.heal;
    ui.strong("CAD import healing (OpenCASCADE)");
    ui.horizontal_wrapped(|ui| {
        crate::theme::checkbox(ui, &mut h.fix_degenerated, "Fix degenerated");
        crate::theme::checkbox(ui, &mut h.fix_small_edges, "Fix small edges");
        crate::theme::checkbox(ui, &mut h.fix_small_faces, "Fix small faces");
        crate::theme::checkbox(ui, &mut h.sew_faces, "Sew faces");
        crate::theme::checkbox(ui, &mut h.make_solids, "Make solids");
    });
    egui::Grid::new("gmsh-heal")
        .num_columns(2)
        .spacing([space::L, 4.0])
        .show(ui, |ui| {
            number(ui, "Tolerance", &mut h.tolerance, 1e-6);
            ui.label("Scale");
            ui.add(
                crate::numbers::drag(ui, &mut h.scaling)
                    .speed(0.001)
                    .range(1e-9..=1e9),
            );
            ui.end_row();
            ui.label("Convert STEP and IGES units to");
            egui::ComboBox::from_id_salt("gmsh-unit")
                .selected_text(if h.target_unit.is_empty() {
                    "millimetres (default)".to_string()
                } else {
                    h.target_unit.clone()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut h.target_unit, String::new(), "millimetres (default)");
                    for unit in ["MM", "M", "INCH"] {
                        ui.selectable_value(&mut h.target_unit, unit.to_string(), unit);
                    }
                });
            ui.end_row();
        });
}

/// Preferences > Meshing.
pub fn meshing(ui: &mut egui::Ui, d: &mut Settings, s: &AppState) {
    let found = locate(d, &s.solve.solver_dirs);
    let g = &mut d.gmsh;
    ui.horizontal(|ui| {
        ui.label("Mesher for geometry");
        let shown = if found.is_ok() {
            g.engine
        } else {
            Engine::BuiltIn
        };
        if ui
            .add_enabled(
                found.is_ok(),
                crate::theme::Radio::new(shown == Engine::Gmsh, "Gmsh"),
            )
            .clicked()
        {
            g.engine = Engine::Gmsh;
        }
        if crate::theme::radio(ui, shown == Engine::BuiltIn, "Built-in").clicked() {
            g.engine = Engine::BuiltIn;
        }
        if ui.button("Restore defaults").clicked() {
            let executable = std::mem::take(&mut g.executable);
            *g = Settings::company().gmsh;
            g.executable = executable;
        }
    });
    if let Err(why) = &found {
        ui.weak(why.as_str());
    }
    ui.horizontal(|ui| {
        ui.label("Time limit of a Gmsh run");
        ui.add(
            crate::numbers::drag(ui, &mut g.time_limit_seconds).custom_formatter(|v, _| {
                if v == 0.0 {
                    "none".into()
                } else {
                    format!("{v:.0} s")
                }
            }),
        );
    });
    ui.separator();
    ui.strong("Gmsh meshing options");
    mesh_options(ui, &mut g.options);
    ui.add_space(space::M);
    healing(ui, g);
    ui.add_space(space::M);
    ui.weak("The built-in mesher's choices are on the meshing forms and in Geometry Options.");
}
