//! Coordinate systems resolved to the basic system.
//!
//! Nastran conventions: angles are in degrees; a cylindrical point is
//! `(r, theta, z)`; a spherical point is `(r, theta, phi)` with `theta`
//! measured from the +z axis and `phi` about it. A system may be defined in
//! another system (`CoordSys::ref_cs`), to any depth.

use crate::types::{CoordKind, CoordSys, Id, Model, V3};
use crate::vec3::{add, combine, cross, norm, project, sub, unit};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Relative size below which defining points count as coincident or collinear,
/// and below which a point counts as lying on a system's z axis.
const RELATIVE_ZERO: f64 = 1e-10;

/// A coordinate system resolved to basic.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Frame {
    /// Origin in basic.
    pub origin: V3,
    /// Unit x, y, z axes in basic.
    pub axes: [V3; 3],
    /// How local coordinates are interpreted.
    pub kind: CoordKind,
}

/// Why a coordinate system could not be resolved. The id is the system that
/// was left out; the variant is the root cause somewhere along its chain of
/// reference systems.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoordError {
    /// The system, or one it is defined in, refers to a system that does not exist.
    Missing(Id),
    /// The chain of reference systems loops back on itself.
    Cycle(Id),
    /// The defining points of the system, or of one it is defined in, are
    /// coincident, collinear or not finite.
    Degenerate(Id),
}

impl fmt::Display for CoordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoordError::Missing(id) => write!(
                f,
                "coordinate system {id} depends on a system that does not exist"
            ),
            CoordError::Cycle(id) => write!(
                f,
                "coordinate system {id} depends on a circular chain of reference systems"
            ),
            CoordError::Degenerate(id) => write!(
                f,
                "coordinate system {id} depends on coincident or collinear defining points"
            ),
        }
    }
}

impl std::error::Error for CoordError {}

/// Every coordinate system of a model resolved to basic.
#[derive(Clone, Debug)]
pub struct Frames {
    map: BTreeMap<Id, Frame>,
}

const BASIC: Frame = Frame {
    origin: [0.0; 3],
    axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    kind: CoordKind::Rectangular,
};

#[derive(Clone, Copy)]
enum Cause {
    Missing,
    Cycle,
    Degenerate,
}

impl Frames {
    /// Resolves all systems of `model`. Unresolvable systems are left out and
    /// reported, one error per system, in id order. An entry with id 0 is
    /// ignored because 0 always means basic.
    pub fn new(model: &Model) -> (Frames, Vec<CoordError>) {
        let mut map = BTreeMap::new();
        map.insert(0, BASIC);
        let mut failed: BTreeMap<Id, Cause> = BTreeMap::new();

        for &start in model.coord_systems.keys() {
            // Walk down the reference chain without recursion, then resolve on the way back.
            let mut chain: Vec<(Id, &CoordSys)> = Vec::new();
            let mut on_chain = BTreeSet::new();
            let mut at = start;
            let mut cause = None;
            while !map.contains_key(&at) {
                if let Some(&c) = failed.get(&at) {
                    cause = Some(c);
                    break;
                }
                if !on_chain.insert(at) {
                    cause = Some(Cause::Cycle);
                    break;
                }
                let Some(sys) = model.coord_systems.get(&at) else {
                    cause = Some(Cause::Missing);
                    break;
                };
                chain.push((at, sys));
                at = sys.ref_cs;
            }
            let mut parent = at;
            while let Some((id, sys)) = chain.pop() {
                if cause.is_none() {
                    match map.get(&parent).and_then(|p| build(p, sys)) {
                        Some(frame) => {
                            map.insert(id, frame);
                        }
                        None => cause = Some(Cause::Degenerate),
                    }
                }
                if let Some(c) = cause {
                    failed.insert(id, c);
                }
                parent = id;
            }
        }

        let errors = failed
            .into_iter()
            .map(|(id, c)| match c {
                Cause::Missing => CoordError::Missing(id),
                Cause::Cycle => CoordError::Cycle(id),
                Cause::Degenerate => CoordError::Degenerate(id),
            })
            .collect();
        (Frames { map }, errors)
    }

    /// The resolved frame of system `cs`. 0 is basic and is always present.
    pub fn get(&self, cs: Id) -> Option<&Frame> {
        self.map.get(&cs)
    }

    /// `p` is in the system's own coordinates: (x,y,z), (r,theta,z) or (r,theta,phi), degrees.
    pub fn point_to_basic(&self, cs: Id, p: V3) -> Option<V3> {
        self.get(cs).map(|f| to_basic(f, p))
    }

    /// Coordinates of the basic point `p` in system `cs`. On the z axis the
    /// undefined angles are returned as 0.
    pub fn point_from_basic(&self, cs: Id, p: V3) -> Option<V3> {
        let f = self.get(cs)?;
        let l = project(&f.axes, sub(p, f.origin));
        Some(match f.kind {
            CoordKind::Rectangular => l,
            CoordKind::Cylindrical => [l[0].hypot(l[1]), l[1].atan2(l[0]).to_degrees(), l[2]],
            CoordKind::Spherical => {
                let rho = l[0].hypot(l[1]);
                [
                    norm(l),
                    rho.atan2(l[2]).to_degrees(),
                    l[1].atan2(l[0]).to_degrees(),
                ]
            }
        })
    }

    /// `v` holds components along the system's local directions at the basic point `at`
    /// (for cylindrical: radial, tangential, axial).
    pub fn vector_to_basic(&self, cs: Id, at: V3, v: V3) -> Option<V3> {
        self.get(cs).map(|f| combine(&f.directions_at(at), v))
    }

    /// Components of the basic vector `v` along the system's local directions
    /// at the basic point `at`.
    pub fn vector_from_basic(&self, cs: Id, at: V3, v: V3) -> Option<V3> {
        self.get(cs).map(|f| project(&f.directions_at(at), v))
    }
}

impl Frame {
    /// The three local unit directions, in basic, at the basic point `at`:
    /// (x, y, z), (radial, tangential, axial) or (radial, theta, phi).
    /// On the z axis the undefined angles are taken as 0.
    pub fn directions_at(&self, at: V3) -> [V3; 3] {
        let l = project(&self.axes, sub(at, self.origin));
        let rho = l[0].hypot(l[1]);
        let r = norm(l);
        let (sp, cp) = if rho > RELATIVE_ZERO * r {
            (l[1] / rho, l[0] / rho)
        } else {
            (0.0, 1.0)
        };
        match self.kind {
            CoordKind::Rectangular => self.axes,
            CoordKind::Cylindrical => [
                combine(&self.axes, [cp, sp, 0.0]),
                combine(&self.axes, [-sp, cp, 0.0]),
                self.axes[2],
            ],
            CoordKind::Spherical => {
                let (st, ct) = if r > 0.0 {
                    (rho / r, l[2] / r)
                } else {
                    (0.0, 1.0)
                };
                [
                    combine(&self.axes, [st * cp, st * sp, ct]),
                    combine(&self.axes, [ct * cp, ct * sp, -st]),
                    combine(&self.axes, [-sp, cp, 0.0]),
                ]
            }
        }
    }
}

fn to_basic(f: &Frame, p: V3) -> V3 {
    let local = match f.kind {
        CoordKind::Rectangular => p,
        CoordKind::Cylindrical => {
            let (s, c) = p[1].to_radians().sin_cos();
            [p[0] * c, p[0] * s, p[2]]
        }
        CoordKind::Spherical => {
            let (st, ct) = p[1].to_radians().sin_cos();
            let (sp, cp) = p[2].to_radians().sin_cos();
            [p[0] * st * cp, p[0] * st * sp, p[0] * ct]
        }
    };
    add(f.origin, combine(&f.axes, local))
}

fn build(parent: &Frame, sys: &CoordSys) -> Option<Frame> {
    let origin = to_basic(parent, sys.origin);
    let zp = to_basic(parent, sys.z_point);
    let xp = to_basic(parent, sys.xz_point);
    if !origin.iter().all(|v| v.is_finite()) {
        return None;
    }
    let dz = sub(zp, origin);
    let dx = sub(xp, origin);
    let size = norm(origin).max(norm(zp)).max(norm(xp));
    if norm(dz) <= RELATIVE_ZERO * size || norm(dx) <= RELATIVE_ZERO * size {
        return None;
    }
    let z = unit(dz)?;
    let n = cross(z, unit(dx)?);
    if norm(n) <= RELATIVE_ZERO {
        return None;
    }
    let y = unit(n)?;
    // Re-normalising keeps long reference chains orthonormal.
    let x = unit(cross(y, z))?;
    Some(Frame {
        origin,
        axes: [x, y, z],
        kind: sys.kind,
    })
}

impl Model {
    /// Basic-system position of every node whose coordinate system resolves.
    pub fn node_positions(&self) -> BTreeMap<Id, V3> {
        let (frames, _) = Frames::new(self);
        self.nodes
            .iter()
            .filter_map(|(&id, n)| frames.point_to_basic(n.cs, n.xyz).map(|p| (id, p)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{assert_close, sys};
    use crate::types::Node;

    fn frames(systems: Vec<CoordSys>) -> (Frames, Vec<CoordError>) {
        let mut m = Model::default();
        for s in systems {
            m.coord_systems.insert(s.id, s);
        }
        Frames::new(&m)
    }

    /// A tilted, shifted system of the given kind.
    fn tilted(kind: CoordKind) -> Frames {
        let (f, e) = frames(vec![sys(
            1,
            kind,
            0,
            [1.0, -2.0, 3.0],
            [2.0, -1.0, 5.0],
            [4.0, -2.0, 3.5],
        )]);
        assert!(e.is_empty());
        f
    }

    #[test]
    fn point_round_trips() {
        for (kind, p) in [
            (CoordKind::Rectangular, [1.5, -2.5, 0.25]),
            (CoordKind::Cylindrical, [2.5, 37.0, -1.25]),
            (CoordKind::Cylindrical, [0.75, -143.0, 4.0]),
            (CoordKind::Spherical, [3.0, 61.0, -112.0]),
            (CoordKind::Spherical, [0.5, 154.0, 12.0]),
        ] {
            let f = tilted(kind);
            let b = f.point_to_basic(1, p).unwrap();
            assert_close(f.point_from_basic(1, b).unwrap(), p, 1e-12);
            assert_close(
                f.point_to_basic(1, f.point_from_basic(1, b).unwrap())
                    .unwrap(),
                b,
                1e-12,
            );
        }
    }

    #[test]
    fn spherical_convention() {
        let (f, _) = frames(vec![sys(
            1,
            CoordKind::Spherical,
            0,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
        )]);
        assert_close(
            f.point_to_basic(1, [2.0, 0.0, 77.0]).unwrap(),
            [0.0, 0.0, 2.0],
            1e-12,
        );
        assert_close(
            f.point_to_basic(1, [2.0, 90.0, 90.0]).unwrap(),
            [0.0, 2.0, 0.0],
            1e-12,
        );
        assert_close(
            f.point_from_basic(1, [0.0, 0.0, -3.0]).unwrap(),
            [3.0, 180.0, 0.0],
            1e-12,
        );
    }

    #[test]
    fn chained_systems() {
        // 1: cylindrical at (10,0,0). 2: rectangular whose points are given in 1.
        // 3: defined in 2.
        let (f, e) = frames(vec![
            sys(
                1,
                CoordKind::Cylindrical,
                0,
                [10.0, 0.0, 0.0],
                [10.0, 0.0, 1.0],
                [11.0, 0.0, 0.0],
            ),
            sys(
                3,
                CoordKind::Rectangular,
                2,
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
                [2.0, 0.0, 0.0],
            ),
            sys(
                2,
                CoordKind::Rectangular,
                1,
                [5.0, 90.0, 0.0],
                [5.0, 90.0, 1.0],
                [6.0, 90.0, 0.0],
            ),
        ]);
        assert!(e.is_empty(), "{e:?}");
        // System 2 sits at (10,5,0) with x along +y.
        assert_close(f.get(2).unwrap().origin, [10.0, 5.0, 0.0], 1e-12);
        assert_close(f.get(2).unwrap().axes[0], [0.0, 1.0, 0.0], 1e-12);
        assert_close(f.get(3).unwrap().origin, [10.0, 6.0, 0.0], 1e-12);
        assert_close(
            f.point_to_basic(3, [0.0, 1.0, 2.0]).unwrap(),
            [9.0, 6.0, 2.0],
            1e-12,
        );
    }

    #[test]
    fn cycles_missing_and_degenerate_are_reported() {
        let p = ([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let s = |id, r| sys(id, CoordKind::Rectangular, r, p.0, p.1, p.2);
        let (f, e) = frames(vec![
            s(1, 2),
            s(2, 3),
            s(3, 1),
            s(4, 1),
            s(5, 99),
            s(6, 5),
            sys(7, CoordKind::Rectangular, 0, p.0, p.1, [0.0, 0.0, 2.0]),
            s(8, 7),
            s(9, 9),
            s(10, 0),
        ]);
        use CoordError::*;
        assert_eq!(
            e,
            vec![
                Cycle(1),
                Cycle(2),
                Cycle(3),
                Cycle(4),
                Missing(5),
                Missing(6),
                Degenerate(7),
                Degenerate(8),
                Cycle(9)
            ]
        );
        assert!(f.get(10).is_some() && f.get(0).is_some());
        assert!(f.get(1).is_none() && f.point_to_basic(8, [0.0; 3]).is_none());
    }

    #[test]
    fn vectors_at_a_cylindrical_point() {
        let (f, _) = frames(vec![sys(
            1,
            CoordKind::Cylindrical,
            0,
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
            [2.0, 1.0, 0.0],
        )]);
        // At theta = 90 degrees the radial direction is +y and the tangential -x.
        let at = [1.0, 3.0, 5.0];
        assert_close(
            f.vector_to_basic(1, at, [1.0, 0.0, 0.0]).unwrap(),
            [0.0, 1.0, 0.0],
            1e-12,
        );
        assert_close(
            f.vector_to_basic(1, at, [0.0, 1.0, 0.0]).unwrap(),
            [-1.0, 0.0, 0.0],
            1e-12,
        );
        assert_close(
            f.vector_to_basic(1, at, [0.0, 0.0, 1.0]).unwrap(),
            [0.0, 0.0, 1.0],
            1e-12,
        );
        assert_close(
            f.vector_from_basic(1, at, [-1.0, 2.0, 3.0]).unwrap(),
            [2.0, 1.0, 3.0],
            1e-12,
        );
    }

    #[test]
    fn vectors_at_a_spherical_point() {
        let f = tilted(CoordKind::Spherical);
        let at = [4.0, 1.0, -2.0];
        let v = [0.3, -1.7, 2.2];
        let b = f.vector_to_basic(1, at, v).unwrap();
        assert_close(f.vector_from_basic(1, at, b).unwrap(), v, 1e-12);
        // Each local direction is the derivative of position with respect to that coordinate.
        let l = f.point_from_basic(1, at).unwrap();
        for k in 0..3 {
            let mut lp = l;
            lp[k] += 1e-6;
            let d = unit(sub(f.point_to_basic(1, lp).unwrap(), at)).unwrap();
            let mut e = [0.0; 3];
            e[k] = 1.0;
            assert_close(f.vector_to_basic(1, at, e).unwrap(), d, 1e-6);
        }
    }

    #[test]
    fn node_positions_skip_unresolved() {
        let mut m = Model::default();
        m.coord_systems.insert(
            1,
            sys(
                1,
                CoordKind::Cylindrical,
                0,
                [0.0; 3],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
            ),
        );
        m.nodes.insert(
            1,
            Node {
                id: 1,
                cs: 1,
                xyz: [2.0, 90.0, 1.0],
                ..Node::default()
            },
        );
        m.nodes.insert(
            2,
            Node {
                id: 2,
                cs: 42,
                ..Node::default()
            },
        );
        let p = m.node_positions();
        assert_eq!(p.len(), 1);
        assert_close(p[&1], [0.0, 2.0, 1.0], 1e-12);
    }
}
