//! `--show tool:<name>`: a small model, a dialog of this module filled in and
//! applied, for pictures.

use super::ops::{self, CalculateWhat, MeasureWhat, Target};
use super::Dialog;
use crate::document::Document;
use crate::entity::{EntityRef, Kind};
use crate::state::AppState;
use sf_model::assembly::{ConnectionKind, GroupRule};
use sf_model::*;

pub const SCENARIOS: [&str; 9] = [
    "connect-auto",
    "connect-fastener",
    "tools-measure",
    "tools-mass-properties",
    "modify-project",
    "view-color-by-property",
    "output-calculate",
    "output-envelope",
    "group-auto",
];

fn plate(m: &mut Model, pid: Id, x0: f64, x1: f64, z: f64) {
    let rules = sf_mesh::IdRules::default();
    let corners = [[x0, 0.0], [x1, 0.0], [x1, 40.0], [x0, 40.0]].map(|p| {
        sf_mesh::create::node(m, 0, [p[0], p[1], z], 0, &rules)
            .ok()
            .and_then(|r| r.created_nodes.first().copied())
            .unwrap_or(0)
    });
    let options = sf_mesh::between::BetweenOptions {
        pid,
        ..Default::default()
    };
    let n = ((x1 - x0) / 10.0).round() as u32;
    let _ = sf_mesh::between::mapped_surface(m, corners, n, 4, [1.0, 1.0], &options);
    // The surface makes its own corner nodes; drop any left unused.
    for id in corners {
        if !m.elements.values().any(|e| e.nodes.contains(&id)) {
            m.nodes.remove(&id);
        }
    }
}

/// Two plates lapping over x = 80..120 and a third standing clear.
pub fn lap_model() -> Model {
    let mut m = Model {
        title: "Lap joint".into(),
        ..Model::default()
    };
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "Aluminium 2024".into(),
            data: MaterialData::Isotropic {
                e: Some(73000.0),
                g: None,
                nu: Some(0.33),
                rho: 2.78e-9,
                alpha: 0.0,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: None,
        },
    );
    for (pid, title, thickness) in [(1, "Skin 2.0", 2.0), (2, "Splice 3.0", 3.0)] {
        m.properties.insert(
            pid,
            Property {
                id: pid,
                title: title.into(),
                data: PropertyData::Shell {
                    mid: 1,
                    thickness,
                    mid_bend: Some(1),
                    bend_ratio: 1.0,
                    mid_shear: Some(1),
                    shear_ratio: 0.833333,
                    nsm: 0.0,
                    z1: None,
                    z2: None,
                    mid_coupling: None,
                },
            },
        );
    }
    plate(&mut m, 1, 0.0, 120.0, 0.0);
    plate(&mut m, 2, 80.0, 200.0, 2.5);
    m
}

/// Two load cases of made-up displacements, for the output pictures.
fn results(m: &Model) -> Results {
    let positions = m.node_positions();
    let set = |title: &str, sign: f64, subcase: Id| {
        let vector = |name: &str, f: &dyn Fn(V3) -> f64| OutputVector {
            name: name.into(),
            quantity: Quantity::Displacement,
            location: Location::Node,
            ids: positions.keys().copied().collect(),
            values: positions.values().map(|&p| f(p)).collect(),
        };
        ResultSet {
            title: title.into(),
            subcase,
            kind: ResultKind::Static,
            vectors: vec![
                vector(names::T1, &|p| 1e-3 * p[0] * (1.0 + 0.3 * sign)),
                vector(names::T2, &|p| -2e-4 * (p[1] - 20.0) * sign),
                vector(names::T3, &|p| {
                    sign * 2e-4 * p[0] * p[0] / 100.0 - 5e-3 * sign * p[1]
                }),
            ],
            provenance: None,
            grid_forces: Vec::new(),
        }
    };
    Results {
        sets: vec![set("Case up", 1.0, 1), set("Case down", -0.8, 2)],
    }
}

fn start(s: &mut AppState, m: Model) {
    s.set_document(Document::new(m, s.settings.undo_levels));
}

fn select(s: &mut AppState, kind: Kind, ids: &[Id]) {
    s.doc
        .selection
        .set_many(ids.iter().map(|&i| EntityRef::new(kind, i)));
}

fn nodes_at(m: &Model, x: f64, y: f64) -> Vec<Id> {
    m.node_positions()
        .iter()
        .filter(|(_, p)| (p[0] - x).abs() < 1e-6 && (p[1] - y).abs() < 1e-6)
        .map(|(&i, _)| i)
        .collect()
}

pub fn scenario(s: &mut AppState, name: &str) {
    start(s, lap_model());
    s.tools = Default::default();
    match name {
        "connect-auto" => {
            super::open(s, Dialog::AutoConnect);
            s.tools.form.tolerance = 2.6;
            s.tools.form.kind = ConnectionKind::Rigid;
            super::apply(s);
        }
        "connect-fastener" => {
            for x in [90.0, 110.0] {
                for y in [10.0, 30.0] {
                    super::open(s, Dialog::Fastener);
                    let f = &mut s.tools.form;
                    f.point = [x, y, 1.25];
                    f.diameter = 4.8;
                    f.spider_radius = 9.0;
                    f.from_joint = true;
                    super::apply(s);
                }
            }
        }
        "tools-measure" => {
            let mut ids = nodes_at(&s.doc.model, 0.0, 0.0);
            ids.extend(nodes_at(&s.doc.model, 120.0, 40.0).first().copied());
            select(s, Kind::Node, &ids);
            super::open(s, Dialog::Measure);
            s.tools.form.measure = MeasureWhat::Nodes;
            super::apply(s);
        }
        "tools-mass-properties" => {
            super::open(s, Dialog::MassProperties);
            super::apply(s);
        }
        "modify-project" => {
            let rules = sf_mesh::IdRules::default();
            let mut made = Vec::new();
            let mut m = s.doc.model.clone();
            for k in 0..9 {
                let x = f64::from(k) * 15.0 + 10.0;
                if let Ok(r) =
                    sf_mesh::create::node(&mut m, 0, [x, 20.0, 30.0 + x / 6.0], 0, &rules)
                {
                    made.extend(r.created_nodes);
                }
            }
            start(s, m);
            select(s, Kind::Node, &made);
            super::open(s, Dialog::Project);
            let f = &mut s.tools.form;
            f.target = Target::Plane;
            f.origin = [0.0, 0.0, 15.0];
            f.toward = [0.0, 0.0, 1.0];
            super::apply(s);
        }
        "view-color-by-property" => {
            s.settings.graphics.view.color_by = crate::gfx::config::ColorBy::Property;
        }
        "output-calculate" | "output-envelope" => {
            let r = results(&s.doc.model);
            s.doc.add_results(r);
            super::open(s, Dialog::Calculate);
            let f = &mut s.tools.form;
            if name == "output-calculate" {
                f.calculate = CalculateWhat::Expression;
                f.name = "In-plane magnitude".into();
                f.expression = format!("sqrt([{}]^2 + [{}]^2)", names::T1, names::T2);
                f.sets = "all".into();
            } else {
                f.calculate = CalculateWhat::Envelope;
                f.vectors = names::T3.into();
                f.envelope = crate::post::calc::Envelope::AbsMax;
            }
            super::apply(s);
        }
        "group-auto" => {
            super::open(s, Dialog::AutoGroup);
            super::apply(s);
            let group = s.doc.model.groups.keys().next().copied().unwrap_or(0);
            s.tools.form.group = group;
            let _ = ops::group_rule(s, group, GroupRule::Property(1), true);
            s.doc.selection.set(EntityRef::new(Kind::Group, group));
        }
        _ => s.log.error(format!("--show: unknown tool scenario {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str) -> AppState {
        let mut s = AppState::new(Default::default(), None);
        scenario(&mut s, name);
        assert!(!s.tools.failed, "{name}: {}", s.tools.report);
        s
    }

    #[test]
    fn every_scenario_works_and_undoes() {
        for name in SCENARIOS {
            run(name);
        }
        let mut s = run("connect-auto");
        assert_eq!(s.doc.model.connections.len(), 1);
        s.doc.undo();
        assert!(s.doc.model.connections.is_empty());
        let s = run("connect-fastener");
        assert_eq!(s.doc.model.connections.len(), 4);
    }

    #[test]
    fn measure_and_mass_answer_with_the_hand_numbers() {
        // sqrt(120^2 + 40^2) = 126.491106.
        assert!(run("tools-measure").tools.report.contains("126.491106"));
        // 120 x 40 x 2 and 120 x 40 x 3 at 2.78e-9: 6.672e-5.
        let report = run("tools-mass-properties").tools.report;
        assert!(report.contains("Mass 6.672000e-5"), "{report}");
        assert!(report.contains("Area 9600"), "{report}");
    }

    #[test]
    fn groups_follow_the_model_and_results_steps_undo() {
        let mut s = run("group-auto");
        let group = *s.doc.model.groups.keys().next().unwrap();
        let before = s.doc.model.groups[&group].elements.len();
        let id = *s.doc.model.groups[&group].elements.iter().next().unwrap();
        s.doc.edit("delete one", None, |m| {
            m.elements.remove(&id);
        });
        assert_eq!(s.doc.model.groups[&group].elements.len(), before - 1);
        let mut s = run("output-envelope");
        assert_eq!(s.doc.results.sets.len(), 3);
        s.doc.undo();
        assert_eq!(s.doc.results.sets.len(), 2);
        s.doc.redo();
        assert_eq!(s.doc.results.sets.len(), 3);
    }

    #[test]
    fn dialogs_report_what_is_missing() {
        let mut s = AppState::new(Default::default(), None);
        for dialog in Dialog::ALL {
            super::super::open(&mut s, dialog);
            super::super::apply(&mut s);
            assert!(!s.tools.report.is_empty(), "{}", dialog.label());
        }
        assert!(s.doc.model == Model::default());
    }
}
