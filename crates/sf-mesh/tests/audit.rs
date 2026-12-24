//! Audit of the quadrilateral aspect ratio, skew and taper (audit.md, Q1 to Q3)
//! against values worked out by hand from these definitions:
//!
//! - midlines join the midpoints of opposite edges
//! - aspect: longer midline / shorter midline
//! - skew: 90 degrees minus the acute angle between the midlines
//! - taper: max |Ai - m| / m over the four triangles cut off by the two
//!   diagonals, m their mean (unsigned areas)

#![allow(clippy::unwrap_used)]

use sf_mesh::quality::element_quality;
use sf_mesh::vec::{add, rotate, unit};
use sf_model::{ElementKind, V3};

fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} is not {b}");
}

/// Aspect ratio, skew in degrees and taper.
fn measure(p: &[V3]) -> [f64; 3] {
    let q = element_quality(ElementKind::Quad4, p).unwrap();
    [q.aspect.unwrap(), q.skew.unwrap(), q.taper.unwrap()]
}

fn pins(p: &[V3], expected: [f64; 3]) {
    for (got, want) in measure(p).into_iter().zip(expected) {
        close(got, want);
    }
}

#[test]
fn rectangle() {
    let (a, b) = (6.0, 2.0);
    let p = [[0.0, 0.0, 0.0], [a, 0.0, 0.0], [a, b, 0.0], [0.0, b, 0.0]];
    pins(&p, [a / b, 0.0, 0.0]);
    // The longer side may be either pair.
    let p = [[0.0, 0.0, 0.0], [b, 0.0, 0.0], [b, a, 0.0], [0.0, a, 0.0]];
    pins(&p, [a / b, 0.0, 0.0]);
}

#[test]
fn parallelogram() {
    // Base a, height h, sides leaning by `lean` from the normal to the base.
    // Midlines are (a, 0) and (h tan(lean), h), so skew is the lean angle and
    // aspect is a / (h / cos(lean)). All four triangles have half the area.
    let (a, h) = (4.0_f64, 2.0_f64);
    for lean in [10.0_f64, 30.0, 60.0, -30.0] {
        let t = lean.to_radians();
        let s = h * t.tan();
        let p = [[0.0, 0.0, 0.0], [a, 0.0, 0.0], [a + s, h, 0.0], [s, h, 0.0]];
        let side = h / t.cos();
        pins(&p, [a.max(side) / a.min(side), lean.abs(), 0.0]);
    }
}

#[test]
fn symmetric_trapezoid() {
    // Parallel sides a (bottom) and b (top), height h. The diagonal triangles
    // stand on a or b with height h: areas ah/2, bh/2, ah/2, bh/2. Their mean
    // is (a + b) h / 4, half the face area, so taper = (a - b) / (a + b).
    // Midlines: (a + b) / 2 along x and h along y.
    let (a, b, h) = (6.0, 2.0, 3.0);
    let d = (a - b) / 2.0;
    let p = [[0.0, 0.0, 0.0], [a, 0.0, 0.0], [d + b, h, 0.0], [d, h, 0.0]];
    pins(&p, [(a + b) / 2.0 / h, 0.0, (a - b) / (a + b)]);
}

#[test]
fn concave_quadrilateral_uses_the_mean_triangle_area() {
    // Triangle areas 0.5, 0.5, 2 and 1 (unsigned), mean 1, so taper is 1.
    // The face area is 1, so here the mean is not half the face area.
    let p = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [0.5, 0.5, 0.0],
        [0.0, 2.0, 0.0],
    ];
    close(measure(&p)[2], 1.0);
}

fn moved(p: &[V3]) -> Vec<V3> {
    let axis = unit([1.0, -2.0, 3.0]).unwrap();
    p.iter()
        .map(|&v| add(rotate(v, axis, 37.0), [10.0, -20.0, 5.0]))
        .collect()
}

/// A quadrilateral with all three metrics away from their ideal values.
const GENERAL: [V3; 4] = [
    [0.0, 0.0, 0.0],
    [5.0, 0.0, 0.0],
    [4.0, 2.0, 0.0],
    [1.0, 3.0, 0.0],
];

#[test]
fn rigid_motion_in_3d() {
    let square = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ];
    pins(&moved(&square), [1.0, 0.0, 0.0]);
    pins(&moved(&GENERAL), measure(&GENERAL));
}

#[test]
fn node_order() {
    // Midlines (4, -0.5) and (0, 2.5). Triangle areas 5, 5, 7.5 and 2.5:
    // mean 5, largest deviation 2.5.
    let expected = [
        16.25_f64.sqrt() / 2.5,
        (0.5_f64 / 4.0).atan().to_degrees(),
        0.5,
    ];
    let mut p = GENERAL;
    for _ in 0..2 {
        for _ in 0..4 {
            pins(&p, expected);
            p.rotate_left(1);
        }
        p.reverse();
    }
}
