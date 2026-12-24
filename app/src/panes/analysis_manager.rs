//! The Analysis Manager window, after FEMAP's Analysis Set Manager: the tree of
//! analyses, their setup and solution method, the extra deck text, the deck as
//! it will be written, and the jobs with their output. The work behind it is in
//! `solve/`.

use crate::entity::{analysis_kind_name, EntityRef, Kind};
use crate::solve::{self, forms, optional, setup, State};
use crate::state::AppState;
use crate::theme::space;
use crate::theme::{rgb, Palette};
use eframe::egui::{self, RichText};
use sf_model::validate::EntityKind;
use sf_model::{Analysis, AnalysisKind, Id, MassFormulation, Model, Subcase};
use sf_solve::{
    AnalysisFamily, AnalysisType, Availability, Issue, MethodField, MethodOption, Severity,
    SolverDef, Stream,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tab {
    #[default]
    Setup,
    Functions,
    Text,
    Preview,
    Jobs,
}

struct Preview {
    key: (u64, Id, crate::interop::ExportSettings, bool),
    lines: Vec<String>,
    warnings: Vec<String>,
    error: Option<String>,
}

#[derive(Default)]
pub struct PaneState {
    pub open: bool,
    pub tab: Tab,
    pub selected: Option<Id>,
    /// Ticked for "Analyze multiple".
    pub checked: BTreeSet<Id>,
    /// The job whose log is shown.
    pub job: Option<u64>,
    /// Findings of the last check, with the analysis they are about.
    pub issues: Option<(Id, Vec<Issue>)>,
    preview: Option<Preview>,
    new_param: (String, String),
    new_extra: (String, String),
    /// The function shown on the Functions tab.
    pub function: Option<Id>,
    /// Whether the list of every analysis type, with reasons, is open.
    pub show_types: bool,
}

/// The prefixes `Analysis::extra_lines` uses to say where a line goes.
const PREFIXES: [&str; 3] = ["EXEC:", "CASE:", "MODEL:"];
/// The forced setting that must be seen.
const EQUATION_THREADS: &str = "CCX_NPROC_EQUATION_SOLVER";

fn in_group(line: &str, prefix: &str) -> bool {
    if prefix.is_empty() {
        !PREFIXES.iter().any(|p| line.starts_with(p))
    } else {
        line.starts_with(prefix)
    }
}

/// The lines of one group, without their prefix, as one text.
pub fn group_text(lines: &[String], prefix: &str) -> String {
    let own: Vec<&str> = lines
        .iter()
        .filter(|l| in_group(l, prefix))
        .map(|l| &l[prefix.len()..])
        .collect();
    own.join("\n")
}

/// Replaces one group by the lines of `text`, leaving the others as they were.
pub fn set_group(lines: &mut Vec<String>, prefix: &str, text: &str) {
    let at = lines
        .iter()
        .position(|l| in_group(l, prefix))
        .unwrap_or(lines.len());
    lines.retain(|l| !in_group(l, prefix));
    let at = at.min(lines.len());
    let new: Vec<String> = if text.is_empty() {
        Vec::new()
    } else {
        text.split('\n').map(|l| format!("{prefix}{l}")).collect()
    };
    lines.splice(at..at, new);
}

/// The method choices the solver reports that bear on this kind of analysis.
pub fn methods_for<'a>(
    def: &'a SolverDef,
    kind: &AnalysisKind,
    field: MethodField,
) -> Vec<&'a MethodOption> {
    let family = AnalysisFamily::of(kind);
    def.methods
        .iter()
        .filter(|m| m.field == field && m.families.contains(&family))
        .collect()
}

/// Why a choice cannot be made; `None` when it can.
pub fn unavailable(a: Availability) -> Option<String> {
    match a {
        Availability::Available => None,
        Availability::NeedsOtherBuild(why) => Some(format!("needs another build: {why}")),
        Availability::NotOffered(why) => Some(format!("not offered: {why}")),
    }
}

/// The row that shows the thread count held for the SPOOLES factorisation.
pub fn forced_threads(a: &Analysis) -> (String, bool) {
    if !a.solution.allow_multithreaded_spooles {
        return (
            "SPOOLES factorisation threads: 1 (forced: the bundled CalculiX can return wrong displacements with more)".into(),
            false,
        );
    }
    let set = a
        .solution
        .extra
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(EQUATION_THREADS))
        .map(|(_, v)| v.trim().to_string());
    let n = set.unwrap_or_else(|| {
        a.solution
            .threads
            .filter(|&n| n > 0)
            .unwrap_or(1)
            .to_string()
    });
    let risky = n.parse::<u32>().map_or(true, |x| x > 1);
    let note = if risky {
        " (the bundled CalculiX can return wrong displacements)"
    } else {
        ""
    };
    (
        format!("SPOOLES factorisation threads: {n}, allowed by you{note}"),
        risky,
    )
}

fn app_kind(k: EntityKind) -> Kind {
    match k {
        EntityKind::CoordSystem => Kind::CoordSys,
        EntityKind::Node => Kind::Node,
        EntityKind::Element => Kind::Element,
        EntityKind::Property => Kind::Property,
        EntityKind::Material => Kind::Material,
        EntityKind::LoadSet => Kind::LoadSet,
        EntityKind::LoadCombination => Kind::LoadCombination,
        EntityKind::ConstraintSet => Kind::ConstraintSet,
        EntityKind::Group => Kind::Group,
        EntityKind::Analysis => Kind::Analysis,
    }
}

fn set_name(m: &Model, id: Option<Id>, loads: bool) -> String {
    let Some(id) = id else {
        return "0..None".into();
    };
    use crate::entity::shown_title;
    let title = if !loads {
        shown_title(m, Kind::ConstraintSet, id)
    } else if m.load_sets.contains_key(&id) {
        shown_title(m, Kind::LoadSet, id)
    } else {
        shown_title(m, Kind::LoadCombination, id)
    };
    if title.is_empty() {
        format!("{id}..(does not exist)")
    } else {
        format!("{id}..{title}")
    }
}

fn set_combo(
    ui: &mut egui::Ui,
    salt: (&str, usize),
    value: &mut Option<Id>,
    m: &Model,
    loads: bool,
) {
    egui::ComboBox::from_id_salt(salt)
        .width(230.0)
        .truncate()
        .selected_text(set_name(m, *value, loads))
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "0..None");
            let ids: Vec<Id> = if loads {
                m.load_sets
                    .keys()
                    .chain(m.load_combinations.keys())
                    .copied()
                    .collect()
            } else {
                m.constraint_sets.keys().copied().collect()
            };
            for id in ids {
                ui.selectable_value(value, Some(id), set_name(m, Some(id), loads));
            }
        });
}

fn heading(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.add_space(space::XS);
    let width = ui.available_width();
    let height = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let radius = crate::theme::radii(ui.ctx()).sm;
    ui.painter().rect_filled(rect, radius, rgb(p.caption));
    ui.painter().text(
        egui::pos2(rect.left() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::TextStyle::Body.resolve(ui.style()),
        rgb(p.caption_text),
    );
}

fn note(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text.into()).weak().small()).wrap());
}

fn outputs_text(a: &Analysis) -> String {
    let o = a.outputs;
    let names: Vec<&str> = [
        (o.displacement, "Displacement"),
        (o.constraint_forces, "Reactions"),
        (o.applied_loads, "Applied loads"),
        (o.stress, "Stress"),
        (o.strain, "Strain"),
        (o.element_forces, "Forces"),
        (o.strain_energy, "Strain energy"),
        (o.grid_point_forces, "Grid point forces"),
    ]
    .into_iter()
    .filter_map(|(on, n)| on.then_some(n))
    .collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

fn method_text(a: &Analysis) -> String {
    let s = &a.solution;
    let mut parts = Vec::new();
    parts.extend(s.equation_solver.clone());
    parts.extend(s.eigen_method.clone());
    parts.extend(s.threads.map(|n| format!("{n} threads")));
    parts.extend(s.mass.map(|m| format!("{m:?} mass")));
    parts.extend(s.extra.iter().map(|(k, v)| format!("{k}={v}")));
    if parts.is_empty() {
        "solver default".into()
    } else {
        parts.join(", ")
    }
}

/// The tree of analyses on the left.
fn tree(ui: &mut egui::Ui, s: &mut AppState) {
    let m = &s.doc.model;
    let pane = &mut s.solve.pane;
    if m.analyses.is_empty() {
        ui.weak("No analyses. Press New.");
    }
    for a in m.analyses.values() {
        let id = ui.make_persistent_id(("am-analysis", a.id));
        let open = pane.selected == Some(a.id);
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open)
            .show_header(ui, |ui| {
                let mut ticked = pane.checked.contains(&a.id);
                if ui
                    .add(crate::theme::Check::new(&mut ticked, ""))
                    .on_hover_text("Include in Analyze multiple")
                    .changed()
                {
                    if ticked {
                        pane.checked.insert(a.id);
                    } else {
                        pane.checked.remove(&a.id);
                    }
                }
                if ui
                    .selectable_label(
                        open,
                        format!(
                            "{}..{}",
                            a.id,
                            if a.title.trim().is_empty() {
                                crate::entity::analysis_kind_name(&a.kind)
                            } else {
                                &a.title
                            }
                        ),
                    )
                    .clicked()
                {
                    pane.selected = Some(a.id);
                }
            })
            .body(|ui| {
                match s.solve.registry.get(&a.solver).map(|x| x.def()) {
                    Some(def) => {
                        let text = format!("Solver: {}", def.name);
                        let text = optional::badged(ui, &text, def.maturity);
                        optional::explained(ui.label(text), def.maturity);
                    }
                    None => {
                        ui.label(format!("Solver: {} (unknown)", a.solver));
                    }
                }
                ui.label(format!("Type: {}", analysis_kind_name(&a.kind)));
                for c in &a.subcases {
                    ui.label(format!(
                        "Subcase {}{}{}",
                        c.id,
                        if c.title.is_empty() { "" } else { ": " },
                        c.title
                    ));
                    ui.indent(("am-sub", a.id, c.id), |ui| {
                        ui.label(format!("Loads: {}", set_name(m, c.load_set, true)));
                        ui.label(format!(
                            "Constraints: {}",
                            set_name(m, c.constraint_set, false)
                        ));
                        if c.mpc_set.is_some() {
                            ui.label(format!("Equations: {}", set_name(m, c.mpc_set, false)));
                        }
                        if c.temperature_set.is_some() {
                            ui.label(format!(
                                "Temperatures: {}",
                                set_name(m, c.temperature_set, true)
                            ));
                        }
                    });
                }
                ui.label(format!("Output: {}", outputs_text(a)));
                ui.label(format!("Method: {}", method_text(a)));
                if !a.extra_lines.is_empty() {
                    ui.label(format!("Extra deck lines: {}", a.extra_lines.len()));
                }
            });
    }
}

fn general(ui: &mut egui::Ui, p: &Palette, s: &mut AppState, a: &mut Analysis) {
    let mut show_types = s.solve.pane.show_types;
    heading(ui, p, "General");
    egui::Grid::new("am-general")
        .num_columns(2)
        .spacing([space::M, 4.0])
        .show(ui, |ui| {
            ui.label("Title");
            ui.add(egui::TextEdit::singleline(&mut a.title).desired_width(230.0));
            ui.end_row();
            ui.label("Solver");
            let chosen = s.solve.registry.get(&a.solver).map(|x| x.def());
            let maturity = chosen.map_or(sf_solve::Maturity::Established, |d| d.maturity);
            let name = chosen.map_or(a.solver.as_str(), |d| d.name);
            let shown = optional::badged(ui, name, maturity);
            let combo = egui::ComboBox::from_id_salt("am-solver")
                .width(230.0)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    optional::choices(ui, &s.settings, s, &mut a.solver);
                });
            optional::explained(combo.response, maturity);
            ui.end_row();
            ui.label("Analysis type");
            let def = s.solve.registry.get(&a.solver).map(|x| x.def());
            egui::ComboBox::from_id_salt("am-type")
                .width(230.0)
                .height(420.0)
                .selected_text(AnalysisType::of(a).label())
                .show_ui(ui, |ui| forms::type_list(ui, def, a, false));
            ui.end_row();
        });
    let def = s.solve.registry.get(&a.solver).map(|x| x.def());
    crate::theme::checkbox(ui, &mut show_types, "Show what this solver runs");
    if show_types {
        forms::type_list(ui, def, a, true);
    }
    if let Some(why) = forms::refusal(AnalysisType::of(a), def) {
        ui.colored_label(ui.visuals().warn_fg_color, format!("Not available: {why}."));
    }
    forms::settings(ui, &s.doc.model, a);
    s.solve.pane.show_types = show_types;
}

fn subcases(ui: &mut egui::Ui, p: &Palette, s: &AppState, a: &mut Analysis) {
    heading(ui, p, "Subcases and boundary conditions");
    let m = &s.doc.model;
    let mut remove = None;
    for (i, c) in a.subcases.iter_mut().enumerate() {
        egui::Grid::new(("am-subcase", i))
            .num_columns(2)
            .spacing([space::M, 3.0])
            .show(ui, |ui| {
                ui.strong(format!("Subcase {}", c.id));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut c.title)
                            .desired_width(160.0)
                            .hint_text("title"),
                    );
                    if ui.button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
                ui.end_row();
                ui.label("Load set / combination");
                set_combo(ui, ("am-load", i), &mut c.load_set, m, true);
                ui.end_row();
                ui.label("Constraint set");
                set_combo(ui, ("am-spc", i), &mut c.constraint_set, m, false);
                ui.end_row();
                ui.label("Equations (MPC) from");
                set_combo(ui, ("am-mpc", i), &mut c.mpc_set, m, false);
                ui.end_row();
                ui.label("Temperatures");
                set_combo(ui, ("am-temp", i), &mut c.temperature_set, m, true);
                ui.end_row();
            });
    }
    if let Some(i) = remove {
        a.subcases.remove(i);
    }
    if ui.button("Add subcase").clicked() {
        let id = a
            .subcases
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let (load_set, constraint_set) = (s.doc.active.load_set, s.doc.active.constraint_set);
        a.subcases.push(Subcase {
            id,
            load_set,
            constraint_set,
            ..Subcase::default()
        });
    }
    heading(ui, p, "Output requests (all subcases)");
    let o = &mut a.outputs;
    egui::Grid::new("am-outputs")
        .num_columns(2)
        .spacing([space::XL, 2.0])
        .show(ui, |ui| {
            crate::theme::checkbox(ui, &mut o.displacement, "Displacements");
            crate::theme::checkbox(
                ui,
                &mut o.constraint_forces,
                "Reactions (constraint forces)",
            );
            ui.end_row();
            crate::theme::checkbox(ui, &mut o.stress, "Stresses");
            crate::theme::checkbox(ui, &mut o.strain, "Strains");
            ui.end_row();
            crate::theme::checkbox(ui, &mut o.element_forces, "Element forces");
            crate::theme::checkbox(ui, &mut o.applied_loads, "Applied loads");
            ui.end_row();
            crate::theme::checkbox(ui, &mut o.strain_energy, "Strain energy");
            crate::theme::checkbox(ui, &mut o.grid_point_forces, "Grid point forces (freebody)");
            ui.end_row();
        });
}

/// One group of exclusive choices: the solver default, then every option the
/// solver reports, the unavailable ones greyed with the reason.
fn choices(ui: &mut egui::Ui, title: &str, options: &[&MethodOption], value: &mut Option<String>) {
    if options.is_empty() {
        return;
    }
    ui.strong(title);
    if crate::theme::radio(ui, value.is_none(), "Solver default").clicked() {
        *value = None;
    }
    for o in options {
        let why = unavailable(o.availability);
        let on = value.as_deref() == Some(o.value);
        let r = ui.add_enabled(why.is_none() || on, crate::theme::Radio::new(on, o.label));
        if r.clicked() {
            *value = Some(o.value.to_string());
        }
        ui.indent(o.value, |ui| {
            note(ui, o.description);
            if let Some(why) = why {
                note(ui, format!("Unavailable, {why}."));
            }
        });
    }
    if let Some(v) = value
        .clone()
        .filter(|v| !options.iter().any(|o| o.value == v))
    {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("\"{v}\" is set but not offered here."),
        );
        if ui.button("Use the solver default").clicked() {
            *value = None;
        }
    }
}

/// "Shell elements for CalculiX".
fn shell_choice(ui: &mut egui::Ui, solution: &mut sf_model::SolutionOptions, preferred: bool) {
    ui.strong("Shell elements for CalculiX");
    let mut quadratic = solution.quadratic_shells.unwrap_or(preferred);
    let before = quadratic;
    crate::theme::radio_value(ui, &mut quadratic, false, "As modelled");
    crate::theme::radio_value(
        ui,
        &mut quadratic,
        true,
        "Promote linear shells to quadratic (S8R, S6) for the solve",
    );
    if quadratic != before {
        solution.quadratic_shells = Some(quadratic);
    }
    note(
        ui,
        "Linear S4 and S3 shells are far too stiff in CalculiX. Promotion solves a copy with midside nodes and brings the results back to your nodes; the model is not changed.",
    );
    ui.add_space(space::XS);
}

/// Name and value pairs, edited in place and passed through as written.
fn pairs(
    ui: &mut egui::Ui,
    salt: &str,
    map: &mut std::collections::BTreeMap<String, String>,
    new: &mut (String, String),
) {
    let mut remove = None;
    egui::Grid::new(salt)
        .num_columns(3)
        .spacing([space::S, 3.0])
        .show(ui, |ui| {
            for (name, value) in map.iter_mut() {
                ui.label(name);
                ui.add(egui::TextEdit::singleline(value).desired_width(130.0));
                if ui.small_button("Remove").clicked() {
                    remove = Some(name.clone());
                }
                ui.end_row();
            }
            let height = ui.spacing().interact_size.y;
            ui.add_sized(
                [180.0, height],
                egui::TextEdit::singleline(&mut new.0).hint_text("name"),
            );
            ui.add_sized(
                [130.0, height],
                egui::TextEdit::singleline(&mut new.1).hint_text("value"),
            );
            if ui
                .add_enabled(!new.0.trim().is_empty(), egui::Button::new("Add").small())
                .clicked()
            {
                map.insert(new.0.trim().to_string(), new.1.clone());
                *new = Default::default();
            }
            ui.end_row();
        });
    if let Some(name) = remove {
        map.remove(&name);
    }
}

fn solution(ui: &mut egui::Ui, p: &Palette, s: &mut AppState, a: &mut Analysis) {
    heading(ui, p, "Solution method");
    let Some(solver) = s.solve.registry.get(&a.solver) else {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Choose a solver to see its methods.",
        );
        return;
    };
    let def = solver.def();
    let kind = a.kind.clone();
    if !def.analyses.contains(&AnalysisFamily::of(&kind)) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{} cannot run this analysis type.", def.name),
        );
    }
    if def.key == "calculix" {
        let (text, risky) = forced_threads(a);
        let colour = if risky {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().warn_fg_color
        };
        ui.add(egui::Label::new(RichText::new(text).color(colour).strong()).wrap());
        ui.add_space(space::XS);
    }
    if def.key == "calculix" {
        shell_choice(ui, &mut a.solution, s.settings.analysis.quadratic_shells);
    }
    let kinds: std::collections::HashSet<_> =
        s.doc.model.elements.values().map(|e| e.kind).collect();
    ui.strong("Element formulation");
    let shown = crate::solve::formulation::choices(ui, def.key, &mut a.solution.elements, |k| {
        kinds.contains(&k)
            || (def.key == "mystran"
                && k == sf_model::ElementKind::Hexa8
                && kinds.contains(&sf_model::ElementKind::Penta6))
    });
    if !shown {
        note(ui, "The elements of this model have one formulation each.");
    }
    ui.add_space(space::XS);
    choices(
        ui,
        "Equation solver",
        &methods_for(def, &kind, MethodField::EquationSolver),
        &mut a.solution.equation_solver,
    );
    choices(
        ui,
        "Eigenvalue method",
        &methods_for(def, &kind, MethodField::EigenMethod),
        &mut a.solution.eigen_method,
    );

    for o in methods_for(def, &kind, MethodField::Threads) {
        ui.strong(o.label);
        let why = unavailable(o.availability);
        ui.add_enabled_ui(why.is_none() || a.solution.threads.is_some(), |ui| {
            ui.horizontal(|ui| {
                let mut default = a.solution.threads.is_none();
                if crate::theme::checkbox(ui, &mut default, "Solver default").changed() {
                    a.solution.threads = (!default).then_some(4);
                }
                if let Some(n) = &mut a.solution.threads {
                    ui.add(
                        crate::numbers::drag(ui, n)
                            .range(1..=256)
                            .suffix(" threads"),
                    );
                }
            });
        });
        note(ui, o.description);
        if let Some(why) = why {
            note(ui, format!("Unavailable, {why}."));
        }
    }

    let mass = methods_for(def, &kind, MethodField::Mass);
    if !mass.is_empty() {
        ui.strong("Mass formulation");
        crate::theme::radio_value(ui, &mut a.solution.mass, None, "Solver default");
        for o in mass {
            let value = if o.value == "coupled" {
                MassFormulation::Coupled
            } else {
                MassFormulation::Lumped
            };
            let why = unavailable(o.availability);
            let on = a.solution.mass == Some(value);
            if ui
                .add_enabled(why.is_none() || on, crate::theme::Radio::new(on, o.label))
                .clicked()
            {
                a.solution.mass = Some(value);
            }
            ui.indent(o.label, |ui| {
                note(ui, o.description);
                if let Some(why) = why {
                    note(ui, format!("Unavailable, {why}."));
                }
            });
        }
    }

    let switches = methods_for(def, &kind, MethodField::Extra);
    if !switches.is_empty() {
        ui.strong("Other choices");
        for o in switches {
            let Some((name, value)) = o.value.split_once('=') else {
                continue;
            };
            let why = unavailable(o.availability);
            let mut on = a.solution.extra.get(name).is_some_and(|v| v == value);
            if ui
                .add_enabled(
                    why.is_none() || on,
                    crate::theme::Check::new(&mut on, o.label),
                )
                .changed()
            {
                if on {
                    a.solution.extra.insert(name.to_string(), value.to_string());
                } else {
                    a.solution.extra.remove(name);
                }
            }
            ui.indent(o.value, |ui| {
                note(ui, o.description);
                if let Some(why) = why {
                    note(ui, format!("Unavailable, {why}."));
                }
            });
        }
    }

    if def.key == "calculix" {
        crate::theme::checkbox(
            ui,
            &mut a.solution.allow_multithreaded_spooles,
            sf_solve::ALLOW_SPOOLES_LABEL,
        );
    }

    ui.add_space(space::XS);
    let calculix = def.dialect == sf_model::Dialect::CalculiX;
    ui.strong(if calculix {
        "Environment variables for the run"
    } else {
        "Extra PARAM values of the method"
    });
    pairs(
        ui,
        "am-extra",
        &mut a.solution.extra,
        &mut s.solve.pane.new_extra,
    );
    if !calculix {
        ui.strong("PARAM cards of the analysis (these win)");
        pairs(ui, "am-params", &mut a.params, &mut s.solve.pane.new_param);
    }
}

/// The extra deck text, group by group.
fn deck_text(ui: &mut egui::Ui, p: &Palette, s: &AppState, a: &mut Analysis) {
    let calculix = s
        .solve
        .registry
        .get(&a.solver)
        .is_some_and(|x| x.def().dialect == sf_model::Dialect::CalculiX);
    let groups: &[(&str, &str, &str)] = if calculix {
        &[
            (
                "MODEL:",
                "Model keyword lines",
                "Written once, before the first *STEP.",
            ),
            ("", "Step keyword lines", "Written inside the last *STEP."),
        ]
    } else {
        &[
            (
                "EXEC:",
                "Executive control",
                "Written before CEND. A SOL line here replaces the generated one.",
            ),
            ("CASE:", "Case control", "Written above the subcases."),
            ("", "Bulk data", "Written before ENDDATA."),
        ]
    };
    note(ui, "Your text is written into the deck exactly as typed. Lines without a section are bulk data for MYSTRAN and step lines for CalculiX.");
    for (prefix, title, where_) in groups {
        heading(ui, p, title);
        note(ui, *where_);
        let before = group_text(&a.extra_lines, prefix);
        let mut text = before.clone();
        egui::ScrollArea::vertical()
            .id_salt(("am-text", *title))
            .max_height(120.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(5),
                );
            });
        if text != before {
            set_group(&mut a.extra_lines, prefix, &text);
        }
    }
    let used: Vec<&str> = groups.iter().map(|g| g.0).collect();
    let other = a
        .extra_lines
        .iter()
        .filter(|l| !used.iter().any(|p| in_group(l, p)))
        .count();
    if other > 0 {
        note(
            ui,
            format!("{other} line(s) meant for the other solver family are kept and not written."),
        );
    }
}

fn monospace_lines(
    ui: &mut egui::Ui,
    salt: &str,
    count: usize,
    bottom: bool,
    line: impl Fn(&mut egui::Ui, usize),
) {
    let height = ui.text_style_height(&egui::TextStyle::Monospace);
    egui::ScrollArea::both()
        .id_salt(salt)
        .auto_shrink([false, false])
        .stick_to_bottom(bottom)
        .show_rows(ui, height, count, |ui, range| {
            for i in range {
                line(ui, i);
            }
        });
}

fn preview(ui: &mut egui::Ui, s: &mut AppState, id: Id) {
    let key = (
        s.doc.revision(),
        id,
        s.settings.export.clone(),
        s.settings.analysis.quadratic_shells,
    );
    if s.solve.pane.preview.as_ref().is_none_or(|c| c.key != key) {
        let made = s
            .doc
            .model
            .analyses
            .get(&id)
            .map(|a| setup::deck(&s.solve.registry, &s.doc.model, a, &s.settings));
        s.solve.pane.preview = made.map(|made| match made {
            Ok(d) => Preview {
                key,
                lines: d.text.lines().map(String::from).collect(),
                warnings: d.warnings,
                error: None,
            },
            Err(e) => Preview {
                key,
                lines: Vec::new(),
                warnings: Vec::new(),
                error: Some(e),
            },
        });
    }
    let Some(c) = &s.solve.pane.preview else {
        return;
    };
    if let Some(e) = &c.error {
        ui.colored_label(
            ui.visuals().error_fg_color,
            format!("The deck cannot be written: {e}"),
        );
        return;
    }
    ui.label(format!(
        "{} lines, exactly as they will be written.",
        c.lines.len()
    ));
    for w in c.warnings.iter().take(6) {
        ui.colored_label(ui.visuals().warn_fg_color, w);
    }
    ui.separator();
    monospace_lines(ui, "am-preview", c.lines.len(), false, |ui, i| {
        ui.add(egui::Label::new(RichText::new(&c.lines[i]).monospace()).extend());
    });
}

fn state_colour(ui: &egui::Ui, state: State) -> egui::Color32 {
    match state {
        State::Failed => ui.visuals().error_fg_color,
        State::Cancelled | State::AskProgram | State::AskWarnings => ui.visuals().warn_fg_color,
        State::Done => crate::theme::rgb(crate::theme::current(ui.ctx()).p.success),
        _ => ui.visuals().text_color(),
    }
}

fn job_list(ui: &mut egui::Ui, s: &mut AppState) {
    if s.solve.jobs.is_empty() {
        ui.weak("No jobs in this session.");
    }
    for j in s.solve.jobs.iter().rev() {
        let text = format!(
            "{} ({})\n{}, {:.1} s",
            j.title,
            j.solver,
            j.state.label(),
            j.time().as_secs_f64()
        );
        let on = s.solve.pane.job == Some(j.id);
        let colour = state_colour(ui, j.state);
        if ui
            .selectable_label(on, RichText::new(text).color(colour))
            .clicked()
        {
            s.solve.pane.job = Some(j.id);
        }
    }
}

fn job_view(ui: &mut egui::Ui, s: &mut AppState) {
    let shown = s
        .solve
        .pane
        .job
        .or_else(|| s.solve.jobs.last().map(|j| j.id));
    let Some(j) = s.solve.jobs.iter().find(|j| Some(j.id) == shown) else {
        ui.weak("Press Analyze to run one.");
        return;
    };
    let mut cancel = false;
    let mut folder_error = None;
    ui.horizontal(|ui| {
        ui.strong(format!("{} on {}", j.title, j.solver));
        ui.colored_label(state_colour(ui, j.state), j.state.label());
        ui.label(format!("elapsed {:.1} s", j.time().as_secs_f64()));
        if let Some(pid) = j.pid.filter(|_| j.state == State::Running) {
            ui.weak(format!("process {pid}"));
        }
        cancel = ui
            .add_enabled(!j.state.finished(), egui::Button::new("Cancel job"))
            .clicked();
        if let Some(folder) = &j.folder {
            if ui.button("Open job folder").clicked() {
                if let Err(e) = crate::filedialog::show_folder(folder) {
                    folder_error = Some(format!("Cannot open the job folder: {e}"));
                }
            }
        }
    });
    if let Some(folder) = &j.folder {
        ui.add(egui::Label::new(RichText::new(folder.display().to_string()).weak()).wrap());
    }
    if !j.errors.is_empty() {
        egui::ScrollArea::vertical()
            .id_salt("am-errors")
            .max_height(110.0)
            .show(ui, |ui| {
                for e in &j.errors {
                    ui.add(
                        egui::Label::new(RichText::new(e).color(ui.visuals().error_fg_color))
                            .wrap(),
                    );
                }
            });
    }
    if !j.warnings.is_empty() {
        egui::CollapsingHeader::new(format!("{} warning(s)", j.warnings.len()))
            .id_salt("am-warnings")
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("am-warning-list")
                    .max_height(110.0)
                    .show(ui, |ui| {
                        for w in &j.warnings {
                            ui.add(egui::Label::new(w).wrap());
                        }
                    });
            });
    }
    if let (Some(end), Some(t)) = (j.end_time, j.reached) {
        if j.state == State::Running && end > 0.0 {
            let text = format!(
                "increment {}, time {} of {}",
                j.increment.unwrap_or(0),
                crate::entity::num(t),
                crate::entity::num(end)
            );
            let fill = ui.visuals().selection.stroke.color;
            let done = (t / end).clamp(0.0, 1.0) as f32;
            ui.add(egui::ProgressBar::new(done).fill(fill).text(text));
        }
    } else if let Some(n) = j.increment.filter(|_| j.state == State::Running) {
        ui.label(format!("increment {n}"));
    }
    ui.separator();
    if j.dropped > 0 {
        ui.weak(format!(
            "{} earlier line(s) are only in the job folder.",
            j.dropped
        ));
    }
    monospace_lines(ui, "am-log", j.log.len(), true, |ui, i| {
        let Some((stream, line)) = j.log.get(i) else {
            return;
        };
        let mut text = RichText::new(line).monospace();
        if *stream == Stream::Err {
            text = text.color(ui.visuals().warn_fg_color);
        }
        ui.add(egui::Label::new(text).extend());
    });
    let id = j.id;
    if cancel {
        solve::cancel(s, id);
    }
    if let Some(e) = folder_error {
        s.log.error(e);
    }
}

fn issues(ui: &mut egui::Ui, s: &mut AppState) {
    let Some((id, list)) = &s.solve.pane.issues else {
        return;
    };
    let errors = list
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .count();
    let mut close = false;
    let mut pick = None;
    ui.horizontal(|ui| {
        ui.strong(format!(
            "Check of analysis {id}: {errors} error(s), {} warning(s)",
            list.len() - errors
        ));
        close = ui.small_button("Clear").clicked();
    });
    egui::ScrollArea::vertical()
        .id_salt("am-issues")
        .max_height(90.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for i in list {
                let (word, colour) = match i.severity {
                    Severity::Error => ("Error", ui.visuals().error_fg_color),
                    Severity::Warning => ("Warning", ui.visuals().warn_fg_color),
                };
                let text = RichText::new(format!("{word}: {i}")).color(colour);
                match i.entity {
                    Some(e) => {
                        if ui
                            .selectable_label(false, text)
                            .on_hover_text("Select it")
                            .clicked()
                        {
                            pick = Some(EntityRef::new(app_kind(e.kind), e.id));
                        }
                    }
                    None => {
                        ui.add(egui::Label::new(text).wrap());
                    }
                }
            }
        });
    if close {
        s.solve.pane.issues = None;
    }
    if let Some(r) = pick {
        if crate::entity::exists(&s.doc, r) {
            s.doc.selection.set(r);
            s.tree.reveal(&s.doc, r);
        }
    }
}

fn export_deck(s: &mut AppState, id: Id) {
    let Some(a) = s.doc.model.analyses.get(&id) else {
        return;
    };
    let made = setup::deck(&s.solve.registry, &s.doc.model, a, &s.settings);
    let extension = s
        .solve
        .registry
        .get(&a.solver)
        .map_or("txt", |x| x.def().deck_extension);
    match made {
        Ok(deck) => {
            let name = format!("{}.{extension}", sf_solve::job_name(&a.title));
            let dialog = crate::filedialog::FileDialog::new()
                .add_filter("Deck", &[extension])
                .set_file_name(name);
            let Some(path) = dialog.save_file() else {
                return;
            };
            match crate::safeio::write_atomic(&path, deck.text.as_bytes()) {
                Ok(()) => {
                    if let Some(folder) = path.parent() {
                        if let Err(e) = deck.write_files(folder) {
                            s.log
                                .error(format!("Cannot write the mesh of the deck: {e}"));
                        }
                    }
                    for w in deck.warnings {
                        s.log.warn(format!("Export: {w}"));
                    }
                    s.log.info(format!(
                        "Deck of analysis {id} written to {}.",
                        path.display()
                    ));
                }
                Err(e) => s.log.error(format!("Cannot write {}: {e}", path.display())),
            }
        }
        Err(e) => s.log.error(format!("The deck cannot be written: {e}")),
    }
}

fn buttons(ui: &mut egui::Ui, s: &mut AppState) {
    let id = s.solve.pane.selected;
    let has = id.is_some();
    ui.horizontal_wrapped(|ui| {
        if ui.button("New").clicked() {
            solve::new_analysis(s);
            s.solve.pane.tab = Tab::Setup;
        }
        if ui.add_enabled(has, egui::Button::new("Copy")).clicked() {
            id.into_iter().for_each(|id| solve::copy_analysis(s, id));
        }
        if ui.add_enabled(has, egui::Button::new("Delete")).clicked() {
            id.into_iter().for_each(|id| solve::delete_analysis(s, id));
        }
        ui.separator();
        if ui
            .add_enabled(has, egui::Button::new("Preview deck"))
            .clicked()
        {
            s.solve.pane.tab = Tab::Preview;
        }
        if ui
            .add_enabled(has, egui::Button::new("Export deck..."))
            .clicked()
        {
            id.into_iter().for_each(|id| export_deck(s, id));
        }
        if ui.add_enabled(has, egui::Button::new("Check")).clicked() {
            if let Some((id, a)) = id.and_then(|id| Some((id, s.doc.model.analyses.get(&id)?))) {
                let found = setup::check(
                    &s.solve.registry,
                    &s.doc.model,
                    a,
                    &s.settings,
                    &s.solve.solver_dirs,
                );
                if found.is_empty() {
                    s.log
                        .info(format!("Check of analysis {id}: nothing found."));
                }
                s.solve.pane.issues = (!found.is_empty()).then_some((id, found));
            }
        }
        ui.separator();
        if crate::theme::button_enabled(ui, has, crate::theme::Variant::Solid, "Analyze").clicked()
        {
            if let Some(id) = id {
                if solve::analyze(s, id) {
                    s.solve.pane.tab = Tab::Jobs;
                }
            }
        }
        let many: Vec<Id> = s
            .doc
            .model
            .analyses
            .keys()
            .copied()
            .filter(|i| s.solve.pane.checked.contains(i))
            .collect();
        let label = if many.is_empty() {
            "Analyze multiple".to_string()
        } else {
            format!("Analyze multiple ({})", many.len())
        };
        let r = ui.add_enabled(!many.is_empty(), egui::Button::new(label));
        if r.on_disabled_hover_text("Tick analyses in the tree first.")
            .clicked()
        {
            for id in many {
                solve::analyze(s, id);
            }
            s.solve.pane.tab = Tab::Jobs;
        }
    });
}

fn body(ui: &mut egui::Ui, s: &mut AppState) {
    let p = s.palette();
    egui::Panel::top("am-tabs").show(ui, |ui| {
        ui.horizontal(|ui| {
            let running = s.solve.active();
            let jobs = if running == 0 {
                "Jobs / Monitor".to_string()
            } else {
                format!("Jobs / Monitor ({running})")
            };
            let tabs = [
                (Tab::Setup, "Setup".to_string()),
                (Tab::Functions, "Functions".to_string()),
                (Tab::Text, "Extra deck text".to_string()),
                (Tab::Preview, "Deck preview".to_string()),
                (Tab::Jobs, jobs),
            ];
            crate::theme::tabs(ui, &mut s.solve.pane.tab, tabs);
        });
    });
    egui::Panel::bottom("am-buttons").show(ui, |ui| {
        ui.add_space(space::XS);
        issues(ui, s);
        buttons(ui, s);
    });
    egui::Panel::left("am-left")
        .resizable(true)
        .default_size(250.0)
        .size_range(160.0..=420.0)
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("am-tree")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if s.solve.pane.tab == Tab::Jobs {
                        job_list(ui, s);
                    } else {
                        tree(ui, s);
                    }
                });
        });
    let selected = s
        .solve
        .pane
        .selected
        .filter(|id| s.doc.model.analyses.contains_key(id));
    let selected = selected.or_else(|| s.doc.model.analyses.keys().next().copied());
    s.solve.pane.selected = selected;
    if s.solve.pane.tab == Tab::Jobs {
        egui::CentralPanel::default_margins().show(ui, |ui| job_view(ui, s));
        return;
    }
    let Some(before) = selected
        .and_then(|id| s.doc.model.analyses.get(&id))
        .cloned()
    else {
        egui::CentralPanel::default_margins()
            .show(ui, |ui| ui.weak("Press New to make an analysis."));
        return;
    };
    let mut a = before.clone();
    match s.solve.pane.tab {
        Tab::Setup => {
            egui::Panel::right("am-method")
                .resizable(true)
                .default_size(430.0)
                .size_range(300.0..=600.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("am-method-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            solution(ui, &p, s, &mut a);
                        });
                });
            egui::CentralPanel::default_margins().show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("am-setup")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        general(ui, &p, s, &mut a);
                        subcases(ui, &p, s, &mut a);
                    });
            });
        }
        Tab::Functions => {
            let mut functions = s.doc.model.functions.clone();
            let selected = &mut s.solve.pane.function;
            egui::CentralPanel::default_margins().show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("am-functions")
                    .auto_shrink([false, false])
                    .show(ui, |ui| forms::functions(ui, &mut functions, selected));
            });
            if functions != s.doc.model.functions {
                s.doc
                    .edit("Edit Functions", Some(0x616e_6675_0000_0000), |m| {
                        m.functions = functions;
                    });
            }
        }
        Tab::Text => {
            egui::CentralPanel::default_margins().show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("am-text-all")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        deck_text(ui, &p, s, &mut a);
                    });
            });
        }
        Tab::Preview => {
            egui::CentralPanel::default_margins().show(ui, |ui| preview(ui, s, a.id));
        }
        Tab::Jobs => {}
    }
    // Only if it is still there: a button may have deleted it.
    if a != before && s.doc.model.analyses.contains_key(&a.id) {
        let group = 0x616e_616c_0000_0000 | u64::from(a.id);
        s.doc
            .edit(&format!("Edit Analysis {}", a.id), Some(group), |m| {
                m.analyses.insert(a.id, a);
            });
    }
}

/// The questions a job may be waiting with, one at a time.
fn questions(ctx: &egui::Context, s: &mut AppState) {
    let Some(j) = s
        .solve
        .jobs
        .iter()
        .find(|j| matches!(j.state, State::AskWarnings | State::AskProgram))
    else {
        return;
    };
    let (id, title, state) = (j.id, j.title.clone(), j.state);
    let (mut yes, mut no) = (false, false);
    crate::theme::modal(ctx, egui::Id::unique("solve-question")).show(ctx, |ui| {
        ui.set_width(560.0);
        if state == State::AskProgram {
            ui.heading("Run this program?");
            ui.label(format!(
                "FEMOS has not run this solver executable before. Analysis {title} needs it."
            ));
            ui.add_space(space::XS);
            if let Some(p) = &j.program {
                ui.add(
                    egui::Label::new(RichText::new(p.path.display().to_string()).monospace())
                        .wrap(),
                );
                ui.label(format!(
                    "{}; {} bytes; changed {}.",
                    p.how.text(),
                    p.size,
                    date(p.modified)
                ));
            }
            ui.add_space(space::XS);
            ui.label(
                "Only allow a program you know. The answer is remembered until the file changes.",
            );
        } else {
            ui.heading("Run with warnings?");
            ui.label(format!("The check of analysis {title} found:"));
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, |ui| {
                    for w in &j.preflight {
                        ui.add(egui::Label::new(w).wrap());
                    }
                });
        }
        ui.add_space(space::S);
        ui.horizontal(|ui| {
            yes = ui
                .button(if state == State::AskProgram {
                    "Run it"
                } else {
                    "Run anyway"
                })
                .clicked();
            no = ui.button("Do not run").clicked();
        });
    });
    if yes {
        match state {
            State::AskProgram => solve::allow_program(s, id),
            _ => solve::accept_warnings(s, id),
        }
    } else if no {
        solve::cancel(s, id);
    }
}

/// Asked before jobs would be left behind.
fn closing_question(ctx: &egui::Context, s: &mut AppState) {
    if s.solve.closing.is_none() {
        return;
    }
    if s.solve.active() == 0 {
        // They finished while the question was up: go on as asked.
        solve::answer_closing(s, true);
        return;
    }
    let running: Vec<String> = s
        .solve
        .jobs
        .iter()
        .filter(|j| !j.state.finished())
        .map(|j| format!("{}: {}", j.title, j.state.label()))
        .collect();
    let mut answer = None;
    let modal = crate::theme::modal(ctx, egui::Id::unique("closing-with-jobs")).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.heading("Jobs are still running");
        for line in running.iter().take(8) {
            ui.label(line);
        }
        ui.add_space(space::S);
        ui.label("Closing now cancels them. Their job folders are kept.");
        ui.add_space(space::M);
        ui.horizontal(|ui| {
            if ui.button("Cancel jobs and close").clicked() {
                answer = Some(true);
            }
            if ui.button("Keep waiting").clicked() {
                answer = Some(false);
            }
        });
    });
    if modal.should_close() {
        answer = Some(false);
    }
    if let Some(cancel_jobs) = answer {
        solve::answer_closing(s, cancel_jobs);
    }
}

/// `YYYY-MM-DD` (UTC) of seconds since 1970.
pub fn date(seconds: u64) -> String {
    let days = i64::try_from(seconds / 86_400).unwrap_or(0) + 719_468;
    let era = days / 146_097;
    let day = days - era * 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let of_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let d = of_year - (153 * month + 2) / 5 + 1;
    let m = if month < 10 { month + 3 } else { month - 9 };
    format!("{:04}-{m:02}-{d:02}", year + era * 400 + i64::from(m <= 2))
}

/// Draws the window and any question. Call once per frame.
pub fn show(ctx: &egui::Context, s: &mut AppState) {
    if s.solve.pane.open {
        let mut open = true;
        let screen = ctx.content_rect();
        let size = egui::vec2(
            (screen.width() - 120.0).clamp(640.0, 1200.0),
            (screen.height() - 120.0).clamp(420.0, 740.0),
        );
        egui::Window::new("Analysis Manager")
            .open(&mut open)
            .default_size(size)
            .default_pos(screen.center() - size / 2.0)
            // Below the menu bar and toolbars, which stay in reach.
            .constrain_to(s.dock.area.unwrap_or(screen))
            .min_size([640.0, 420.0])
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_min_size(ui.available_size());
                let surface = ui.visuals().window_fill;
                ui.visuals_mut().panel_fill = surface;
                body(ui, s);
            });
        s.solve.pane.open = open;
    }
    crate::panes::charting::show(ctx, s);
    questions(ctx, s);
    closing_question(ctx, s);
}
