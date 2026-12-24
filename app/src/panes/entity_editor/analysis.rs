//! The analysis editor: type, subcases and output requests. The solver and how
//! it goes about the solution are set elsewhere.

use super::fields::*;
use super::ops::EditOp;
use super::Cx;
use eframe::egui;
use sf_model::*;

fn whole(ui: &mut egui::Ui, label: &str, v: &mut u32) {
    row(ui, label, |ui| {
        ui.add(
            crate::numbers::drag(ui, v)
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
        .map(|s| {
            (
                s.id,
                crate::entity::shown_title(m, crate::entity::Kind::LoadSet, s.id),
            )
        })
        .chain(m.load_combinations.values().map(|c| {
            (
                c.id,
                crate::entity::shown_title(m, crate::entity::Kind::LoadCombination, c.id),
            )
        }))
        .collect();
    let constraints: Vec<(u32, String)> = m
        .constraint_sets
        .values()
        .map(|s| {
            (
                s.id,
                crate::entity::shown_title(m, crate::entity::Kind::ConstraintSet, s.id),
            )
        })
        .collect();
    grid(ui, "analysis", |ui| {
        category(ui, "General");
        fixed(ui, "ID", a.id.to_string());
        text(ui, "Title", &mut a.title);
        fixed(ui, "Solver", a.solver.clone());
        row(ui, "Analysis type", |ui| {
            let registry = sf_solve::Registry::builtin();
            let def = registry.get(&a.solver).map(|s| s.def());
            let shown = sf_solve::AnalysisType::of(&a).label();
            combo(ui, "analysis-type", shown.into(), |ui| {
                crate::solve::forms::type_list(ui, def, &mut a, false);
            });
        });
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
            AnalysisKind::TransientHeat { time_step, steps } => {
                number(ui, "Time step", time_step);
                whole(ui, "Steps", steps);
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
            ("Grid point forces", &mut o.grid_point_forces),
        ] {
            row(ui, name, |ui| {
                let r = crate::theme::checkbox(ui, v, "");
                let on = *v;
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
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
