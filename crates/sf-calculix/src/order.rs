//! Node order, faces and the small vector maths shared by reader and writer.

use sf_model::{ElementKind, Id, V3};

/// `p` with `nastran[i] = abaqus[p[i]]`; `None` when both orders agree.
pub(crate) fn permutation(kind: ElementKind) -> Option<&'static [usize]> {
    match kind {
        ElementKind::Hexa20 => Some(&[
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 16, 17, 18, 19, 12, 13, 14, 15,
        ]),
        ElementKind::Penta15 => Some(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 9, 10, 11]),
        _ => None,
    }
}

pub(crate) fn to_nastran(kind: ElementKind, abaqus: &[Id]) -> Vec<Id> {
    match permutation(kind) {
        Some(p) if p.len() == abaqus.len() => p.iter().map(|&i| abaqus[i]).collect(),
        _ => abaqus.to_vec(),
    }
}

pub(crate) fn to_abaqus(kind: ElementKind, nastran: &[Id]) -> Vec<Id> {
    match permutation(kind) {
        Some(p) if p.len() == nastran.len() => {
            let mut out = nastran.to_vec();
            for (i, &j) in p.iter().enumerate() {
                out[j] = nastran[i];
            }
            out
        }
        _ => nastran.to_vec(),
    }
}

/// Abaqus solid faces P1, P2, ... as corner indices.
pub(crate) fn solid_faces(kind: ElementKind) -> &'static [&'static [usize]] {
    match kind {
        ElementKind::Hexa8 | ElementKind::Hexa20 => &[
            &[0, 1, 2, 3],
            &[4, 7, 6, 5],
            &[0, 4, 5, 1],
            &[1, 5, 6, 2],
            &[2, 6, 7, 3],
            &[3, 7, 4, 0],
        ],
        ElementKind::Tetra4 | ElementKind::Tetra10 => {
            &[&[0, 1, 2], &[0, 3, 1], &[1, 3, 2], &[2, 3, 0]]
        }
        ElementKind::Penta6 | ElementKind::Penta15 => &[
            &[0, 1, 2],
            &[3, 5, 4],
            &[0, 3, 4, 1],
            &[1, 4, 5, 2],
            &[2, 5, 3, 0],
        ],
        _ => &[],
    }
}

/// Nastran PLOAD4 style node pair naming face `face` (0-based) of a solid:
/// quad face: a corner and its diagonal; tetrahedron: a face corner and the
/// corner off the face; wedge triangle: a face corner and 0.
pub(crate) fn face_pair(kind: ElementKind, nodes: &[Id], face: usize) -> Option<(Id, Id)> {
    let f = *solid_faces(kind).get(face)?;
    let get = |i: usize| nodes.get(i).copied();
    let a = get(f[0])?;
    let b = match (kind, f.len()) {
        (_, 4) => get(f[2])?,
        (ElementKind::Tetra4 | ElementKind::Tetra10, _) => get((0..4).find(|i| !f.contains(i))?)?,
        _ => 0,
    };
    Some((a, b))
}

/// Inverse of [`face_pair`]: the 0-based face a node pair names.
pub(crate) fn face_from_pair(kind: ElementKind, nodes: &[Id], pair: (Id, Id)) -> Option<usize> {
    let faces = solid_faces(kind);
    let pos = |n: Id| nodes.iter().position(|&x| x == n);
    let a = pos(pair.0)?;
    let b = pos(pair.1);
    if matches!(kind, ElementKind::Tetra4 | ElementKind::Tetra10) {
        let b = b.filter(|&b| b < 4)?;
        return faces.iter().position(|f| f.contains(&a) && !f.contains(&b));
    }
    if let Some(b) = b {
        let diagonal =
            |f: &&[usize]| f.len() == 4 && (0..4).any(|i| f[i] == a && f[(i + 2) % 4] == b);
        if let Some(i) = faces.iter().position(diagonal) {
            return Some(i);
        }
    }
    faces
        .iter()
        .position(|f| f.len() == 3 && f.contains(&a) && b.is_none_or(|b| f.contains(&b)))
}

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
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
pub(crate) fn unit(a: V3) -> Option<V3> {
    let n = dot(a, a).sqrt();
    (n > 1e-12 && n.is_finite()).then(|| scale(a, 1.0 / n))
}

/// Unit normal `n` and unit G1-G2 direction `e1` in the plane of a shell.
pub(crate) fn shell_frame(corners: &[V3]) -> Option<(V3, V3)> {
    let n = match corners {
        [a, b, c] => cross(sub(*b, *a), sub(*c, *a)),
        [a, b, c, d] => cross(sub(*c, *a), sub(*d, *b)),
        _ => return None,
    };
    let n = unit(n)?;
    let e = sub(corners[1], corners[0]);
    let e1 = unit(sub(e, scale(n, dot(e, n))))?;
    Some((n, e1))
}
