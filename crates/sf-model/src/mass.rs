//! Mass, centre of gravity and inertia of a model.

use crate::coords::Frames;
use crate::topology::{line_ends, measure_and_centroid, shell_normal, Shape};
use crate::types::{BarSection, Element, ElementExtra, ElementKind, Id, Model, PropertyData, V3};
use crate::vec3::{add, dot, norm, scale, sub};
use std::collections::BTreeMap;

/// Result of [`mass_summary`].
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MassSummary {
    /// Total mass.
    pub mass: f64,
    /// Centre of gravity in basic; the origin when the mass is zero.
    pub cg: V3,
    /// Inertia tensor about `cg` in basic axes. Off-diagonal terms are the
    /// negated products of inertia, e.g. `[0][1] = -sum(m x y)`.
    pub inertia_cg: [[f64; 3]; 3],
    /// Mass of the elements using each property. Concentrated masses have no property.
    pub by_property: BTreeMap<Id, f64>,
    /// Elements that should carry mass but could not be evaluated (missing
    /// node, property, material or coordinate system).
    pub skipped: Vec<Id>,
}

struct Lump {
    mass: f64,
    at: V3,
    own: [[f64; 3]; 3],
}

/// Sums the mass of every element, structural and non-structural.
///
/// Each element is lumped at its centroid (length, area or volume weighted,
/// including bar and shell offsets) for the centre of gravity and inertia, so
/// an element's own rotary inertia about its centroid is not counted and the
/// inertia of a coarse mesh is slightly low. Concentrated mass elements add
/// their own inertia. Springs, bushes and constraint elements have no mass.
pub fn mass_summary(model: &Model) -> MassSummary {
    let (frames, _) = Frames::new(model);
    let positions = model.node_positions();
    let mut out = MassSummary::default();
    let mut lumps = Vec::with_capacity(model.elements.len());
    for (&id, e) in &model.elements {
        if e.kind.shape() == Shape::Constraint
            || matches!(e.kind, ElementKind::Spring | ElementKind::Bush)
        {
            continue;
        }
        match lump(model, &frames, &positions, e) {
            Some(l) => {
                if e.kind.shape() != Shape::Point {
                    *out.by_property.entry(e.pid).or_insert(0.0) += l.mass;
                }
                lumps.push(l);
            }
            None => out.skipped.push(id),
        }
    }

    out.mass = lumps.iter().map(|l| l.mass).sum();
    if out.mass != 0.0 {
        let first = lumps
            .iter()
            .fold([0.0; 3], |s, l| add(s, scale(l.at, l.mass)));
        out.cg = scale(first, 1.0 / out.mass);
    }
    for l in &lumps {
        let d = sub(l.at, out.cg);
        let dd = dot(d, d);
        for (i, row) in out.inertia_cg.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                let delta = if i == j { dd } else { 0.0 };
                *value += l.mass * (delta - d[i] * d[j]) + l.own[i][j];
            }
        }
    }
    out
}

fn density(model: &Model, mid: Id) -> Option<f64> {
    model.materials.get(&mid).map(|m| m.data.density())
}

fn lump(model: &Model, frames: &Frames, positions: &BTreeMap<Id, V3>, e: &Element) -> Option<Lump> {
    let none = [[0.0; 3]; 3];
    match e.kind.shape() {
        Shape::Point => concentrated(frames, positions, e),
        Shape::Line => {
            let [a, b] = line_ends(model, frames, e, positions)?;
            let length = norm(sub(b, a));
            let per_length = match &model.properties.get(&e.pid)?.data {
                PropertyData::Rod { mid, area, nsm, .. } => density(model, *mid)? * area + nsm,
                PropertyData::Bar { mid, section, .. } => {
                    let rho = density(model, *mid)?;
                    rho * section.area + section.nsm
                }
                PropertyData::Beam { mid, a, b, .. } => {
                    let rho = density(model, *mid)?;
                    let end = |s: &BarSection| rho * s.area + s.nsm;
                    0.5 * (end(a) + end(b.as_ref().unwrap_or(a)))
                }
                _ => return None,
            };
            Some(Lump {
                mass: per_length * length,
                at: scale(add(a, b), 0.5),
                own: none,
            })
        }
        Shape::Surface => {
            let (area, mut at) = measure_and_centroid(e, positions)?;
            let (z_offset, corners) = match &e.extra {
                ElementExtra::Shell {
                    z_offset,
                    corner_thickness,
                    ..
                } => (*z_offset, *corner_thickness),
                _ => (0.0, None),
            };
            if z_offset != 0.0 {
                at = add(at, scale(shell_normal(e, positions)?, z_offset));
            }
            let per_area = match &model.properties.get(&e.pid)?.data {
                PropertyData::Shell {
                    mid,
                    mid_bend,
                    thickness,
                    nsm,
                    ..
                } => {
                    let n = e.kind.corner_count();
                    let t =
                        corners.map_or(*thickness, |c| c.iter().take(n).sum::<f64>() / n as f64);
                    let material = if *mid != 0 { *mid } else { (*mid_bend)? };
                    density(model, material)? * t + nsm
                }
                PropertyData::Shear {
                    mid,
                    thickness,
                    nsm,
                } => density(model, *mid)? * thickness + nsm,
                PropertyData::Laminate {
                    plies, nsm, layup, ..
                } => {
                    let mut sum = 0.0;
                    for ply in plies {
                        sum += density(model, ply.mid)? * ply.thickness;
                    }
                    // A symmetric layup lists only one half of the plies.
                    let halves = if layup.trim().eq_ignore_ascii_case("SYM") {
                        2.0
                    } else {
                        1.0
                    };
                    halves * sum + nsm
                }
                _ => return None,
            };
            Some(Lump {
                mass: per_area * area,
                at,
                own: none,
            })
        }
        Shape::Solid => {
            let (volume, at) = measure_and_centroid(e, positions)?;
            let PropertyData::Solid { mid, .. } = model.properties.get(&e.pid)?.data else {
                return None;
            };
            Some(Lump {
                mass: density(model, mid)? * volume.abs(),
                at,
                own: none,
            })
        }
        Shape::Constraint => None,
    }
}

fn concentrated(frames: &Frames, positions: &BTreeMap<Id, V3>, e: &Element) -> Option<Lump> {
    let ElementExtra::Mass {
        cs,
        mass,
        offset,
        inertia,
    } = &e.extra
    else {
        return None;
    };
    let node = *positions.get(e.nodes.first()?)?;
    let axes = frames.get(*cs)?.directions_at(node);
    let at = add(node, frames.vector_to_basic(*cs, node, *offset)?);
    let [i11, i21, i22, i31, i32, i33] = *inertia;
    // CONM2 gives the products of inertia as positive integrals.
    let local = [[i11, -i21, -i31], [-i21, i22, -i32], [-i31, -i32, i33]];
    let mut own = [[0.0; 3]; 3];
    for (i, row) in own.iter_mut().enumerate() {
        for (j, value) in row.iter_mut().enumerate() {
            for (a, local_row) in local.iter().enumerate() {
                for (b, l) in local_row.iter().enumerate() {
                    *value += axes[a][i] * l * axes[b][j];
                }
            }
        }
    }
    Some(Lump {
        mass: *mass,
        at,
        own,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{assert_close, block, element, isotropic, plate, property, sys};
    use crate::types::{CoordKind, Node, Ply};

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-10 * b.abs().max(1.0), "{a} != {b}");
    }

    /// Inertia of an n1 x n2 x n3 grid of equal point masses at cell centres:
    /// each direction contributes m L^2 (1 - 1/n^2) / 12.
    fn check_box(s: &MassSummary, m: f64, size: V3, n: [u32; 3]) {
        let second: Vec<f64> = (0..3)
            .map(|k| m * size[k] * size[k] * (1.0 - 1.0 / f64::from(n[k] * n[k])) / 12.0)
            .collect();
        close(s.mass, m);
        assert_close(s.cg, scale(size, 0.5), 1e-10);
        for (i, row) in s.inertia_cg.iter().enumerate() {
            for (j, &got) in row.iter().enumerate() {
                let want = if i == j {
                    second[(i + 1) % 3] + second[(i + 2) % 3]
                } else {
                    0.0
                };
                close(got, want);
            }
        }
    }

    #[test]
    fn solid_block() {
        let size = [2.0, 3.0, 4.0];
        let mut model = block([4, 3, 2], size);
        model.materials.insert(1, isotropic(1, 7.0));
        let s = mass_summary(&model);
        check_box(&s, 7.0 * 24.0, size, [4, 3, 2]);
        close(s.by_property[&1], 168.0);
        assert!(s.skipped.is_empty());
    }

    #[test]
    fn plate_with_nsm() {
        let mut model = plate([5, 4], [10.0, 2.0]);
        model.materials.insert(1, isotropic(1, 3.0));
        // t = 0.1 from the helper; nsm 0.2 per area: (3 * 0.1 + 0.2) * 20 = 10.
        if let PropertyData::Shell { nsm, .. } = &mut model.properties.get_mut(&1).unwrap().data {
            *nsm = 0.2;
        }
        let s = mass_summary(&model);
        check_box(&s, 10.0, [10.0, 2.0, 0.0], [5, 4, 1]);
    }

    #[test]
    fn lines_laminates_points_and_skips() {
        let mut m = Model::default();
        for (id, xyz) in [
            (1, [0.0; 3]),
            (2, [4.0, 0.0, 0.0]),
            (3, [4.0, 1.0, 0.0]),
            (4, [0.0, 1.0, 0.0]),
        ] {
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz,
                    ..Node::default()
                },
            );
        }
        m.materials.insert(1, isotropic(1, 2.0));
        let section = |area, nsm| BarSection {
            area,
            nsm,
            ..BarSection::default()
        };
        m.properties.insert(
            1,
            property(
                1,
                PropertyData::Beam {
                    mid: 1,
                    a: section(1.0, 0.5),
                    b: Some(section(3.0, 0.5)),
                    k1: None,
                    k2: None,
                    shape: None,
                },
            ),
        );
        let plies = vec![Ply {
            mid: 1,
            thickness: 0.25,
            angle: 0.0,
            output: true,
        }];
        m.properties.insert(
            2,
            property(
                2,
                PropertyData::Laminate {
                    plies,
                    z0: None,
                    nsm: 1.0,
                    allowable_shear: 0.0,
                    failure_theory: String::new(),
                    tref: 0.0,
                    ge: 0.0,
                    layup: "SYM".into(),
                },
            ),
        );
        let with_pid = |mut e: Element, pid| {
            e.pid = pid;
            e
        };
        m.elements
            .insert(1, with_pid(element(1, ElementKind::Beam, &[1, 2]), 1));
        m.elements.insert(
            2,
            with_pid(element(2, ElementKind::Quad4, &[1, 2, 3, 4]), 2),
        );
        m.elements
            .insert(3, with_pid(element(3, ElementKind::Rod, &[1, 2]), 9));
        m.elements
            .insert(4, element(4, ElementKind::Rigid, &[1, 2]));
        let s = mass_summary(&m);
        close(s.by_property[&1], (2.0 * 2.0 + 0.5) * 4.0);
        close(s.by_property[&2], (2.0 * 0.5 + 1.0) * 4.0);
        assert_eq!(s.skipped, vec![3]);

        // A concentrated mass in a system rotated 90 degrees about z.
        let mut m = Model::default();
        m.coord_systems.insert(
            5,
            sys(
                5,
                CoordKind::Rectangular,
                0,
                [0.0; 3],
                [0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0],
            ),
        );
        m.nodes.insert(
            1,
            Node {
                id: 1,
                xyz: [1.0, 1.0, 1.0],
                ..Node::default()
            },
        );
        let mut mass = element(1, ElementKind::Mass, &[1]);
        mass.extra = ElementExtra::Mass {
            cs: 5,
            mass: 2.0,
            offset: [3.0, 0.0, 0.0],
            inertia: [1.0, 0.5, 2.0, 0.0, 0.0, 3.0],
        };
        m.elements.insert(1, mass);
        let s = mass_summary(&m);
        close(s.mass, 2.0);
        assert_close(s.cg, [1.0, 4.0, 1.0], 1e-12);
        assert_close(s.inertia_cg[0], [2.0, 0.5, 0.0], 1e-12);
        assert_close(s.inertia_cg[1], [0.5, 1.0, 0.0], 1e-12);
        assert_close(s.inertia_cg[2], [0.0, 0.0, 3.0], 1e-12);
        assert!(s.by_property.is_empty());
    }
}
