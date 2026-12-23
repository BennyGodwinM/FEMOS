//! Constants of the PBARL / PBEAML library shapes.
//!
//! The element y axis is "up" (plane 1), z is across. I1 is the inertia for
//! bending in plane 1, I2 in plane 2. Values are about the area centroid and
//! stress points C, D, E, F are (y, z) measured from it.

use sf_model::BarSection;

/// Number of dimensions of a shape, for every type whose length is known.
pub(crate) fn dim_count(kind: &str) -> Option<usize> {
    Some(match kind {
        "ROD" => 1,
        "BAR" | "TUBE" | "TUBE2" => 2,
        "HEXA" => 3,
        "BOX" | "L" | "T" | "CHAN" | "CROSS" | "H" | "T1" | "I1" | "CHAN1" | "Z" | "CHAN2"
        | "T2" | "HAT" => 4,
        "HAT1" => 5,
        "I" | "BOX1" => 6,
        "DBOX" => 10,
        _ => return None,
    })
}

/// A rectangle as (y0, y1, z0, z1).
type Rect = [f64; 4];

struct Built {
    area: f64,
    yc: f64,
    zc: f64,
    i1: f64,
    i2: f64,
    i12: f64,
}

fn build(rects: &[Rect]) -> Option<Built> {
    let (mut area, mut sy, mut sz) = (0.0, 0.0, 0.0);
    for &[y0, y1, z0, z1] in rects {
        if y1 < y0 || z1 < z0 {
            return None;
        }
        let a = (y1 - y0) * (z1 - z0);
        area += a;
        sy += a * (y0 + y1) / 2.0;
        sz += a * (z0 + z1) / 2.0;
    }
    if area <= 0.0 {
        return None;
    }
    let (yc, zc) = (sy / area, sz / area);
    let (mut i1, mut i2, mut i12) = (0.0, 0.0, 0.0);
    for &[y0, y1, z0, z1] in rects {
        let (h, w) = (y1 - y0, z1 - z0);
        let a = h * w;
        let dy = (y0 + y1) / 2.0 - yc;
        let dz = (z0 + z1) / 2.0 - zc;
        i1 += a * (h * h / 12.0 + dy * dy);
        i2 += a * (w * w / 12.0 + dz * dz);
        i12 += a * dy * dz;
    }
    Some(Built {
        area,
        yc,
        zc,
        i1,
        i2,
        i12,
    })
}

fn section(b: Built, j: f64, points: [[f64; 2]; 4]) -> BarSection {
    let clean = |v: f64, scale: f64| if v.abs() <= scale * 1e-12 { 0.0 } else { v };
    let scale = b.i1.abs().max(b.i2.abs());
    BarSection {
        area: b.area,
        i1: b.i1,
        i2: b.i2,
        i12: clean(b.i12, scale),
        j,
        nsm: 0.0,
        stress_points: points.map(|[y, z]| [y - b.yc, z - b.zc]),
    }
}

/// Section constants of a named shape, or `None` when the shape is not one of
/// BAR, ROD, TUBE, I, BOX, L, T, CHAN or the dimensions are not physical.
pub fn section_properties(kind: &str, dims: &[f64]) -> Option<BarSection> {
    if dim_count(kind) != Some(dims.len()) || dims.iter().any(|d| !d.is_finite() || *d < 0.0) {
        return None;
    }
    let pi = std::f64::consts::PI;
    match (kind, dims) {
        ("ROD", &[r]) => round(pi * r * r, pi * r.powi(4) / 4.0, r),
        ("TUBE", &[r, ri]) if ri < r => round(
            pi * (r * r - ri * ri),
            pi * (r.powi(4) - ri.powi(4)) / 4.0,
            r,
        ),
        ("BAR", &[w, h]) => {
            let built = build(&[[-h / 2.0, h / 2.0, -w / 2.0, w / 2.0]])?;
            let (a, b) = (w.max(h), w.min(h));
            let ratio = b / a;
            let j = a * b.powi(3) * (1.0 / 3.0 - 0.21 * ratio * (1.0 - ratio.powi(4) / 12.0));
            Some(section(built, j, rectangle_points(h, w)))
        }
        // width, height, top/bottom wall, side wall
        ("BOX", &[w, h, th, tv]) if 2.0 * th < h && 2.0 * tv < w => {
            let (y, z) = (h / 2.0, w / 2.0);
            let built = build(&[
                [y - th, y, -z, z],
                [-y, -y + th, -z, z],
                [-y + th, y - th, -z, -z + tv],
                [-y + th, y - th, z - tv, z],
            ])?;
            let den = w * tv + h * th - tv * tv - th * th;
            let j = if den > 0.0 {
                2.0 * th * tv * (w - tv).powi(2) * (h - th).powi(2) / den
            } else {
                0.0
            };
            Some(section(built, j, rectangle_points(h, w)))
        }
        // height, bottom flange width, top flange width, web, bottom thickness, top thickness
        ("I", &[h, wa, wb, tw, ta, tb]) if ta + tb < h => {
            let built = build(&[
                [0.0, ta, -wa / 2.0, wa / 2.0],
                [ta, h - tb, -tw / 2.0, tw / 2.0],
                [h - tb, h, -wb / 2.0, wb / 2.0],
            ])?;
            let j = (wa * ta.powi(3) + wb * tb.powi(3) + (h - (ta + tb) / 2.0) * tw.powi(3)) / 3.0;
            Some(section(
                built,
                j,
                [
                    [h, wb / 2.0],
                    [0.0, wa / 2.0],
                    [0.0, -wa / 2.0],
                    [h, -wb / 2.0],
                ],
            ))
        }
        // flange width, height, web thickness, flange thickness; web on -z
        ("CHAN", &[w, h, tw, tf]) if 2.0 * tf < h && tw <= w => {
            let built = build(&[
                [0.0, tf, 0.0, w],
                [tf, h - tf, 0.0, tw],
                [h - tf, h, 0.0, w],
            ])?;
            let j = (2.0 * (w - tw / 2.0) * tf.powi(3) + (h - tf) * tw.powi(3)) / 3.0;
            Some(section(built, j, [[h, w], [0.0, w], [0.0, 0.0], [h, 0.0]]))
        }
        // flange width, height, flange thickness, web thickness; flange on +y
        ("T", &[w, h, tf, tw]) if tf < h && tw <= w => {
            let built = build(&[
                [h - tf, h, -w / 2.0, w / 2.0],
                [0.0, h - tf, -tw / 2.0, tw / 2.0],
            ])?;
            let j = (w * tf.powi(3) + (h - tf / 2.0) * tw.powi(3)) / 3.0;
            Some(section(
                built,
                j,
                [
                    [h, w / 2.0],
                    [0.0, tw / 2.0],
                    [0.0, -tw / 2.0],
                    [h, -w / 2.0],
                ],
            ))
        }
        // horizontal leg width, height, horizontal leg thickness, vertical leg thickness
        ("L", &[w, h, t1, t2]) if t1 < h && t2 <= w => {
            let built = build(&[[0.0, t1, 0.0, w], [t1, h, 0.0, t2]])?;
            let j = ((w - t2 / 2.0) * t1.powi(3) + (h - t1 / 2.0) * t2.powi(3)) / 3.0;
            Some(section(built, j, [[h, 0.0], [0.0, 0.0], [0.0, w], [t1, w]]))
        }
        _ => None,
    }
}

fn rectangle_points(h: f64, w: f64) -> [[f64; 2]; 4] {
    let (y, z) = (h / 2.0, w / 2.0);
    [[y, z], [-y, z], [-y, -z], [y, -z]]
}

fn round(area: f64, i: f64, r: f64) -> Option<BarSection> {
    (area > 0.0).then(|| BarSection {
        area,
        i1: i,
        i2: i,
        i12: 0.0,
        j: 2.0 * i,
        nsm: 0.0,
        stress_points: [[r, 0.0], [0.0, r], [-r, 0.0], [0.0, -r]],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} != {b}");
    }

    #[test]
    fn closed_form_values() {
        let pi = std::f64::consts::PI;
        let Some(bar) = section_properties("BAR", &[2.0, 6.0]) else {
            panic!("no BAR section");
        };
        near(bar.area, 12.0);
        near(bar.i1, 2.0 * 216.0 / 12.0);
        near(bar.i2, 6.0 * 8.0 / 12.0);
        near(bar.stress_points[0][0], 3.0);
        near(bar.stress_points[0][1], 1.0);
        let Some(square) = section_properties("BAR", &[1.0, 1.0]) else {
            panic!("no BAR section");
        };
        assert!((square.j - 0.1406).abs() < 5e-4);

        let Some(rod) = section_properties("ROD", &[2.0]) else {
            panic!("no ROD section");
        };
        near(rod.area, 4.0 * pi);
        near(rod.i1, 4.0 * pi);
        near(rod.j, 8.0 * pi);

        let Some(tube) = section_properties("TUBE", &[2.0, 1.0]) else {
            panic!("no TUBE section");
        };
        near(tube.area, 3.0 * pi);
        near(tube.j, 15.0 * pi / 2.0);

        let Some(boxed) = section_properties("BOX", &[10.0, 20.0, 1.0, 1.0]) else {
            panic!("no BOX section");
        };
        near(boxed.area, 200.0 - 144.0);
        near(boxed.i1, (10.0 * 8000.0 - 8.0 * 5832.0) / 12.0);
        near(boxed.i2, (20.0 * 1000.0 - 18.0 * 512.0) / 12.0);

        let Some(i) = section_properties("I", &[20.0, 10.0, 10.0, 1.0, 2.0, 2.0]) else {
            panic!("no I section");
        };
        near(i.area, 56.0);
        near(i.i1, (10.0 * 8000.0 - 9.0 * 4096.0) / 12.0);
        near(i.i2, (2.0 * 2.0 * 1000.0 + 16.0) / 12.0);

        let Some(c) = section_properties("CHAN", &[10.0, 20.0, 1.0, 2.0]) else {
            panic!("no CHAN section");
        };
        near(c.area, 56.0);
        near(c.i1, (10.0 * 8000.0 - 9.0 * 4096.0) / 12.0);

        let Some(t) = section_properties("T", &[10.0, 12.0, 2.0, 2.0]) else {
            panic!("no T section");
        };
        near(t.area, 40.0);
        near(t.i2, (2.0 * 1000.0 + 10.0 * 8.0) / 12.0);

        let Some(l) = section_properties("L", &[10.0, 10.0, 1.0, 1.0]) else {
            panic!("no L section");
        };
        near(l.area, 19.0);
        near(l.i1, l.i2);
        assert!(l.i12 < 0.0);
    }

    #[test]
    fn unsupported_or_impossible() {
        assert_eq!(section_properties("HAT", &[1.0, 1.0, 1.0, 1.0]), None);
        assert_eq!(section_properties("BAR", &[1.0]), None);
        assert_eq!(section_properties("TUBE", &[1.0, 2.0]), None);
        assert_eq!(section_properties("BOX", &[1.0, 1.0, 1.0, 1.0]), None);
    }
}
