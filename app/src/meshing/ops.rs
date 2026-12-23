//! The model-changing operations as plain data, each run as one undo step.

use super::settings::MeshSettings;
use crate::state::AppState;
use sf_mesh::between::{self, BetweenOptions};
use sf_mesh::copy::{self, CopyOptions, Selection};
use sf_mesh::create::{self, NewElement};
use sf_mesh::delete::{self, DeleteOptions};
use sf_mesh::merge::{self, MergeOptions};
use sf_mesh::modify::{self, Method, Numbered, Orientation};
use sf_mesh::refine::{self, CombineOptions, Diagonal};
use sf_mesh::sweep::{self, Path, Source, SweepOptions};
use sf_mesh::transform::Transform;
use sf_mesh::{Report, Result};
use sf_model::{Id, Model, V3};

/// `elements: None` means every element.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Op {
    Node {
        cs: Id,
        xyz: V3,
        out_cs: Id,
    },
    NodesOnLine {
        cs: Id,
        start: V3,
        end: V3,
        count: u32,
        bias: f64,
        out_cs: Id,
    },
    NodesBetween {
        a: Id,
        b: Id,
        divisions: u32,
        bias: f64,
    },
    Element(NewElement),
    Ruled {
        a: Vec<Id>,
        b: Vec<Id>,
        across: u32,
        bias: f64,
        opts: BetweenOptions,
    },
    Surface {
        corners: [Id; 4],
        m: u32,
        n: u32,
        bias: [f64; 2],
        opts: BetweenOptions,
    },
    Block {
        corners: [Id; 8],
        divisions: [u32; 3],
        bias: [f64; 3],
        opts: BetweenOptions,
    },
    Copy {
        sel: Selection,
        t: Transform,
        opts: CopyOptions,
    },
    Move {
        sel: Selection,
        t: Transform,
        loads: bool,
    },
    Sweep {
        source: Source,
        path: Path,
        opts: SweepOptions,
    },
    Merge(MergeOptions),
    Split {
        elements: Option<Vec<Id>>,
        diagonal: Diagonal,
    },
    Combine {
        elements: Option<Vec<Id>>,
        opts: CombineOptions,
    },
    Refine {
        elements: Option<Vec<Id>>,
    },
    Quadratic {
        elements: Option<Vec<Id>>,
    },
    Linear {
        elements: Option<Vec<Id>>,
    },
    Reverse {
        elements: Option<Vec<Id>>,
    },
    Align {
        seed: Option<Id>,
    },
    SetProperty {
        elements: Vec<Id>,
        pid: Id,
    },
    SetMaterial {
        elements: Vec<Id>,
        mid: Id,
    },
    Orient {
        elements: Vec<Id>,
        orientation: Orientation,
    },
    Renumber {
        what: Numbered,
        subset: Option<Vec<Id>>,
        method: Method,
    },
    Delete {
        nodes: Vec<Id>,
        elements: Vec<Id>,
        opts: DeleteOptions,
    },
}

impl Op {
    pub fn label(&self) -> String {
        match self {
            Op::Node { .. } => "Create Node".into(),
            Op::NodesOnLine { .. } => "Create Nodes on Line".into(),
            Op::NodesBetween { .. } => "Create Nodes Between".into(),
            Op::Element(e) => format!("Create {} Element", e.kind.name()),
            Op::Ruled { .. } => "Mesh Between Lines".into(),
            Op::Surface { .. } => "Mesh Between Corners".into(),
            Op::Block { .. } => "Mesh Block".into(),
            Op::Copy { t, .. } => format!("{} Copy", transform_word(t)),
            Op::Move { t, .. } => format!("{} Move", transform_word(t)),
            Op::Sweep {
                path: Path::Revolve { .. },
                ..
            } => "Revolve".into(),
            Op::Sweep { .. } => "Extrude".into(),
            Op::Merge(_) => "Merge Coincident Nodes".into(),
            Op::Split { .. } => "Split Quads".into(),
            Op::Combine { .. } => "Combine Triangles".into(),
            Op::Refine { .. } => "Refine Elements".into(),
            Op::Quadratic { .. } => "Convert to Quadratic".into(),
            Op::Linear { .. } => "Convert to Linear".into(),
            Op::Reverse { .. } => "Reverse Normals".into(),
            Op::Align { .. } => "Align Normals".into(),
            Op::SetProperty { .. } => "Change Element Property".into(),
            Op::SetMaterial { .. } => "Change Element Material".into(),
            Op::Orient { .. } => "Change Element Orientation".into(),
            Op::Renumber { what, .. } => format!("Renumber {}", what.label()),
            Op::Delete { .. } => "Delete Mesh Entities".into(),
        }
    }

    /// Carries the operation out. An error leaves the model unchanged.
    pub fn apply(&self, m: &mut Model, cfg: &MeshSettings) -> Result<Report> {
        let rules = cfg.rules();
        match self {
            Op::Node { cs, xyz, out_cs } => create::node(m, *cs, *xyz, *out_cs, &rules),
            Op::NodesOnLine {
                cs,
                start,
                end,
                count,
                bias,
                out_cs,
            } => create::nodes_on_line(m, *cs, *start, *end, *count, *bias, *out_cs, &rules),
            Op::NodesBetween {
                a,
                b,
                divisions,
                bias,
            } => create::nodes_between(m, *a, *b, *divisions, *bias, &rules),
            Op::Element(e) => create::element(m, e, &rules),
            Op::Ruled {
                a,
                b,
                across,
                bias,
                opts,
            } => between::ruled(m, a, b, *across, *bias, opts),
            Op::Surface {
                corners,
                m: nx,
                n,
                bias,
                opts,
            } => between::mapped_surface(m, *corners, *nx, *n, *bias, opts),
            Op::Block {
                corners,
                divisions,
                bias,
                opts,
            } => between::mapped_block(m, *corners, *divisions, *bias, opts),
            Op::Copy { sel, t, opts } => copy::copy(m, sel, t, opts),
            Op::Move { sel, t, loads } => copy::move_selection(m, sel, t, *loads),
            Op::Sweep { source, path, opts } => sweep::sweep(m, source, path, opts),
            Op::Merge(opts) => {
                let plan = merge::plan(m, opts)?;
                let mut report = merge::apply(m, &plan)?;
                if plan.skipped_count > 0 {
                    report.warn(format!(
                        "{} coincident pair(s) were left apart by the merge rules.",
                        plan.skipped_count
                    ));
                }
                Ok(report)
            }
            Op::Split { elements, diagonal } => {
                refine::split_quads(m, elements.as_deref(), *diagonal, &rules)
            }
            Op::Combine { elements, opts } => refine::combine_tris(m, elements.as_deref(), opts),
            Op::Refine { elements } => refine::refine(m, elements.as_deref(), &rules),
            Op::Quadratic { elements } => {
                refine::to_quadratic(m, elements.as_deref(), &rules).map(|r| r.0)
            }
            Op::Linear { elements } => refine::to_linear(m, elements.as_deref()),
            Op::Reverse { elements } => refine::reverse_normals(m, elements.as_deref()),
            Op::Align { seed } => refine::align_normals(m, *seed),
            Op::SetProperty { elements, pid } => modify::set_property(m, elements, *pid),
            Op::SetMaterial { elements, mid } => modify::set_material(m, elements, *mid, &rules),
            Op::Orient {
                elements,
                orientation,
            } => modify::set_orientation(m, elements, orientation),
            Op::Renumber {
                what,
                subset,
                method,
            } => modify::renumber(m, *what, subset.as_deref(), method).map(|(report, map)| {
                crate::tools::ops::renumbered(m, *what, &map);
                report
            }),
            Op::Delete {
                nodes,
                elements,
                opts,
            } => delete::delete(m, nodes, elements, *opts),
        }
    }
}

fn transform_word(t: &Transform) -> &'static str {
    match t {
        Transform::Translate { .. } => "Translate",
        Transform::Rotate { .. } => "Rotate",
        Transform::Reflect { .. } => "Reflect",
        Transform::Scale { .. } => "Scale",
    }
}

/// Runs an operation as one undo step and reports it in the Messages pane.
/// Returns the report when it succeeded.
pub fn run(s: &mut AppState, op: &Op) -> Option<Report> {
    let label = op.label();
    let cfg = s.settings.meshing.clone();
    let mut outcome = None;
    s.doc.end_group();
    let changed = s
        .doc
        .edit(&label, None, |m| outcome = Some(op.apply(m, &cfg)));
    match outcome? {
        Ok(report) => {
            s.log.info(format!("{label}: {}.", report.summary()));
            for w in &report.warnings {
                s.log.warn(format!("{label}: {w}"));
            }
            if matches!(op, Op::Renumber { .. }) && changed {
                // The ids the selection and view state hold now mean other things.
                s.doc.selection.clear();
                s.doc.hidden.clear();
                let output = s.doc.active.output_set;
                s.doc.activate_defaults();
                s.doc.active.output_set = output;
                if !s.doc.results.sets.is_empty() || !s.doc.checks.is_empty() {
                    s.log
                        .warn("Loaded results and strength check selections refer to the old ids.");
                }
            }
            s.doc.prune_selection();
            Some(report)
        }
        Err(e) => {
            s.log.error(format!("{label}: {e}."));
            None
        }
    }
}

/// What the operation would do, tried on a copy of the model.
#[derive(Clone, PartialEq, Debug)]
pub struct Preview {
    pub op: Op,
    /// The document revision it was made against.
    pub revision: u64,
    pub lines: Vec<String>,
    /// Nodes and elements it concerns, to highlight.
    pub nodes: Vec<Id>,
    pub elements: Vec<Id>,
}

const PREVIEW_LINES: usize = 12;

pub fn preview(model: &Model, revision: u64, op: &Op, cfg: &MeshSettings) -> Result<Preview> {
    let mut out = Preview {
        op: op.clone(),
        revision,
        lines: Vec::new(),
        nodes: Vec::new(),
        elements: Vec::new(),
    };
    let mut copy = model.clone();
    match op {
        Op::Merge(opts) => {
            let plan = merge::plan(model, opts)?;
            out.lines
                .push(format!("{} node(s) would merge.", plan.pairs.len()));
            for p in plan.pairs.iter().take(PREVIEW_LINES) {
                out.lines.push(format!(
                    "Node {} into {}  (distance {})",
                    p.remove,
                    p.keep,
                    crate::entity::num(p.distance)
                ));
            }
            if plan.pairs.len() > PREVIEW_LINES {
                out.lines
                    .push(format!("... and {} more", plan.pairs.len() - PREVIEW_LINES));
            }
            if plan.skipped_count > 0 {
                out.lines.push(format!(
                    "{} coincident pair(s) left apart:",
                    plan.skipped_count
                ));
                for (a, b, why) in plan.skipped.iter().take(PREVIEW_LINES / 2) {
                    out.lines.push(format!("Nodes {a}, {b}: {why}"));
                }
            }
            out.nodes = plan.pairs.iter().flat_map(|p| [p.keep, p.remove]).collect();
        }
        Op::Renumber {
            what,
            subset,
            method,
        } => {
            let (_, map) = modify::renumber(&mut copy, *what, subset.as_deref(), method)?;
            let changed: Vec<(&Id, &Id)> = map.iter().filter(|(a, b)| a != b).collect();
            out.lines
                .push(format!("{} id(s) would change.", changed.len()));
            for (a, b) in changed.iter().take(PREVIEW_LINES) {
                out.lines.push(format!("{a} becomes {b}"));
            }
        }
        _ => {
            let report = op.apply(&mut copy, cfg)?;
            out.lines.push(format!("Would have: {}.", report.summary()));
            out.lines.extend(report.warnings.clone());
            out.nodes = report.deleted_nodes;
            out.elements = report.deleted_elements;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{self, Command};
    use crate::meshing::Action;
    use sf_model::ElementKind;

    fn state() -> AppState {
        AppState::new(Default::default(), None)
    }

    fn mesh(s: &mut AppState, op: Op) {
        commands::dispatch(s, Command::Mesh(Action::Run(Box::new(op))));
    }

    fn undo_steps(s: &mut AppState) -> usize {
        let mut n = 0;
        while s.doc.undo().is_some() {
            n += 1;
        }
        for _ in 0..n {
            s.doc.redo();
        }
        n
    }

    #[test]
    fn every_operation_is_one_undo_step() {
        let mut s = state();
        let cfg = s.settings.meshing.clone();
        for xy in [[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]] {
            mesh(
                &mut s,
                Op::Node {
                    cs: 0,
                    xyz: [xy[0], xy[1], 0.0],
                    out_cs: 0,
                },
            );
        }
        assert_eq!(undo_steps(&mut s), 4);
        let ops = [
            Op::Surface {
                corners: [1, 2, 3, 4],
                m: 4,
                n: 2,
                bias: [1.0, 1.0],
                opts: cfg.between(),
            },
            Op::Copy {
                sel: Selection {
                    nodes: vec![],
                    elements: (1..=8).collect(),
                },
                t: Transform::Translate {
                    cs: 0,
                    vector: [4.0, 0.0, 0.0],
                },
                opts: cfg.copy(),
            },
            Op::Merge(cfg.merge()),
            Op::Refine { elements: None },
            Op::Quadratic { elements: None },
            Op::Linear { elements: None },
            Op::Split {
                elements: None,
                diagonal: Diagonal::Shortest,
            },
            Op::Sweep {
                source: Source::Elements((1..=20).collect()),
                path: Path::Vector {
                    cs: 0,
                    vector: [0.0, 0.0, 1.0],
                },
                opts: cfg.sweep(),
            },
            Op::Renumber {
                what: Numbered::Nodes,
                subset: None,
                method: Method::Offset(1000),
            },
            Op::Delete {
                nodes: vec![],
                elements: vec![1],
                opts: DeleteOptions {
                    cascade: true,
                    orphan_nodes: true,
                },
            },
        ];
        for op in ops {
            let (before, steps) = (s.doc.model.clone(), undo_steps(&mut s));
            mesh(&mut s, op.clone());
            assert_eq!(undo_steps(&mut s), steps + 1, "{}", op.label());
            commands::dispatch(&mut s, Command::Undo);
            assert_eq!(s.doc.model, before, "{}", op.label());
            commands::dispatch(&mut s, Command::Redo);
            assert_ne!(s.doc.model, before);
        }
    }

    #[test]
    fn a_refused_operation_adds_no_undo_step_and_says_why() {
        let mut s = state();
        mesh(
            &mut s,
            Op::Node {
                cs: 0,
                xyz: [0.0; 3],
                out_cs: 0,
            },
        );
        let before = s.doc.model.clone();
        mesh(
            &mut s,
            Op::Element(NewElement {
                kind: ElementKind::Quad4,
                nodes: vec![1, 2, 3, 4],
                ..NewElement::default()
            }),
        );
        assert_eq!((undo_steps(&mut s), s.doc.model == before), (1, true));
        assert!(
            s.log
                .entries
                .iter()
                .any(|e| e.text.contains("node 2 does not exist")),
            "the log lacks it"
        );
    }

    #[test]
    fn a_preview_does_not_change_the_model() {
        let mut s = state();
        for x in [0.0, 0.0, 1.0] {
            mesh(
                &mut s,
                Op::Node {
                    cs: 0,
                    xyz: [x, 0.0, 0.0],
                    out_cs: 0,
                },
            );
        }
        let cfg = s.settings.meshing.clone();
        let before = s.doc.model.clone();
        let p = preview(
            &s.doc.model,
            s.doc.revision(),
            &Op::Merge(cfg.merge()),
            &cfg,
        );
        assert!(p.as_ref().is_ok_and(|p| p.nodes == [1, 2]), "{p:?}");
        assert_eq!(s.doc.model, before);
    }
}
