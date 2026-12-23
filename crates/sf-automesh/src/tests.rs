use crate::*;
use sf_geom::{GeoConstraint, GeoLoad, GeoLoadKind, Sizing};
use sf_mesh::quality::Metric;
use sf_model::{ConstraintSet, LoadSet};

const TOL: f64 = 1e-6;

/// A plate of two rectangles sharing an edge.
fn two_plates(model: &mut Model) -> (Id, Id, Id) {
    let g = &mut model.geometry;
    let a = g
        .add_rectangle([0.0; 3], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0], true, TOL)
        .unwrap();
    let right = a.curves[1];
    let (p, q) = (a.points[1], a.points[2]);
    let r = g.add_point([10.0, 0.0, 0.0]).unwrap();
    let s = g.add_point([10.0, 4.0, 0.0]).unwrap();
    let c1 = g.add_line(p, r).unwrap();
    let c2 = g.add_line(r, s).unwrap();
    let c3 = g.add_line(s, q).unwrap();
    let b = g.add_planar_surface(&[right, c1, c2, c3], TOL).unwrap();
    (a.surfaces[0], b, right)
}

fn options(size: f64) -> Options {
    Options {
        size,
        ..Options::default()
    }
}

#[test]
fn mapped_surfaces_share_the_nodes_of_their_common_curve() {
    let mut m = Model::default();
    let (a, b, common) = two_plates(&mut m);
    let r = mesh_surfaces(&mut m, &[a, b], &options(1.0)).unwrap();
    assert_eq!((r.quads, r.triangles, r.method), (16 + 24, 0, "mapped"));
    // 5 x 5 + 7 x 5 with one column of 5 shared.
    assert_eq!(m.nodes.len(), 55);
    assert_eq!(m.geometry.mesh.curves[&common].nodes.len(), 5);
    let ja = r
        .quality
        .iter()
        .find(|q| q.0 == Metric::Jacobian)
        .unwrap()
        .1;
    assert!((ja - 1.0).abs() < 1e-9);
    // Meshing again replaces the mesh and leaves no strays.
    mesh_surfaces(&mut m, &[a, b], &options(2.0)).unwrap();
    assert_eq!((m.elements.len(), m.nodes.len()), (4 + 6, 18));
    // One surface remeshed keeps the neighbour's divisions on the shared edge.
    let r = mesh_surfaces(&mut m, &[a], &options(0.5)).unwrap();
    assert!(
        r.warnings.iter().any(|w| w.contains("keeps its")),
        "{:?}",
        r.warnings
    );
    assert_eq!(m.geometry.mesh.curves[&common].nodes.len(), 3);
    clear_surface(&mut m, a);
    clear_surface(&mut m, b);
    assert!(m.nodes.is_empty() && m.elements.is_empty() && m.geometry.mesh.is_empty());
}

#[test]
fn a_bias_moves_the_nodes_and_symmetric_bias_mirrors_them() {
    let mut m = Model::default();
    let (_, _, common) = two_plates(&mut m);
    let set = |m: &mut Model, s: Sizing| m.geometry.curves.get_mut(&common).unwrap().sizing = s;
    set(
        &mut m,
        Sizing {
            divisions: Some(5),
            bias: 4.0,
            ..Sizing::default()
        },
    );
    let f = fractions(&m, common, 1.0, &options(1.0)).unwrap();
    let ratio = (f[5] - f[4]) / (f[1] - f[0]);
    assert!((ratio - 4.0).abs() < 1e-9, "{ratio}");
    for n in [6, 7] {
        set(
            &mut m,
            Sizing {
                divisions: Some(n),
                bias: 3.0,
                symmetric: true,
                ..Sizing::default()
            },
        );
        let f = fractions(&m, common, 1.0, &options(1.0)).unwrap();
        assert_eq!(f.len(), n as usize + 1);
        for i in 0..f.len() {
            assert!((f[i] + f[f.len() - 1 - i] - 1.0).abs() < 1e-9);
        }
        assert!(f[1] < f[4] - f[3]);
    }
    assert!(fractions(&m, common, 0.0, &options(0.0)).is_ok()); // divisions given
    set(&mut m, Sizing::default());
    assert!(fractions(&m, common, 0.0, &options(0.0)).is_err());
}

fn plate_with_hole(m: &mut Model) -> (Id, Id, Vec<Id>) {
    let g = &mut m.geometry;
    let made = g
        .add_rectangle(
            [-100.0, -50.0, 0.0],
            [200.0, 0.0, 0.0],
            [0.0, 100.0, 0.0],
            false,
            TOL,
        )
        .unwrap();
    let hole = g.add_circle([0.0; 3], [0.0, 0.0, 1.0], 10.0).unwrap();
    let mut all = made.curves.clone();
    all.push(hole);
    let s = g.add_planar_surface(&all, TOL).unwrap();
    g.curves.get_mut(&hole).unwrap().sizing.divisions = Some(40);
    (s, hole, made.curves)
}

#[test]
fn free_mesh_of_a_hole_plate_lies_on_its_curves() {
    let mut m = Model::default();
    let (s, hole, edges) = plate_with_hole(&mut m);
    let r = mesh_surfaces(&mut m, &[s], &options(5.0)).unwrap();
    assert_eq!(r.method, "free");
    assert!(r.quads > 5 * r.triangles);
    for n in &m.geometry.mesh.curves[&hole].nodes {
        let p = m.nodes[n].xyz;
        assert!((p[0].hypot(p[1]) - 10.0).abs() < 1e-9);
    }
    for n in &m.geometry.mesh.curves[&edges[1]].nodes {
        assert!((m.nodes[n].xyz[0] - 100.0).abs() < 1e-9);
    }
    let value = |metric| r.quality.iter().find(|q| q.0 == metric).unwrap().1;
    assert!(value(Metric::MinAngle) > 30.0, "{}", r.quality_text());
    assert!(value(Metric::Aspect) < 3.0, "{}", r.quality_text());
    println!("{}: {}", r.summary(), r.quality_text());
}

#[test]
fn loads_and_constraints_on_curves_reach_the_nodes_and_both_decks() {
    let mut m = Model::default();
    let (s, hole, edges) = plate_with_hole(&mut m);
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            ..LoadSet::default()
        },
    );
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            ..ConstraintSet::default()
        },
    );
    m.geometry.loads.push(GeoLoad {
        id: 1,
        set: 1,
        target: Target::Curve(edges[1]),
        kind: GeoLoadKind::ForceTotal([1000.0, 0.0, 0.0]),
    });
    for (id, dofs, edge) in [(1, 0b1, edges[3]), (2, 0b111, edges[3])] {
        m.geometry.constraints.push(GeoConstraint {
            id,
            set: 1,
            target: Target::Curve(edge),
            dofs,
            value: 0.0,
        });
    }
    let (_, notes) = m.expand_geometry();
    assert!(notes.iter().all(|n| n.contains("not meshed")) && notes.len() == 3);
    assert_eq!(unmeshed_targets(&m).len(), 2);
    let opts = Options {
        pid: 1,
        ..options(10.0)
    };
    mesh_surfaces(&mut m, &[s], &opts).unwrap();
    let (x, notes) = m.expand_geometry();
    assert!(notes.is_empty(), "{notes:?}");
    let forces: Vec<f64> = x.load_sets[&1]
        .loads
        .iter()
        .map(|l| match l {
            Load::Force { vector, .. } => vector[0],
            _ => panic!("{l:?}"),
        })
        .collect();
    assert_eq!(forces.len(), 11);
    assert!((forces.iter().sum::<f64>() - 1000.0).abs() < 1e-9);
    // Ends carry half what the others do.
    let small = forces.iter().filter(|&&f| (f - 50.0).abs() < 1e-9).count();
    assert_eq!(small, 2);
    let spcs = &x.constraint_sets[&1].spcs;
    assert_eq!(spcs.iter().map(|s| s.dofs.0.count_ones()).sum::<u32>(), 33);
    // The model itself is untouched, and the deck writer applies them.
    assert!(m.load_sets[&1].loads.is_empty());
    let deck = sf_nastran::write_bdf_with_warnings(&m, None, &Default::default()).unwrap();
    assert_eq!(
        deck.text.lines().filter(|l| l.starts_with("FORCE")).count(),
        11
    );
    // A circle's nodes are each listed once.
    m.geometry.loads[0].target = Target::Curve(hole);
    m.geometry.loads[0].kind = GeoLoadKind::ForcePerNode([1.0, 0.0, 0.0]);
    assert_eq!(m.expand_geometry().0.load_sets[&1].loads.len(), 40);
    // A pressure on the surface goes to its elements.
    m.geometry.loads[0].target = Target::Surface(s);
    m.geometry.loads[0].kind = GeoLoadKind::Pressure(2.0);
    assert_eq!(
        m.expand_geometry().0.load_sets[&1].loads.len(),
        m.elements.len()
    );
}

#[test]
fn a_model_with_geometry_round_trips_and_old_files_load() {
    let mut m = Model::default();
    let plain = serde_json::to_string(&m).unwrap();
    assert!(!plain.contains("geometry"));
    let (s, _, _) = plate_with_hole(&mut m);
    mesh_surfaces(&mut m, &[s], &options(10.0)).unwrap();
    let back: Model = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back.geometry, m.geometry);
    let old: Model = serde_json::from_str(&plain).unwrap();
    assert!(old.geometry.is_empty());
}

#[test]
fn curved_and_three_sided_regions_and_errors() {
    let mut m = Model::default();
    let g = &mut m.geometry;
    // A quarter annulus: four sides, mapped.
    let a = g.add_point([1.0, 0.0, 0.0]).unwrap();
    let b = g.add_point([3.0, 0.0, 0.0]).unwrap();
    let line = g.add_line(a, b).unwrap();
    let ring = g
        .revolve_curve(line, [0.0; 3], [0.0, 0.0, 1.0], 90.0, TOL)
        .unwrap()
        .surfaces[0];
    let p = g.add_point([10.0, 0.0, 0.0]).unwrap();
    let q = g.add_point([16.0, 0.0, 0.0]).unwrap();
    let r = g.add_point([10.0, 6.0, 0.0]).unwrap();
    let sides = [
        g.add_line(p, q).unwrap(),
        g.add_line(q, r).unwrap(),
        g.add_line(r, p).unwrap(),
    ];
    let tri = g.add_planar_surface(&sides, TOL).unwrap();
    let report = mesh_surfaces(&mut m, &[ring], &options(0.5)).unwrap();
    assert_eq!(report.method, "mapped");
    assert!(report.quads > 0 && report.triangles == 0);
    let report = mesh_surfaces(&mut m, &[tri], &options(2.0)).unwrap();
    assert_eq!(report.method, "mapped");
    let before = m.clone();
    for bad in [0.0, -1.0, f64::NAN] {
        assert!(mesh_surfaces(&mut m, &[tri], &options(bad)).is_err());
    }
    assert!(mesh_surfaces(&mut m, &[999], &options(1.0)).is_err());
    assert!(mesh_surfaces(&mut m, &[], &options(1.0)).is_err());
    assert_eq!(m.elements, before.elements);
    assert_eq!(m.nodes, before.nodes);
}

#[test]
fn curves_mesh_into_line_elements() {
    let mut m = Model::default();
    let c = m
        .geometry
        .add_circle([0.0; 3], [0.0, 0.0, 1.0], 5.0)
        .unwrap();
    let r = mesh_curve(&mut m, c, LineElement::Bar, &options(1.0)).unwrap();
    assert_eq!(r.elements.len(), 32);
    assert_eq!(m.nodes.len(), 32);
    mesh_curve(&mut m, c, LineElement::Rod, &options(2.0)).unwrap();
    assert_eq!((m.elements.len(), m.nodes.len()), (16, 16));
    clear_curve(&mut m, c);
    assert!(m.nodes.is_empty() && m.elements.is_empty());
}
