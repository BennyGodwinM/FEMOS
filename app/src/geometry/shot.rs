//! `--show geom:<scenario>`: geometry built with the commands a user would run.

use super::{Action, FormKind, On, Op};
use crate::commands::{self, Command};
use crate::document::Document;
use crate::entity::{EntityRef, Kind};
use crate::gfx::config::View;
use crate::state::AppState;
use sf_automesh::{LineElement, Options};
use sf_model::sf_geom::{GeoLoadKind, Sizing};
use sf_model::*;

pub const SCENARIOS: [&str; 6] = [
    "curves",
    "surface-hole",
    "mesh-free",
    "mesh-mapped",
    "size-on-curve",
    "solved-hole",
];

fn geometry(s: &mut AppState, action: Action) {
    commands::dispatch(s, Command::Geometry(action));
}

fn op(s: &mut AppState, op: Op) {
    geometry(s, Action::Run(Box::new(op)));
}

/// A new document holding an aluminium shell property.
pub fn start(s: &mut AppState, title: &str, thickness: f64) {
    let mut model = Model {
        title: title.into(),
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
            thermal: None,
        },
    );
    model.properties.insert(
        1,
        Property {
            id: 1,
            title: "Skin".into(),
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
    let doc = Document::new(model, s.settings.undo_levels);
    s.set_document(doc);
    s.settings.geometry.mesh.pid = 1;
}

/// The curves of a flat plate with a central hole.
pub struct Plate {
    pub surface: Id,

    pub right: Id,

    pub left: Id,
    pub hole: Id,
    /// The lower left corner point.
    pub corner: Id,
}

/// A `length` by `width` plate along x, centred, with a hole of `diameter`.
pub fn plate_with_hole(s: &mut AppState, length: f64, width: f64, diameter: f64) -> Option<Plate> {
    op(
        s,
        Op::Rectangle {
            corner: [-length / 2.0, -width / 2.0, 0.0],
            width: length,
            height: width,
            surface: false,
        },
    );
    op(
        s,
        Op::Circle {
            center: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            radius: diameter / 2.0,
        },
    );
    let curves: Vec<Id> = s.doc.model.geometry.curves.keys().copied().collect();
    let [_, right, _, left, hole]: [Id; 5] = curves.clone().try_into().ok()?;
    op(s, Op::Surface(curves));
    Some(Plate {
        surface: *s.doc.model.geometry.surfaces.keys().next()?,

        right,

        left,
        hole,
        corner: *s.doc.model.geometry.points.keys().next()?,
    })
}

fn divisions(s: &mut AppState, curves: Vec<Id>, n: u32) {
    op(
        s,
        Op::SizeCurve {
            curves,
            sizing: Sizing {
                divisions: Some(n),
                ..Sizing::default()
            },
        },
    );
}

fn mesh(s: &mut AppState, surfaces: Vec<Id>, size: f64) {
    let options = Options {
        size,
        ..s.settings.geometry.mesh
    };
    op(s, Op::MeshSurface { surfaces, options });
}

/// The tension test: the plate meshed, held on the left, pulled by `force` on
/// the right, with a static analysis. Returns the hole's curve.
pub fn tension(s: &mut AppState, force: f64, size: f64, around_hole: u32) -> Option<Plate> {
    start(s, "Plate with a hole in tension", 2.0);
    let p = plate_with_hole(s, 200.0, 100.0, 20.0)?;
    divisions(s, vec![p.hole], around_hole);
    mesh(s, vec![p.surface], size);
    op(
        s,
        Op::Load {
            set: 0,
            on: On::Curve,
            ids: vec![p.right],
            kind: GeoLoadKind::ForceTotal([force, 0.0, 0.0]),
        },
    );
    // Held along x (and out of plane) on the left edge; one point holds y.
    op(
        s,
        Op::Constraint {
            set: 0,
            on: On::Curve,
            ids: vec![p.left],
            dofs: 0b01_1101,
            value: 0.0,
        },
    );
    let set = *s.doc.model.constraint_sets.keys().next()?;
    op(
        s,
        Op::Constraint {
            set,
            on: On::Point,
            ids: vec![p.corner],
            dofs: 0b00_0010,
            value: 0.0,
        },
    );
    let load_set = s.doc.model.load_sets.keys().next().copied();
    s.doc.edit("New Analysis", None, |m| {
        m.analyses.insert(
            1,
            Analysis {
                id: 1,
                title: "Tension".into(),
                solver: "mystran".into(),
                kind: AnalysisKind::Static,
                subcases: vec![Subcase {
                    id: 1,
                    title: "Tension".into(),
                    load_set,
                    constraint_set: Some(set),
                    mpc_set: None,
                    temperature_set: None,
                }],
                ..Analysis::default()
            },
        );
    });
    s.doc.activate_defaults();
    Some(p)
}

fn top_view(s: &mut AppState) {
    commands::dispatch(s, Command::Orient(View::Top));
    s.settings.graphics.view.show_coord_systems = false;
}

fn curves(s: &mut AppState) {
    start(s, "Points and curves", 1.0);
    for xyz in [
        [0.0, 0.0, 0.0],
        [40.0, 0.0, 0.0],
        [40.0, 25.0, 0.0],
        [0.0, 30.0, 0.0],
        [15.0, 42.0, 0.0],
        [32.0, 36.0, 0.0],
        [55.0, 30.0, 0.0],
        [68.0, 42.0, 0.0],
        [85.0, 34.0, 0.0],
    ] {
        op(s, Op::Point { xyz, cs: 0 });
    }
    op(s, Op::Line { a: 1, b: 2 });
    op(s, Op::Line { a: 2, b: 3 });
    op(
        s,
        Op::Fillet {
            a: 1,
            b: 2,
            radius: 10.0,
        },
    );
    op(s, Op::Arc { a: 4, mid: 5, b: 6 });
    op(s, Op::Spline(vec![6, 7, 8, 9]));
    op(
        s,
        Op::Circle {
            center: [65.0, 13.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            radius: 10.0,
        },
    );
    s.doc.selection.clear();
}

fn mapped(s: &mut AppState) {
    start(s, "Mapped meshing", 1.0);
    // A four-sided region with unequal sides.
    for xyz in [
        [0.0, 0.0, 0.0],
        [40.0, 0.0, 0.0],
        [34.0, 30.0, 0.0],
        [4.0, 22.0, 0.0],
    ] {
        op(s, Op::Point { xyz, cs: 0 });
    }
    for (a, b) in [(1, 2), (2, 3), (3, 4), (4, 1)] {
        op(s, Op::Line { a, b });
    }
    op(s, Op::Surface(vec![1, 2, 3, 4]));
    // A quarter ring, swept from a line.
    op(
        s,
        Op::Point {
            xyz: [62.0, 0.0, 0.0],
            cs: 0,
        },
    );
    op(
        s,
        Op::Point {
            xyz: [78.0, 0.0, 0.0],
            cs: 0,
        },
    );
    op(s, Op::Line { a: 5, b: 6 });
    op(
        s,
        Op::Revolve {
            curve: 5,
            origin: [46.0, 0.0, 0.0],
            axis: [0.0, 0.0, 1.0],
            degrees: 90.0,
        },
    );
    // Three sides.
    for xyz in [[86.0, 0.0, 0.0], [116.0, 0.0, 0.0], [101.0, 28.0, 0.0]] {
        op(s, Op::Point { xyz, cs: 0 });
    }
    let n = s.doc.model.geometry.points.len() as Id;
    for (a, b) in [(n - 2, n - 1), (n - 1, n), (n, n - 2)] {
        op(s, Op::Line { a, b });
    }
    let last = s.doc.model.geometry.curves.len() as Id;
    op(s, Op::Surface(vec![last - 2, last - 1, last]));
    let surfaces: Vec<Id> = s.doc.model.geometry.surfaces.keys().copied().collect();
    mesh(s, surfaces, 3.0);
    s.doc.selection.clear();
}

/// A scenario name, or `form:<key>` to open one form on the current document.
pub fn known(name: &str) -> bool {
    SCENARIOS.contains(&name) || form_of(name).is_some()
}

fn form_of(name: &str) -> Option<FormKind> {
    let key = name.strip_prefix("form:")?;
    FormKind::ALL.into_iter().find(|k| k.key() == key)
}

pub fn scenario(s: &mut AppState, name: &str) {
    if let Some(kind) = form_of(name) {
        return geometry(s, Action::Open(kind, false));
    }
    match name {
        "curves" => {
            curves(s);
            top_view(s);
        }
        "surface-hole" => {
            start(s, "Plate with a hole: geometry", 2.0);
            let _ = plate_with_hole(s, 200.0, 100.0, 20.0);
            s.doc.selection.clear();
            top_view(s);
        }
        "mesh-free" => {
            start(s, "Plate with a hole: free quad mesh", 2.0);
            if let Some(p) = plate_with_hole(s, 200.0, 100.0, 20.0) {
                divisions(s, vec![p.hole], 40);
                mesh(s, vec![p.surface], 5.0);
            }
            s.doc.selection.clear();
            s.settings.graphics.view.show_points = false;
            top_view(s);
        }
        "mesh-mapped" => {
            mapped(s);
            top_view(s);
        }
        "size-on-curve" => {
            start(s, "Biased spacing on curves", 1.0);
            op(
                s,
                Op::Rectangle {
                    corner: [0.0; 3],
                    width: 100.0,
                    height: 50.0,
                    surface: true,
                },
            );
            for (curves, bias, symmetric, divisions) in
                [(vec![1, 3], 5.0, false, 12), (vec![2, 4], 4.0, true, 10)]
            {
                op(
                    s,
                    Op::SizeCurve {
                        curves,
                        sizing: Sizing {
                            divisions: Some(divisions),
                            bias,
                            symmetric,
                            ..Sizing::default()
                        },
                    },
                );
            }
            // Opposite curves run opposite ways; turn the bias round on one.
            op(
                s,
                Op::SizeCurve {
                    curves: vec![3],
                    sizing: Sizing {
                        divisions: Some(12),
                        bias: 0.2,
                        ..Sizing::default()
                    },
                },
            );
            let options = s.settings.geometry.mesh;
            op(
                s,
                Op::MeshCurve {
                    curves: vec![1, 2, 3, 4],
                    element: LineElement::None,
                    options,
                },
            );
            s.settings.graphics.view.show_nodes = true;
            geometry(s, Action::Open(FormKind::SizeCurve, true));
            let f = &mut s.geometry.form;
            f.divisions = 12;
            f.bias = 5.0;
            s.doc.selection.set_many([EntityRef::new(Kind::Curve, 1)]);
            top_view(s);
        }
        "solved-hole" => {
            // Run files of a picture do not belong in the user's job folder.
            if s.settings.analysis.scratch_folder.is_empty() {
                let folder = std::env::temp_dir().join("stressfield-pictures");
                s.settings.analysis.scratch_folder = folder.to_string_lossy().into_owned();
            }
            if tension(s, 10000.0, 5.0, 96).is_none() {
                return;
            }
            s.doc.selection.clear();
            let solved = crate::solve::run_blocking(s, &[crate::solve::Which::One(1)]);
            s.settings.graphics.view.show_points = false;
            s.settings.graphics.view.show_surfaces = false;
            top_view(s);
            if !solved {
                s.log
                    .error("--show geom:solved-hole needs MYSTRAN (--solvers <dir>).");
                return;
            }
            let vector = s.doc.results.sets.first().and_then(|r| {
                r.vectors
                    .iter()
                    .map(|v| v.name.clone())
                    .find(|n| n.contains("VonMises"))
            });
            if let (Some(vector), Some(v)) = (vector, s.viewport_mut()) {
                v.display.output_set = Some(1);
                v.display.vector = Some(vector);
                v.display.contour = true;
                v.display.deform = false;
            }
            s.settings.layout.activate(crate::settings::Pane::Messages);
        }
        _ => {}
    }
}
