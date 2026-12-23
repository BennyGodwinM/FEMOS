//! Small 3D vector helpers on `[f64; 3]`.

use crate::V3;

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn dist(a: V3, b: V3) -> f64 {
    norm(sub(a, b))
}
/// `None` for a zero or non-finite vector.
pub fn unit(a: V3) -> Option<V3> {
    let n = norm(a);
    (n.is_finite() && n > 1e-300).then(|| scale(a, 1.0 / n))
}
pub fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, scale(sub(b, a), t))
}
pub fn finite(a: V3) -> bool {
    a.iter().all(|v| v.is_finite())
}

/// Rotates `v` about the unit axis `k` by `angle` radians.
pub fn rotate(v: V3, k: V3, angle: f64) -> V3 {
    let (s, c) = angle.sin_cos();
    add(
        add(scale(v, c), scale(cross(k, v), s)),
        scale(k, dot(k, v) * (1.0 - c)),
    )
}

/// Any unit vector perpendicular to the unit vector `n`.
pub fn perpendicular(n: V3) -> V3 {
    let a = if n[0].abs() < 0.6 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    unit(cross(n, a)).unwrap_or([0.0, 0.0, 1.0])
}

/// The normal direction with its largest component positive, so that a region
/// in the XY plane faces +Z however its boundary was drawn.
pub fn canonical(n: V3) -> V3 {
    let mut big = 2;
    for i in [1, 0] {
        if n[i].abs() > n[big].abs() + 1e-9 {
            big = i;
        }
    }
    if n[big] < 0.0 {
        scale(n, -1.0)
    } else {
        n
    }
}
