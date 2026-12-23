//! Cases that can be checked by hand.

use crate::mesh2d::{self, FreeOptions, P2};
use crate::transform::{Picked, Transform};
use crate::vec::*;
use crate::*;
use std::f64::consts::{PI, TAU};

const TOL: f64 = 1e-6;

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn pt(g: &mut Geometry, x: f64, y: f64) -> Id {
    g.add_point([x, y, 0.0]).unwrap()
}

#[test]
fn arc_length_midpoint_tangent_and_normal() {
    let mut g = Geometry::default();
    let (a, b) = (pt(&mut g, 10.0, 0.0), pt(&mut g, -10.0, 0.0));
    let arc = g.add_arc_3(a, [0.0, 10.0, 0.0], b).unwrap();
    let s = g.shape(arc).unwrap();
    assert!(near(s.length(), 10.0 * PI, 1e-9));
    assert!(dist(s.point(0.5), [0.0, 10.0, 0.0]) < 1e-9);
    assert!(dist(s.tangent(0.0).unwrap(), [0.0, 1.0, 0.0]) < 1e-9);
    assert!(dist(s.normal(0.5).unwrap(), [0.0, -1.0, 0.0]) < 1e-3);
    // The same arc by centre, start and end, turning counter-clockwise.
    let arc2 = g
        .add_arc_center([0.0; 3], a, b, Some([0.0, 0.0, 1.0]))
        .unwrap();
    assert!(near(g.curve_length(arc2).unwrap(), 10.0 * PI, 1e-9));
    let circle = g.add_circle([1.0, 2.0, 0.0], [0.0, 0.0, 1.0], 3.0).unwrap();
    assert!(near(g.curve_length(circle).unwrap(), 6.0 * PI, 1e-9));
}

#[test]
fn bad_input_gives_messages_not_entities() {
    let mut g = Geometry::default();
    let a = pt(&mut g, 0.0, 0.0);
    let b = pt(&mut g, 1.0, 0.0);
    let c = pt(&mut g, 0.0, 0.0);
    assert!(g
        .add_line(a, c)
        .is_err_and(|e| e.to_string().contains("coincide")));
    assert!(g
        .add_arc_3(a, [0.5, 0.0, 0.0], b)
        .is_err_and(|e| e.to_string().contains("straight")));
    assert!(g.add_circle([0.0; 3], [0.0; 3], 1.0).is_err());
    assert!(g.add_spline(&[a]).is_err());
    assert!(g.add_point([f64::NAN, 0.0, 0.0]).is_err());
    assert!(g.curves.is_empty() && g.points.len() == 3);
    let ab = g.add_line(a, b).unwrap();
    assert!(g
        .add_planar_surface(&[ab], TOL)
        .is_err_and(|e| e.to_string().contains("open")));
    assert!(g.surfaces.is_empty());
}

#[test]
fn a_self_intersecting_loop_is_refused() {
    let mut g = Geometry::default();
    let p: Vec<Id> = [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (10.0, 10.0)]
        .iter()
        .map(|&(x, y)| pt(&mut g, x, y))
        .collect();
    let c: Vec<Id> = (0..4)
        .map(|i| g.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    let e = g.add_planar_surface(&c, TOL).unwrap_err().to_string();
    assert!(e.contains("cross") || e.contains("no area"), "{e}");
}

#[test]
fn closest_point_on_line_arc_spline_and_surface() {
    let mut g = Geometry::default();
    let made = g
        .add_rectangle([0.0; 3], [10.0, 0.0, 0.0], [0.0, 5.0, 0.0], true, TOL)
        .unwrap();
    let (t, p) = g.shape(made.curves[0]).unwrap().closest([3.0, 7.0, 0.0]);
    assert!(near(t, 0.3, 1e-12) && dist(p, [3.0, 0.0, 0.0]) < 1e-12);
    let s = made.surfaces[0];
    assert!(
        dist(
            g.closest_on_surface(s, [2.0, 2.0, 9.0]).unwrap(),
            [2.0, 2.0, 0.0]
        ) < 1e-9
    );
    assert!(
        dist(
            g.closest_on_surface(s, [20.0, 2.0, 0.0]).unwrap(),
            [10.0, 2.0, 0.0]
        ) < 1e-9
    );
    let circle = g.add_circle([0.0; 3], [0.0, 0.0, 1.0], 2.0).unwrap();
    let (_, p) = g.shape(circle).unwrap().closest([5.0, 5.0, 0.0]);
    assert!(dist(p, [2f64.sqrt(), 2f64.sqrt(), 0.0]) < 1e-6);
}

#[test]
fn a_spline_passes_through_its_points_and_splits_unchanged() {
    let mut g = Geometry::default();
    let p: Vec<Id> = [(0.0, 0.0), (1.0, 2.0), (3.0, 2.5), (4.0, 0.0), (6.0, 1.0)]
        .iter()
        .map(|&(x, y)| pt(&mut g, x, y))
        .collect();
    let c = g.add_spline(&p).unwrap();
    let whole = g.shape(c).unwrap();
    for &id in &p {
        let q = g.point(id).unwrap();
        assert!(dist(whole.closest(q).1, q) < 1e-6);
    }
    let at = whole.point(0.37);
    let length = whole.length();
    let (new, mid) = g.split_curve(c, at, 1e-6).unwrap();
    let (a, b) = (g.shape(c).unwrap(), g.shape(new).unwrap());
    assert!(near(a.length() + b.length(), length, 1e-6));
    assert!(dist(g.point(mid).unwrap(), at) < 1e-6);
    for i in 0..=10 {
        assert!(
            dist(
                whole.closest(a.point(i as f64 / 10.0)).1,
                a.point(i as f64 / 10.0)
            ) < 1e-6
        );
    }
}

#[test]
fn fillet_is_tangent_to_both_lines_and_joins_the_surface() {
    let mut g = Geometry::default();
    let made = g
        .add_rectangle([0.0; 3], [10.0, 0.0, 0.0], [0.0, 6.0, 0.0], true, TOL)
        .unwrap();
    let (bottom, right) = (made.curves[0], made.curves[1]);
    let arc = g.fillet(bottom, right, 2.0, TOL).unwrap();
    let s = g.shape(arc).unwrap();
    assert!(near(s.length(), PI, 1e-9));
    // Tangent points 2 short of the corner; tangents along the lines.
    assert!(
        dist(s.point(0.0), [8.0, 0.0, 0.0]) < 1e-9 || dist(s.point(1.0), [8.0, 0.0, 0.0]) < 1e-9
    );
    for end in [0.0, 1.0] {
        let t = s.tangent(end).unwrap();
        let line = if s.point(end)[1] < 1e-9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        assert!(norm(cross(t, line)) < 1e-9, "{t:?}");
    }
    let area = g.surface_area(made.surfaces[0]).unwrap();
    assert!(near(area, 60.0 - (4.0 - PI), 1e-9), "{area}");
    assert!(g
        .fillet(made.curves[2], made.curves[3], 100.0, TOL)
        .is_err());
}

fn plate_with_hole(g: &mut Geometry, w: f64, h: f64, r: f64) -> (Id, Id) {
    let made = g
        .add_rectangle(
            [-w / 2.0, -h / 2.0, 0.0],
            [w, 0.0, 0.0],
            [0.0, h, 0.0],
            false,
            TOL,
        )
        .unwrap();
    let hole = g.add_circle([0.0; 3], [0.0, 0.0, 1.0], r).unwrap();
    let mut all = made.curves.clone();
    all.push(hole);
    (g.add_planar_surface(&all, TOL).unwrap(), hole)
}

#[test]
fn area_of_a_rectangle_with_a_circular_hole() {
    let mut g = Geometry::default();
    let (s, _) = plate_with_hole(&mut g, 200.0, 100.0, 10.0);
    let exact = 20000.0 - PI * 100.0;
    assert!(near(g.surface_area(s).unwrap(), exact, 1e-8));
    // The triangles for display are within the chordal tolerance of it.
    let tol = 0.05;
    let t = g.tessellate_surface(s, tol).unwrap();
    let area: f64 = t
        .triangles
        .iter()
        .map(|i| {
            let p = |k: usize| t.points[i[k] as usize];
            norm(cross(sub(p(1), p(0)), sub(p(2), p(0)))) / 2.0
        })
        .sum();
    assert!(near(area, exact, tol * TAU * 10.0), "{area} {exact}");
}

#[test]
fn ruled_extruded_and_revolved_areas() {
    let mut g = Geometry::default();
    let a = pt(&mut g, 2.0, 0.0);
    let b = g.add_point([2.0, 0.0, 5.0]).unwrap();
    let line = g.add_line(a, b).unwrap();
    let cylinder = g
        .revolve_curve(line, [0.0; 3], [0.0, 0.0, 1.0], 360.0, TOL)
        .unwrap();
    assert!(near(
        g.surface_area(cylinder.surfaces[0]).unwrap(),
        TAU * 2.0 * 5.0,
        1e-3
    ));
    let quarter = g
        .revolve_curve(line, [0.0; 3], [0.0, 0.0, 1.0], 90.0, TOL)
        .unwrap();
    assert!(near(
        g.surface_area(quarter.surfaces[0]).unwrap(),
        PI * 5.0,
        1e-3
    ));
    let swept = g.extrude_curve(line, [0.0, 4.0, 0.0], TOL).unwrap();
    assert!(near(g.surface_area(swept.surfaces[0]).unwrap(), 20.0, 1e-6));
    let c = pt(&mut g, 10.0, 0.0);
    let d = pt(&mut g, 10.0, 3.0);
    let e = pt(&mut g, 14.0, 0.0);
    let f = pt(&mut g, 14.0, 3.0);
    let (l1, l2) = (g.add_line(c, d).unwrap(), g.add_line(f, e).unwrap());
    let ruled = g.add_ruled(l1, l2, TOL).unwrap();
    assert!(near(g.surface_area(ruled.surfaces[0]).unwrap(), 12.0, 1e-6));
    assert!(g
        .revolve_curve(line, [2.0, 0.0, 0.0], [0.0, 0.0, 1.0], 90.0, TOL)
        .is_err_and(|e| e.to_string().contains("axis")));
}

#[test]
fn intersections_of_lines_and_arcs() {
    let mut g = Geometry::default();
    let p: Vec<Id> = [(-5.0, 1.0), (5.0, 1.0), (0.0, -5.0), (0.0, 5.0)]
        .iter()
        .map(|&(x, y)| pt(&mut g, x, y))
        .collect();
    let h = g.add_line(p[0], p[1]).unwrap();
    let v = g.add_line(p[2], p[3]).unwrap();
    let x = g.intersections(h, v, TOL).unwrap();
    assert!(x.len() == 1 && dist(x[0], [0.0, 1.0, 0.0]) < 1e-9);
    let circle = g.add_circle([0.0; 3], [0.0, 0.0, 1.0], 2.0).unwrap();
    let x = g.intersections(h, circle, TOL).unwrap();
    assert_eq!(x.len(), 2);
    assert!(x.iter().all(|q| near(q[0].abs(), 3f64.sqrt(), 1e-9)));
}

#[test]
fn transforms_copy_and_refuse_to_distort() {
    let mut g = Geometry::default();
    let (s, hole) = plate_with_hole(&mut g, 20.0, 10.0, 2.0);
    let what = Picked {
        surfaces: vec![s],
        ..Picked::default()
    };
    let area = g.surface_area(s).unwrap();
    for t in [
        Transform::Move([1.0, 2.0, 3.0]),
        Transform::Rotate {
            origin: [0.0; 3],
            axis: [1.0, 1.0, 0.0],
            degrees: 30.0,
        },
        Transform::Reflect {
            origin: [0.0; 3],
            normal: [1.0, 0.0, 0.0],
        },
    ] {
        g.transform(&what, &t).unwrap();
        assert!(near(g.surface_area(s).unwrap(), area, 1e-8), "{t:?}");
        // The arc still ends on its own point.
        let c = g.curve(hole).unwrap();
        let shape = g.shape(hole).unwrap();
        assert!(dist(shape.point(0.0), g.point(c.start).unwrap()) < 1e-9);
    }
    let made = g
        .copy(
            &what,
            &Transform::Scale {
                origin: [0.0; 3],
                factor: 2.0,
            },
        )
        .unwrap();
    assert!(near(
        g.surface_area(made.surfaces[0]).unwrap(),
        4.0 * area,
        1e-6
    ));
    let lone = Picked {
        points: vec![g.curve(hole).unwrap().start],
        ..Picked::default()
    };
    assert!(g
        .transform(&lone, &Transform::Move([1.0, 0.0, 0.0]))
        .is_err());
}

#[test]
fn deleting_is_refused_while_something_depends_on_it() {
    let mut g = Geometry::default();
    let (s, hole) = plate_with_hole(&mut g, 20.0, 10.0, 2.0);
    assert!(g.delete(&[], &[hole], &[], true).is_err());
    assert!(g.delete(&[1], &[], &[], true).is_err());
    let curves = g.curves_of_surface(s);
    g.delete(&[], &curves, &[s], true).unwrap();
    assert!(g.is_empty());
}

#[test]
fn geometry_survives_serialisation() {
    let mut g = Geometry::default();
    plate_with_hole(&mut g, 20.0, 10.0, 2.0);
    let text = serde_json::to_string(&g).unwrap();
    assert_eq!(serde_json::from_str::<Geometry>(&text).unwrap(), g);
    assert_eq!(
        serde_json::from_str::<Geometry>("{}").unwrap(),
        Geometry::default()
    );
}

// ------------------------------------------------------------------ meshing

fn line(a: P2, b: P2, n: usize) -> Vec<P2> {
    (0..n)
        .map(|i| {
            let t = i as f64 / n as f64;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        })
        .collect()
}

fn rect(w: f64, h: f64, size: f64) -> Vec<P2> {
    let n = |l: f64| (l / size).round().max(1.0) as usize;
    let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    (0..4)
        .flat_map(|i| line(c[i], c[(i + 1) % 4], n(if i % 2 == 0 { w } else { h })))
        .collect()
}

fn circle(c: P2, r: f64, n: usize) -> Vec<P2> {
    (0..n)
        .map(|i| {
            let a = TAU * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// Every element counter-clockwise with area; edges used at most twice and the
/// boundary edges once; areas summing to the region, so nothing overlaps.
fn check_mesh(loops: &[Vec<P2>], m: &mesh2d::Mesh2) {
    let mut edges = std::collections::HashMap::new();
    let mut total = 0.0;
    let elements = m
        .triangles
        .iter()
        .map(|t| t.to_vec())
        .chain(m.quads.iter().map(|q| q.to_vec()));
    for e in elements {
        let p: Vec<P2> = e.iter().map(|&i| m.points[i as usize]).collect();
        let a = mesh2d::area(&p);
        assert!(a > 0.0, "area {a}");
        total += a;
        for i in 0..e.len() {
            // A directed edge used twice means two elements on the same side.
            assert!(edges.insert((e[i], e[(i + 1) % e.len()]), ()).is_none());
        }
    }
    let region = mesh2d::area(&loops[0]).abs()
        - loops[1..]
            .iter()
            .map(|l| mesh2d::area(l).abs())
            .sum::<f64>();
    assert!(
        near(total, region, 1e-9 * region.max(1.0)),
        "{total} {region}"
    );
    let boundary: usize = loops.iter().map(Vec::len).sum();
    let open = edges
        .keys()
        .filter(|(a, b)| !edges.contains_key(&(*b, *a)))
        .count();
    assert_eq!(open, boundary);
    for (i, p) in loops.iter().flatten().enumerate() {
        assert_eq!(m.points[i], *p, "boundary point {i} unmoved");
    }
}

/// Smallest and largest corner angle and the largest edge ratio.
fn quality(m: &mesh2d::Mesh2) -> (f64, f64, f64) {
    let mut out = (180.0f64, 0.0f64, 1.0f64);
    let elements = m
        .triangles
        .iter()
        .map(|t| t.to_vec())
        .chain(m.quads.iter().map(|q| q.to_vec()));
    for e in elements {
        let n = e.len();
        let p = |i: usize| m.points[e[i % n] as usize];
        let len = |i: usize| (p(i + 1)[0] - p(i)[0]).hypot(p(i + 1)[1] - p(i)[1]);
        let (lo, hi) = (0..n).fold((f64::INFINITY, 0.0f64), |a, i| {
            (a.0.min(len(i)), a.1.max(len(i)))
        });
        out.2 = out.2.max(hi / lo);
        for i in 0..n {
            let (a, o, b) = (p(i + n - 1), p(i), p(i + 1));
            let (u, v) = ([a[0] - o[0], a[1] - o[1]], [b[0] - o[0], b[1] - o[1]]);
            let angle = (u[0] * v[1] - u[1] * v[0])
                .abs()
                .atan2(u[0] * v[0] + u[1] * v[1])
                .to_degrees();
            out.0 = out.0.min(angle);
            out.1 = out.1.max(angle);
        }
    }
    out
}

#[test]
fn free_mesh_of_a_plate_with_a_hole_meets_its_limits() {
    let loops = vec![rect(200.0, 100.0, 4.0), circle([100.0, 50.0], 10.0, 32)];
    for quads in [false, true] {
        let o = FreeOptions {
            size: 4.0,
            quads,
            ..FreeOptions::default()
        };
        let m = mesh2d::free(&loops, &o).unwrap();
        check_mesh(&loops, &m);
        let (lo, hi, aspect) = quality(&m);
        let share = m.quads.len() as f64 / (m.quads.len() + m.triangles.len()) as f64;
        println!(
            "quads={quads}: {} quads, {} triangles, angles {lo:.1}..{hi:.1}, aspect {aspect:.2}",
            m.quads.len(),
            m.triangles.len()
        );
        assert!(!m.capped);
        assert!(lo >= if quads { 25.0 } else { 30.0 }, "min angle {lo}");
        assert!(hi <= 150.0, "max angle {hi}");
        assert!(aspect <= 3.0, "aspect {aspect}");
        if quads {
            assert!(share > 0.85, "quad share {share}");
        }
    }
}

#[test]
fn free_mesh_grades_between_fine_and_coarse_boundaries() {
    let loops = vec![rect(100.0, 100.0, 10.0), circle([50.0, 50.0], 8.0, 48)];
    let o = FreeOptions {
        size: 10.0,
        ..FreeOptions::default()
    };
    let m = mesh2d::free(&loops, &o).unwrap();
    check_mesh(&loops, &m);
    let (lo, _, _) = quality(&m);
    assert!(lo > 25.0, "{lo}");
}

#[test]
fn slivers_and_coarse_regions_terminate() {
    for (w, h, size) in [(100.0, 0.001, 1.0), (10.0, 10.0, 100.0), (1000.0, 0.5, 2.0)] {
        let loops = vec![rect(w, h, size)];
        let o = FreeOptions {
            size,
            ..FreeOptions::default()
        };
        let m = mesh2d::free(&loops, &o).unwrap();
        check_mesh(&loops, &m);
    }
    let loops = vec![rect(100.0, 100.0, 10.0)];
    let capped = mesh2d::free(
        &loops,
        &FreeOptions {
            size: 1.0,
            max_points: 3000,
            ..FreeOptions::default()
        },
    );
    assert!(capped.is_err() || capped.is_ok_and(|m| m.capped));
    assert!(mesh2d::free(
        &loops,
        &FreeOptions {
            size: 0.0,
            ..FreeOptions::default()
        }
    )
    .is_err());
}

/// The timing the report quotes: `cargo test -p sf-geom --release -- --ignored --nocapture`.
#[test]
#[ignore]
fn forty_thousand_elements() {
    let loops = vec![rect(200.0, 200.0, 1.0)];
    for quads in [true, false] {
        let start = std::time::Instant::now();
        let m = mesh2d::free(
            &loops,
            &FreeOptions {
                quads,
                ..FreeOptions::default()
            },
        )
        .unwrap();
        let took = start.elapsed();
        let (lo, hi, aspect) = quality(&m);
        println!(
            "200x200 at 1 (quads={quads}): {} quads, {} triangles in {took:?}; angles {lo:.1}..{hi:.1}, aspect {aspect:.2}",
            m.quads.len(),
            m.triangles.len()
        );
        check_mesh(&loops, &m);
        assert!(took.as_secs() < 20);
    }
}

#[test]
fn mapped_counts_and_coordinates() {
    let side = |a: V3, b: V3, n: usize| -> Vec<V3> {
        (0..=n).map(|i| lerp(a, b, i as f64 / n as f64)).collect()
    };
    let c = [
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 3.0, 0.0],
        [0.0, 3.0, 0.0],
    ];
    let sides = [
        side(c[0], c[1], 4),
        side(c[1], c[2], 3),
        side(c[2], c[3], 4),
        side(c[3], c[0], 3),
    ];
    let m = mesh2d::mapped4(&sides, true).unwrap();
    assert_eq!((m.points.len(), m.quads.len()), (20, 12));
    for j in 0..4 {
        for i in 0..5 {
            assert!(dist(m.points[j * 5 + i], [i as f64, j as f64, 0.0]) < 1e-12);
        }
    }
    let bad = [
        sides[0].clone(),
        sides[1].clone(),
        side(c[2], c[3], 5),
        sides[3].clone(),
    ];
    assert!(mesh2d::mapped4(&bad, true).is_err_and(|e| e.to_string().contains("4 and 5")));

    let t = [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [0.0, 6.0, 0.0]];
    let tri = [
        side(t[0], t[1], 3),
        side(t[1], t[2], 3),
        side(t[2], t[0], 3),
    ];
    let m = mesh2d::mapped3(&tri, false).unwrap();
    assert_eq!((m.points.len(), m.triangles.len()), (10, 9));
    assert!(m.points.iter().any(|p| dist(*p, [2.0, 2.0, 0.0]) < 1e-12));
    let m = mesh2d::mapped3(&tri, true).unwrap();
    assert_eq!((m.quads.len(), m.triangles.len()), (3, 3));
}
