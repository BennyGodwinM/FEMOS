//! The hand-written files under `fixtures/step`: counts, volumes, boxes,
//! messages, and watertight tetrahedral meshes of what they hold.

use sf_automesh::{mesh_solids, TetOptions};
use sf_model::{Model, V3};
use sf_step::{import_step, Import, Options, UnitChoice};
use std::collections::BTreeMap;
use std::f64::consts::PI;

fn read(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn import(name: &str, o: &Options) -> Import {
    import_step(&read(name), o, &|_, _| true).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn close(a: f64, b: f64, relative: f64) {
    assert!((a - b).abs() <= relative * b.abs(), "{a} != {b}");
}

/// Volume and bounding box of each solid.
fn measure(i: &Import) -> Vec<(f64, V3, V3)> {
    i.solids
        .iter()
        .map(|&s| {
            let g = &i.geometry;
            let shell = g.solid_shell(s, g.extent() * 1e-4).unwrap();
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in &shell.points {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            (g.solid_properties(s).unwrap().volume, lo, hi)
        })
        .collect()
}

fn same(a: V3, b: V3) {
    for k in 0..3 {
        assert!((a[k] - b[k]).abs() < 1e-3, "{a:?} != {b:?}");
    }
}

/// Tet-meshes the first solid and checks it: conforming, watertight,
/// positive, and its volume near the solid's.
fn mesh(i: &Import, size: f64) -> (f64, f64) {
    let mut m = Model {
        geometry: i.geometry.clone(),
        ..Model::default()
    };
    let solid = i.solids[0];
    let o = TetOptions {
        size,
        quadratic: false,
        ..TetOptions::default()
    };
    let r = mesh_solids(&mut m, &[solid], &o, 4, &|_, _| true).unwrap_or_else(|e| panic!("{e}"));
    let mut faces: BTreeMap<[u64; 3], usize> = BTreeMap::new();
    let mut volume = 0.0;
    for id in &m.geometry.mesh.solids[&solid].elements {
        let e = &m.elements[id];
        let p: Vec<V3> = e.nodes.iter().map(|n| m.nodes[n].xyz).collect();
        let d = |k: usize| sf_geom::vec::sub(p[k], p[0]);
        let v = sf_geom::vec::dot(sf_geom::vec::cross(d(1), d(2)), d(3)) / 6.0;
        assert!(v > 0.0);
        volume += v;
        for f in e.kind.faces() {
            let mut k = [0, 1, 2].map(|j| u64::from(e.nodes[f[j]]));
            k.sort_unstable();
            *faces.entry(k).or_default() += 1;
        }
    }
    let mut edges: BTreeMap<(u64, u64), usize> = BTreeMap::new();
    for (f, &n) in &faces {
        assert!(n == 1 || n == 2);
        if n == 1 {
            for e in [(f[0], f[1]), (f[1], f[2]), (f[0], f[2])] {
                *edges.entry(e).or_default() += 1;
            }
        }
    }
    assert!(edges.values().all(|&n| n == 2), "not watertight");
    println!("{}", r.summary());
    (volume, r.quality.min_dihedral)
}

#[test]
fn box_plate_and_bracket() {
    let i = import("box.stp", &Options::default());
    let r = &i.report;
    assert_eq!((r.solids, r.surfaces, r.curves, r.points), (1, 6, 12, 8));
    assert_eq!(r.length_unit, "millimetre");
    assert_eq!(i.titles, ["Bar"]);
    let (v, lo, hi) = measure(&i)[0];
    close(v, 20000.0, 1e-9);
    same(lo, [0.0; 3]);
    same(hi, [100.0, 10.0, 20.0]);
    let (v, angle) = mesh(&i, 4.0);
    close(v, 20000.0, 1e-9);
    assert!(angle > 10.0);

    let i = import("plate-hole.stp", &Options::default());
    let r = &i.report;
    assert_eq!((r.solids, r.surfaces, r.curves, r.points), (1, 7, 15, 10));
    let exact = (2400.0 - 36.0 * PI) * 5.0;
    close(measure(&i)[0].0, exact, 1e-5);
    let (v, angle) = mesh(&i, 3.0);
    close(v, exact, 0.005);
    assert!(angle > 8.0);

    let i = import("bracket-fillet.stp", &Options::default());
    assert_eq!((i.report.solids, i.report.surfaces), (1, 9));
    // Two legs and the fillet's addition in the corner.
    let exact = (600.0 + 400.0 + 36.0 * (1.0 - PI / 4.0)) * 20.0;
    let (v, lo, hi) = measure(&i)[0];
    close(v, exact, 1e-5);
    same(lo, [0.0; 3]);
    same(hi, [60.0, 50.0, 20.0]);
    let (v, angle) = mesh(&i, 4.0);
    close(v, exact, 0.005);
    assert!(angle > 8.0);
}

#[test]
fn units_are_reported_and_applied() {
    let exact = PI * 4.0;
    let i = import("cylinder-inch.stp", &Options::default());
    assert_eq!(i.report.length_unit, "inch");
    close(i.report.unit_millimetres.unwrap(), 25.4, 1e-9);
    close(measure(&i)[0].0, exact, 1e-4);
    for (unit, factor) in [
        (UnitChoice::Millimetre, 25.4),
        (UnitChoice::Metre, 0.0254),
        (UnitChoice::Inch, 1.0),
        (UnitChoice::Factor(2.0), 2.0),
    ] {
        let o = Options {
            unit,
            ..Options::default()
        };
        let i = import("cylinder-inch.stp", &o);
        close(measure(&i)[0].0, exact * factor * factor * factor, 1e-4);
    }
    let o = Options {
        unit: UnitChoice::Millimetre,
        ..Options::default()
    };
    let i = import("cylinder-inch.stp", &o);
    let (v, angle) = mesh(&i, 8.0);
    close(v, exact * 25.4f64.powi(3), 0.02);
    assert!(angle > 8.0);
}

#[test]
fn a_nurbs_face_and_an_assembly() {
    let i = import("nurbs-top.stp", &Options::default());
    assert_eq!((i.report.solids, i.report.surfaces), (1, 6));
    assert!(i
        .geometry
        .surfaces
        .values()
        .any(|s| s.type_name() == "B-spline"));
    // The raised middle point adds its height times a ninth of the area.
    let exact = 500.0 + 3.0 * 100.0 / 9.0;
    close(measure(&i)[0].0, exact, 1e-3);
    let (v, angle) = mesh(&i, 1.5);
    close(v, exact, 0.01);
    assert!(angle > 8.0);

    let i = import("assembly.stp", &Options::default());
    assert_eq!(i.solids.len(), 2);
    assert_eq!(i.titles, ["Cube (1)", "Cube (2)"]);
    let mut all = measure(&i);
    all.sort_by(|a, b| b.1[0].total_cmp(&a.1[0]));
    close(all[0].0, 1000.0, 1e-9);
    same(all[0].1, [20.0, 0.0, 0.0]);
    same(all[0].2, [30.0, 10.0, 10.0]);
    // z of the part goes to x, its x to y.
    same(all[1].1, [0.0, 30.0, 0.0]);
    same(all[1].2, [10.0, 40.0, 10.0]);
}

#[test]
fn unsupported_entities_are_counted_and_named() {
    let i = import("unsupported.stp", &Options::default());
    assert_eq!(i.solids.len(), 1);
    close(measure(&i)[0].0, 1000.0, 1e-9);
    let left = &i.report.not_translated;
    assert_eq!(left.get("COLOUR_RGB"), Some(&2));
    assert_eq!(left.get("ANNOTATION_TEXT_OCCURRENCE"), Some(&1));
    assert_eq!(left.get("AXIS1_PLACEMENT"), Some(&1));
    assert!(
        i.report
            .warnings
            .iter()
            .any(|w| w.contains("SURFACE_OF_REVOLUTION") && w.contains("line ")),
        "{:?}",
        i.report.warnings
    );
}

#[test]
fn a_broken_file_names_the_line_and_cancel_stops() {
    let e = import_step(&read("broken.stp"), &Options::default(), &|_, _| true).unwrap_err();
    assert!(e.line >= 41, "{e}");
    assert!(e.to_string().starts_with("line "), "{e}");
    let e = import_step(&read("box.stp"), &Options::default(), &|_, _| false).unwrap_err();
    assert_eq!(e.message, "cancelled");
    assert!(sf_step::iges::import_iges(b"").is_err());
}
