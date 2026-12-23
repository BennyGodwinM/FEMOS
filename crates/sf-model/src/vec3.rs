//! Small vector arithmetic on [`V3`], shared by the logic modules.

use crate::types::V3;

pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn norm(a: V3) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}

/// Unit vector along `a`, or `None` when `a` is zero or not finite.
pub(crate) fn unit(a: V3) -> Option<V3> {
    let n = norm(a);
    (n > 0.0 && n.is_finite()).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

/// `axes[0] * c[0] + axes[1] * c[1] + axes[2] * c[2]`.
pub(crate) fn combine(axes: &[V3; 3], c: V3) -> V3 {
    add(
        add(scale(axes[0], c[0]), scale(axes[1], c[1])),
        scale(axes[2], c[2]),
    )
}

/// Components of `v` along the orthonormal `axes`.
pub(crate) fn project(axes: &[V3; 3], v: V3) -> V3 {
    [dot(axes[0], v), dot(axes[1], v), dot(axes[2], v)]
}
