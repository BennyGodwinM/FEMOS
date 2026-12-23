//! Hand-built mesh: the glue between the window and `sf-mesh`. Every action
//! arrives as a command, so menus, toolbars, the Meshing Toolbox and `--show`
//! all do the same thing.

pub mod form;
pub mod ops;
pub mod select;
pub mod settings;
pub mod shot;

use crate::entity::{num, EntityRef, Kind};
use crate::settings::Pane;
use crate::state::AppState;
use crate::viewport::Range;
use sf_mesh::check;
use sf_mesh::quality::{self, Metric};
use sf_model::results::{Location, OutputVector, Quantity, ResultKind, ResultSet};
use sf_model::Id;
use std::collections::BTreeSet;

pub use ops::Op;

/// Title of the output set the quality check writes.
pub const QUALITY_TITLE: &str = "Mesh Quality";

/// The tools of the Meshing Toolbox.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Node,
    NodeLine,
    Element,
    Between,
    Transform,
    Sweep,
    Merge,
    Edit,
    Update,
    Renumber,
    Delete,
    Quality,
    Check,
    Options,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::Node => "Node",
            Tool::NodeLine => "Nodes on Line",
            Tool::Element => "Element",
            Tool::Between => "Mesh Between",
            Tool::Transform => "Copy / Move",
            Tool::Sweep => "Extrude / Revolve",
            Tool::Merge => "Merge Nodes",
            Tool::Edit => "Split / Convert",
            Tool::Update => "Update Elements",
            Tool::Renumber => "Renumber",
            Tool::Delete => "Delete",
            Tool::Quality => "Mesh Quality",
            Tool::Check => "Check Model",
            Tool::Options => "Meshing Options",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tool::Node => "node",
            Tool::NodeLine => "nodeline",
            Tool::Element => "element",
            Tool::Between => "between",
            Tool::Transform => "copy",
            Tool::Sweep => "extrude",
            Tool::Merge => "merge",
            Tool::Edit => "edit",
            Tool::Update => "update",
            Tool::Renumber => "renumber",
            Tool::Delete => "delete",
            Tool::Quality => "quality",
            Tool::Check => "check",
            Tool::Options => "options",
        }
    }
}

/// What a menu entry sets up in the tool it opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    Keep,
    Extrude,
    Revolve,
    Copy(form::Motion),
    Move(form::Motion),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CheckKind {
    FreeEdges,
    FreeFaces,
    Coincident,
    Duplicates,
    Normals,
    Unreferenced,
    Mass,
}

impl CheckKind {
    pub const ALL: [CheckKind; 7] = [
        CheckKind::FreeEdges,
        CheckKind::FreeFaces,
        CheckKind::Coincident,
        CheckKind::Duplicates,
        CheckKind::Normals,
        CheckKind::Unreferenced,
        CheckKind::Mass,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CheckKind::FreeEdges => "Free Edges",
            CheckKind::FreeFaces => "Free Faces",
            CheckKind::Coincident => "Coincident Nodes",
            CheckKind::Duplicates => "Duplicate Elements",
            CheckKind::Normals => "Shell Normals",
            CheckKind::Unreferenced => "Unreferenced",
            CheckKind::Mass => "Mass Properties",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Open(Tool, Preset),
    Run(Box<Op>),
    Preview(Box<Op>),
    Check(CheckKind),
    Quality {
        elements: Option<Vec<Id>>,
        metric: Metric,
    },
    /// A form that cannot be used, and why.
    Problem(String),
    SelectFindings,
    GroupFindings,
    RestoreDefaults,
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::Open(tool, preset) => match preset {
                Preset::Extrude => "Extrude...".into(),
                Preset::Revolve => "Revolve...".into(),
                Preset::Copy(m) => format!("{} Copy...", m.label()),
                Preset::Move(m) => format!("{} Move...", m.label()),
                Preset::Keep => format!("{}...", tool.label()),
            },
            Action::Run(op) => op.label(),
            Action::Preview(op) => format!("Preview {}", op.label()),
            Action::Check(k) => format!("Check {}", k.label()),
            Action::Quality { .. } => "Check Element Quality".into(),
            Action::Problem(_) => "Mesh Tool".into(),
            Action::SelectFindings => "Select Offenders".into(),
            Action::GroupFindings => "Group Offenders".into(),
            Action::RestoreDefaults => "Restore Meshing Defaults".into(),
        }
    }
}

/// What the last check found.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Findings {
    pub title: String,
    pub lines: Vec<String>,
    pub nodes: Vec<Id>,
    pub elements: Vec<Id>,
}

#[derive(Default)]
pub struct MeshingState {
    /// The open tool.
    pub tool: Option<Tool>,
    pub form: form::Forms,
    pub preview: Option<ops::Preview>,
    pub findings: Option<Findings>,
    /// Why the last form could not be used.
    pub message: Option<String>,
    /// Bring the open tool into view on the next frame.
    pub scroll: bool,
}

pub fn run(s: &mut AppState, action: Action) {
    s.meshing.message = None;
    match action {
        Action::Open(tool, preset) => {
            // One open form in the toolbox at a time.
            if s.geometry.docked {
                s.geometry.open = None;
            }
            s.meshing.form.preset(preset);
            s.meshing.tool = Some(tool);
            s.meshing.scroll = true;
            s.meshing.preview = None;
            s.settings.layout.activate(Pane::MeshingToolbox);
        }
        Action::Run(op) => {
            s.meshing.preview = None;
            if ops::run(s, &op).is_none() {
                s.meshing.message = Some("Not done; see the Messages pane.".into());
            }
        }
        Action::Preview(op) => {
            let cfg = s.settings.meshing.clone();
            match ops::preview(&s.doc.model, s.doc.revision(), &op, &cfg) {
                Ok(p) => {
                    for line in &p.lines {
                        s.log.info(format!("Preview {}: {line}", op.label()));
                    }
                    if matches!(*op, Op::Merge(_)) {
                        s.doc.selection.set_many(refs(Kind::Node, &p.nodes));
                    }
                    s.meshing.preview = Some(p);
                }
                Err(e) => {
                    s.log.error(format!("{}: {e}.", op.label()));
                    s.meshing.message = Some(e.to_string());
                    s.meshing.preview = None;
                }
            }
        }
        Action::Check(kind) => run_check(s, kind),
        Action::Problem(why) => {
            s.log.error(why.clone());
            s.meshing.message = Some(why);
        }
        Action::Quality { elements, metric } => run_quality(s, elements.as_deref(), metric),
        Action::SelectFindings => {
            if let Some(f) = &s.meshing.findings {
                let items = refs(Kind::Node, &f.nodes)
                    .into_iter()
                    .chain(refs(Kind::Element, &f.elements));
                s.doc.selection.set_many(items);
            }
        }
        Action::GroupFindings => {
            let Some(f) = s.meshing.findings.clone() else {
                return;
            };
            let rule = s.settings.meshing.rules().group;
            let mut made = None;
            s.doc.edit("Group Offenders", None, |m| {
                made = Some(check::group_of(m, &f.title, &f.nodes, &f.elements, rule).map(|x| x.1));
            });
            match made {
                Some(Ok(id)) => s.log.info(format!("Group {id} '{}' made.", f.title)),
                Some(Err(e)) => s.log.error(format!("Group Offenders: {e}.")),
                None => {}
            }
        }
        Action::RestoreDefaults => {
            s.settings.meshing = crate::settings::Settings::company().meshing;
            s.save_settings();
        }
    }
}

fn refs(kind: Kind, ids: &[Id]) -> Vec<EntityRef> {
    ids.iter().map(|&i| EntityRef::new(kind, i)).collect()
}

/// Logs the findings, highlights them and keeps them for the buttons.
fn report(s: &mut AppState, f: Findings) {
    for line in &f.lines {
        if f.nodes.is_empty() && f.elements.is_empty() {
            s.log.info(format!("{}: {line}", f.title));
        } else {
            s.log.warn(format!("{}: {line}", f.title));
        }
    }
    let items = refs(Kind::Node, &f.nodes)
        .into_iter()
        .chain(refs(Kind::Element, &f.elements));
    s.doc.selection.set_many(items);
    s.meshing.findings = Some(f);
}

fn some_ids(ids: &[Id]) -> String {
    let shown: Vec<Id> = ids.iter().copied().take(200).collect();
    let more = if ids.len() > shown.len() { ", ..." } else { "" };
    format!("{}{more}", select::format(&shown))
}

fn run_check(s: &mut AppState, kind: CheckKind) {
    let tolerance = s.settings.meshing.tolerance;
    let mut f = Findings {
        title: kind.label().to_string(),
        ..Findings::default()
    };
    let model = &s.doc.model;
    let boundary = |list: Vec<check::Boundary>| -> (usize, Vec<Id>, Vec<Id>) {
        let nodes: BTreeSet<Id> = list.iter().flat_map(|b| b.nodes.iter().copied()).collect();
        let elements: BTreeSet<Id> = list.iter().map(|b| b.element).collect();
        (
            list.len(),
            nodes.into_iter().collect(),
            elements.into_iter().collect(),
        )
    };
    let outcome: Result<(), sf_mesh::MeshError> = (|| {
        match kind {
            CheckKind::FreeEdges => {
                let (count, nodes, elements) = boundary(check::free_edges(model));
                f.lines.push(format!(
                    "{count} free edge(s) on {} shell element(s).",
                    elements.len()
                ));
                f.nodes = nodes;
            }
            CheckKind::FreeFaces => {
                let (count, _, elements) = boundary(check::free_faces(model));
                f.lines.push(format!(
                    "{count} free face(s) on {} solid element(s).",
                    elements.len()
                ));
                f.elements = elements;
            }
            CheckKind::Coincident => {
                let pairs = check::coincident_nodes(model, tolerance)?;
                f.lines.push(format!(
                    "{} coincident node(s) within {}.",
                    pairs.len(),
                    num(tolerance)
                ));
                let nodes: BTreeSet<Id> = pairs.iter().flat_map(|p| [p.keep, p.remove]).collect();
                f.nodes = nodes.into_iter().collect();
            }
            CheckKind::Duplicates => {
                let sets = check::duplicate_elements(model, tolerance)?;
                f.lines
                    .push(format!("{} set(s) of duplicate elements.", sets.len()));
                f.lines.extend(
                    sets.iter()
                        .take(10)
                        .map(|v| format!("Same nodes: elements {}", some_ids(v))),
                );
                // The extra copies, so that deleting them leaves one of each.
                f.elements = sets
                    .iter()
                    .flat_map(|v| v.iter().skip(1).copied())
                    .collect();
            }
            CheckKind::Normals => {
                let pairs = check::inconsistent_normals(model);
                f.lines.push(format!(
                    "{} neighbouring pair(s) of shells face opposite ways.",
                    pairs.len()
                ));
                let (turn, one_sided) = sf_mesh::refine::misaligned(model, None);
                if one_sided {
                    f.lines
                        .push("Part of the surface is one-sided or branches.".into());
                }
                f.elements = turn;
            }
            CheckKind::Unreferenced => {
                let u = check::unreferenced(model);
                f.lines.push(format!(
                    "{} node(s), {} propert(ies), {} material(s) are not used.",
                    u.nodes.len(),
                    u.properties.len(),
                    u.materials.len()
                ));
                if !u.properties.is_empty() {
                    f.lines
                        .push(format!("Properties: {}", some_ids(&u.properties)));
                }
                if !u.materials.is_empty() {
                    f.lines
                        .push(format!("Materials: {}", some_ids(&u.materials)));
                }
                f.nodes = u.nodes;
            }
            CheckKind::Mass => {
                let m = check::mass_summary(model);
                f.lines.push(format!("Mass {}", num(m.mass)));
                f.lines.push(format!(
                    "Centre of gravity {}, {}, {}",
                    num(m.cg[0]),
                    num(m.cg[1]),
                    num(m.cg[2])
                ));
                let i = &m.inertia_cg;
                f.lines.push(format!("Inertia about CG (basic) {i:?}"));
                if !m.skipped.is_empty() {
                    f.lines.push(format!(
                        "{} element(s) had no mass that could be worked out.",
                        m.skipped.len()
                    ));
                }
            }
        }
        Ok(())
    })();
    match outcome {
        Ok(()) => {
            if kind == CheckKind::FreeEdges {
                s.settings.graphics.view.free_edges_only = true;
                s.log
                    .info("Showing free edges only (View Options turns this off).");
            }
            report(s, f);
        }
        Err(e) => s.log.error(format!("Check {}: {e}.", kind.label())),
    }
}

/// Measures the elements, puts the metrics in an output set and contours one.
fn run_quality(s: &mut AppState, elements: Option<&[Id]>, metric: Metric) {
    let limits = s.settings.meshing.thresholds();
    let measured = match quality::check(&s.doc.model, elements, &limits) {
        Ok(r) => r,
        Err(e) => return s.log.error(format!("Mesh quality: {e}.")),
    };
    if measured.values.is_empty() {
        return s
            .log
            .warn("Mesh quality: there are no shell or solid elements to measure.");
    }
    let vectors: Vec<OutputVector> = Metric::ALL
        .iter()
        .filter_map(|m| {
            let (ids, values): (Vec<Id>, Vec<f64>) = measured
                .values
                .iter()
                .filter_map(|(id, q)| m.of(q).map(|v| (*id, v)))
                .unzip();
            (!ids.is_empty()).then(|| OutputVector {
                name: m.label().to_string(),
                quantity: Quantity::Other,
                location: Location::Element,
                ids,
                values,
            })
        })
        .collect();
    let shown = if vectors.iter().any(|v| v.name == metric.label()) {
        metric.label().to_string()
    } else {
        vectors.first().map(|v| v.name.clone()).unwrap_or_default()
    };
    let set = ResultSet {
        title: QUALITY_TITLE.into(),
        subcase: 0,
        kind: ResultKind::Static,
        vectors,
        provenance: None,
        grid_forces: Vec::new(),
    };
    let sets = &mut s.doc.results.sets;
    let at = match sets
        .iter()
        .position(|r| r.subcase == 0 && r.title == QUALITY_TITLE)
    {
        Some(i) => {
            if let Some(slot) = sets.get_mut(i) {
                *slot = set;
            }
            i
        }
        None => {
            sets.push(set);
            sets.len() - 1
        }
    };
    let number = u32::try_from(at + 1).unwrap_or(u32::MAX);
    s.doc.results_changed();
    s.doc.active.output_set = Some(number);
    s.settings.graphics.view.contour_average = false;
    if let Some(v) = s.viewport_mut() {
        v.display.output_set = Some(number);
        v.display.vector = Some(shown);
        v.display.contour = true;
        v.display.deform = false;
        v.display.range = Range::Auto;
    }

    let mut f = Findings {
        title: QUALITY_TITLE.into(),
        ..Findings::default()
    };
    f.lines
        .push(format!("{} element(s) measured.", measured.values.len()));
    for (m, failed) in Metric::ALL.iter().zip(&measured.failed) {
        if let Some((id, worst)) = measured.worst(*m) {
            let limit = if m.low_is_bad() { "below" } else { "above" };
            f.lines.push(format!(
                "{}: worst {} (element {id}); {} {limit} {}",
                m.label(),
                num(worst),
                failed.len(),
                num(limits.limit(*m))
            ));
        }
    }
    if !measured.unreadable.is_empty() {
        f.lines.push(format!(
            "Could not measure elements {}",
            some_ids(&measured.unreadable)
        ));
    }
    f.elements = measured.offenders();
    let offenders = f.elements.len();
    for line in &f.lines {
        s.log.info(format!("{}: {line}", f.title));
    }
    s.log.info(format!(
        "{QUALITY_TITLE}: {offenders} element(s) beyond a threshold."
    ));
    s.meshing.findings = Some(f);
}
