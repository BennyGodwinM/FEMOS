use crate::solid::{estimate, mesh_solids, valid_tet10};
use crate::tet::{dihedrals, volume, TetOptions};
use sf_model::{ElementKind, Id, Model, V3};
use std::collections::BTreeMap;
use std::f64::consts::PI;

const TOL: f64 = 1e-6;

fn run(m: &mut Model, solid: Id, o: &TetOptions) -> crate::SolidReport {
    mesh_solids(m, &[solid], o, 4, &|_, _| true).unwrap_or_else(|e| panic!("{e}"))
}

/// All positive volume, interior faces shared by two, boundary faces exactly
/// the faces recorded on the surfaces and closed; returns (volume, worst
/// dihedral angle).
pub(crate) fn check_mesh(m: &Model, solid: Id) -> (f64, f64) {
    let mesh = &m.geometry.mesh.solids[&solid];
    let at = m.node_positions();
    let points: Vec<V3> = at.values().copied().collect();
    let index: BTreeMap<Id, u32> = at.keys().enumerate().map(|(i, &n)| (n, i as u32)).collect();
    let mut faces: BTreeMap<[Id; 3], usize> = BTreeMap::new();
    let (mut total, mut worst) = (0.0, 180.0f64);
    for id in &mesh.elements {
        let e = &m.elements[id];
        let t = [0, 1, 2, 3].map(|i| index[&e.nodes[i]]);
        let v = volume(&points, t);
        assert!(v > 0.0, "element {id} has volume {v}");
        total += v;
        worst = dihedrals(t.map(|i| points[i as usize]))
            .iter()
            .fold(worst, |a, &b| a.min(b));
        for f in e.kind.faces() {
            let mut k = [e.nodes[f[0]], e.nodes[f[1]], e.nodes[f[2]]];
            k.sort_unstable();
            *faces.entry(k).or_default() += 1;
        }
        if e.kind == ElementKind::Tetra10 {
            let p: Vec<V3> = e.nodes.iter().map(|n| at[n]).collect();
            assert!(valid_tet10(&<[V3; 10]>::try_from(p).unwrap()));
        }
    }
    assert!(faces.values().all(|&n| n == 1 || n == 2));
    let mut outer: Vec<[Id; 3]> = faces.iter().filter(|f| *f.1 == 1).map(|f| *f.0).collect();
    let mut recorded: Vec<[Id; 3]> = m.geometry.solids[&solid]
        .surfaces
        .iter()
        .flat_map(|s| &m.geometry.mesh.surfaces[s].faces)
        .map(|f| {
            let e = &m.elements[&f.element];
            let ring = e.kind.faces()[usize::from(f.face)];
            let mut k = [e.nodes[ring[0]], e.nodes[ring[1]], e.nodes[ring[2]]];
            k.sort_unstable();
            k
        })
        .collect();
    outer.sort_unstable();
    recorded.sort_unstable();
    assert_eq!(outer, recorded);
    let mut edges: BTreeMap<(Id, Id), usize> = BTreeMap::new();
    for f in &outer {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[0], f[2])] {
            *edges.entry((a, b)).or_default() += 1;
        }
    }
    assert!(
        edges.values().all(|&n| n == 2),
        "boundary is not watertight"
    );
    (total, worst)
}

fn close(a: f64, b: f64, relative: f64) {
    assert!((a - b).abs() <= relative * b.abs(), "{a} != {b}");
}

#[test]
fn a_box_meshes_exactly() {
    let mut m = Model::default();
    let b = m
        .geometry
        .add_box([0.0; 3], [20.0, 10.0, 5.0], TOL)
        .unwrap();
    let o = TetOptions {
        size: 1.5,
        quadratic: false,
        ..TetOptions::default()
    };
    let r = run(&mut m, b, &o);
    println!("box: {}", r.summary());
    let (v, worst) = check_mesh(&m, b);
    close(v, 1000.0, 1e-9);
    assert_eq!(r.boundary_points_added, 0);
    assert!(worst >= 12.0, "{worst}");
    assert!(r.quality.max_aspect < 6.0);
    let n = estimate(&m, b, &o).unwrap();
    assert!(n > r.tetrahedra / 3 && n < r.tetrahedra * 3, "{n}");
    // Meshing again replaces the mesh.
    let (nodes, elements) = (m.nodes.len(), m.elements.len());
    run(&mut m, b, &o);
    assert_eq!((m.nodes.len(), m.elements.len()), (nodes, elements));
    crate::clear_solid(&mut m, b);
    assert!(m.nodes.is_empty() && m.elements.is_empty() && m.geometry.mesh.is_empty());
}

#[test]
fn a_cylinder_has_curved_midside_nodes() {
    let mut m = Model::default();
    let c = m
        .geometry
        .add_cylinder([0.0; 3], [0.0, 0.0, 1.0], 5.0, 12.0, TOL)
        .unwrap();
    let o = TetOptions {
        size: 2.0,
        min_circle_divisions: 24,
        ..TetOptions::default()
    };
    let r = run(&mut m, c, &o);
    println!("cylinder: {}", r.summary());
    let (v, worst) = check_mesh(&m, c);
    // The corner mesh is inscribed; its volume is just under the cylinder's.
    close(v, PI * 25.0 * 12.0, 0.02);
    assert!(worst >= 8.0, "{worst}");
    assert!(r.curved_edges > 0);
    // Every node of the curved face is on it.
    let side = m.geometry.solids[&c]
        .surfaces
        .iter()
        .copied()
        .find(|s| m.geometry.surfaces[s].type_name() == "Extruded")
        .unwrap();
    for f in &m.geometry.mesh.surfaces[&side].faces {
        let e = &m.elements[&f.element];
        for &i in e.kind.face_rings()[usize::from(f.face)] {
            let p = m.nodes[&e.nodes[i]].xyz;
            close(p[0].hypot(p[1]), 5.0, 1e-6);
        }
    }
}

#[test]
fn a_plate_with_a_hole_and_a_revolved_ring() {
    let mut m = Model::default();
    let g = &mut m.geometry;
    g.add_rectangle(
        [-10.0, -5.0, 0.0],
        [20.0, 0.0, 0.0],
        [0.0, 10.0, 0.0],
        false,
        TOL,
    )
    .unwrap();
    g.add_circle([0.0; 3], [0.0, 0.0, 1.0], 2.0).unwrap();
    let curves: Vec<Id> = g.curves.keys().copied().collect();
    let s = g.add_planar_surface(&curves, TOL).unwrap();
    let plate = g.extrude_solid(s, [0.0, 0.0, 2.0], TOL).unwrap();
    let o = TetOptions {
        size: 1.0,
        ..TetOptions::default()
    };
    let r = run(&mut m, plate, &o);
    println!("plate with hole: {}", r.summary());
    let (v, worst) = check_mesh(&m, plate);
    close(v, (200.0 - 4.0 * PI) * 2.0, 0.005);
    assert!(worst >= 8.0, "{worst}");

    let mut m = Model::default();
    let face = m
        .geometry
        .add_rectangle([4.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 3.0], true, TOL)
        .unwrap()
        .surfaces[0];
    let ring = m
        .geometry
        .revolve_solid(face, [0.0; 3], [0.0, 0.0, 1.0], 360.0, TOL)
        .unwrap();
    let o = TetOptions {
        size: 0.8,
        ..TetOptions::default()
    };
    let r = run(&mut m, ring, &o);
    println!("ring: {}", r.summary());
    let (v, worst) = check_mesh(&m, ring);
    close(v, PI * (36.0 - 16.0) * 3.0, 0.01);
    assert!(worst >= 8.0, "{worst}");
}

#[test]
fn a_thin_plate_and_a_graded_size_still_mesh() {
    let mut m = Model::default();
    let b = m
        .geometry
        .add_box([0.0; 3], [50.0, 50.0, 1.0], TOL)
        .unwrap();
    let o = TetOptions {
        size: 4.0,
        quadratic: false,
        ..TetOptions::default()
    };
    let r = run(&mut m, b, &o);
    println!("thin plate: {}", r.summary());
    let (v, _) = check_mesh(&m, b);
    close(v, 2500.0, 1e-9);

    let mut m = Model::default();
    let b = m
        .geometry
        .add_box([0.0; 3], [20.0, 20.0, 20.0], TOL)
        .unwrap();
    // A fine face on a coarse block.
    let face = m.geometry.solids[&b].surfaces[0];
    m.geometry.surfaces.get_mut(&face).unwrap().mesh_size = Some(1.0);
    let o = TetOptions {
        size: 5.0,
        quadratic: false,
        ..TetOptions::default()
    };
    let r = run(&mut m, b, &o);
    println!("graded block: {}", r.summary());
    let (v, worst) = check_mesh(&m, b);
    close(v, 8000.0, 1e-9);
    assert!(worst >= 5.0, "{worst}");
}

#[test]
fn bad_boundaries_give_messages() {
    use crate::tet::{check_boundary, tetrahedralize};
    let p = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    let good = [[0u32, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]];
    let mut t = good.to_vec();
    assert!(check_boundary(&p, &mut t).is_ok());
    let open: Vec<([u32; 3], u32)> = good[..3].iter().map(|&t| (t, 1)).collect();
    let keep = |_: [u32; 2], p: V3| p;
    let e = tetrahedralize(&p, &open, &TetOptions::default(), &keep, &|_, _| true);
    assert!(e.is_err());
    // Non-manifold: a fifth triangle on an edge.
    let mut extra = good.to_vec();
    extra.push([0, 1, 2]);
    assert!(check_boundary(&p, &mut extra).is_err());
    // Self-intersecting: two tetrahedra through each other.
    let mut two = p.clone();
    two.extend(p.iter().map(|q| [q[0] + 0.2, q[1] + 0.2, q[2] - 0.1]));
    let mut t = good.to_vec();
    t.extend(good.iter().map(|t| t.map(|v| v + 4)));
    let e = check_boundary(&two, &mut t).unwrap_err();
    assert!(e.contains("intersects"), "{e}");
    // Cancel is honoured.
    let full: Vec<([u32; 3], u32)> = good.iter().map(|&t| (t, 1)).collect();
    let o = TetOptions {
        size: 0.2,
        ..TetOptions::default()
    };
    let e = tetrahedralize(&p, &full, &o, &keep, &|_, _| false);
    assert_eq!(e.err().as_deref(), Some("cancelled"));
}

/// Run with `--release -- --ignored --nocapture`.
#[test]
#[ignore]
fn a_hundred_thousand_tetrahedra() {
    let mut m = Model::default();
    let b = m.geometry.add_box([0.0; 3], [100.0; 3], TOL).unwrap();
    for quadratic in [false, true] {
        let o = TetOptions {
            size: 4.7,
            quadratic,
            ..TetOptions::default()
        };
        let start = std::time::Instant::now();
        let r = run(&mut m, b, &o);
        println!(
            "{:.2} s, quadratic {quadratic}: {}",
            start.elapsed().as_secs_f64(),
            r.summary()
        );
        assert!(r.tetrahedra > 80_000);
        check_mesh(&m, b);
    }
}

#[test]
fn a_shell_mesh_on_curved_faces_is_free_and_watertight() {
    // Every face of a cylinder as shells: the ends are planar, the side is a
    // curved face meshed free, and all share the circles' nodes.
    let mut m = Model::default();
    let id = m
        .geometry
        .add_cylinder([0.0; 3], [0.0, 0.0, 1.0], 5.0, 12.0, 1e-9)
        .unwrap();
    let faces = m.geometry.solid(id).unwrap().surfaces.clone();
    let options = crate::Options {
        method: crate::Method::Free,
        quads: false,
        size: 1.5,
        ..crate::Options::default()
    };
    let r = crate::mesh_surfaces(&mut m, &faces, &options).unwrap();
    assert_eq!(r.quads, 0);
    let mut edges = std::collections::BTreeMap::new();
    let mut area = 0.0;
    for e in m.elements.values() {
        for k in 0..3 {
            let (a, b) = (e.nodes[k], e.nodes[(k + 1) % 3]);
            *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
        let p: Vec<[f64; 3]> = e.nodes.iter().map(|n| m.nodes[n].xyz).collect();
        let n = sf_geom::vec::cross(sf_geom::vec::sub(p[1], p[0]), sf_geom::vec::sub(p[2], p[0]));
        area += sf_geom::vec::dot(n, n).sqrt() / 2.0;
    }
    assert!(edges.values().all(|&c| c == 2), "not watertight");
    let exact = std::f64::consts::TAU * 5.0 * (12.0 + 5.0);
    assert!((area / exact - 1.0).abs() < 0.02, "{area} {exact}");
}
