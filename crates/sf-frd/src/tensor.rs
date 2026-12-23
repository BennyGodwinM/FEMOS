//! Invariants of symmetric tensors stored as xx, yy, zz, xy, yz, zx with
//! tensor (not engineering) shear.

use sf_model::V3;

/// Principal values, largest first.
fn principals(t: &[f64; 6]) -> V3 {
    let [xx, yy, zz, xy, yz, zx] = *t;
    let mean = (xx + yy + zz) / 3.0;
    let (a, b, c) = (xx - mean, yy - mean, zz - mean);
    let p = ((a * a + b * b + c * c + 2.0 * (xy * xy + yz * yz + zx * zx)) / 6.0).sqrt();
    if p == 0.0 {
        return [mean; 3];
    }
    let det = a * (b * c - yz * yz) - xy * (xy * c - yz * zx) + zx * (xy * yz - b * zx);
    let angle = (det / (2.0 * p * p * p)).clamp(-1.0, 1.0).acos() / 3.0;
    let high = mean + 2.0 * p * angle.cos();
    let low = mean + 2.0 * p * (angle + std::f64::consts::TAU / 3.0).cos();
    [high, 3.0 * mean - high - low, low]
}

/// `[von Mises, largest principal, smallest principal]` of the full tensor.
/// For strain, the first value is the equivalent strain sqrt(2/3 e':e').
pub(crate) fn spatial(t: &[f64; 6], strain: bool) -> [f64; 3] {
    let [a, b, c] = principals(t);
    let von_mises = (0.5 * ((a - b).powi(2) + (b - c).powi(2) + (c - a).powi(2))).sqrt();
    [
        if strain {
            von_mises * 2.0 / 3.0
        } else {
            von_mises
        },
        a,
        c,
    ]
}

/// The same for the part of the tensor in the plane with unit normal `n`
/// (plane stress, as a plate result is defined). For strain the first value is
/// the in-plane equivalent 2/sqrt(3) sqrt(e1^2 - e1 e2 + e2^2).
pub(crate) fn in_plane(t: &[f64; 6], n: V3, strain: bool) -> [f64; 3] {
    let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let seed = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let along = dot(seed, n);
    let raw: V3 = std::array::from_fn(|k| seed[k] - along * n[k]);
    let len = dot(raw, raw).sqrt();
    let u: V3 = raw.map(|x| x / len);
    let v: V3 = [
        n[1] * u[2] - n[2] * u[1],
        n[2] * u[0] - n[0] * u[2],
        n[0] * u[1] - n[1] * u[0],
    ];
    let [xx, yy, zz, xy, yz, zx] = *t;
    let apply = |a: V3| {
        [
            xx * a[0] + xy * a[1] + zx * a[2],
            xy * a[0] + yy * a[1] + yz * a[2],
            zx * a[0] + yz * a[1] + zz * a[2],
        ]
    };
    let (suu, svv, suv) = (dot(u, apply(u)), dot(v, apply(v)), dot(u, apply(v)));
    let centre = 0.5 * (suu + svv);
    let radius = (0.25 * (suu - svv).powi(2) + suv * suv).sqrt();
    let (a, b) = (centre + radius, centre - radius);
    let von_mises = (a * a - a * b + b * b).sqrt();
    [
        if strain {
            von_mises * 2.0 / 3.0f64.sqrt()
        } else {
            von_mises
        },
        a,
        b,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invariants_of_known_tensors() {
        // Pure shear: principals are +/- tau, von Mises sqrt(3) tau.
        let [vm, high, low] = spatial(&[0.0, 0.0, 0.0, 2.0, 0.0, 0.0], false);
        assert!(
            (vm - 2.0 * 3f64.sqrt()).abs() < 1e-12
                && (high - 2.0).abs() < 1e-12
                && (low + 2.0).abs() < 1e-12
        );
        // The normal stress is left out of a plate's in-plane values.
        let t = [10.0, 0.0, 7.0, 0.0, 0.0, 0.0];
        assert_eq!(in_plane(&t, [0.0, 0.0, 1.0], false), [10.0, 10.0, 0.0]);
        assert_eq!(
            spatial(&[5.0, 5.0, 5.0, 0.0, 0.0, 0.0], false),
            [0.0, 5.0, 5.0]
        );
    }
}
