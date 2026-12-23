//! Where the ply stresses of a laminate check come from, and the two routes
//! that do not start from element force resultants: the solver's own ply
//! results, and strains recovered from the nodal displacements.

use super::num;
use super::{mode_name, Eval, Laminate, Trail};
use crate::checks::{element, margin_of, value};
use sf_laminate::{
    check_ply_stresses, failure_settings, laminate_from_property, shell_strain, NodeMotion,
    ShellStrain,
};
use sf_model::results::names;
use sf_model::{Id, PropertyData, ResultSet};

pub const SOURCES: &[&str] = &[
    "Automatic",
    "Solver ply results",
    "Element force resultants",
    "Nodal displacements",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route {
    Plies,
    Resultants,
    Displacements,
}

impl Route {
    pub fn describe(self) -> &'static str {
        match self {
            Route::Plies => "solver ply results (one station per ply)",
            Route::Resultants => "element force and moment resultants with lamination theory",
            Route::Displacements => {
                "nodal displacements and rotations, element-centre strains, lamination theory"
            }
        }
    }
}

fn present(r: &ResultSet, route: Route) -> bool {
    match route {
        Route::Plies => r.vector(&names::ply(1, names::PLY_STRESSES[0])).is_some(),
        Route::Resultants => {
            r.vector(super::MOMENT[0]).is_some() && r.vector(super::MEMBRANE[0]).is_some()
        }
        Route::Displacements => r.vector(names::T1).is_some() && r.vector(names::R1).is_some(),
    }
}

/// The route for one output set: the one asked for, else the first it holds.
pub fn choose(source: &str, r: &ResultSet) -> Result<Route, String> {
    let order = [Route::Plies, Route::Resultants, Route::Displacements];
    let asked = SOURCES
        .iter()
        .position(|s| *s == source)
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| order.get(i).copied());
    match asked {
        Some(route) if present(r, route) => Ok(route),
        Some(route) => Err(format!(
            "it does not hold what \"{source}\" needs ({})",
            route.describe()
        )),
        None => order
            .into_iter()
            .find(|&route| present(r, route))
            .ok_or_else(|| {
                "it holds no ply results, no shell resultants and no displacements with rotations"
                    .into()
            }),
    }
}

impl Laminate {
    /// Whether `id` has the values the route needs.
    pub(super) fn has(&self, route: Route, r: &ResultSet, id: Id) -> bool {
        let at = |name: &str, key: Id| r.vector(name).is_some_and(|v| v.get(key).is_some());
        match route {
            Route::Plies => at(&names::ply(1, names::PLY_STRESSES[0]), id),
            Route::Resultants => at(super::MOMENT[0], id),
            Route::Displacements => self.model.elements.get(&id).is_some_and(|e| {
                e.nodes
                    .iter()
                    .take(e.kind.corner_count())
                    .all(|&n| at(names::T1, n) && at(names::R1, n))
            }),
        }
    }

    /// Strains of the reference surface of an element, in its element axes.
    pub(super) fn strains(&self, r: &ResultSet, id: Id) -> Result<ShellStrain, String> {
        let e = element(&self.model, id)?;
        let frame = self.geometry.shell(e)?;
        let points = self.geometry.corners(e)?;
        let origin = points.first().copied().unwrap_or_default();
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let mut corners = Vec::with_capacity(points.len());
        for (p, &n) in points.iter().zip(&e.nodes) {
            let d = [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
            let three = |labels: [&str; 3]| -> Result<[f64; 3], String> {
                Ok([
                    value(r, labels[0], n)?,
                    value(r, labels[1], n)?,
                    value(r, labels[2], n)?,
                ])
            };
            let u = three([names::T1, names::T2, names::T3])?;
            let theta = three([names::R1, names::R2, names::R3])?;
            corners.push(NodeMotion {
                xy: [dot(d, frame.x), dot(d, frame.y)],
                u: [dot(u, frame.x), dot(u, frame.y)],
                theta: [dot(theta, frame.x), dot(theta, frame.y)],
            });
        }
        let mut strain = shell_strain(&corners).map_err(|e| e.to_string())?;
        // An offset shell has its reference surface away from the nodes.
        if let sf_model::ElementExtra::Shell { z_offset, .. } = e.extra {
            for i in 0..3 {
                strain.eps0[i] += z_offset * strain.kappa[i];
            }
        }
        Ok(strain)
    }

    /// One element from the ply stresses the solver reports.
    pub(super) fn check_plies(
        &mut self,
        set: u32,
        r: &ResultSet,
        id: Id,
        trail: Option<&mut Trail>,
    ) -> Result<Eval, String> {
        let e = element(&self.model, id)?;
        let property = self
            .model
            .properties
            .get(&e.pid)
            .ok_or_else(|| format!("property {} is missing", e.pid))?;
        let materials = |mid: Id| self.model.materials.get(&mid).map(|m| &m.data);
        let laminate = laminate_from_property(&property.data, materials, &self.options.strengths)
            .map_err(|e| e.to_string())?;
        let settings =
            failure_settings(&property.data, &self.options).map_err(|e| e.to_string())?;
        let mut stresses = Vec::with_capacity(laminate.plies.len());
        let mut through = Vec::with_capacity(laminate.plies.len());
        for k in 1..=laminate.plies.len() as u32 {
            let get = |i: usize| value(r, &names::ply(k, names::PLY_STRESSES[i]), id);
            stresses.push([get(0)?, get(1)?, get(2)?]);
            through.push(get(3)?.hypot(get(4)?));
        }
        let strength =
            check_ply_stresses(&laminate, &stresses, &settings).map_err(|e| e.to_string())?;
        let critical = strength
            .plies
            .get(strength.critical_ply)
            .ok_or("the laminate has no plies")?;
        let c = &critical.result;
        let mut eval = Eval {
            margin: strength.margin,
            ratio: c.strength_ratio,
            index: c.failure_index,
            ply: strength.critical_ply as u32 + 1,
            mode: mode_name(c.mode),
            place: "Ply, as the solver reports it",
        };
        let own = match &property.data {
            PropertyData::Laminate {
                allowable_shear, ..
            } => (*allowable_shear != 0.0).then(|| allowable_shear.abs()),
            _ => None,
        };
        let allowable = self
            .ils_input
            .or(own)
            .filter(|_| self.check_ils)
            .map(|a| a * self.knockdown);
        let peak = through
            .iter()
            .copied()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, 0.0));
        if let Some(allowable) = allowable.filter(|_| peak.1 > 0.0) {
            let ratio = allowable / peak.1;
            let margin = margin_of(ratio, settings.factor_of_safety);
            if margin < eval.margin {
                eval = Eval {
                    margin,
                    ratio,
                    index: 1.0 / ratio,
                    ply: peak.0 as u32 + 1,
                    mode: "Interlaminar shear",
                    place: "Through thickness",
                };
            }
        }
        if let Some(t) = trail {
            t.head("Loads");
            t.text(
                "Output set",
                format!("{set} {}", crate::entity::set_name(r)),
            );
            t.text("Stresses from", Route::Plies.describe());
            t.head("Plies (solver stresses in material axes)");
            for (p, layer) in strength.plies.iter().zip(&laminate.plies) {
                let k = p.ply + 1;
                let stress = stresses.get(p.ply).copied().unwrap_or_default();
                t.text(
                    format!("Ply {k}"),
                    format!(
                        "angle {} deg, t = {}",
                        num(layer.def.angle),
                        num(layer.def.thickness)
                    ),
                );
                t.list(format!("Ply {k} stress 1, 2, 12"), &stress);
                t.num(format!("Ply {k} failure index"), p.result.failure_index);
                t.num(format!("Ply {k} strength ratio"), p.result.strength_ratio);
                t.text(format!("Ply {k} mode"), mode_name(p.result.mode));
            }
            let st = &c.strengths;
            t.head("Critical ply allowables (after knock-down)");
            t.list("Xt, Xc, Yt, Yc, S", &[st.xt, st.xc, st.yt, st.yc, st.s]);
            t.head("Interlaminar shear");
            t.num("Largest transverse shear stress of a ply", peak.1);
            match allowable {
                Some(a) => t.num("Allowable (after knock-down)", a),
                None => t.text("Allowable", "not checked"),
            }
            t.head("Result");
            t.num("Factor of safety x fitting factor", self.factor);
            t.num("First ply strength ratio", c.strength_ratio);
            t.num("Margin of safety", eval.margin);
            t.text(
                "Governing",
                format!("{}, ply {}, {}", eval.mode, eval.ply, eval.place),
            );
        }
        Ok(eval)
    }
}
