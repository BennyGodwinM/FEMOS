//! Small vector arithmetic on [`V3`].

use sf_model::V3;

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
    a[0].hypot(a[1]).hypot(a[2])
}
pub fn dist(a: V3, b: V3) -> f64 {
    norm(sub(a, b))
}
pub fn mid(a: V3, b: V3) -> V3 {
    scale(add(a, b), 0.5)
}
pub fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(scale(a, 1.0 - t), scale(b, t))
}
/// Unit vector along `a`, or `None` when `a` is zero or not finite.
pub fn unit(a: V3) -> Option<V3> {
    let n = norm(a);
    (n > 0.0 && n.is_finite()).then(|| scale(a, 1.0 / n))
}
/// Average of the points; the origin for none.
pub fn mean(points: &[V3]) -> V3 {
    let sum = points.iter().fold([0.0; 3], |s, &p| add(s, p));
    scale(sum, 1.0 / points.len().max(1) as f64)
}
/// Area vector of a polygon (Newell), along the right-hand normal.
pub fn area_vector(p: &[V3]) -> V3 {
    let c = mean(p);
    let mut out = [0.0; 3];
    for (i, &a) in p.iter().enumerate() {
        let b = p.get(i + 1).or_else(|| p.first()).copied().unwrap_or(a);
        out = add(out, scale(cross(sub(a, c), sub(b, c)), 0.5));
    }
    out
}
/// Angle between two vectors in degrees, 0 when either is zero.
pub fn angle(a: V3, b: V3) -> f64 {
    norm(cross(a, b)).atan2(dot(a, b)).to_degrees()
}
/// `v` turned by `angle` degrees about the unit axis `k` (Rodrigues).
pub fn rotate(v: V3, k: V3, angle: f64) -> V3 {
    let (s, c) = angle.to_radians().sin_cos();
    add(
        add(scale(v, c), scale(cross(k, v), s)),
        scale(k, dot(k, v) * (1.0 - c)),
    )
}
