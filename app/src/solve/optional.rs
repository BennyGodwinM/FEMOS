//! Optional solvers in the windows: their state in Preferences > Solvers, the
//! confirmed version probe, and the greyed entries of the solver lists.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui;
use sf_solve::{Maturity, OptionalSolver, OptionalState, Registry};

use super::{approve, setup};
use crate::settings::{Settings, SolverEntry};
use crate::state::AppState;
use crate::theme::tokens::space;

/// Longest a version probe may take.
const PROBE_LIMIT: Duration = Duration::from_secs(20);

/// A probe the user asked for, per solver key.
pub enum Probe {
    /// Waiting for the user to confirm that the program may run.
    Ask(PathBuf),
    Running(PathBuf, Receiver<Result<String, String>>),
    Failed(String),
}

/// Where `solver` stands with these settings. A version counts only for the
/// very file it was read from.
pub fn state(
    settings: &Settings,
    command_line: &[PathBuf],
    solver: &OptionalSolver,
) -> OptionalState {
    let config = setup::solver_config(settings, command_line, solver.key);
    let found = sf_solve::optional_state(solver, &config, None);
    let OptionalState::Found(path) = found else {
        return found;
    };
    let entry = settings.solvers.iter().find(|e| e.key == solver.key);
    let confirmed = setup::stamp(&path).is_ok_and(|(size, modified)| {
        setup::is_trusted(
            &settings.analysis.trusted,
            &setup::Found {
                path: path.clone(),
                how: setup::How::Configured,
                size,
                modified,
            },
        )
    });
    match entry.filter(|e| confirmed && !e.version.is_empty()) {
        Some(e) => OptionalState::Versioned(path, e.version.clone()),
        None => OptionalState::Found(path),
    }
}

/// The greyed line a solver list shows for a solver that cannot be chosen,
/// with what to do about it. `None` for one that can.
pub fn unavailable(
    settings: &Settings,
    command_line: &[PathBuf],
    solver: &OptionalSolver,
) -> Option<(String, &'static str)> {
    match (state(settings, command_line, solver), solver.translator) {
        (OptionalState::NotInstalled, _) => Some((
            format!("{} (not installed: how to get it)", solver.name),
            solver.how_to_get,
        )),
        (_, false) => Some((
            format!("{} (translator not yet available)", solver.name),
            "FEMOS can find this program but cannot write its input or read its results yet.",
        )),
        _ => None,
    }
}

/// A solver's name with its maturity badge, if it has one.
pub fn badged(ui: &egui::Ui, name: &str, maturity: Maturity) -> egui::WidgetText {
    let Some(badge) = maturity.badge() else {
        return name.into();
    };
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::TextFormat::simple(body, egui::Color32::PLACEHOLDER);
    job.append(name, 0.0, plain);
    let mut mark = egui::TextFormat::simple(small, ui.visuals().warn_fg_color);
    mark.background = ui.visuals().extreme_bg_color;
    mark.valign = egui::Align::Center;
    job.append(badge, space::S, mark);
    job.into()
}

/// Gives a widget naming a solver the reason for its badge.
pub fn explained(response: egui::Response, maturity: Maturity) -> egui::Response {
    match maturity.reason() {
        Some(reason) => response.on_hover_text(format!("Experimental: {reason}.")),
        None => response,
    }
}

/// What a solver list offers, as `(key, name)`, and what it only shows greyed,
/// as `(line, reason)`.
type Listed = (
    Vec<(&'static str, &'static str, Maturity)>,
    Vec<(String, &'static str)>,
);

fn listed(settings: &Settings, command_line: &[PathBuf], registry: &Registry) -> Listed {
    let usable = registry
        .iter()
        .filter(|def| {
            sf_solve::optional_solver(def.key)
                .and_then(|o| unavailable(settings, command_line, o))
                .is_none()
        })
        .map(|def| (def.key, def.name, def.maturity))
        .collect();
    let greyed = registry
        .optional()
        .iter()
        .filter_map(|solver| unavailable(settings, command_line, solver))
        .collect();
    (usable, greyed)
}

/// The entries of a solver list: the usable ones to choose from, the others
/// greyed with the reason on hover.
pub fn choices(ui: &mut egui::Ui, settings: &Settings, s: &AppState, chosen: &mut String) {
    let (usable, greyed) = listed(settings, &s.solve.solver_dirs, &s.solve.registry);
    for (key, name, maturity) in usable {
        let text = badged(ui, name, maturity);
        explained(ui.selectable_value(chosen, key.to_string(), text), maturity);
    }
    for (text, how) in greyed {
        ui.add_enabled_ui(false, |ui| ui.selectable_label(false, text))
            .inner
            .on_disabled_hover_text(how);
    }
}

fn entry_of<'a>(d: &'a mut Settings, solver: &OptionalSolver) -> &'a mut SolverEntry {
    let i = d
        .solvers
        .iter()
        .position(|e| e.key == solver.key)
        .unwrap_or_else(|| {
            d.solvers.push(SolverEntry::optional(solver));
            d.solvers.len() - 1
        });
    &mut d.solvers[i]
}

/// Records what a finished probe found: the user's yes (as for any solver), the
/// version and the SHA-256 of the file.
fn record(d: &mut Settings, solver: &OptionalSolver, path: &std::path::Path, version: String) {
    let Ok((size, modified)) = setup::stamp(path) else {
        return;
    };
    setup::trust(
        &mut d.analysis.trusted,
        &setup::Found {
            path: path.to_path_buf(),
            how: setup::How::Configured,
            size,
            modified,
        },
    );
    let hash = approve::sha256_file(path).unwrap_or_default();
    let entry = entry_of(d, solver);
    entry.version = version;
    entry.sha256 = hash;
}

fn poll(d: &mut Settings, s: &mut AppState, solver: &OptionalSolver) {
    let Some(Probe::Running(path, rx)) = s.solve.probes.get(solver.key) else {
        return;
    };
    let answer = match rx.try_recv() {
        Ok(a) => a,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Err("the probe stopped".to_string()),
    };
    let path = path.clone();
    match answer {
        Ok(version) => {
            s.solve.probes.remove(solver.key);
            record(d, solver, &path, version);
        }
        Err(e) => {
            s.solve.probes.insert(solver.key, Probe::Failed(e));
        }
    }
}

/// One optional solver in Preferences > Solvers.
pub fn block(
    ui: &mut egui::Ui,
    d: &mut Settings,
    s: &mut AppState,
    solver: &'static OptionalSolver,
    forget: &mut Vec<String>,
) {
    poll(d, s, solver);
    ui.strong(format!("{} (optional)", solver.name));
    let now = state(d, &s.solve.solver_dirs, solver);
    egui::Grid::new(("optional", solver.key))
        .num_columns(2)
        .spacing([space::L, 3.0])
        .show(ui, |ui| {
            let entry = entry_of(d, solver);
            ui.label("Executable");
            ui.horizontal(|ui| {
                let size = egui::vec2(400.0, ui.spacing().interact_size.y);
                ui.add_sized(
                    size,
                    egui::TextEdit::singleline(&mut entry.path).hint_text("empty: not installed"),
                );
                if ui.button("Browse...").clicked() {
                    if let Some(p) = crate::filedialog::FileDialog::new()
                        .add_filter("Programs", &["exe", "bat", "cmd"])
                        .pick_file()
                    {
                        entry.path = p.display().to_string();
                    }
                }
            });
            ui.end_row();
            ui.label("Version arguments");
            let size = egui::vec2(160.0, ui.spacing().interact_size.y);
            ui.add_sized(size, egui::TextEdit::singleline(&mut entry.probe_args));
            ui.end_row();
            if solver.translator {
                ui.label("Extra arguments");
                let size = egui::vec2(400.0, ui.spacing().interact_size.y);
                ui.add_sized(size, egui::TextEdit::singleline(&mut entry.extra_args));
                ui.end_row();
            }
            ui.label("State");
            let text = match &now {
                OptionalState::NotInstalled => "not installed".to_string(),
                OptionalState::Found(p) => format!("found at {}", p.display()),
                OptionalState::Versioned(p, v) => {
                    format!("version {v} at {}", p.display())
                }
            };
            ui.add(egui::Label::new(text).wrap());
            ui.end_row();
            if !solver.translator {
                ui.label("Translator");
                ui.label("not yet available: analyses cannot be run on it");
                ui.end_row();
            }
            match &now {
                OptionalState::NotInstalled => {
                    ui.label("How to get it");
                    ui.add(egui::Label::new(solver.how_to_get).wrap());
                    ui.end_row();
                }
                OptionalState::Found(path) | OptionalState::Versioned(path, _) => {
                    let path = path.clone();
                    ui.label("Check");
                    ui.vertical(|ui| check_row(ui, d, s, solver, &path));
                    ui.end_row();
                    if let OptionalState::Versioned(..) = now {
                        let entry = entry_of(d, solver);
                        ui.label("SHA-256 when confirmed");
                        ui.add(egui::Label::new(entry.sha256.clone()).wrap());
                        ui.end_row();
                        let shown = path.display().to_string();
                        ui.label("Allowed to run");
                        ui.horizontal(|ui| {
                            if forget.contains(&shown) {
                                ui.label("not any more");
                            } else {
                                ui.label("yes");
                                if ui.small_button("Forget").clicked() {
                                    forget.push(shown.clone());
                                }
                            }
                        });
                        ui.end_row();
                    }
                }
            }
        });
    ui.add_space(space::S);
}

fn check_row(
    ui: &mut egui::Ui,
    d: &mut Settings,
    s: &mut AppState,
    solver: &'static OptionalSolver,
    path: &std::path::Path,
) {
    match s.solve.probes.get(solver.key) {
        Some(Probe::Ask(asked)) if asked == path => {
            ui.add(
                egui::Label::new(format!(
                    "This runs {} and allows FEMOS to run it from now on.",
                    path.display()
                ))
                .wrap(),
            );
            ui.horizontal(|ui| {
                if ui.button("Run it and remember").clicked() {
                    let arguments = setup::split_arguments(&entry_of(d, solver).probe_args);
                    let (tx, rx) = std::sync::mpsc::channel();
                    let program = path.to_path_buf();
                    std::thread::spawn(move || {
                        // The window may have been closed meanwhile.
                        let _ = tx.send(sf_solve::probe(&program, &arguments, PROBE_LIMIT));
                    });
                    s.solve
                        .probes
                        .insert(solver.key, Probe::Running(path.to_path_buf(), rx));
                }
                if ui.button("Do not run").clicked() {
                    s.solve.probes.remove(solver.key);
                }
            });
        }
        Some(Probe::Running(..)) => {
            ui.label("asking the program for its version...");
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        other => {
            if let Some(Probe::Failed(e)) = other {
                ui.colored_label(ui.visuals().warn_fg_color, e);
            }
            if ui.button("Check version...").clicked() {
                s.solve
                    .probes
                    .insert(solver.key, Probe::Ask(path.to_path_buf()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_solver_that_is_not_installed_is_greyed_and_cannot_be_chosen() {
        let mut settings = Settings::default();
        for solver in sf_solve::OPTIONAL_SOLVERS {
            // A named program that is not there: not installed, whatever this
            // computer has.
            entry_of(&mut settings, solver).path = "no such folder/solver.exe".into();
        }
        let registry = Registry::builtin();
        let (usable, greyed) = listed(&settings, &[], &registry);
        assert!(usable.iter().any(|(key, ..)| *key == "mystran"));
        for solver in registry.optional() {
            assert!(
                usable.iter().all(|(key, ..)| *key != solver.key),
                "{} can be chosen",
                solver.name
            );
            assert!(greyed
                .iter()
                .any(|(line, reason)| line.starts_with(solver.name) && !reason.is_empty()));
        }
    }
}
