//! Swept hex meshing and mid-surface extraction of prismatic solids: two flat
//! faces, one a straight translation of the other, joined by the side faces.

use sf_mesh::sweep::{self, Path, Source, SweepOptions};
use sf_model::sf_geom::transform::{Picked, Transform};
use sf_model::sf_geom::SurfaceKind;
use sf_model::{Id, Model, V3};

/// The pair of faces a solid can be swept between.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Prism {
    pub base: Id,
    pub top: Id,
    /// From the base to the top.
    pub vector: V3,
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn length(a: V3) -> f64 {
    a.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// The end points of a surface's boundary curves.
fn corners(m: &Model, surface: Id) -> Result<Vec<V3>, String> {
    let g = &m.geometry;
    let s = g.surface(surface).map_err(|e| e.to_string())?;
    let mut ids: Vec<Id> = Vec::new();
    for u in s.loops.iter().flatten() {
        let c = g.curve(u.curve).map_err(|e| e.to_string())?;
        ids.extend([c.start, c.end]);
    }
    ids.sort_unstable();
    ids.dedup();
    ids.iter()
        .map(|i| {
            g.points
                .get(i)
                .map(|p| p.xyz)
                .ok_or_else(|| format!("point {i} is missing"))
        })
        .collect()
}

/// The thinnest prismatic pair of flat faces of a solid, if it has one.
pub fn prism(m: &Model, solid: Id, tolerance: f64) -> Result<Prism, String> {
    let s = m.geometry.solid(solid).map_err(|e| e.to_string())?;
    let mut faces = Vec::new();
    for &id in &s.surfaces {
        let surface = m.geometry.surface(id).map_err(|e| e.to_string())?;
        faces.push((
            id,
            matches!(surface.kind, SurfaceKind::Plane { .. }),
            corners(m, id)?,
        ));
    }
    let all: Vec<V3> = faces.iter().flat_map(|f| f.2.iter().copied()).collect();
    let size = all
        .iter()
        .map(|p| length(sub(*p, all[0])))
        .fold(0.0, f64::max);
    let tol = tolerance.max(size * 1e-9);
    let within = |list: &[V3], p: V3| list.iter().any(|q| length(sub(p, *q)) <= tol);
    let mut best: Option<Prism> = None;
    for (i, a) in faces.iter().enumerate() {
        for b in faces.iter().skip(i + 1) {
            if !a.1 || !b.1 || a.2.len() != b.2.len() || a.2.is_empty() {
                continue;
            }
            // Every vertex must lie on one of the two faces.
            if !all.iter().all(|&p| within(&a.2, p) || within(&b.2, p)) {
                continue;
            }
            for &to in &b.2 {
                let v = sub(to, a.2[0]);
                let translated = a.2.iter().all(|&p| within(&b.2, add(p, v)));
                if translated
                    && length(v) > tol
                    && best.is_none_or(|x| length(v) < length(x.vector))
                {
                    best = Some(Prism {
                        base: a.0,
                        top: b.0,
                        vector: v,
                    });
                }
            }
        }
    }
    best.ok_or_else(|| {
        format!(
            "Solid {solid} is not a straight prism (two flat faces, one a translation of the other)"
        )
    })
}

/// Hexahedra (wedges where the face mesh has triangles) swept from the base
/// face. Returns the new solid elements. The model is unchanged on error.
pub fn hex_mesh(
    m: &mut Model,
    solid: Id,
    size: f64,
    layers: u32,
    property: Id,
    tolerance: f64,
) -> Result<Vec<Id>, String> {
    if !(size.is_finite() && size > 0.0) {
        return Err("The element size must be above zero".into());
    }
    let p = prism(m, solid, tolerance)?;
    let mut work = m.clone();
    let options = sf_automesh::Options {
        size,
        quads: true,
        pid: 0,
        ..sf_automesh::Options::default()
    };
    let face =
        sf_automesh::mesh_surfaces(&mut work, &[p.base], &options).map_err(|e| e.to_string())?;
    let sweep_options = SweepOptions {
        divisions: layers.max(1),
        pid: property,
        delete_source: true,
        ..SweepOptions::default()
    };
    let made = sweep::sweep(
        &mut work,
        &Source::Elements(face.elements),
        &Path::Vector {
            cs: 0,
            vector: p.vector,
        },
        &sweep_options,
    )
    .map_err(|e| e.to_string())?;
    // The base face's shells are gone, so the face is no longer meshed.
    work.geometry.mesh.surfaces.remove(&p.base);
    let elements = made.created_elements.clone();
    *m = work;
    Ok(elements)
}

/// A surface half way between the two faces of a constant-thickness solid.
/// Returns its id and the thickness. The solid is kept.
pub fn mid_surface(m: &mut Model, solid: Id, tolerance: f64) -> Result<(Id, f64), String> {
    let p = prism(m, solid, tolerance)?;
    let normal = match m.geometry.surface(p.base).map_err(|e| e.to_string())?.kind {
        SurfaceKind::Plane { u, v, .. } => [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ],
        _ => return Err("The faces are not flat".into()),
    };
    let thickness = (0..3).map(|k| normal[k] * p.vector[k]).sum::<f64>().abs() / length(normal);
    let mut geometry = m.geometry.clone();
    let picked = Picked {
        surfaces: vec![p.base],
        ..Picked::default()
    };
    let made = geometry
        .copy(&picked, &Transform::Move(p.vector.map(|x| x * 0.5)))
        .map_err(|e| e.to_string())?;
    let id = made
        .surfaces
        .first()
        .copied()
        .ok_or("No surface was made")?;
    m.geometry = geometry;
    Ok((id, thickness))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed() -> Model {
        let mut m = Model::default();
        let settings = crate::geometry::settings::GeometrySettings::default();
        let op = crate::geometry::Op::SolidBox {
            corner: [0.0; 3],
            size: [20.0, 10.0, 2.0],
        };
        crate::geometry::apply(&mut m, &op, &settings).unwrap();
        m
    }

    #[test]
    fn a_plate_solid_sweeps_into_hexahedra() {
        let mut m = boxed();
        let made = hex_mesh(&mut m, 1, 5.0, 2, 0, 1e-6).unwrap();
        // The thinnest pair is the 20 x 10 faces: 4 x 2 quads, 2 layers.
        assert_eq!(made.len(), 16);
        assert_eq!(m.elements.len(), 16);
        let volume = sf_mesh::measure::extent(&m, None).unwrap().volume;
        assert!((volume - 400.0).abs() < 1e-6, "{volume}");
    }

    #[test]
    fn a_plate_solid_has_a_mid_surface() {
        let mut m = boxed();
        let (surface, t) = mid_surface(&mut m, 1, 1e-6).unwrap();
        assert!((t - 2.0).abs() < 1e-9);
        for p in corners(&m, surface).unwrap() {
            assert!((p[2] - 1.0).abs() < 1e-9);
        }
    }
}
