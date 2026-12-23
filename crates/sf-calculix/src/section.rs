//! Beam cross-sections: CalculiX `*BEAM SECTION` data to section constants.
//!
//! The CalculiX 1-direction is the Nastran element y axis (the orientation
//! vector), the 2-direction is element z. `i1` resists bending in the x-y
//! plane.

use sf_model::{BarSection, SectionShape};
use std::f64::consts::PI;

/// Saint-Venant torsion constant of a solid rectangle.
fn rect_j(h: f64, b: f64) -> f64 {
    let (a, c) = if h >= b { (h, b) } else { (b, h) };
    if a <= 0.0 {
        return 0.0;
    }
    a * c.powi(3) * (1.0 / 3.0 - 0.21 * c / a * (1.0 - c.powi(4) / (12.0 * a.powi(4))))
}

fn corners(h: f64, b: f64) -> [[f64; 2]; 4] {
    let (y, z) = (h / 2.0, b / 2.0);
    [[y, z], [-y, z], [-y, -z], [y, -z]]
}

fn round_points(y: f64, z: f64) -> [[f64; 2]; 4] {
    [[y, 0.0], [0.0, z], [-y, 0.0], [0.0, -z]]
}

/// Solid rectangle: `t1` along element y, `t2` along element z.
pub(crate) fn rect(t1: f64, t2: f64) -> (BarSection, Option<SectionShape>) {
    let section = BarSection {
        area: t1 * t2,
        i1: t2 * t1.powi(3) / 12.0,
        i2: t1 * t2.powi(3) / 12.0,
        j: rect_j(t1, t2),
        stress_points: corners(t1, t2),
        ..BarSection::default()
    };
    (
        section,
        Some(SectionShape {
            kind: "BAR".into(),
            dims: vec![t2, t1],
        }),
    )
}

/// Ellipse with diameters `t1` (element y) and `t2` (element z). Only a circle
/// has a library shape.
pub(crate) fn circ(t1: f64, t2: f64) -> (BarSection, Option<SectionShape>) {
    let (a, b) = (t1 / 2.0, t2 / 2.0);
    let sum = a * a + b * b;
    let section = BarSection {
        area: PI * a * b,
        i1: PI * b * a.powi(3) / 4.0,
        i2: PI * a * b.powi(3) / 4.0,
        j: if sum > 0.0 {
            PI * a.powi(3) * b.powi(3) / sum
        } else {
            0.0
        },
        stress_points: round_points(a, b),
        ..BarSection::default()
    };
    let shape = (t1 == t2).then(|| SectionShape {
        kind: "ROD".into(),
        dims: vec![a],
    });
    (section, shape)
}

/// Tube with outer radius and wall thickness.
pub(crate) fn pipe(ro: f64, t: f64) -> (BarSection, Option<SectionShape>) {
    let ri = (ro - t).max(0.0);
    let i = PI * (ro.powi(4) - ri.powi(4)) / 4.0;
    let section = BarSection {
        area: PI * (ro * ro - ri * ri),
        i1: i,
        i2: i,
        j: 2.0 * i,
        stress_points: round_points(ro, ro),
        ..BarSection::default()
    };
    (
        section,
        Some(SectionShape {
            kind: "TUBE".into(),
            dims: vec![ro, ri],
        }),
    )
}

/// Box: `a` along element y, `b` along z, walls at +y, +z, -y, -z.
pub(crate) fn boxed(a: f64, b: f64, t: [f64; 4]) -> (BarSection, Option<SectionShape>) {
    let [t1, t2, t3, t4] = t;
    // Outer rectangle minus the hole.
    let (hy, hz) = ((a - t1 - t3).max(0.0), (b - t2 - t4).max(0.0));
    let (cy, cz) = ((t3 - t1) / 2.0, (t4 - t2) / 2.0);
    let (ao, ah) = (a * b, hy * hz);
    let area = ao - ah;
    let (yc, zc) = if area > 0.0 {
        (-ah * cy / area, -ah * cz / area)
    } else {
        (0.0, 0.0)
    };
    let i1 =
        b * a.powi(3) / 12.0 + ao * yc * yc - (hz * hy.powi(3) / 12.0 + ah * (cy - yc).powi(2));
    let i2 =
        a * b.powi(3) / 12.0 + ao * zc * zc - (hy * hz.powi(3) / 12.0 + ah * (cz - zc).powi(2));
    // Bredt-Batho for the closed thin wall.
    let (mh, mb) = (a - (t1 + t3) / 2.0, b - (t2 + t4) / 2.0);
    let path = if t.iter().all(|&v| v > 0.0) {
        mb / t1 + mb / t3 + mh / t2 + mh / t4
    } else {
        0.0
    };
    let j = if path > 0.0 {
        4.0 * (mh * mb).powi(2) / path
    } else {
        0.0
    };
    let section = BarSection {
        area,
        i1,
        i2,
        j,
        stress_points: corners(a, b),
        ..BarSection::default()
    };
    let symmetric = t1 == t3 && t2 == t4;
    let shape = symmetric.then(|| SectionShape {
        kind: "BOX".into(),
        dims: vec![b, a, t1, t2],
    });
    (section, shape)
}

/// `SECTION=` name and data line for a library shape, if CalculiX has it.
pub(crate) fn shape_data(shape: &SectionShape) -> Option<(&'static str, Vec<f64>)> {
    match (
        shape.kind.to_ascii_uppercase().as_str(),
        shape.dims.as_slice(),
    ) {
        ("BAR", &[w, h]) => Some(("RECT", vec![h, w])),
        ("ROD", &[r]) => Some(("CIRC", vec![2.0 * r, 2.0 * r])),
        ("TUBE", &[ro, ri]) => Some(("PIPE", vec![ro, ro - ri])),
        ("BOX", &[w, h, th, tv]) => Some(("BOX", vec![h, w, th, tv, th, tv])),
        _ => None,
    }
}
