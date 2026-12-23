//! The analysis editor: type, subcases and output requests. The solver and how
//! it goes about the solution are set elsewhere.

use super::fields::*;
use super::ops::EditOp;
use super::Cx;
use eframe::egui;
use sf_model::*;

const TYPES: [&str; 7] = [
    "Static",
    "Normal modes",
    "Buckling",
    "Nonlinear static",
    "Steady heat",
    "Frequency response",
    "Transient",
];

fn type_index(k: &AnalysisKind) -> usize {
    match k {
        AnalysisKind::Static => 0,
        AnalysisKind::Modes { .. } => 1,
        AnalysisKind::Buckling { .. } => 2,
        AnalysisKind::NonlinearStatic { .. } => 3,
        AnalysisKind::SteadyHeat => 4,
        AnalysisKind::FrequencyResponse { .. } => 5,
        AnalysisKind::Transient { .. } => 6,
    }
}

fn of_type(i: usize) -> AnalysisKind {
    match i {
        1 => AnalysisKind::Modes {
            count: 10,
            f_min: None,
            f_max: None,
            method: String::new(),
        },
        2 => AnalysisKind::Buckling { count: 5 },
        3 => AnalysisKind::NonlinearStatic {
            large_displacement: true,
            initial_increment: 0.1,
            max_increments: 100,
        },
        4 => AnalysisKind::SteadyHeat,
        5 => AnalysisKind::FrequencyResponse {
            f_start: 0.0,
            f_end: 100.0,
            steps: 100,
            damping: 0.02,
        },
        6 => AnalysisKind::Transient {
            time_step: 0.001,
            steps: 100,
            damping: 0.02,
        },
        _ => AnalysisKind::Static,
    }
}

fn whole(ui: &mut egui::Ui, label: &str, v: &mut u32) {
    row(ui, label, |ui| {
        ui.add(
            egui::DragValue::new(v)
                .speed(0.2)
                .update_while_editing(false),
        );
    });
}

fn set_picker(ui: &mut egui::Ui, label: &str, v: &mut Option<Id>, sets: &[(u32, String)]) {
    row(ui, label, |ui| {
        let mut id = v.unwrap_or(0);
        id_picker(ui, label, &mut id, sets, "0..None");
        *v = (id != 0).then_some(id);
    });
}

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>, id: Id) {
    let Some(before) = cx.doc.model.analyses.get(&id).cloned() else {
        return;
    };
    let mut a = before.clone();
    let m = &cx.doc.model;
    let loads: Vec<(u32, String)> = m
        .load_sets
        .values()
        .map(|s| (s.id, s.title.clone()))
        .chain(
            m.load_combinations
                .values()
                .map(|c| (c.id, c.title.clone())),
        )
        .collect();
    let constraints: Vec<(u32, String)> = m
        .constraint_sets
        .values()
        .map(|s| (s.id, s.title.clone()))
        .collect();
    grid(ui, "analysis", |ui| {
        category(ui, "General");
        fixed(ui, "ID", a.id.to_string());
        text(ui, "Title", &mut a.title);
        fixed(ui, "Solver", a.solver.clone());
        let mut kind = type_index(&a.kind);
        row(ui, "Analysis type", |ui| {
            combo(ui, "analysis-type", TYPES[kind].into(), |ui| {
                for (i, name) in TYPES.iter().enumerate() {
                    ui.selectable_value(&mut kind, i, *name);
                }
            });
        });
        if kind != type_index(&a.kind) {
            a.kind = of_type(kind);
        }
        match &mut a.kind {
            AnalysisKind::Modes {
                count,
                f_min,
                f_max,
                ..
            } => {
                whole(ui, "Number of modes", count);
                optional(ui, "Lowest frequency", f_min, 0.0, "not limited");
                optional(ui, "Highest frequency", f_max, 1000.0, "not limited");
            }
            AnalysisKind::Buckling { count } => whole(ui, "Number of modes", count),
            AnalysisKind::FrequencyResponse {
                f_start,
                f_end,
                steps,
                damping,
            } => {
                number(ui, "Start frequency", f_start);
                number(ui, "End frequency", f_end);
                whole(ui, "Steps", steps);
                number(ui, "Damping ratio", damping);
            }
            AnalysisKind::Transient {
                time_step,
                steps,
                damping,
            } => {
                number(ui, "Time step", time_step);
                whole(ui, "Steps", steps);
                number(ui, "Damping ratio", damping);
            }
            AnalysisKind::Static
            | AnalysisKind::NonlinearStatic { .. }
            | AnalysisKind::SteadyHeat => {}
        }
        let mut remove = None;
        for (i, s) in a.subcases.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                category(ui, &format!("Subcase {}", s.id));
                text(ui, "Subcase title", &mut s.title);
                set_picker(ui, "Load set", &mut s.load_set, &loads);
                set_picker(ui, "Constraint set", &mut s.constraint_set, &constraints);
                set_picker(ui, "Equations from", &mut s.mpc_set, &constraints);
                set_picker(ui, "Temperatures", &mut s.temperature_set, &loads);
                if button(ui, "", "Remove subcase") {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            a.subcases.remove(i);
        }
        category(ui, "Output requests");
        let o = &mut a.outputs;
        for (name, v) in [
            ("Displacements", &mut o.displacement),
            ("Constraint forces", &mut o.constraint_forces),
            ("Applied loads", &mut o.applied_loads),
            ("Stresses", &mut o.stress),
            ("Strains", &mut o.strain),
            ("Element forces", &mut o.element_forces),
            ("Strain energy", &mut o.strain_energy),
        ] {
            row(ui, name, |ui| {
                ui.checkbox(v, "").widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, true, false, name)
                });
            });
        }
    });
    if ui.button("Add subcase").clicked() {
        let next = a
            .subcases
            .iter()
            .map(|s| s.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        a.subcases.push(Subcase {
            id: next,
            load_set: cx.doc.active.load_set,
            constraint_set: cx.doc.active.constraint_set,
            ..Subcase::default()
        });
    }
    if a != before {
        cx.submit(ui, &format!("Edit Analysis {id}"), EditOp::Analysis(a));
    }
}
