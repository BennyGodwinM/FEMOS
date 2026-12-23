use crate::solid::Shell;
use crate::vec::*;
use crate::{Geometry, Id, Surface, SurfaceKind, V3};
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

const TOL: f64 = 1e-6;

/// Every edge is used once in each direction.
fn watertight(shell: &Shell) {
    let mut edges: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
    for t in &shell.triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let e = edges.entry((a.min(b), a.max(b))).or_default();
            if a < b {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
        }
    }
    assert!(edges.values().all(|&c| c == (1, 1)), "not watertight");
}

fn close(a: f64, b: f64, relative: f64) {
    assert!((a - b).abs() <= relative * b.abs(), "{a} != {b}");
}

fn check(g: &Geometry, id: Id, volume: f64, area: f64, centroid: V3) {
    assert_eq!(g.check_solid(id), Ok(vec![]));
    let shell = g.solid_shell(id, g.extent() * 1e-3).unwrap();
    watertight(&shell);
    let p = g.solid_properties(id).unwrap();
    close(p.volume, volume, 1e-6);
    close(p.area, area, 1e-6);
    assert!(
        dist(p.centroid, centroid) < 1e-6 * g.extent(),
        "{:?} != {centroid:?}",
        p.centroid
    );
}

#[test]
fn box_and_cylinder() {
    let mut g = Geometry::default();
    let b = g.add_box([1.0, 2.0, 3.0], [10.0, 4.0, 2.0], TOL).unwrap();
    assert_eq!(g.solids[&b].surfaces.len(), 6);
    assert_eq!(g.curves.len(), 12);
    assert_eq!(g.points.len(), 8);
    check(&g, b, 80.0, 2.0 * (40.0 + 20.0 + 8.0), [6.0, 4.0, 4.0]);
    let mut g = Geometry::default();
    let c = g
        .add_cylinder([0.0; 3], [0.0, 0.0, 1.0], 3.0, 7.0, TOL)
        .unwrap();
    check(
        &g,
        c,
        PI * 9.0 * 7.0,
        TAU * 3.0 * 7.0 + 2.0 * PI * 9.0,
        [0.0, 0.0, 3.5],
    );
}

fn plate_with_hole(g: &mut Geometry) -> Id {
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
    g.add_planar_surface(&curves, TOL).unwrap()
}

#[test]
fn extruded_plate_with_a_hole() {
    let mut g = Geometry::default();
    let s = plate_with_hole(&mut g);
    let id = g.extrude_solid(s, [0.0, 0.0, 3.0], TOL).unwrap();
    let face = 200.0 - PI * 4.0;
    check(
        &g,
        id,
        face * 3.0,
        2.0 * face + 60.0 * 3.0 + TAU * 2.0 * 3.0,
        [0.0, 0.0, 1.5],
    );
    // A face of a solid cannot be deleted; the solid takes all with it.
    assert!(g.delete(&[], &[], &[s], false).is_err());
    g.delete_solids(&[id]).unwrap();
    assert!(g.surfaces.is_empty() && g.curves.is_empty() && g.points.is_empty());
}

fn rectangle(g: &mut Geometry, r0: f64, r1: f64, h: f64) -> Id {
    // In the XZ plane, so that it can turn about Z.
    let made = g
        .add_rectangle(
            [r0, 0.0, 0.0],
            [r1 - r0, 0.0, 0.0],
            [0.0, 0.0, h],
            true,
            TOL,
        )
        .unwrap();
    made.surfaces[0]
}

#[test]
fn revolved_rings() {
    for degrees in [360.0, 90.0, -120.0] {
        let mut g = Geometry::default();
        let s = rectangle(&mut g, 2.0, 5.0, 4.0);
        let id = g
            .revolve_solid(s, [0.0; 3], [0.0, 0.0, 1.0], degrees, TOL)
            .unwrap();
        let turn = f64::abs(degrees).to_radians();
        let volume = turn / 2.0 * (25.0 - 4.0) * 4.0;
        let ends = if degrees.abs() == 360.0 { 0.0 } else { 24.0 };
        let area = turn * (2.0 + 5.0) * 4.0 + turn * (25.0 - 4.0) + ends;
        assert_eq!(g.check_solid(id), Ok(vec![]));
        let p = g.solid_properties(id).unwrap();
        close(p.volume, volume, 1e-6);
        close(p.area, area, 1e-6);
    }
}

#[test]
fn revolved_circle_is_a_torus() {
    let mut g = Geometry::default();
    let c = g.add_circle([5.0, 0.0, 0.0], [0.0, 1.0, 0.0], 1.0).unwrap();
    let s = g.add_planar_surface(&[c], TOL).unwrap();
    let id = g
        .revolve_solid(s, [0.0; 3], [0.0, 0.0, 1.0], 360.0, TOL)
        .unwrap();
    let shell = g.solid_shell(id, 0.01).unwrap();
    watertight(&shell);
    let p = g.solid_properties(id).unwrap();
    // Doubly curved: the extrapolation from two tessellations is a little
    // less exact than on cylinders.
    close(p.volume, TAU * 5.0 * PI, 3e-4);
    close(p.area, TAU * 5.0 * TAU, 3e-4);
}

#[test]
fn an_open_shell_is_reported() {
    let mut g = Geometry::default();
    let b = g.add_box([0.0; 3], [1.0, 1.0, 1.0], TOL).unwrap();
    let faces: Vec<Id> = g.solids[&b].surfaces[1..].to_vec();
    let check = g.check_shell(&faces).unwrap();
    assert_eq!(check.free.len(), 4);
    assert!(!check.closed());
    assert!(g.add_solid(&faces, "open").is_err());
}

/// An octant of a sphere and three planar quarter discs: analytic surfaces
/// with a pole on the boundary.
#[test]
fn sphere_octant() {
    let mut g = Geometry::default();
    let o = g.add_point([0.0; 3]).unwrap();
    let x = g.add_point([2.0, 0.0, 0.0]).unwrap();
    let y = g.add_point([0.0, 2.0, 0.0]).unwrap();
    let z = g.add_point([0.0, 0.0, 2.0]).unwrap();
    let ox = g.add_line(o, x).unwrap();
    let oy = g.add_line(o, y).unwrap();
    let oz = g.add_line(o, z).unwrap();
    let xy = g.add_arc_center([0.0; 3], x, y, None).unwrap();
    let yz = g.add_arc_center([0.0; 3], y, z, None).unwrap();
    let zx = g.add_arc_center([0.0; 3], z, x, None).unwrap();
    let mut faces = vec![
        g.add_planar_surface(&[ox, xy, oy], TOL).unwrap(),
        g.add_planar_surface(&[oy, yz, oz], TOL).unwrap(),
        g.add_planar_surface(&[oz, zx, ox], TOL).unwrap(),
    ];
    let id = crate::next_id(&g.surfaces);
    g.surfaces.insert(
        id,
        Surface {
            id,
            kind: SurfaceKind::Sphere {
                origin: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                x: [1.0, 0.0, 0.0],
                radius: 2.0,
            },
            loops: vec![vec![
                crate::CurveUse::new(xy),
                crate::CurveUse::new(yz),
                crate::CurveUse::new(zx),
            ]],
            mesh_size: None,
        },
    );
    faces.push(id);
    let solid = g.add_solid(&faces, "octant").unwrap();
    watertight(&g.solid_shell(solid, 0.01).unwrap());
    let p = g.solid_properties(solid).unwrap();
    close(p.volume, PI * 8.0 / 6.0, 1e-4);
    close(p.area, PI * 4.0 / 2.0 + 3.0 * PI, 1e-4);
}
