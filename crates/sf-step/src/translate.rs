//! From the entity graph to geometry: units, curves, surfaces, faces, shells,
//! solids, names and assembly placements.

use crate::parse::{Entity, Exchange, StepError, Value};
use crate::{Import, ImportReport, Options, UnitChoice};
use sf_geom::curve::CurveKind;
use sf_geom::nurbs::Nurbs;
use sf_geom::surface::{CurveUse, NurbsPatch, SurfaceKind};
use sf_geom::vec::*;
use sf_geom::{Geometry, Id, V3};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::{FRAC_PI_2, TAU};

type Result<T> = std::result::Result<T, String>;

/// A rigid placement: columns are the images of x, y, z.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Frame {
    o: V3,
    x: V3,
    y: V3,
    z: V3,
}

impl Frame {
    const WORLD: Frame = Frame {
        o: [0.0; 3],
        x: [1.0, 0.0, 0.0],
        y: [0.0, 1.0, 0.0],
        z: [0.0, 0.0, 1.0],
    };
    fn turn(&self, v: V3) -> V3 {
        add(
            add(scale(self.x, v[0]), scale(self.y, v[1])),
            scale(self.z, v[2]),
        )
    }
    fn point(&self, p: V3) -> V3 {
        add(self.o, self.turn(p))
    }
    fn after(&self, first: &Frame) -> Frame {
        Frame {
            o: self.point(first.o),
            x: self.turn(first.x),
            y: self.turn(first.y),
            z: self.turn(first.z),
        }
    }
    fn inverse(&self) -> Frame {
        let back = |v: V3| [dot(v, self.x), dot(v, self.y), dot(v, self.z)];
        Frame {
            o: back(scale(self.o, -1.0)),
            x: back([1.0, 0.0, 0.0]),
            y: back([0.0, 1.0, 0.0]),
            z: back([0.0, 0.0, 1.0]),
        }
    }
}

/// The graph with a record of what was used.
struct Graph<'a> {
    x: &'a Exchange,
    used: RefCell<BTreeSet<u64>>,
}

impl<'a> Graph<'a> {
    fn get(&self, id: u64) -> Result<&'a Entity> {
        let e = self
            .x
            .entities
            .get(&id)
            .ok_or_else(|| format!("#{id} is referred to but not defined"))?;
        self.used.borrow_mut().insert(id);
        Ok(e)
    }

    fn bad(&self, id: u64, what: &str) -> String {
        let line = self.x.entities.get(&id).map_or(0, |e| e.line);
        format!("#{id} (line {line}): {what}")
    }

    /// The type name and arguments of a simple entity.
    fn simple(&self, id: u64) -> Result<(&'a str, &'a [Value])> {
        let e = self.get(id)?;
        match e.parts.first() {
            Some((n, a)) if e.parts.len() == 1 => Ok((n, a)),
            _ => Ok(("", &[])),
        }
    }

    fn args(&self, id: u64, name: &str) -> Result<&'a [Value]> {
        let e = self.get(id)?;
        e.part(name)
            .ok_or_else(|| self.bad(id, &format!("a {name} was expected, not {}", e.type_name())))
    }

    fn arg(&self, id: u64, a: &'a [Value], i: usize) -> Result<&'a Value> {
        a.get(i).ok_or_else(|| self.bad(id, "too few values"))
    }
    fn reference(&self, id: u64, a: &'a [Value], i: usize) -> Result<u64> {
        self.arg(id, a, i)?
            .reference()
            .ok_or_else(|| self.bad(id, "a reference was expected"))
    }
    fn real(&self, id: u64, a: &'a [Value], i: usize) -> Result<f64> {
        self.arg(id, a, i)?
            .real()
            .ok_or_else(|| self.bad(id, "a number was expected"))
    }
    fn list(&self, id: u64, a: &'a [Value], i: usize) -> Result<&'a [Value]> {
        self.arg(id, a, i)?
            .list()
            .ok_or_else(|| self.bad(id, "a list was expected"))
    }
    fn flag(&self, id: u64, a: &'a [Value], i: usize) -> Result<bool> {
        match self.arg(id, a, i)?.name() {
            Some("T") => Ok(true),
            Some("F") => Ok(false),
            _ => Err(self.bad(id, ".T. or .F. was expected")),
        }
    }
    fn refs(&self, id: u64, a: &'a [Value], i: usize) -> Result<Vec<u64>> {
        self.list(id, a, i)?
            .iter()
            .map(|v| {
                v.reference()
                    .ok_or_else(|| self.bad(id, "a list of references was expected"))
            })
            .collect()
    }

    fn triple(&self, id: u64, a: &'a [Value], i: usize) -> Result<V3> {
        let l = self.list(id, a, i)?;
        let mut p = [0.0; 3];
        if !(2..=3).contains(&l.len()) {
            return Err(self.bad(id, "two or three coordinates were expected"));
        }
        for (k, v) in l.iter().enumerate() {
            p[k] = v
                .real()
                .ok_or_else(|| self.bad(id, "a coordinate is not a number"))?;
        }
        Ok(p)
    }
}

/// The units of one representation context.
#[derive(Clone, Debug)]
struct Units {
    length_name: String,
    millimetres: Option<f64>,
    /// Radians per angle unit.
    angle: f64,
    accuracy: Option<f64>,
}

fn prefix(name: &str) -> Option<f64> {
    Some(match name {
        "" => 1.0,
        "MILLI" => 1e-3,
        "CENTI" => 1e-2,
        "DECI" => 1e-1,
        "MICRO" => 1e-6,
        "NANO" => 1e-9,
        "KILO" => 1e3,
        _ => return None,
    })
}

/// The name and size in metres (or radians) of a unit entity.
fn unit_of(g: &Graph<'_>, id: u64, depth: u32) -> Option<(String, f64)> {
    let e = g.get(id).ok()?;
    if let Some(si) = e.part("SI_UNIT") {
        let p = si.first().and_then(Value::name).unwrap_or("");
        let base = si.get(1).and_then(Value::name)?;
        let factor = prefix(p)?;
        let name = format!("{}{}", p.to_ascii_lowercase(), base.to_ascii_lowercase());
        return Some((name, factor));
    }
    let c = e.part("CONVERSION_BASED_UNIT")?;
    let name = c.first().and_then(Value::text)?.to_ascii_lowercase();
    let measure = c.get(1).and_then(Value::reference)?;
    let m = g.get(measure).ok()?;
    let args = m.parts.iter().find(|p| p.0.contains("MEASURE_WITH_UNIT"))?;
    let value = args.1.first().and_then(Value::real)?;
    let base = args.1.get(1).and_then(Value::reference)?;
    if depth > 4 {
        return None;
    }
    let (_, size) = unit_of(g, base, depth + 1)?;
    Some((name, value * size))
}

fn units(g: &Graph<'_>) -> Units {
    let mut out = Units {
        length_name: String::new(),
        millimetres: None,
        angle: 1.0,
        accuracy: None,
    };
    for (&id, e) in &g.x.entities {
        let Some(assigned) = e.part("GLOBAL_UNIT_ASSIGNED_CONTEXT") else {
            continue;
        };
        g.used.borrow_mut().insert(id);
        for v in assigned.first().and_then(Value::list).unwrap_or(&[]) {
            let Some(u) = v.reference() else { continue };
            let Ok(entity) = g.get(u) else { continue };
            if entity.part("LENGTH_UNIT").is_some() {
                if let Some((name, metres)) = unit_of(g, u, 0) {
                    out.length_name = match name.as_str() {
                        "millimetre" | "metre" | "centimetre" | "inch" | "foot" => name,
                        _ => name,
                    };
                    out.millimetres = Some(metres * 1000.0);
                }
            } else if entity.part("PLANE_ANGLE_UNIT").is_some() {
                if let Some((_, radians)) = unit_of(g, u, 0) {
                    out.angle = radians;
                }
            }
        }
        for v in e
            .part("GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT")
            .and_then(|a| a.first()?.list())
            .unwrap_or(&[])
        {
            let accuracy = v
                .reference()
                .and_then(|r| g.get(r).ok())
                .and_then(|m| m.parts.first()?.1.first()?.real());
            out.accuracy = accuracy.or(out.accuracy);
        }
        break;
    }
    out
}

struct Builder<'a> {
    g: Graph<'a>,
    geo: Geometry,
    place: Frame,
    scale: f64,
    angle: f64,
    tolerance: f64,
    /// Vertex and edge entities to geometry, within one placement.
    vertices: HashMap<u64, Id>,
    edges: HashMap<u64, (Id, bool)>,
    faces: HashMap<u64, Id>,
    /// Points by grid cell, for merging.
    cells: HashMap<[i64; 3], Vec<Id>>,
    /// Curves by their end points, for merging.
    between: HashMap<(Id, Id), Vec<Id>>,
    merged: usize,
}

impl Builder<'_> {
    fn point(&self, id: u64) -> Result<V3> {
        let a = self.g.args(id, "CARTESIAN_POINT")?;
        let p = self.g.triple(id, a, 1)?;
        Ok(self.place.point(scale(p, self.scale)))
    }

    fn local_point(&self, id: u64) -> Result<V3> {
        let a = self.g.args(id, "CARTESIAN_POINT")?;
        Ok(scale(self.g.triple(id, a, 1)?, self.scale))
    }

    fn direction(&self, id: u64) -> Result<V3> {
        let a = self.g.args(id, "DIRECTION")?;
        unit(self.g.triple(id, a, 1)?).ok_or_else(|| self.g.bad(id, "a direction of no length"))
    }

    /// An AXIS2_PLACEMENT_3D in the coordinates of its representation.
    fn axis(&self, id: u64) -> Result<Frame> {
        let a = self.g.args(id, "AXIS2_PLACEMENT_3D")?;
        let o = self.local_point(self.g.reference(id, a, 1)?)?;
        let z = match a.get(2).and_then(Value::reference) {
            Some(d) => self.direction(d)?,
            None => [0.0, 0.0, 1.0],
        };
        let hint = match a.get(3).and_then(Value::reference) {
            Some(d) => self.direction(d)?,
            None => [1.0, 0.0, 0.0],
        };
        let x = unit(sub(hint, scale(z, dot(hint, z)))).unwrap_or_else(|| perpendicular(z));
        Ok(Frame {
            o,
            x,
            y: cross(z, x),
            z,
        })
    }

    fn placed_axis(&self, id: u64) -> Result<Frame> {
        Ok(self.place.after(&self.axis(id)?))
    }

    fn near(&mut self, p: V3) -> Result<Id> {
        let cell = self.tolerance.max(1e-12) * 4.0;
        let key: [i64; 3] = std::array::from_fn(|k| (p[k] / cell).floor() as i64);
        for i in -1i64..=1 {
            for j in -1i64..=1 {
                for k in -1i64..=1 {
                    let at = [
                        key[0].saturating_add(i),
                        key[1].saturating_add(j),
                        key[2].saturating_add(k),
                    ];
                    for &id in self.cells.get(&at).into_iter().flatten() {
                        if self
                            .geo
                            .point(id)
                            .is_ok_and(|q| dist(p, q) <= self.tolerance)
                        {
                            return Ok(id);
                        }
                    }
                }
            }
        }
        let id = self.geo.add_point(p).map_err(|e| e.to_string())?;
        self.cells.entry(key).or_default().push(id);
        Ok(id)
    }

    fn vertex(&mut self, id: u64) -> Result<Id> {
        if let Some(&v) = self.vertices.get(&id) {
            return Ok(v);
        }
        let a = self.g.args(id, "VERTEX_POINT")?;
        let p = self.point(self.g.reference(id, a, 1)?)?;
        let v = self.near(p)?;
        self.vertices.insert(id, v);
        Ok(v)
    }

    /// The curve of an EDGE_CURVE and whether the edge runs against it.
    fn edge(&mut self, id: u64) -> Result<(Id, bool)> {
        if let Some(&e) = self.edges.get(&id) {
            return Ok(e);
        }
        let a = self.g.args(id, "EDGE_CURVE")?;
        let start = self.vertex(self.g.reference(id, a, 1)?)?;
        let end = self.vertex(self.g.reference(id, a, 2)?)?;
        let mut curve = self.g.reference(id, a, 3)?;
        let same = self.g.flag(id, a, 4)?;
        // Curves wrapped with their images on surfaces.
        for _ in 0..4 {
            let e = self.g.get(curve)?;
            let wrapper = e.parts.iter().find(|p| {
                matches!(
                    p.0.as_str(),
                    "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "TRIMMED_CURVE"
                )
            });
            match wrapper.and_then(|p| p.1.get(1)?.reference()) {
                Some(inner) => curve = inner,
                None => break,
            }
        }
        let made = self.curve(curve, start, end, same)?;
        // The same edge written twice by the file.
        let key = (start.min(end), start.max(end));
        let middle = self.geo.shape(made).map_err(|e| e.to_string())?.point(0.5);
        let twin = self
            .between
            .get(&key)
            .into_iter()
            .flatten()
            .copied()
            .find(|&c| {
                self.geo
                    .shape(c)
                    .is_ok_and(|s| dist(s.closest(middle).1, middle) <= self.tolerance.max(1e-9))
            });
        let result = match twin {
            Some(c) => {
                self.geo.curves.remove(&made);
                self.merged += 1;
                // Which way the kept curve runs, seen from this edge.
                let kept = self.geo.curve(c).map_err(|e| e.to_string())?;
                let against = if start == end {
                    let shape = self.geo.shape(c).map_err(|e| e.to_string())?;
                    let t = shape.closest(middle).0;
                    !same ^ (t > 0.75)
                } else {
                    kept.start != start
                };
                (c, against)
            }
            None => {
                self.between.entry(key).or_default().push(made);
                let kept = self.geo.curve(made).map_err(|e| e.to_string())?;
                let against = if start == end {
                    // Arcs are built to run with the edge; splines and
                    // ellipses are reversed there too.
                    false
                } else {
                    kept.start != start
                };
                (made, against)
            }
        };
        self.edges.insert(id, result);
        Ok(result)
    }

    fn curve(&mut self, id: u64, start: Id, end: Id, same: bool) -> Result<Id> {
        let text = |e: sf_geom::GeomError| e.to_string();
        let (pa, pb) = (
            self.geo.point(start).map_err(text)?,
            self.geo.point(end).map_err(text)?,
        );
        let entity = self.g.get(id)?;
        if entity.part("LINE").is_some() {
            if start == end {
                return Err(self.g.bad(id, "a line whose ends coincide"));
            }
            return self
                .geo
                .add_curve(CurveKind::Line, start, end)
                .map_err(text);
        }
        if let Some(a) = entity.part("CIRCLE") {
            let f = self.placed_axis(self.g.reference(id, a, 1)?)?;
            let radius = self.g.real(id, a, 2)? * self.scale;
            let normal = if same { f.z } else { scale(f.z, -1.0) };
            let (x, y) = (sub(pa, f.o), sub(pb, f.o));
            if radius.is_nan()
                || radius <= 0.0
                || (norm(x) - radius).abs() > self.tolerance + radius * 1e-4
            {
                return Err(self.g.bad(id, "the vertices do not lie on the circle"));
            }
            let mut sweep = TAU;
            if start != end {
                sweep = dot(normal, cross(x, y)).atan2(dot(x, y));
                if sweep <= 0.0 {
                    sweep += TAU;
                }
            }
            return self
                .geo
                .add_curve(
                    CurveKind::Arc {
                        center: f.o,
                        normal,
                        sweep,
                    },
                    start,
                    end,
                )
                .map_err(text);
        }
        if let Some(a) = entity.part("ELLIPSE") {
            let f = self.placed_axis(self.g.reference(id, a, 1)?)?;
            let (ra, rb) = (
                self.g.real(id, a, 2)? * self.scale,
                self.g.real(id, a, 3)? * self.scale,
            );
            if !(ra > 0.0 && rb > 0.0) {
                return Err(self.g.bad(id, "an ellipse needs two radii above zero"));
            }
            let angle = |p: V3| {
                let d = sub(p, f.o);
                (dot(d, f.y) / rb).atan2(dot(d, f.x) / ra)
            };
            // Along the ellipse from the curve's own start to its end.
            let (from, to) = if same { (pa, pb) } else { (pb, pa) };
            let a0 = angle(from);
            let mut sweep = angle(to) - a0;
            if sweep <= 1e-9 {
                sweep += TAU;
            }
            if start == end {
                sweep = TAU;
            }
            let mut spline = ellipse_spline(&f, ra, rb, a0, sweep);
            if !same {
                reverse(&mut spline);
            }
            return self.spline(spline, start, end);
        }
        if let Some(spline) = self.bspline(id, entity)? {
            let mut spline = spline;
            let (from, to) = if same { (pa, pb) } else { (pb, pa) };
            if start != end {
                spline = between_points(&spline, from, to, self.tolerance)
                    .map_err(|e| self.g.bad(id, &e))?;
            }
            if !same {
                reverse(&mut spline);
            }
            return self.spline(spline, start, end);
        }
        Err(self.g.bad(
            id,
            &format!("curve type {} is not supported", entity.type_name()),
        ))
    }

    fn spline(&mut self, spline: Nurbs, start: Id, end: Id) -> Result<Id> {
        self.geo
            .add_curve(CurveKind::Spline(spline), start, end)
            .map_err(|e| e.to_string())
    }

    /// Knots written as distinct values and multiplicities.
    fn knots(&self, id: u64, mults: &[Value], values: &[Value]) -> Result<Vec<f64>> {
        let mut out = Vec::new();
        if mults.len() != values.len() {
            return Err(self.g.bad(id, "knots and multiplicities differ in number"));
        }
        for (m, v) in mults.iter().zip(values) {
            let (m, v) = (
                m.int().filter(|m| (1..=16).contains(m)),
                v.real().filter(|v| v.is_finite()),
            );
            let (Some(m), Some(v)) = (m, v) else {
                return Err(self.g.bad(id, "unusable knot data"));
            };
            out.extend(std::iter::repeat_n(v, m as usize));
            if out.len() > 100_000 {
                return Err(self.g.bad(id, "too many knots"));
            }
        }
        Ok(out)
    }

    fn bspline(&self, id: u64, e: &Entity) -> Result<Option<Nurbs>> {
        // Simple form: all values in one record. Complex form: split by part.
        let (degree, points, mults, values);
        let mut weights = Vec::new();
        if let (Some(base), Some(k)) = (
            e.part("B_SPLINE_CURVE"),
            e.part("B_SPLINE_CURVE_WITH_KNOTS"),
        ) {
            degree = base.first();
            points = base.get(1);
            mults = k.first();
            values = k.get(1);
            if let Some(w) = e.part("RATIONAL_B_SPLINE_CURVE") {
                for v in w.first().and_then(Value::list).unwrap_or(&[]) {
                    weights.push(v.real().ok_or_else(|| self.g.bad(id, "a bad weight"))?);
                }
            }
        } else if let Some(k) = e.part("B_SPLINE_CURVE_WITH_KNOTS") {
            degree = k.get(1);
            points = k.get(2);
            mults = k.get(6);
            values = k.get(7);
        } else {
            return Ok(None);
        }
        let degree = degree
            .and_then(Value::int)
            .filter(|d| (1..=9).contains(d))
            .ok_or_else(|| self.g.bad(id, "an unusable degree"))? as usize;
        let mut cps = Vec::new();
        for v in points.and_then(Value::list).unwrap_or(&[]) {
            let r = v
                .reference()
                .ok_or_else(|| self.g.bad(id, "a control point is not a reference"))?;
            cps.push(self.point(r)?);
        }
        let empty: &[Value] = &[];
        let knots = self.knots(
            id,
            mults.and_then(Value::list).unwrap_or(empty),
            values.and_then(Value::list).unwrap_or(empty),
        )?;
        let spline = Nurbs {
            degree,
            knots,
            points: cps,
            weights,
        };
        spline.check().map_err(|e| self.g.bad(id, &e.to_string()))?;
        Ok(Some(spline))
    }

    fn surface_kind(&mut self, id: u64) -> Result<SurfaceKind> {
        let e = self.g.get(id)?;
        let placed = |b: &Self, a: &[Value]| -> Result<Frame> {
            let r = a
                .get(1)
                .and_then(Value::reference)
                .ok_or_else(|| b.g.bad(id, "a placement was expected"))?;
            b.placed_axis(r)
        };
        let number = |b: &Self, a: &[Value], i: usize| -> Result<f64> {
            a.get(i)
                .and_then(Value::real)
                .ok_or_else(|| b.g.bad(id, "a number was expected"))
        };
        if let Some(a) = e.part("PLANE") {
            let f = placed(self, a)?;
            return Ok(SurfaceKind::Plane {
                origin: f.o,
                u: f.x,
                v: f.y,
            });
        }
        if let Some(a) = e.part("CYLINDRICAL_SURFACE") {
            let f = placed(self, a)?;
            return Ok(SurfaceKind::Cylinder {
                origin: f.o,
                axis: f.z,
                x: f.x,
                radius: number(self, a, 2)? * self.scale,
            });
        }
        if let Some(a) = e.part("CONICAL_SURFACE") {
            let f = placed(self, a)?;
            let half = number(self, a, 3)? * self.angle;
            if !(half.abs() > 1e-9 && half.abs() < FRAC_PI_2 - 1e-6) {
                return Err(self.g.bad(id, "an unusable cone angle"));
            }
            return Ok(SurfaceKind::Cone {
                origin: f.o,
                axis: f.z,
                x: f.x,
                radius: number(self, a, 2)? * self.scale,
                half_angle: half,
            });
        }
        if let Some(a) = e.part("SPHERICAL_SURFACE") {
            let f = placed(self, a)?;
            return Ok(SurfaceKind::Sphere {
                origin: f.o,
                axis: f.z,
                x: f.x,
                radius: number(self, a, 2)? * self.scale,
            });
        }
        if let Some(a) = e.part("TOROIDAL_SURFACE") {
            let f = placed(self, a)?;
            let (major, minor) = (number(self, a, 2)?, number(self, a, 3)?);
            if major.is_nan() || minor.is_nan() || major <= minor {
                return Err(self.g.bad(id, "a self-intersecting torus is not supported"));
            }
            return Ok(SurfaceKind::Torus {
                origin: f.o,
                axis: f.z,
                x: f.x,
                major: major * self.scale,
                minor: minor * self.scale,
            });
        }
        if let Some(patch) = self.patch(id, e)? {
            return Ok(SurfaceKind::Spline(patch));
        }
        Err(self.g.bad(
            id,
            &format!("surface type {} is not supported", e.type_name()),
        ))
    }

    fn patch(&self, id: u64, e: &Entity) -> Result<Option<NurbsPatch>> {
        let (du, dv, rows, mu, mv, ku, kv);
        let mut weight_rows = None;
        if let (Some(base), Some(k)) = (
            e.part("B_SPLINE_SURFACE"),
            e.part("B_SPLINE_SURFACE_WITH_KNOTS"),
        ) {
            du = base.first();
            dv = base.get(1);
            rows = base.get(2);
            mu = k.first();
            mv = k.get(1);
            ku = k.get(2);
            kv = k.get(3);
            weight_rows = e
                .part("RATIONAL_B_SPLINE_SURFACE")
                .and_then(|w| w.first()?.list());
        } else if let Some(k) = e.part("B_SPLINE_SURFACE_WITH_KNOTS") {
            du = k.get(1);
            dv = k.get(2);
            rows = k.get(3);
            mu = k.get(8);
            mv = k.get(9);
            ku = k.get(10);
            kv = k.get(11);
        } else {
            return Ok(None);
        }
        let bad = |what: &str| self.g.bad(id, what);
        let degree = |v: Option<&Value>| {
            v.and_then(Value::int)
                .filter(|d| (1..=9).contains(d))
                .map(|d| d as usize)
                .ok_or_else(|| bad("an unusable degree"))
        };
        let mut points = Vec::new();
        for row in rows.and_then(Value::list).unwrap_or(&[]) {
            for v in row
                .list()
                .ok_or_else(|| bad("a row of points was expected"))?
            {
                let r = v
                    .reference()
                    .ok_or_else(|| bad("a control point is not a reference"))?;
                points.push(self.point(r)?);
                if points.len() > 1_000_000 {
                    return Err(bad("too many control points"));
                }
            }
        }
        let mut weights = Vec::new();
        for row in weight_rows.unwrap_or(&[]) {
            for v in row
                .list()
                .ok_or_else(|| bad("a row of weights was expected"))?
            {
                weights.push(v.real().ok_or_else(|| bad("a bad weight"))?);
            }
        }
        let empty: &[Value] = &[];
        let list = |v: Option<&Value>| v.and_then(Value::list).unwrap_or(empty).to_vec();
        let patch = NurbsPatch {
            degree_u: degree(du)?,
            degree_v: degree(dv)?,
            knots_u: self.knots(id, &list(mu), &list(ku))?,
            knots_v: self.knots(id, &list(mv), &list(kv))?,
            points,
            weights,
        };
        patch.check().map_err(|e| bad(&e.to_string()))?;
        Ok(Some(patch))
    }

    /// One ADVANCED_FACE as a surface.
    fn face(&mut self, id: u64) -> Result<Id> {
        if let Some(&s) = self.faces.get(&id) {
            return Ok(s);
        }
        let e = self.g.get(id)?;
        let a = e
            .part("ADVANCED_FACE")
            .or_else(|| e.part("FACE_SURFACE"))
            .ok_or_else(|| {
                self.g
                    .bad(id, &format!("face type {} is not supported", e.type_name()))
            })?;
        let bounds = self.g.refs(id, a, 1)?;
        let surface = self.g.reference(id, a, 2)?;
        let same = self.g.flag(id, a, 3)?;
        let kind = self.surface_kind(surface)?;
        let mut outer = Vec::new();
        let mut inner = Vec::new();
        for b in bounds {
            let (name, args) = self.g.simple(b)?;
            let is_outer = name == "FACE_OUTER_BOUND";
            if !is_outer && name != "FACE_BOUND" {
                return Err(self.g.bad(b, "a face bound was expected"));
            }
            let lp = self.g.reference(b, args, 1)?;
            let orientation = self.g.flag(b, args, 2)?;
            let (loop_name, loop_args) = self.g.simple(lp)?;
            if loop_name == "VERTEX_LOOP" {
                continue;
            }
            if loop_name != "EDGE_LOOP" {
                return Err(self.g.bad(lp, "only edge loops are supported"));
            }
            let mut uses = Vec::new();
            for oe in self.g.refs(lp, loop_args, 1)? {
                let o = self.g.args(oe, "ORIENTED_EDGE")?;
                let edge = self.g.reference(oe, o, 3)?;
                let forward = self.g.flag(oe, o, 4)?;
                let (curve, against) = self.edge(edge)?;
                uses.push(CurveUse {
                    curve,
                    reversed: forward == against,
                });
            }
            if uses.is_empty() {
                continue;
            }
            // Kept counter-clockwise about the surface's own normal.
            if orientation != same {
                uses.reverse();
                uses.iter_mut().for_each(|u| u.reversed = !u.reversed);
            }
            if is_outer {
                outer.push(uses);
            } else {
                inner.push(uses);
            }
        }
        outer.extend(inner);
        if outer.is_empty() {
            return Err(self
                .g
                .bad(id, "a face without boundary edges is not supported"));
        }
        let s = self
            .geo
            .add_surface(kind, outer)
            .map_err(|e| self.g.bad(id, &e.to_string()))?;
        self.faces.insert(id, s);
        Ok(s)
    }
}

/// An elliptic arc as a rational quadratic B-spline.
fn ellipse_spline(f: &Frame, ra: f64, rb: f64, from: f64, sweep: f64) -> Nurbs {
    let pieces = ((sweep / FRAC_PI_2) - 1e-9).ceil().max(1.0) as usize;
    let step = sweep / pieces as f64;
    let half = (step / 2.0).cos();
    let at = |t: f64, stretch: f64| {
        add(
            f.o,
            add(
                scale(f.x, ra * t.cos() * stretch),
                scale(f.y, rb * t.sin() * stretch),
            ),
        )
    };
    let mut points = vec![at(from, 1.0)];
    let mut weights = vec![1.0];
    let mut knots = vec![0.0; 3];
    for i in 0..pieces {
        let a = from + step * i as f64;
        points.push(at(a + step / 2.0, 1.0 / half));
        weights.push(half);
        points.push(at(a + step, 1.0));
        weights.push(1.0);
        let k = (i + 1) as f64 / pieces as f64;
        knots.extend([k, k]);
    }
    knots.push(1.0);
    Nurbs {
        degree: 2,
        knots,
        points,
        weights,
    }
}

fn reverse(n: &mut Nurbs) {
    n.points.reverse();
    n.weights.reverse();
    let (a, b) = (
        n.knots.first().copied().unwrap_or(0.0),
        n.knots.last().copied().unwrap_or(1.0),
    );
    n.knots.reverse();
    n.knots.iter_mut().for_each(|k| *k = a + b - *k);
}

/// The part of a spline running from `from` to `to`.
fn between_points(n: &Nurbs, from: V3, to: V3, tolerance: f64) -> Result<Nurbs> {
    let param = |p: V3| {
        let samples = 400;
        let mut best = (0.0, f64::INFINITY);
        for i in 0..=samples {
            let t = f64::from(i) / f64::from(samples);
            let d = dist(n.point(t), p);
            if d < best.1 {
                best = (t, d);
            }
        }
        let mut step = 1.0 / f64::from(samples);
        while step > 1e-12 {
            for t in [best.0 - step, best.0 + step] {
                let t = t.clamp(0.0, 1.0);
                let d = dist(n.point(t), p);
                if d < best.1 {
                    best = (t, d);
                }
            }
            step *= 0.5;
        }
        best
    };
    let (mut a, mut b) = (param(from), param(to));
    // On a closed spline the seam may be either end.
    if dist(n.point(0.0), n.point(1.0)) <= tolerance.max(1e-9) {
        if a.0 > 1.0 - 1e-7 {
            a.0 = 0.0;
        }
        if b.0 < 1e-7 {
            b.0 = 1.0;
        }
    }
    let slack = tolerance.max(1e-9) * 10.0 + 1e-4 * dist(from, to);
    if a.1 > slack || b.1 > slack {
        return Err("the vertices do not lie on the spline".into());
    }
    if b.0 - a.0 < 1e-9 {
        return Err("the edge runs across the seam of its spline, which is not supported".into());
    }
    let mut part = n.clone();
    if b.0 < 1.0 - 1e-7 {
        part = part.split(b.0).map_err(|e| e.to_string())?.0;
    }
    if a.0 > 1e-7 {
        part = part
            .split(a.0 / if b.0 < 1.0 - 1e-7 { b.0 } else { 1.0 })
            .map_err(|e| e.to_string())?
            .1;
    }
    Ok(part)
}

/// A body of the file: a solid's shells, or an open shell.
struct Body {
    item: u64,
    name: String,
    shells: Vec<u64>,
    solid: bool,
}

fn bodies(g: &Graph<'_>) -> Vec<Body> {
    let mut out = Vec::new();
    let text = |a: &[Value]| {
        a.first()
            .and_then(Value::text)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    for (&id, e) in &g.x.entities {
        let Some((name, a)) = e.parts.first().map(|p| (p.0.as_str(), &p.1)) else {
            continue;
        };
        let (shells, solid): (Vec<u64>, bool) = match name {
            "MANIFOLD_SOLID_BREP" | "FACETED_BREP" => (
                a.get(1).and_then(Value::reference).into_iter().collect(),
                true,
            ),
            "BREP_WITH_VOIDS" => {
                let mut v: Vec<u64> = a.get(1).and_then(Value::reference).into_iter().collect();
                v.extend(
                    a.get(2)
                        .and_then(Value::list)
                        .unwrap_or(&[])
                        .iter()
                        .filter_map(Value::reference),
                );
                (v, true)
            }
            "SHELL_BASED_SURFACE_MODEL" => (
                a.get(1)
                    .and_then(Value::list)
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(Value::reference)
                    .collect(),
                false,
            ),
            _ => continue,
        };
        g.used.borrow_mut().insert(id);
        out.push(Body {
            item: id,
            name: text(a),
            shells,
            solid,
        });
    }
    out
}

/// The faces of a shell, following oriented shells.
fn shell_faces(g: &Graph<'_>, shell: u64, depth: u32) -> Result<Vec<u64>> {
    let (name, a) = g.simple(shell)?;
    match name {
        "CLOSED_SHELL" | "OPEN_SHELL" => g.refs(shell, a, 1),
        "ORIENTED_CLOSED_SHELL" | "ORIENTED_OPEN_SHELL" if depth < 4 => {
            shell_faces(g, g.reference(shell, a, 2)?, depth + 1)
        }
        _ => Err(g.bad(shell, "a shell was expected")),
    }
}

/// Where each representation item is placed, and its product's name.
struct Assembly {
    /// Representation of each item.
    of_item: HashMap<u64, u64>,
    /// Representations joined without a transformation, as a forest.
    group: HashMap<u64, u64>,
    /// Child group to (parent group, placement) for each occurrence.
    parents: HashMap<u64, Vec<(u64, Frame)>>,
    names: HashMap<u64, String>,
}

impl Assembly {
    fn root(&self, mut r: u64) -> u64 {
        let mut guard = 0;
        while let Some(&p) = self.group.get(&r) {
            if p == r || guard > 10_000 {
                break;
            }
            r = p;
            guard += 1;
        }
        r
    }

    fn read(b: &Builder<'_>) -> Assembly {
        let g = &b.g;
        let mut out = Assembly {
            of_item: HashMap::new(),
            group: HashMap::new(),
            parents: HashMap::new(),
            names: HashMap::new(),
        };
        let mut items: HashMap<u64, Vec<u64>> = HashMap::new();
        for (&id, e) in &g.x.entities {
            let Some((name, a)) = e.parts.first() else {
                continue;
            };
            if e.parts.len() == 1 && name.ends_with("REPRESENTATION") {
                if let Some(list) = a.get(1).and_then(Value::list) {
                    let refs: Vec<u64> = list.iter().filter_map(Value::reference).collect();
                    for &r in &refs {
                        out.of_item.entry(r).or_insert(id);
                    }
                    items.insert(id, refs);
                }
            }
        }
        let mut placed = Vec::new();
        for (&id, e) in &g.x.entities {
            let relation = e
                .part("REPRESENTATION_RELATIONSHIP")
                .or_else(|| e.part("SHAPE_REPRESENTATION_RELATIONSHIP"));
            let Some(a) = relation else { continue };
            let n = a.len();
            if n < 2 {
                continue;
            }
            let (Some(r1), Some(r2)) = (a[n - 2].reference(), a[n - 1].reference()) else {
                continue;
            };
            g.used.borrow_mut().insert(id);
            match e.part("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION") {
                Some(t) => placed.push((r1, r2, t.first().and_then(Value::reference))),
                None => {
                    let (x, y) = (out.root(r1), out.root(r2));
                    if x != y {
                        out.group.insert(x, y);
                    }
                }
            }
        }
        for (r1, r2, t) in placed {
            let frame = t.and_then(|t| {
                let a = g.args(t, "ITEM_DEFINED_TRANSFORMATION").ok()?;
                let one = a.get(2).and_then(Value::reference)?;
                let two = a.get(3).and_then(Value::reference)?;
                // The first placement belongs to the child unless the file
                // wrote them the other way round.
                let holds = |r: u64, i: u64| items.get(&r).is_some_and(|l| l.contains(&i));
                let (child, parent) = if holds(r2, one) && !holds(r1, one) {
                    (two, one)
                } else {
                    (one, two)
                };
                let (child, parent) = (b.axis(child).ok()?, b.axis(parent).ok()?);
                Some(parent.after(&child.inverse()))
            });
            let frame = frame.unwrap_or(Frame::WORLD);
            let (child, parent) = (out.root(r1), out.root(r2));
            if child != parent {
                out.parents.entry(child).or_default().push((parent, frame));
            }
        }
        // Product names.
        let refer = |id: u64, i: usize, name: &str| -> Option<u64> {
            g.args(id, name).ok()?.get(i)?.reference()
        };
        for (&id, e) in &g.x.entities {
            if e.part("SHAPE_DEFINITION_REPRESENTATION").is_none() {
                continue;
            }
            let name = (|| {
                let a = g.args(id, "SHAPE_DEFINITION_REPRESENTATION").ok()?;
                let shape = a.first()?.reference()?;
                let rep = a.get(1)?.reference()?;
                let definition = refer(shape, 2, "PRODUCT_DEFINITION_SHAPE")?;
                let formation = refer(definition, 2, "PRODUCT_DEFINITION")?;
                let f = g.get(formation).ok()?;
                let product = f.parts.first()?.1.get(2)?.reference()?;
                let p = g.args(product, "PRODUCT").ok()?;
                let name = p.get(1).and_then(Value::text).filter(|s| !s.is_empty());
                let name = name.or_else(|| p.first().and_then(Value::text))?;
                Some((rep, name.trim().to_string()))
            })();
            if let Some((rep, name)) = name {
                let r = out.root(rep);
                out.names.insert(r, name);
            }
        }
        out
    }

    /// Every placement of an item.
    fn placements(&self, item: u64, limit: usize) -> Vec<Frame> {
        let Some(&rep) = self.of_item.get(&item) else {
            return vec![Frame::WORLD];
        };
        let mut out = Vec::new();
        let mut stack = vec![(self.root(rep), Frame::WORLD, 0usize)];
        let mut steps = 0usize;
        while let Some((group, frame, depth)) = stack.pop() {
            steps += 1;
            if out.len() >= limit || steps > limit.saturating_mul(32) {
                break;
            }
            match self.parents.get(&group) {
                Some(up) if depth < 32 => {
                    for (parent, f) in up.iter().take(limit) {
                        stack.push((self.root(*parent), f.after(&frame), depth + 1));
                    }
                }
                _ => out.push(frame),
            }
        }
        out.reverse();
        out
    }
}

pub(crate) fn translate(
    exchange: &Exchange,
    o: &Options,
    progress: &dyn Fn(f32, &str) -> bool,
) -> std::result::Result<Import, StepError> {
    let cancelled = || StepError {
        line: 0,
        message: "cancelled".into(),
    };
    if !progress(0.3, "translating") {
        return Err(cancelled());
    }
    let graph = Graph {
        x: exchange,
        used: RefCell::new(BTreeSet::new()),
    };
    let u = units(&graph);
    let factor = match o.unit {
        UnitChoice::AsInFile => Some(1.0),
        UnitChoice::Millimetre => u.millimetres,
        UnitChoice::Metre => u.millimetres.map(|m| m / 1000.0),
        UnitChoice::Inch => u.millimetres.map(|m| m / 25.4),
        UnitChoice::Factor(f) => Some(f),
    };
    let factor = match factor {
        Some(f) if f > 0.0 && f.is_finite() => f,
        _ => {
            return Err(StepError {
                line: 0,
                message: match o.unit {
                    UnitChoice::Factor(_) => "the scale factor must be above zero".into(),
                    _ => "the file states no length unit; import its numbers as they are or give a factor".into(),
                },
            })
        }
    };
    let tolerance = if o.heal_tolerance > 0.0 {
        o.heal_tolerance
    } else {
        u.accuracy.map_or(1e-6, |a| a.abs() * factor).max(1e-9)
    };
    let mut report = ImportReport {
        schema: exchange.schema(),
        length_unit: u.length_name.clone(),
        unit_millimetres: u.millimetres,
        scale: factor,
        heal_tolerance: tolerance,
        entities: exchange.entities.len(),
        ..ImportReport::default()
    };
    let mut b = Builder {
        g: graph,
        geo: Geometry::default(),
        place: Frame::WORLD,
        scale: factor,
        angle: u.angle,
        tolerance,
        vertices: HashMap::new(),
        edges: HashMap::new(),
        faces: HashMap::new(),
        cells: HashMap::new(),
        between: HashMap::new(),
        merged: 0,
    };
    let assembly = Assembly::read(&b);
    let all = bodies(&b.g);
    if all.is_empty() {
        return Err(StepError {
            line: 0,
            message: "the file holds no solid or surface body (wireframe, tessellated and drawing data are not imported)".into(),
        });
    }
    let mut solids = Vec::new();
    let mut titles = Vec::new();
    let total = all.len() as f32;
    let mut instances = 0;
    for (k, body) in all.iter().enumerate() {
        if (body.solid && !o.solids) || (!body.solid && !o.surfaces) {
            continue;
        }
        let places = assembly.placements(body.item, o.max_instances.saturating_sub(instances));
        instances += places.len();
        let product = assembly
            .of_item
            .get(&body.item)
            .and_then(|&r| assembly.names.get(&assembly.root(r)));
        let title = if body.name.is_empty() || body.name.eq_ignore_ascii_case("none") {
            product.cloned().unwrap_or_default()
        } else {
            body.name.clone()
        };
        for (n, place) in places.iter().enumerate() {
            b.place = *place;
            b.vertices.clear();
            b.edges.clear();
            b.faces.clear();
            let mut faces = Vec::new();
            let mut failed = 0usize;
            for &shell in &body.shells {
                let list = match shell_faces(&b.g, shell, 0) {
                    Ok(l) => l,
                    Err(e) => {
                        report.warnings.push(e);
                        failed += 1;
                        continue;
                    }
                };
                for (i, &f) in list.iter().enumerate() {
                    if i % 64 == 0 {
                        let done = k as f32
                            + (n as f32 + i as f32 / list.len() as f32) / places.len() as f32;
                        if !progress(0.35 + 0.55 * done / total, "translating faces") {
                            return Err(cancelled());
                        }
                    }
                    match b.face(f) {
                        Ok(s) => faces.push(s),
                        Err(e) => {
                            failed += 1;
                            report.faces_failed += 1;
                            if report.warnings.len() < 50 {
                                report.warnings.push(format!("A face was left out: {e}"));
                            }
                        }
                    }
                }
            }
            if !body.solid || faces.is_empty() {
                continue;
            }
            let label = if places.len() > 1 {
                format!("{title} ({})", n + 1)
            } else {
                title.clone()
            };
            if failed > 0 {
                report.warnings.push(format!(
                    "Solid '{label}' has {failed} face(s) missing and was imported as surfaces only."
                ));
                continue;
            }
            if !progress(0.35 + 0.55 * (k as f32 + 0.9) / total, "closing the solid") {
                return Err(cancelled());
            }
            match b.geo.add_solid(&faces, &label) {
                Ok(s) => {
                    solids.push(s);
                    titles.push(label);
                }
                Err(e) => report.warnings.push(format!(
                    "Solid '{label}' could not be closed and was imported as surfaces only: {e}"
                )),
            }
        }
    }
    if instances >= o.max_instances {
        report.warnings.push(format!(
            "Only the first {} placements of the assembly were imported.",
            o.max_instances
        ));
    }
    if b.geo.surfaces.is_empty() {
        let why = report.warnings.first().cloned().unwrap_or_default();
        return Err(StepError {
            line: 0,
            message: format!("nothing could be imported. {why}"),
        });
    }
    report.points = b.geo.points.len();
    report.curves = b.geo.curves.len();
    report.surfaces = b.geo.surfaces.len();
    report.solids = b.geo.solids.len();
    report.merged_edges = b.merged;
    let used = b.g.used.borrow();
    let mut left: BTreeMap<String, usize> = BTreeMap::new();
    for (id, e) in &exchange.entities {
        if !used.contains(id) {
            *left.entry(e.type_name()).or_default() += 1;
        }
    }
    drop(used);
    report.not_translated = left;
    progress(1.0, "done");
    Ok(Import {
        geometry: b.geo,
        solids,
        titles,
        report,
    })
}
