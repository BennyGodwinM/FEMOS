//! `--show mesh:<scenario>`: states of the meshing tools, built with the tools
//! themselves, so the pictures show what a user would get.

use super::{Action, CheckKind, Op, Preset, Tool};
use crate::commands::{self, Command};
use crate::document::Document;
use crate::state::AppState;
use sf_mesh::copy::Selection;
use sf_mesh::quality::Metric;
use sf_mesh::sweep::{Path, Source};
use sf_mesh::transform::Transform;
use sf_model::*;

pub const SCENARIOS: [&str; 6] = [
    "toolbox",
    "between",
    "extrude",
    "merge-preview",
    "quality",
    "free-edges",
];

fn mesh(s: &mut AppState, action: Action) {
    commands::dispatch(s, Command::Mesh(action));
}

fn op(s: &mut AppState, op: Op) {
    mesh(s, Action::Run(Box::new(op)));
}

/// A new document holding only a material and the two properties the tools use.
fn start(s: &mut AppState) {
    let mut model = Model {
        title: "Hand-built mesh".into(),
        ..Model::default()
    };
    model.materials.insert(
        1,
        Material {
            id: 1,
            title: "Aluminium".into(),
            data: MaterialData::Isotropic {
                e: Some(71000.0),
                g: None,
                nu: Some(0.33),
                rho: 2.8e-9,
                alpha: 0.0,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: None,
        },
    );
    let shell = PropertyData::Shell {
        mid: 1,
        thickness: 2.0,
        mid_bend: Some(1),
        bend_ratio: 1.0,
        mid_shear: Some(1),
        shear_ratio: 0.833333,
        nsm: 0.0,
        z1: None,
        z2: None,
        mid_coupling: None,
    };
    for (id, title, data) in [
        (1, "Skin 2 mm", shell),
        (
            2,
            "Solid",
            PropertyData::Solid {
                mid: 1,
                material_cs: None,
            },
        ),
    ] {
        model.properties.insert(
            id,
            Property {
                id,
                title: title.into(),
                data,
            },
        );
    }
    s.set_document(Document::new(model, s.settings.undo_levels));
}

fn corners(s: &mut AppState, at: [[f64; 2]; 4]) -> [Id; 4] {
    let mut ids = [0; 4];
    for (slot, p) in ids.iter_mut().zip(at) {
        op(
            s,
            Op::Node {
                cs: 0,
                xyz: [p[0], p[1], 0.0],
                out_cs: 0,
            },
        );
        *slot = s.doc.model.nodes.keys().next_back().copied().unwrap_or(0);
    }
    ids
}

fn plate(s: &mut AppState, at: [[f64; 2]; 4], m: u32, n: u32) {
    let corners = corners(s, at);
    let mut opts = s.settings.meshing.between();
    opts.pid = 1;
    op(
        s,
        Op::Surface {
            corners,
            m,
            n,
            bias: [1.0, 1.0],
            opts,
        },
    );
}

fn all_elements(s: &AppState) -> Vec<Id> {
    s.doc.model.elements.keys().copied().collect()
}

const RECTANGLE: [[f64; 2]; 4] = [[0.0, 0.0], [120.0, 0.0], [120.0, 60.0], [0.0, 60.0]];

pub fn scenario(s: &mut AppState, name: &str) {
    start(s);
    match name {
        "toolbox" => {
            plate(s, RECTANGLE, 8, 4);
            mesh(
                s,
                Action::Open(
                    Tool::Transform,
                    Preset::Copy(super::form::Motion::Translate),
                ),
            );
        }
        "between" => {
            // A tapered, graded panel.
            let corners = corners(s, [[0.0, 0.0], [160.0, 10.0], [160.0, 70.0], [0.0, 100.0]]);
            let mut opts = s.settings.meshing.between();
            opts.pid = 1;
            op(
                s,
                Op::Surface {
                    corners,
                    m: 14,
                    n: 8,
                    bias: [2.0, 1.0],
                    opts,
                },
            );
            mesh(s, Action::Open(Tool::Between, Preset::Keep));
            let f = &mut s.meshing.form;
            (f.corners, f.pid, f.divisions, f.biases) =
                ("1:4".into(), 1, [14, 8, 2], [2.0, 1.0, 1.0]);
        }
        "extrude" => {
            plate(s, RECTANGLE, 8, 4);
            let mut opts = s.settings.meshing.sweep();
            (opts.divisions, opts.pid, opts.delete_source) = (3, 2, true);
            let source = Source::Elements(all_elements(s));
            op(
                s,
                Op::Sweep {
                    source,
                    path: Path::Vector {
                        cs: 0,
                        vector: [0.0, 0.0, 30.0],
                    },
                    opts,
                },
            );
            mesh(s, Action::Open(Tool::Sweep, Preset::Extrude));
            let f = &mut s.meshing.form;
            (f.vector, f.layers, f.pid, f.delete_source) = ([0.0, 0.0, 30.0], 3, 2, true);
        }
        "merge-preview" => {
            plate(s, RECTANGLE, 6, 4);
            let sel = Selection {
                nodes: Vec::new(),
                elements: all_elements(s),
            };
            let opts = s.settings.meshing.copy();
            op(
                s,
                Op::Copy {
                    sel,
                    t: Transform::Translate {
                        cs: 0,
                        vector: [120.0, 0.0, 0.0],
                    },
                    opts,
                },
            );
            mesh(s, Action::Open(Tool::Merge, Preset::Keep));
            let merge = s.settings.meshing.merge();
            mesh(s, Action::Preview(Box::new(Op::Merge(merge))));
        }
        "quality" => {
            plate(s, RECTANGLE, 10, 6);
            // Pull some interior nodes about so that there is something to find.
            let moves = [(3usize, 4.0, 3.0), (5, -5.0, 1.0), (7, 2.0, -4.0)];
            for (k, (row, dx, dy)) in moves.into_iter().enumerate() {
                let at = [12.0 * row as f64, 10.0 * (k as f64 * 2.0 + 1.0), 0.0];
                let near = s
                    .doc
                    .model
                    .nodes
                    .values()
                    .find(|n| (n.xyz[0] - at[0]).abs() < 1.0 && (n.xyz[1] - at[1]).abs() < 1.0);
                if let Some(node) = near.map(|n| n.id) {
                    let sel = Selection {
                        nodes: vec![node],
                        elements: Vec::new(),
                    };
                    let t = Transform::Translate {
                        cs: 0,
                        vector: [dx * 1.6, dy * 1.4, 0.0],
                    };
                    op(
                        s,
                        Op::Move {
                            sel,
                            t,
                            loads: false,
                        },
                    );
                }
            }
            mesh(s, Action::Open(Tool::Quality, Preset::Keep));
            s.meshing.form.metric = Metric::Skew;
            mesh(
                s,
                Action::Quality {
                    elements: None,
                    metric: Metric::Skew,
                },
            );
            s.doc.selection.clear();
        }
        "free-edges" => {
            // Two panels that were never merged: the seam shows as free edges.
            plate(s, RECTANGLE, 8, 4);
            plate(
                s,
                [[120.0, 0.0], [200.0, 0.0], [200.0, 60.0], [120.0, 60.0]],
                5,
                4,
            );
            mesh(s, Action::Open(Tool::Check, Preset::Keep));
            mesh(s, Action::Check(CheckKind::FreeEdges));
        }
        other => s
            .log
            .error(format!("--show: there is no meshing scenario '{other}'.")),
    }
    commands::dispatch(s, Command::Autoscale);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scenario_builds_what_it_shows() {
        for name in SCENARIOS {
            let mut s = AppState::new(Default::default(), None);
            scenario(&mut s, name);
            assert!(!s.doc.model.elements.is_empty(), "{name}");
            assert!(
                s.log
                    .entries
                    .iter()
                    .all(|e| e.level != crate::log::Level::Error),
                "{name}: the log holds an error"
            );
            match name {
                "extrude" => assert_eq!(s.doc.model.elements.len(), 96),
                "merge-preview" => assert!(s
                    .meshing
                    .preview
                    .as_ref()
                    .is_some_and(|p| p.nodes.len() == 10)),
                "quality" => assert!(s
                    .doc
                    .results
                    .sets
                    .iter()
                    .any(|r| r.title == crate::meshing::QUALITY_TITLE)),
                "free-edges" => assert!(s.settings.graphics.view.free_edges_only),
                _ => {}
            }
        }
    }
}
