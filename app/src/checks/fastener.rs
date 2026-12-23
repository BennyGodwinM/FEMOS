//! Fasteners modelled as spring, bush, bar or rod elements: shear-tension
//! interaction, pull-through and bearing, optionally with the group total
//! redistributed as a rigid plate.

use super::geometry::{cross, dot, sub, Geometry};
use super::{value, CheckDef, Eval, Evaluator, Field, Inputs, Picked, Trail};
use sf_joints::boltgroup::{solve_bolt_group, GroupFastener, GroupLoad};
use sf_joints::fastener::{check_fastener, FastenerAllowables, FastenerLoads};
use sf_joints::hole::bearing;
use sf_joints::Factors;
use sf_model::results::names;
use sf_model::{ElementExtra, ElementKind, Id, Location, Model, ResultSet, V3};
use std::collections::{BTreeMap, BTreeSet};

pub const AXES: &[&str] = &["X", "Y", "Z"];
const LOADS: &[&str] = &["Element forces", "Group total redistributed (rigid plate)"];
const BUSH: [&str; 3] = ["Bush X Force", "Bush Y Force", "Bush Z Force"];

/// The crate's default interaction exponents, as text.
fn exponents() -> (String, String) {
    let a = sf_joints::fastener::FastenerAllowables::new(1.0, 1.0);
    (a.shear_exponent.to_string(), a.tension_exponent.to_string())
}

pub fn fields(def: &CheckDef) -> Vec<Field> {
    let on = |key: &str| def.values.get(key).map(String::as_str) == Some("yes");
    let mut f = vec![
        Field::choice(
            "Loads",
            "axis",
            "Fastener axis (bush: element axis; spring: global)",
            AXES,
        ),
        Field::choice("Loads", "loads", "Fastener loads", LOADS),
        Field::number(
            "Allowables",
            "shear_allow",
            "Shear allowable of one fastener",
            "",
        ),
        Field::number(
            "Allowables",
            "tension_allow",
            "Tension allowable of one fastener",
            "",
        ),
        Field::number(
            "Allowables",
            "pull_through",
            "Pull-through allowable (blank: not checked)",
            "",
        ),
        Field::number("Interaction", "m", "Exponent on shear ratio", exponents().0),
        Field::number(
            "Interaction",
            "n",
            "Exponent on tension ratio",
            exponents().1,
        ),
        Field::number("Factors", "fs", "Factor of safety", ""),
        Field::number("Factors", "fitting", "Fitting factor", ""),
        Field::flag("Bearing", "bearing", "Check bearing in the sheet", false),
    ];
    if on("bearing") {
        f.extend([
            Field::number("Bearing", "diameter", "Hole diameter", ""),
            Field::number("Bearing", "thickness", "Sheet thickness", ""),
            Field::number("Bearing", "bearing_allow", "Bearing allowable", ""),
        ]);
    }
    f
}

/// One physical fastener: the element that names it, and the springs that
/// share its nodes.
struct Unit {
    members: Vec<Id>,
}

/// Components along the group's or the element's own directions.
#[derive(Clone, Copy, Default)]
struct Force {
    shear: [f64; 2],
    tension: f64,
}

pub struct Fastener {
    model: Model,
    geometry: Geometry,
    units: BTreeMap<Id, Unit>,
    /// Element id to the unit it belongs to.
    unit_of: BTreeMap<Id, Id>,
    axis: usize,
    group: bool,
    allow: FastenerAllowables,
    factors: Factors,
    bearing: Option<(f64, f64, f64)>,
    /// Rigid-plate shares of each output set.
    shares: BTreeMap<u32, BTreeMap<Id, Force>>,
    warnings: BTreeSet<String>,
}

pub fn prepare(def: &CheckDef, model: &Model, inputs: &Inputs) -> Result<Fastener, String> {
    let Picked { elements, .. } = def.selection.resolve(model)?;
    let total = elements.len();
    let mut units: BTreeMap<Id, Unit> = BTreeMap::new();
    let mut springs: BTreeMap<Vec<Id>, Id> = BTreeMap::new();
    let mut unit_of = BTreeMap::new();
    let mut used = 0;
    for id in elements {
        let Some(e) = model.elements.get(&id) else {
            continue;
        };
        let owner = match e.kind {
            ElementKind::Spring => {
                let mut nodes = e.nodes.clone();
                nodes.sort_unstable();
                *springs.entry(nodes).or_insert(id)
            }
            ElementKind::Bush | ElementKind::Bar | ElementKind::Beam | ElementKind::Rod => id,
            _ => continue,
        };
        used += 1;
        units
            .entry(owner)
            .or_insert_with(|| Unit {
                members: Vec::new(),
            })
            .members
            .push(id);
        unit_of.insert(id, owner);
    }
    if units.is_empty() {
        return Err(
            "the selection holds no spring, bush, bar or rod elements to treat as fasteners".into(),
        );
    }
    let mut warnings = BTreeSet::new();
    if used < total {
        warnings.insert(format!("{} selected element(s) are not spring, bush, bar or rod elements and are not fasteners.", total - used));
    }
    let mut allow = FastenerAllowables::new(
        inputs.positive("shear_allow")?,
        inputs.positive("tension_allow")?,
    );
    allow.pull_through = inputs.opt_positive("pull_through")?;
    allow.shear_exponent = inputs.positive("m")?;
    allow.tension_exponent = inputs.positive("n")?;
    let factors = Factors {
        safety: inputs.positive("fs")?,
        fitting: inputs.positive("fitting")?,
    };
    let bearing = if inputs.flag("bearing") {
        Some((
            inputs.positive("diameter")?,
            inputs.positive("thickness")?,
            inputs.positive("bearing_allow")?,
        ))
    } else {
        None
    };
    warnings.insert(
        "The interaction exponents have no source that was read; confirm them against the governing design manual. No prying or contact is modelled.".into(),
    );
    let group = inputs.text("loads") == LOADS[1];
    if group {
        warnings.insert(
            "Rigid-plate redistribution assumes every fastener has the same element axes and equal stiffness, and lies in one faying plane.".into(),
        );
    }
    Ok(Fastener {
        geometry: Geometry::new(model),
        model: model.clone(),
        units,
        unit_of,
        axis: AXES
            .iter()
            .position(|a| *a == inputs.text("axis"))
            .unwrap_or(0),
        group,
        allow,
        factors,
        bearing,
        shares: BTreeMap::new(),
        warnings,
    })
}

impl Fastener {
    /// The forces of one fastener in its own axes.
    fn force(&mut self, r: &ResultSet, unit: Id) -> Result<Force, String> {
        let members = &self.units.get(&unit).ok_or("not a fastener")?.members;
        let mut f = Force::default();
        // The two directions across the axis, in order.
        let across = [(self.axis + 1) % 3, (self.axis + 2) % 3];
        for &id in members {
            let e = self
                .model
                .elements
                .get(&id)
                .ok_or("the element is not in the model")?;
            match e.kind {
                ElementKind::Bush => {
                    let mut v = [0.0; 3];
                    for (x, name) in v.iter_mut().zip(BUSH) {
                        *x = value(r, name, id)?;
                    }
                    f.tension += v[self.axis];
                    f.shear[0] += v[across[0]];
                    f.shear[1] += v[across[1]];
                }
                ElementKind::Bar | ElementKind::Beam => {
                    f.tension += value(r, names::BAR_AXIAL_FORCE, id)?;
                    f.shear[0] += value(r, names::BAR_SHEAR_1, id)?;
                    f.shear[1] += value(r, names::BAR_SHEAR_2, id)?;
                }
                ElementKind::Rod => {
                    f.tension += value(r, names::ROD_AXIAL_FORCE, id)?;
                    self.warnings.insert(
                        "Rod elements carry no shear: only their tension is checked.".into(),
                    );
                }
                ElementKind::Spring => {
                    let dof = match e.extra {
                        ElementExtra::Spring { dof_a, .. } => dof_a,
                        _ => 0,
                    };
                    let v = value(r, names::SPRING_FORCE, id)?;
                    match dof {
                        1..=3 => {
                            let d = usize::from(dof) - 1;
                            if d == self.axis {
                                f.tension += v;
                            } else {
                                f.shear[usize::from(d != across[0])] += v;
                            }
                        }
                        4..=6 => {}
                        _ => {
                            return Err(
                                "a spring with no direction cannot be split into shear and tension"
                                    .into(),
                            )
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(f)
    }

    /// Global directions of shear 1, shear 2 and tension, taken from the first
    /// fastener.
    fn group_axes(&mut self) -> Result<[V3; 3], String> {
        let (&first, _) = self.units.iter().next().ok_or("there are no fasteners")?;
        let e = self
            .model
            .elements
            .get(&first)
            .ok_or("the element is not in the model")?;
        let unit = |i: usize| std::array::from_fn(|k| f64::from(u8::from(k == i)));
        let across = [(self.axis + 1) % 3, (self.axis + 2) % 3];
        if e.kind == ElementKind::Spring {
            return Ok([unit(across[0]), unit(across[1]), unit(self.axis)]);
        }
        let axes = self.geometry.line_axes(e).unwrap_or_else(|| {
            self.warnings.insert(
                "The first fastener's element axes are not defined by its nodes: the global axes were used for the group.".into(),
            );
            [unit(0), unit(1), unit(2)]
        });
        Ok(match e.kind {
            ElementKind::Bush => [axes[across[0]], axes[across[1]], axes[self.axis]],
            // Bar plane 1 is element y, plane 2 element z, axial element x.
            _ => [axes[1], axes[2], axes[0]],
        })
    }

    fn redistribute(&mut self, r: &ResultSet) -> Result<BTreeMap<Id, Force>, String> {
        let [e1, e2, et] = self.group_axes()?;
        let ids: Vec<Id> = self.units.keys().copied().collect();
        let mut at = Vec::new();
        let mut forces = Vec::new();
        for &id in &ids {
            let e = self
                .model
                .elements
                .get(&id)
                .ok_or("the element is not in the model")?;
            let p: Vec<V3> = e
                .nodes
                .iter()
                .filter_map(|n| self.geometry.positions.get(n).copied())
                .collect();
            if p.is_empty() {
                return Err(format!("fastener {id} has no positioned node"));
            }
            let n = p.len() as f64;
            let mid: V3 = std::array::from_fn(|k| p.iter().map(|v| v[k]).sum::<f64>() / n);
            at.push(mid);
            forces.push(
                self.force(r, id)
                    .map_err(|w| format!("fastener {id}: {w}"))?,
            );
        }
        let flat: Vec<[f64; 2]> = at.iter().map(|p| [dot(*p, e1), dot(*p, e2)]).collect();
        let count = flat.len() as f64;
        let centre = [
            flat.iter().map(|p| p[0]).sum::<f64>() / count,
            flat.iter().map(|p| p[1]).sum::<f64>() / count,
        ];
        let height: Vec<f64> = at.iter().map(|p| dot(*p, cross(e1, e2))).collect();
        let spread = height.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - height.iter().copied().fold(f64::INFINITY, f64::min);
        let size = at
            .iter()
            .map(|p| dot(sub(*p, at[0]), sub(*p, at[0])).sqrt())
            .fold(0.0, f64::max);
        if spread > 0.01 * size {
            self.warnings.insert(
                "The fasteners do not lie in one plane: they were projected onto the faying plane."
                    .into(),
            );
        }
        let mut load = GroupLoad {
            point: [centre[0], centre[1], 0.0],
            ..GroupLoad::default()
        };
        for (p, f) in flat.iter().zip(&forces) {
            let arm = [p[0] - centre[0], p[1] - centre[1]];
            let v = [f.shear[0], f.shear[1], f.tension];
            for k in 0..3 {
                load.force[k] += v[k];
            }
            load.moment[0] += arm[1] * v[2];
            load.moment[1] -= arm[0] * v[2];
            load.moment[2] += arm[0] * v[1] - arm[1] * v[0];
        }
        if dot(cross(e1, e2), et) < 0.0 {
            self.warnings
                .insert("The group axes are left-handed; check the fastener axis choice.".into());
        }
        let pattern: Vec<GroupFastener> = flat
            .iter()
            .map(|p| GroupFastener::new(p[0], p[1]))
            .collect();
        let g = solve_bolt_group(&pattern, &load).map_err(|e| e.to_string())?;
        Ok(ids
            .iter()
            .zip(&g.shares)
            .map(|(&id, s)| {
                (
                    id,
                    Force {
                        shear: s.shear,
                        tension: s.tension,
                    },
                )
            })
            .collect())
    }
}

impl Evaluator for Fastener {
    fn entities(&mut self, set: u32, r: &ResultSet) -> Result<(Location, Vec<Id>), String> {
        let has = [
            BUSH[0],
            names::BAR_AXIAL_FORCE,
            names::ROD_AXIAL_FORCE,
            names::SPRING_FORCE,
        ]
        .iter()
        .any(|n| r.vector(n).is_some());
        if !has {
            return Err("it holds no bush, bar, rod or spring forces".into());
        }
        if self.group {
            let shares = self.redistribute(r)?;
            self.shares.insert(set, shares);
        }
        Ok((Location::Element, self.unit_of.keys().copied().collect()))
    }

    fn eval(
        &mut self,
        set: u32,
        r: &ResultSet,
        id: Id,
        trail: Option<&mut Trail>,
    ) -> Result<Eval, String> {
        let unit = *self.unit_of.get(&id).ok_or("not a fastener")?;
        let own = self.force(r, unit)?;
        let used = if self.group {
            *self
                .shares
                .get(&set)
                .and_then(|s| s.get(&unit))
                .ok_or("no share for this fastener")?
        } else {
            own
        };
        let loads = FastenerLoads {
            shear: used.shear,
            tension: used.tension,
        };
        let c = check_fastener(&loads, &self.allow, self.factors).map_err(|e| e.to_string())?;
        let factor = self.factors.safety * self.factors.fitting;
        let mut margin = c.margin.unwrap_or(f64::INFINITY);
        let mut ratio = c.strength_ratio.map_or(f64::INFINITY, |s| s * factor);
        let (rs, rt) = (
            c.shear_resultant / self.allow.shear,
            c.tension / self.allow.tension,
        );
        let mut index = rs.powf(self.allow.shear_exponent) + rt.powf(self.allow.tension_exponent);
        let mut mode = match (rs > 0.0, rt > 0.0) {
            (true, true) => "Shear-tension interaction",
            (true, false) => "Shear",
            (false, true) => "Tension",
            _ => "Unloaded",
        };
        if let Some(m) = c.pull_through_margin.filter(|m| *m < margin) {
            (margin, ratio, mode) = (m, (m + 1.0) * factor, "Pull-through");
            index = c.tension / self.allow.pull_through.unwrap_or(f64::INFINITY);
        }
        let mut bear = None;
        if let Some((d, t, allowable)) = self.bearing {
            let b = bearing(c.shear_resultant, d, t, allowable, self.factors)
                .map_err(|e| e.to_string())?;
            if let Some(m) = b.margin.filter(|m| *m < margin) {
                (margin, ratio, mode) = (m, (m + 1.0) * factor, "Bearing");
                index = b.stress / allowable;
            }
            bear = Some(b);
        }
        if let Some(t) = trail {
            t.head("Loads");
            t.text(
                "Output set",
                format!("{set} {}", crate::entity::set_name(r)),
            );
            let members = self
                .units
                .get(&unit)
                .map(|u| u.members.clone())
                .unwrap_or_default();
            t.text(
                "Elements of this fastener",
                members
                    .iter()
                    .map(Id::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            t.list(
                "Element shear 1, shear 2, tension",
                &[own.shear[0], own.shear[1], own.tension],
            );
            if self.group {
                t.list(
                    "Rigid-plate share: shear 1, shear 2, tension",
                    &[used.shear[0], used.shear[1], used.tension],
                );
            }
            t.num("Shear resultant", c.shear_resultant);
            t.num("Tension (compression taken as zero)", c.tension);
            t.head("Fastener");
            t.num("Factor of safety x fitting factor", c.load_factor);
            t.num("Factored shear", c.factored_shear);
            t.num("Factored tension", c.factored_tension);
            t.num("Shear allowable", self.allow.shear);
            t.num("Tension allowable", self.allow.tension);
            t.num("Shear ratio Rs", c.shear_ratio);
            t.num("Tension ratio Rt", c.tension_ratio);
            t.num("Interaction Rs^m + Rt^n", c.interaction);
            if let Some(m) = c.margin {
                t.num("Interaction margin", m);
            }
            if let Some(m) = c.pull_through_margin {
                t.num("Pull-through margin", m);
            }
            if let Some(b) = bear {
                t.head("Bearing");
                t.num("Bearing area d t", b.area);
                t.num("Bearing stress", b.stress);
                t.num("Factored bearing stress", b.factored_stress);
                t.num("Bearing allowable", b.allowable);
                if let Some(m) = b.margin {
                    t.num("Bearing margin", m);
                }
            }
            t.head("Result");
            t.num("Margin of safety", margin);
            t.text("Governing", mode);
        }
        Ok(Eval {
            margin,
            ratio,
            index,
            ply: 0,
            mode,
            place: "Fastener",
        })
    }

    fn warnings(&self) -> Vec<String> {
        self.warnings.iter().cloned().collect()
    }
}
