//! The tool forms of the Meshing Toolbox, drawn as FEMAP-like property grids.

use super::{ops, select, Action, CheckKind, Op, Preset, Tool};
use crate::commands::Command;
use crate::entity::Kind;
use crate::panes::entity_editor::fields;
use crate::state::AppState;
use crate::theme::space;
use eframe::egui;
use sf_mesh::copy::Selection;
use sf_mesh::create::NewElement;
use sf_mesh::delete::DeleteOptions;
use sf_mesh::modify::{Method, Numbered, Orientation};
use sf_mesh::quality::Metric;
use sf_mesh::refine::Diagonal;
use sf_mesh::sweep::{Path, Source};
use sf_mesh::transform::Transform;
use sf_model::{Dofs, ElementKind, Id};
use std::collections::BTreeSet;

/// The kind of movement of the Copy / Move tool.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Motion {
    #[default]
    Translate,
    Rotate,
    Reflect,
    Scale,
}

impl Motion {
    const ALL: [Motion; 4] = [
        Motion::Translate,
        Motion::Rotate,
        Motion::Reflect,
        Motion::Scale,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Motion::Translate => "Translate",
            Motion::Rotate => "Rotate",
            Motion::Reflect => "Reflect",
            Motion::Scale => "Scale",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BetweenMode {
    #[default]
    Corners4,
    Lines,
    Corners8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SweepKind {
    #[default]
    Extrude,
    Revolve,
    Curve,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EditKind {
    #[default]
    Split,
    Combine,
    Refine,
    Quadratic,
    Linear,
    Reverse,
    Align,
}

impl EditKind {
    const ALL: [EditKind; 7] = [
        EditKind::Split,
        EditKind::Combine,
        EditKind::Refine,
        EditKind::Quadratic,
        EditKind::Linear,
        EditKind::Reverse,
        EditKind::Align,
    ];
    fn label(self) -> &'static str {
        match self {
            EditKind::Split => "Split quads to triangles",
            EditKind::Combine => "Combine triangles",
            EditKind::Refine => "Refine (2 x 2)",
            EditKind::Quadratic => "Linear to quadratic",
            EditKind::Linear => "Quadratic to linear",
            EditKind::Reverse => "Reverse normals",
            EditKind::Align => "Align normals",
        }
    }
    /// Removes entities or information, so is shown before it is done.
    fn destructive(self) -> bool {
        matches!(self, EditKind::Combine | EditKind::Linear)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum UpdateKind {
    #[default]
    Property,
    Material,
    Theta,
    Direction,
    Vector,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RenumberKind {
    #[default]
    Compress,
    Offset,
    ByCoordinate,
}

/// Every input of every tool; kept between uses.
#[derive(Clone, Debug)]
pub struct Forms {
    pub cs: Id,
    pub out_cs: Id,
    pub xyz: [f64; 3],
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub count: u32,
    pub bias: f64,
    pub between_nodes: bool,
    pub pair: String,
    pub element: NewElement,
    pub element_nodes: String,

    pub between: BetweenMode,
    pub corners: String,
    pub line_a: String,
    pub line_b: String,
    pub divisions: [u32; 3],
    pub biases: [f64; 3],
    pub pid: Id,
    pub triangles: bool,

    pub copy: bool,
    pub motion: Motion,
    pub nodes: String,
    pub elements: String,
    pub vector: [f64; 3],
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub angle: f64,
    pub factors: [f64; 3],
    pub repetitions: u32,
    pub loads: bool,
    pub constraints: bool,
    pub duplicate_properties: bool,
    pub add_to_groups: bool,

    pub sweep: SweepKind,
    pub from_nodes: bool,
    pub source: String,
    pub line_kind: ElementKind,
    pub curve: String,
    pub follow: bool,
    pub delete_source: bool,
    pub layers: u32,
    pub sweep_bias: f64,

    pub merge_nodes: String,
    pub edit: EditKind,
    pub edit_elements: String,
    pub diagonal: Diagonal,
    pub update: UpdateKind,
    pub mid: Id,
    pub theta: f64,
    pub renumber: RenumberKind,
    pub what: Numbered,
    pub offset: f64,
    pub first: u32,
    pub step: u32,
    pub sort: [usize; 3],
    pub delete_nodes: String,
    pub delete_elements: String,
    pub delete: DeleteOptions,
    pub metric: Metric,
    pub quality_elements: String,
}

impl Default for Forms {
    fn default() -> Self {
        Forms {
            cs: 0,
            out_cs: 0,
            xyz: [0.0; 3],
            start: [0.0; 3],
            end: [1.0, 0.0, 0.0],
            count: 11,
            bias: 1.0,
            between_nodes: false,
            pair: String::new(),
            element: NewElement::default(),
            element_nodes: String::new(),
            between: BetweenMode::default(),
            corners: String::new(),
            line_a: String::new(),
            line_b: String::new(),
            divisions: [10, 4, 2],
            biases: [1.0; 3],
            pid: 0,
            triangles: false,
            copy: true,
            motion: Motion::default(),
            nodes: String::new(),
            elements: String::new(),
            vector: [1.0, 0.0, 0.0],
            origin: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            angle: 90.0,
            factors: [1.0; 3],
            repetitions: 1,
            loads: true,
            constraints: true,
            duplicate_properties: false,
            add_to_groups: false,
            sweep: SweepKind::default(),
            from_nodes: false,
            source: String::new(),
            line_kind: ElementKind::Bar,
            curve: String::new(),
            follow: false,
            delete_source: false,
            layers: 4,
            sweep_bias: 1.0,
            merge_nodes: String::new(),
            edit: EditKind::default(),
            edit_elements: String::new(),
            diagonal: Diagonal::default(),
            update: UpdateKind::default(),
            mid: 0,
            theta: 0.0,
            renumber: RenumberKind::default(),
            what: Numbered::Nodes,
            offset: 1000.0,
            first: 1,
            step: 1,
            sort: [0, 1, 2],
            delete_nodes: String::new(),
            delete_elements: String::new(),
            delete: DeleteOptions {
                cascade: false,
                orphan_nodes: true,
            },
            metric: Metric::Aspect,
            quality_elements: String::new(),
        }
    }
}

impl Forms {
    pub fn preset(&mut self, preset: Preset) {
        match preset {
            Preset::Keep => {}
            Preset::Extrude => self.sweep = SweepKind::Extrude,
            Preset::Revolve => self.sweep = SweepKind::Revolve,
            Preset::Copy(m) => (self.copy, self.motion) = (true, m),
            Preset::Move(m) => (self.copy, self.motion) = (false, m),
        }
    }
}

// ------------------------------------------------------------------- inputs

fn selected(s: &AppState, kind: Kind) -> Vec<Id> {
    s.doc
        .selection
        .items
        .iter()
        .filter(|r| r.kind == kind)
        .map(|r| r.id)
        .collect()
}

/// The ids typed in a pick box or, when it is empty, the selected ones.
pub fn picked(s: &AppState, text: &str, kind: Kind) -> Result<Vec<Id>, String> {
    if text.trim().is_empty() {
        Ok(selected(s, kind))
    } else {
        select::parse(text)
    }
}

fn some(s: &AppState, text: &str, kind: Kind, what: &str) -> Result<Vec<Id>, String> {
    let ids = picked(s, text, kind)?;
    if ids.is_empty() {
        return Err(format!(
            "Pick {what}: select them in the model or type their ids."
        ));
    }
    Ok(ids)
}

/// `None` (everything) when nothing is typed or selected.
fn or_all(s: &AppState, text: &str, kind: Kind) -> Result<Option<Vec<Id>>, String> {
    let ids = picked(s, text, kind)?;
    Ok((!ids.is_empty()).then_some(ids))
}

fn exactly<const N: usize>(ids: Vec<Id>, what: &str) -> Result<[Id; N], String> {
    let n = ids.len();
    ids.try_into()
        .map_err(|_| format!("{what} needs exactly {N} nodes; {n} given."))
}

/// A pick box: typed ids, or the selection, with a button to copy it in.
fn pick(ui: &mut egui::Ui, s: &AppState, label: &str, text: &mut String, kind: Kind, empty: &str) {
    pick_or(ui, s, label, text, Some(kind), empty);
}

/// As [`pick`]; with no kind the selection is not offered.
fn pick_or(
    ui: &mut egui::Ui,
    s: &AppState,
    label: &str,
    text: &mut String,
    kind: Option<Kind>,
    empty: &str,
) {
    let chosen = kind.map(|k| selected(s, k)).unwrap_or_default();
    fields::row(ui, label, |ui| {
        let width = (ui.available_width() - 46.0).clamp(60.0, 200.0);
        let hint = if chosen.is_empty() {
            empty.to_string()
        } else {
            format!("selection ({})", chosen.len())
        };
        let r = ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(width)
                .hint_text(hint),
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
        let button = ui.add_enabled(!chosen.is_empty(), egui::Button::new("Pick"));
        if button
            .on_hover_text("Copy the selected ids into the box")
            .clicked()
        {
            *text = select::format(&chosen);
        }
    });
}

fn whole(ui: &mut egui::Ui, label: &str, v: &mut u32, lo: u32) {
    fields::row(ui, label, |ui| {
        let drag = crate::numbers::drag(ui, v)
            .speed(0.1)
            .range(lo..=1_000_000_000)
            .update_while_editing(false);
        ui.add_sized([90.0, ui.spacing().interact_size.y], drag);
    });
}

fn tick(ui: &mut egui::Ui, label: &str, v: &mut bool) {
    fields::row(ui, label, |ui| {
        let r = crate::theme::checkbox(ui, v, "");
        let on = *v;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    });
}

fn choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut T,
    list: &[T],
    name: impl Fn(T) -> String,
) {
    fields::row(ui, label, |ui| {
        fields::combo(ui, label, name(*v), |ui| {
            for &item in list {
                ui.selectable_value(v, item, name(item));
            }
        });
    });
}

fn titles<'a>(it: impl Iterator<Item = (&'a u32, &'a String)>) -> Vec<(u32, String)> {
    it.map(|(i, t)| (*i, t.clone())).collect()
}

fn system(ui: &mut egui::Ui, s: &AppState, label: &str, v: &mut Id) {
    let list = titles(s.doc.model.coord_systems.iter().map(|(i, c)| (i, &c.title)));
    fields::row(ui, label, |ui| fields::cs_picker(ui, label, v, &list));
}

fn property(ui: &mut egui::Ui, s: &AppState, v: &mut Id) {
    let list = titles(s.doc.model.properties.iter().map(|(i, p)| (i, &p.title)));
    fields::row(ui, "Property", |ui| {
        fields::id_picker(ui, "mesh-property", v, &list, "0..None")
    });
}

// -------------------------------------------------------------------- forms

/// What a tool's buttons would do.
struct Buttons {
    op: Option<Result<Op, String>>,
    preview_first: bool,
}

fn op_of(op: Result<Op, String>) -> Buttons {
    Buttons {
        op: Some(op),
        preview_first: false,
    }
}

fn node(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    system(ui, s, "Coord Sys", &mut f.cs);
    fields::vector(ui, "Position", &mut f.xyz);
    system(ui, s, "Output Sys", &mut f.out_cs);
    op_of(Ok(Op::Node {
        cs: f.cs,
        xyz: f.xyz,
        out_cs: f.out_cs,
    }))
}

fn node_line(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    tick(ui, "Between 2 nodes", &mut f.between_nodes);
    if f.between_nodes {
        pick(ui, s, "End Nodes", &mut f.pair, Kind::Node, "two node ids");
        whole(ui, "Divisions", &mut f.count, 2);
    } else {
        system(ui, s, "Coord Sys", &mut f.cs);
        fields::vector(ui, "Start", &mut f.start);
        fields::vector(ui, "End", &mut f.end);
        whole(ui, "Node Count", &mut f.count, 2);
    }
    fields::number(ui, "Bias (last/first)", &mut f.bias);
    op_of(if f.between_nodes {
        some(s, &f.pair, Kind::Node, "the two end nodes")
            .and_then(|ids| exactly::<2>(ids, "A line"))
            .map(|[a, b]| Op::NodesBetween {
                a,
                b,
                divisions: f.count,
                bias: f.bias,
            })
    } else {
        let (start, end) = (f.start, f.end);
        Ok(Op::NodesOnLine {
            cs: f.cs,
            start,
            end,
            count: f.count,
            bias: f.bias,
            out_cs: 0,
        })
    })
}

const KINDS: [ElementKind; 19] = {
    use ElementKind as K;
    [
        K::Rod,
        K::Bar,
        K::Beam,
        K::Spring,
        K::Bush,
        K::Mass,
        K::Tria3,
        K::Quad4,
        K::Tria6,
        K::Quad8,
        K::Shear,
        K::Tetra4,
        K::Tetra10,
        K::Penta6,
        K::Penta15,
        K::Hexa8,
        K::Hexa20,
        K::Rigid,
        K::Interp,
    ]
};

fn element(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    use ElementKind as K;
    choose(ui, "Type", &mut f.element.kind, &KINDS, |k| {
        k.name().to_string()
    });
    let kind = f.element.kind;
    if !matches!(kind, K::Mass | K::Rigid | K::Interp) {
        property(ui, s, &mut f.element.pid);
    }
    let hint = match kind.node_count() {
        Some(n) => format!("{n} node ids, in order"),
        None if kind == K::Rigid => "independent, then dependent".into(),
        None if kind == K::Interp => "reference, then others".into(),
        None => "1 or 2 node ids".into(),
    };
    pick(ui, s, "Nodes", &mut f.element_nodes, Kind::Node, &hint);
    match kind {
        K::Bar | K::Beam | K::Bush => fields::vector(ui, "Orientation", &mut f.element.orient),
        K::Mass => fields::number(ui, "Mass", &mut f.element.mass),
        K::Spring => {
            let mut dof = u32::from(f.element.spring_dof);
            whole(ui, "DOF", &mut dof, 1);
            f.element.spring_dof = dof.min(6) as u8;
            if f.element.pid == 0 {
                fields::number(ui, "Stiffness", &mut f.element.stiffness);
            }
        }
        K::Rigid | K::Interp => {
            let dofs: &mut Dofs = &mut f.element.dofs;
            fields::row(ui, "DOFs", |ui| fields::dofs(ui, dofs));
        }
        _ => {}
    }
    op_of(
        some(s, &f.element_nodes, Kind::Node, "the element's nodes").map(|nodes| {
            let pid = if matches!(kind, K::Mass | K::Rigid | K::Interp) {
                0
            } else {
                f.element.pid
            };
            Op::Element(NewElement {
                pid,
                nodes,
                ..f.element.clone()
            })
        }),
    )
}

fn between(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    let modes = [
        BetweenMode::Corners4,
        BetweenMode::Lines,
        BetweenMode::Corners8,
    ];
    choose(ui, "Method", &mut f.between, &modes, |m| match m {
        BetweenMode::Corners4 => "4 corner nodes".into(),
        BetweenMode::Lines => "2 lines of nodes".into(),
        BetweenMode::Corners8 => "8 corner nodes (hex)".into(),
    });
    property(ui, s, &mut f.pid);
    match f.between {
        BetweenMode::Corners4 => {
            pick(
                ui,
                s,
                "Corners",
                &mut f.corners,
                Kind::Node,
                "4 ids round the face",
            );
            whole(ui, "Divisions 1-2", &mut f.divisions[0], 1);
            whole(ui, "Divisions 1-4", &mut f.divisions[1], 1);
            fields::number(ui, "Bias 1-2", &mut f.biases[0]);
            fields::number(ui, "Bias 1-4", &mut f.biases[1]);
        }
        BetweenMode::Lines => {
            pick(
                ui,
                s,
                "First Line",
                &mut f.line_a,
                Kind::Node,
                "ids along the line",
            );
            pick(
                ui,
                s,
                "Second Line",
                &mut f.line_b,
                Kind::Node,
                "ids along the line",
            );
            whole(ui, "Divisions Across", &mut f.divisions[1], 1);
            fields::number(ui, "Bias", &mut f.biases[1]);
        }
        BetweenMode::Corners8 => {
            pick(
                ui,
                s,
                "Corners",
                &mut f.corners,
                Kind::Node,
                "4 ids, then 4 opposite",
            );
            for (i, name) in ["Divisions 1-2", "Divisions 1-4", "Divisions 1-5"]
                .into_iter()
                .enumerate()
            {
                whole(ui, name, &mut f.divisions[i], 1);
            }
            for (i, name) in ["Bias 1-2", "Bias 1-4", "Bias 1-5"].into_iter().enumerate() {
                fields::number(ui, name, &mut f.biases[i]);
            }
        }
    }
    if f.between != BetweenMode::Corners8 {
        tick(ui, "Triangles", &mut f.triangles);
    }
    if f.between != BetweenMode::Lines {
        system(ui, s, "Interpolate in", &mut f.cs);
    }
    let mut opts = s.settings.meshing.between();
    (opts.pid, opts.triangles, opts.cs) = (f.pid, f.triangles, f.cs);
    let [m, n, k] = f.divisions;
    op_of(match f.between {
        BetweenMode::Corners4 => some(s, &f.corners, Kind::Node, "the corner nodes")
            .and_then(|ids| exactly::<4>(ids, "A surface"))
            .map(|corners| Op::Surface {
                corners,
                m,
                n,
                bias: [f.biases[0], f.biases[1]],
                opts,
            }),
        BetweenMode::Lines => some(s, &f.line_a, Kind::Node, "the first line").and_then(|a| {
            let b = some(s, &f.line_b, Kind::Node, "the second line")?;
            Ok(Op::Ruled {
                a,
                b,
                across: n,
                bias: f.biases[1],
                opts,
            })
        }),
        BetweenMode::Corners8 => some(s, &f.corners, Kind::Node, "the corner nodes")
            .and_then(|ids| exactly::<8>(ids, "A block"))
            .map(|corners| Op::Block {
                corners,
                divisions: [m, n, k],
                bias: f.biases,
                opts,
            }),
    })
}

fn transform(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    choose(ui, "Operation", &mut f.copy, &[true, false], |c| {
        if c {
            "Copy".into()
        } else {
            "Move".into()
        }
    });
    choose(ui, "Movement", &mut f.motion, &Motion::ALL, |m| {
        m.label().to_string()
    });
    pick(
        ui,
        s,
        "Elements",
        &mut f.elements,
        Kind::Element,
        "element ids",
    );
    pick(ui, s, "Nodes", &mut f.nodes, Kind::Node, "extra node ids");
    system(ui, s, "Coord Sys", &mut f.cs);
    match f.motion {
        Motion::Translate => fields::vector(ui, "Vector", &mut f.vector),
        Motion::Rotate => {
            fields::vector(ui, "Axis Point", &mut f.origin);
            fields::vector(ui, "Axis", &mut f.axis);
            fields::number(ui, "Angle (deg)", &mut f.angle);
        }
        Motion::Reflect => {
            fields::vector(ui, "Plane Point", &mut f.origin);
            fields::vector(ui, "Plane Normal", &mut f.axis);
        }
        Motion::Scale => {
            fields::vector(ui, "About", &mut f.origin);
            fields::vector(ui, "Factor", &mut f.factors);
        }
    }
    if f.copy {
        whole(ui, "Repetitions", &mut f.repetitions, 1);
        tick(ui, "Copy Loads", &mut f.loads);
        tick(ui, "Copy Constraints", &mut f.constraints);
        tick(ui, "New Properties", &mut f.duplicate_properties);
        tick(ui, "Add to Groups", &mut f.add_to_groups);
    } else {
        tick(ui, "Turn Loads", &mut f.loads);
    }
    let (cs, origin) = (f.cs, f.origin);
    let t = match f.motion {
        Motion::Translate => Transform::Translate {
            cs,
            vector: f.vector,
        },
        Motion::Rotate => Transform::Rotate {
            cs,
            origin,
            axis: f.axis,
            angle: f.angle,
        },
        Motion::Reflect => Transform::Reflect {
            cs,
            origin,
            normal: f.axis,
        },
        Motion::Scale => Transform::Scale {
            cs,
            origin,
            factors: f.factors,
        },
    };
    let sel = picked(s, &f.elements, Kind::Element).and_then(|elements| {
        Ok(Selection {
            elements,
            nodes: picked(s, &f.nodes, Kind::Node)?,
        })
    });
    op_of(sel.map(|sel| {
        if f.copy {
            let mut opts = s.settings.meshing.copy();
            (opts.repetitions, opts.loads, opts.constraints) =
                (f.repetitions, f.loads, f.constraints);
            (opts.duplicate_properties, opts.add_to_groups) =
                (f.duplicate_properties, f.add_to_groups);
            Op::Copy { sel, t, opts }
        } else {
            Op::Move {
                sel,
                t,
                loads: f.loads,
            }
        }
    }))
}

fn sweep(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    let kinds = [SweepKind::Extrude, SweepKind::Revolve, SweepKind::Curve];
    choose(ui, "Method", &mut f.sweep, &kinds, |k| match k {
        SweepKind::Extrude => "Along a vector".into(),
        SweepKind::Revolve => "About an axis".into(),
        SweepKind::Curve => "Along a curve of nodes".into(),
    });
    choose(ui, "Sweep", &mut f.from_nodes, &[false, true], |n| {
        if n {
            "Nodes to line elements".into()
        } else {
            "Elements".into()
        }
    });
    let kind = if f.from_nodes {
        Kind::Node
    } else {
        Kind::Element
    };
    pick(
        ui,
        s,
        "Source",
        &mut f.source,
        kind,
        if f.from_nodes {
            "node ids"
        } else {
            "element ids"
        },
    );
    match f.sweep {
        SweepKind::Extrude => {
            system(ui, s, "Coord Sys", &mut f.cs);
            fields::vector(ui, "Vector", &mut f.vector);
        }
        SweepKind::Revolve => {
            system(ui, s, "Coord Sys", &mut f.cs);
            fields::vector(ui, "Axis Point", &mut f.origin);
            fields::vector(ui, "Axis", &mut f.axis);
            fields::number(ui, "Angle (deg)", &mut f.angle);
        }
        SweepKind::Curve => {
            pick(
                ui,
                s,
                "Curve Nodes",
                &mut f.curve,
                Kind::Node,
                "ids along the curve",
            );
            tick(ui, "Turn with Curve", &mut f.follow);
        }
    }
    if f.sweep != SweepKind::Curve {
        whole(ui, "Layers", &mut f.layers, 1);
        fields::number(ui, "Bias (last/first)", &mut f.sweep_bias);
    }
    property(ui, s, &mut f.pid);
    if f.from_nodes {
        let kinds = [ElementKind::Rod, ElementKind::Bar, ElementKind::Beam];
        choose(ui, "Line Type", &mut f.line_kind, &kinds, |k| {
            k.name().to_string()
        });
        fields::vector(ui, "Orientation", &mut f.element.orient);
    } else {
        tick(ui, "Delete Source", &mut f.delete_source);
    }
    let path = match f.sweep {
        SweepKind::Extrude => Ok(Path::Vector {
            cs: f.cs,
            vector: f.vector,
        }),
        SweepKind::Revolve => Ok(Path::Revolve {
            cs: f.cs,
            origin: f.origin,
            axis: f.axis,
            angle: f.angle,
        }),
        SweepKind::Curve => {
            some(s, &f.curve, Kind::Node, "the curve nodes").map(|nodes| Path::Curve {
                nodes,
                follow: f.follow,
            })
        }
    };
    let mut opts = s.settings.meshing.sweep();
    (opts.divisions, opts.bias, opts.pid) = (f.layers, f.sweep_bias, f.pid);
    (opts.line_kind, opts.orient) = (f.line_kind, f.element.orient);
    opts.delete_source = f.delete_source && !f.from_nodes;
    let source = some(s, &f.source, kind, "what to sweep").map(|ids| {
        if f.from_nodes {
            Source::Nodes(ids)
        } else {
            Source::Elements(ids)
        }
    });
    op_of(source.and_then(|source| {
        Ok(Op::Sweep {
            source,
            path: path?,
            opts,
        })
    }))
}

fn merge(
    ui: &mut egui::Ui,
    s: &AppState,
    f: &mut Forms,
) -> (Buttons, super::settings::MeshSettings) {
    let mut cfg = s.settings.meshing.clone();
    // The preview selects what it would join; that selection must not then narrow the merge.
    let chosen: BTreeSet<Id> = selected(s, Kind::Node).into_iter().collect();
    let highlighted = match &s.meshing.preview {
        Some(ops::Preview {
            op: Op::Merge(o),
            nodes,
            ..
        }) if nodes.iter().copied().collect::<BTreeSet<_>>() == chosen => Some(o.nodes.clone()),
        _ => None,
    };
    let typed_or_shown = if highlighted.is_some() {
        None
    } else {
        Some(Kind::Node)
    };
    pick_or(
        ui,
        s,
        "Nodes",
        &mut f.merge_nodes,
        typed_or_shown,
        "all nodes",
    );
    fields::number(ui, "Tolerance", &mut cfg.tolerance);
    choose(
        ui,
        "Keep",
        &mut cfg.merge_keep_highest,
        &[false, true],
        |h| {
            if h {
                "Highest id".into()
            } else {
                "Lowest id".into()
            }
        },
    );
    tick(ui, "Same Output Sys", &mut cfg.merge_same_output_cs);
    tick(ui, "Keep SPCs Apart", &mut cfg.merge_keep_constraints_apart);
    let typed = f.merge_nodes.trim();
    let nodes = if !typed.is_empty() {
        select::parse(typed).map(Some)
    } else {
        Ok(highlighted
            .unwrap_or_else(|| (!chosen.is_empty()).then(|| chosen.into_iter().collect())))
    };
    let mut opts = cfg.merge();
    let op = nodes.map(|nodes| {
        opts.nodes = nodes;
        Op::Merge(opts)
    });
    (
        Buttons {
            op: Some(op),
            preview_first: true,
        },
        cfg,
    )
}

fn edit(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    choose(ui, "Operation", &mut f.edit, &EditKind::ALL, |k| {
        k.label().to_string()
    });
    let empty = if f.edit == EditKind::Align {
        "follow the lowest id"
    } else {
        "all elements"
    };
    pick(
        ui,
        s,
        if f.edit == EditKind::Align {
            "Seed Element"
        } else {
            "Elements"
        },
        &mut f.edit_elements,
        Kind::Element,
        empty,
    );
    match f.edit {
        EditKind::Split => {
            let list = [Diagonal::Shortest, Diagonal::First, Diagonal::Second];
            choose(ui, "Diagonal", &mut f.diagonal, &list, |d| match d {
                Diagonal::Shortest => "Shortest".into(),
                Diagonal::First => "Corners 1-3".into(),
                Diagonal::Second => "Corners 2-4".into(),
            });
        }
        EditKind::Combine => {
            fields::fixed(
                ui,
                "Max Fold (deg)",
                crate::entity::num(s.settings.meshing.combine_max_fold),
            );
            fields::fixed(
                ui,
                "Max Angle Error",
                crate::entity::num(s.settings.meshing.combine_max_angle_error),
            );
        }
        _ => {}
    }
    let elements = or_all(s, &f.edit_elements, Kind::Element);
    let diagonal = f.diagonal;
    let opts = s.settings.meshing.combine();
    let kind = f.edit;
    Buttons {
        op: Some(elements.map(|elements| match kind {
            EditKind::Split => Op::Split { elements, diagonal },
            EditKind::Combine => Op::Combine { elements, opts },
            EditKind::Refine => Op::Refine { elements },
            EditKind::Quadratic => Op::Quadratic { elements },
            EditKind::Linear => Op::Linear { elements },
            EditKind::Reverse => Op::Reverse { elements },
            EditKind::Align => Op::Align {
                seed: elements.and_then(|e| e.first().copied()),
            },
        })),
        preview_first: kind.destructive(),
    }
}

fn update(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    let list = [
        UpdateKind::Property,
        UpdateKind::Material,
        UpdateKind::Theta,
        UpdateKind::Direction,
        UpdateKind::Vector,
    ];
    choose(ui, "Change", &mut f.update, &list, |k| match k {
        UpdateKind::Property => "Property".into(),
        UpdateKind::Material => "Material".into(),
        UpdateKind::Theta => "Material angle".into(),
        UpdateKind::Direction => "Material direction".into(),
        UpdateKind::Vector => "Orientation vector".into(),
    });
    pick(
        ui,
        s,
        "Elements",
        &mut f.elements,
        Kind::Element,
        "element ids",
    );
    match f.update {
        UpdateKind::Property => property(ui, s, &mut f.pid),
        UpdateKind::Material => {
            let list = titles(s.doc.model.materials.iter().map(|(i, m)| (i, &m.title)));
            fields::row(ui, "Material", |ui| {
                fields::material_picker(ui, "mesh-material", &mut f.mid, &list)
            });
        }
        UpdateKind::Theta => fields::number(ui, "Angle (deg)", &mut f.theta),
        UpdateKind::Direction => fields::vector(ui, "Direction", &mut f.vector),
        UpdateKind::Vector => fields::vector(ui, "Vector", &mut f.element.orient),
    }
    let (kind, pid, mid, theta) = (f.update, f.pid, f.mid, f.theta);
    let (direction, vector) = (f.vector, f.element.orient);
    op_of(
        some(s, &f.elements, Kind::Element, "the elements").map(|elements| match kind {
            UpdateKind::Property => Op::SetProperty { elements, pid },
            UpdateKind::Material => Op::SetMaterial { elements, mid },
            UpdateKind::Theta => Op::Orient {
                elements,
                orientation: Orientation::Theta(theta),
            },
            UpdateKind::Direction => Op::Orient {
                elements,
                orientation: Orientation::Direction(direction),
            },
            UpdateKind::Vector => Op::Orient {
                elements,
                orientation: Orientation::Vector(vector),
            },
        }),
    )
}

fn renumber(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    choose(ui, "Entities", &mut f.what, &Numbered::ALL, |w| {
        w.label().to_string()
    });
    let list = [
        RenumberKind::Compress,
        RenumberKind::Offset,
        RenumberKind::ByCoordinate,
    ];
    choose(ui, "Method", &mut f.renumber, &list, |k| match k {
        RenumberKind::Compress => "Compress in order".into(),
        RenumberKind::Offset => "Add an offset".into(),
        RenumberKind::ByCoordinate => "Sort by position".into(),
    });
    match f.renumber {
        RenumberKind::Offset => fields::number(ui, "Offset", &mut f.offset),
        kind => {
            whole(ui, "Start Id", &mut f.first, 1);
            whole(ui, "Step", &mut f.step, 1);
            if kind == RenumberKind::ByCoordinate {
                system(ui, s, "Coord Sys", &mut f.cs);
                let orders = [
                    [0, 1, 2],
                    [0, 2, 1],
                    [1, 0, 2],
                    [1, 2, 0],
                    [2, 0, 1],
                    [2, 1, 0],
                ];
                choose(ui, "Sort Order", &mut f.sort, &orders, |o| {
                    o.iter()
                        .map(|&a| ["X", "Y", "Z"].get(a).copied().unwrap_or("?"))
                        .collect::<Vec<_>>()
                        .join(" then ")
                });
            }
        }
    }
    let method = match f.renumber {
        RenumberKind::Offset => Method::Offset(f.offset as i64),
        RenumberKind::Compress => Method::Compress {
            start: f.first,
            step: f.step,
        },
        RenumberKind::ByCoordinate => Method::ByCoordinate {
            start: f.first,
            step: f.step,
            cs: f.cs,
            order: f.sort,
            tolerance: s.settings.meshing.tolerance,
        },
    };
    Buttons {
        op: Some(Ok(Op::Renumber {
            what: f.what,
            subset: None,
            method,
        })),
        preview_first: true,
    }
}

fn delete(ui: &mut egui::Ui, s: &AppState, f: &mut Forms) -> Buttons {
    pick(
        ui,
        s,
        "Elements",
        &mut f.delete_elements,
        Kind::Element,
        "element ids",
    );
    pick(ui, s, "Nodes", &mut f.delete_nodes, Kind::Node, "node ids");
    tick(ui, "Delete Dependents", &mut f.delete.cascade);
    tick(ui, "Delete Orphan Nodes", &mut f.delete.orphan_nodes);
    let elements = picked(s, &f.delete_elements, Kind::Element);
    let nodes = picked(s, &f.delete_nodes, Kind::Node);
    let opts = f.delete;
    let op = elements.and_then(|elements| {
        Ok(Op::Delete {
            nodes: nodes?,
            elements,
            opts,
        })
    });
    Buttons {
        op: Some(op),
        preview_first: true,
    }
}

fn quality(ui: &mut egui::Ui, s: &AppState, f: &mut Forms, out: &mut Vec<Command>) -> Buttons {
    choose(ui, "Contour", &mut f.metric, &Metric::ALL, |m| {
        m.label().to_string()
    });
    pick(
        ui,
        s,
        "Elements",
        &mut f.quality_elements,
        Kind::Element,
        "all elements",
    );
    if fields::button(ui, "", "Check Quality") {
        let typed = f.quality_elements.trim();
        match or_all(s, typed, Kind::Element) {
            Ok(elements) => out.push(Command::Mesh(Action::Quality {
                elements,
                metric: f.metric,
            })),
            Err(e) => out.push(Command::Mesh(Action::Problem(e))),
        }
    }
    Buttons {
        op: None,
        preview_first: false,
    }
}

fn check(ui: &mut egui::Ui, s: &AppState, out: &mut Vec<Command>) -> Buttons {
    fields::fixed(
        ui,
        "Tolerance",
        crate::entity::num(s.settings.meshing.tolerance),
    );
    for kind in CheckKind::ALL {
        if fields::button(ui, kind.label(), "Check") {
            out.push(Command::Mesh(Action::Check(kind)));
        }
    }
    Buttons {
        op: None,
        preview_first: false,
    }
}

fn options(
    ui: &mut egui::Ui,
    s: &AppState,
    out: &mut Vec<Command>,
) -> (Buttons, super::settings::MeshSettings) {
    let mut c = s.settings.meshing.clone();
    fields::number(ui, "Merge Tolerance", &mut c.tolerance);
    fields::number(ui, "Weld Tolerance", &mut c.weld_tolerance);
    whole(ui, "First Node Id", &mut c.node_start, 0);
    whole(ui, "First Element Id", &mut c.element_start, 0);
    whole(ui, "First Property Id", &mut c.property_start, 0);
    whole(ui, "First Group Id", &mut c.group_start, 0);
    let mut max = u32::try_from(c.max_new).unwrap_or(u32::MAX);
    whole(ui, "Most New Entities", &mut max, 1);
    c.max_new = u64::from(max);
    fields::number(ui, "Combine Max Fold", &mut c.combine_max_fold);
    fields::number(ui, "Combine Angle Error", &mut c.combine_max_angle_error);
    let q = &mut c.quality;
    fields::number(ui, "Max Aspect Ratio", &mut q.aspect);
    fields::number(ui, "Max Skew", &mut q.skew);
    fields::number(ui, "Max Taper", &mut q.taper);
    fields::number(ui, "Max Warp", &mut q.warp);
    fields::number(ui, "Min Jacobian", &mut q.jacobian);
    fields::number(ui, "Min Angle", &mut q.min_angle);
    fields::number(ui, "Max Angle", &mut q.max_angle);
    if fields::button(ui, "Id 0 = next free", "Restore Defaults") {
        out.push(Command::Mesh(Action::RestoreDefaults));
    }
    (
        Buttons {
            op: None,
            preview_first: false,
        },
        c,
    )
}

fn note(ui: &mut egui::Ui, text: &str) {
    let p = crate::icons::palette(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.add_space(space::M);
        ui.label(
            egui::RichText::new(text)
                .small()
                .color(crate::theme::rgb(p.weak)),
        );
    });
}

/// The body of one open tool. Returns the commands its buttons asked for.
pub fn show(ui: &mut egui::Ui, s: &mut AppState, tool: Tool) -> Vec<Command> {
    let mut out = Vec::new();
    let mut f = std::mem::take(&mut s.meshing.form);
    let mut changed_settings = None;
    let mut buttons = None;
    fields::grid(ui, tool.key(), |ui| {
        buttons = Some(match tool {
            Tool::Node => node(ui, s, &mut f),
            Tool::NodeLine => node_line(ui, s, &mut f),
            Tool::Element => element(ui, s, &mut f),
            Tool::Between => between(ui, s, &mut f),
            Tool::Transform => transform(ui, s, &mut f),
            Tool::Sweep => sweep(ui, s, &mut f),
            Tool::Merge => {
                let (b, c) = merge(ui, s, &mut f);
                changed_settings = Some(c);
                b
            }
            Tool::Edit => edit(ui, s, &mut f),
            Tool::Update => update(ui, s, &mut f),
            Tool::Renumber => renumber(ui, s, &mut f),
            Tool::Delete => delete(ui, s, &mut f),
            Tool::Quality => quality(ui, s, &mut f, &mut out),
            Tool::Check => check(ui, s, &mut out),
            Tool::Options => {
                let (b, c) = options(ui, s, &mut out);
                changed_settings = Some(c);
                b
            }
        });
    });
    s.meshing.form = f;
    if let Some(c) = changed_settings {
        if c != s.settings.meshing {
            s.settings.meshing = c;
            s.settings.meshing.sanitise();
            s.save_settings();
        }
    }
    if let Some(Buttons {
        op: Some(op),
        preview_first,
    }) = buttons
    {
        let ready = match (&op, &s.meshing.preview) {
            (Ok(op), Some(p)) => p.op == *op && p.revision == s.doc.revision(),
            _ => false,
        };
        ui.add_space(space::XS);
        ui.horizontal(|ui| {
            ui.add_space(space::M);
            let mut ask = |action: fn(Box<Op>) -> Action| match &op {
                Ok(op) => out.push(Command::Mesh(action(Box::new(op.clone())))),
                Err(e) => s.meshing.message = Some(e.clone()),
            };
            if preview_first {
                if ui.button("Preview").clicked() {
                    ask(Action::Preview);
                }
                if ui.add_enabled(ready, egui::Button::new("Apply")).clicked() {
                    ask(Action::Run);
                }
            } else if crate::theme::primary(ui, "Apply").clicked() {
                ask(Action::Run);
            }
        });
    }
    if let Some(message) = &s.meshing.message {
        let p = crate::icons::palette(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            ui.add_space(space::M);
            ui.colored_label(crate::theme::rgb(p.accent), message);
        });
    }
    if let Some(p) = &s.meshing.preview {
        for line in &p.lines {
            note(ui, line);
        }
    }
    if matches!(tool, Tool::Quality | Tool::Check) {
        if let Some(found) = &s.meshing.findings {
            ui.add_space(space::XS);
            for line in &found.lines {
                note(ui, line);
            }
            let any = !found.nodes.is_empty() || !found.elements.is_empty();
            ui.horizontal(|ui| {
                ui.add_space(space::M);
                if ui
                    .add_enabled(any, egui::Button::new("Select Offenders"))
                    .clicked()
                {
                    out.push(Command::Mesh(Action::SelectFindings));
                }
                if ui
                    .add_enabled(any, egui::Button::new("Group Offenders"))
                    .clicked()
                {
                    out.push(Command::Mesh(Action::GroupFindings));
                }
            });
        }
    }
    ui.add_space(space::S);
    out
}
