//! Static margins of isotropic shells (both faces) and solids from their
//! stresses.

use super::format_number as num;
use super::{element, value, CheckDef, Eval, Evaluator, Field, Inputs, Picked, Trail};
use sf_metallic::strength::{
    check_static, Allowables, Criterion, StaticCheck, StrengthFactors, StressState,
};
use sf_model::results::names;
use sf_model::topology::Shape;
use sf_model::{Id, Location, MaterialData, Model, PropertyData, ResultSet};
use std::collections::{BTreeMap, BTreeSet};

pub const CRITERIA: &[&str] = &[
    "Von Mises",
    "Tresca",
    "Max principal",
    "Max absolute principal",
];

fn criterion(name: &str) -> Criterion {
    match name {
        "Tresca" => Criterion::Tresca,
        "Max principal" => Criterion::MaxPrincipal,
        "Max absolute principal" => Criterion::MaxAbsPrincipal,
        _ => Criterion::VonMises,
    }
}

/// The isotropic material of a shell or solid element, if it has one.
fn isotropic_material(model: &Model, id: Id) -> Option<Id> {
    let e = model.elements.get(&id)?;
    if !matches!(e.kind.shape(), Shape::Surface | Shape::Solid) {
        return None;
    }
    let mid = match &model.properties.get(&e.pid)?.data {
        PropertyData::Shell { mid, .. }
        | PropertyData::Solid { mid, .. }
        | PropertyData::Shear { mid, .. } => *mid,
        _ => return None,
    };
    matches!(
        model.materials.get(&mid)?.data,
        MaterialData::Isotropic { .. }
    )
    .then_some(mid)
}

/// The material's tension allowable, if it carries one.
fn tension_allowable(model: &Model, mid: Id) -> Option<f64> {
    match model.materials.get(&mid)?.data {
        MaterialData::Isotropic {
            allowables: [t, ..],
            ..
        } if t != 0.0 => Some(t.abs()),
        _ => None,
    }
}

pub fn fields(def: &CheckDef, model: &Model) -> Vec<Field> {
    let on = |key: &str| def.values.get(key).map(String::as_str) != Some("no");
    let mut f = vec![
        Field::choice("Criterion", "criterion", "Stress compared", CRITERIA),
        Field::flag("Criterion", "check_yield", "Margin against yield", true),
        Field::flag(
            "Criterion",
            "check_ultimate",
            "Margin against ultimate",
            true,
        ),
    ];
    if on("check_yield") {
        f.push(Field::number("Allowables", "yield", "Yield strength", ""));
    }
    if on("check_ultimate") {
        let given: BTreeSet<String> = def
            .selection
            .resolve(model)
            .ok()
            .into_iter()
            .flat_map(|p| p.elements)
            .filter_map(|e| isotropic_material(model, e))
            .collect::<BTreeSet<Id>>()
            .into_iter()
            .map(|m| tension_allowable(model, m).map_or_else(|| "?".into(), num))
            .collect();
        let mut field = Field::number(
            "Allowables",
            "ultimate",
            "Ultimate strength (blank: material)",
            "",
        );
        field.from_model = (!given.is_empty() && !given.contains("?"))
            .then(|| given.into_iter().collect::<Vec<_>>().join(" / "));
        f.push(field);
    }
    if on("check_yield") {
        f.push(Field::number(
            "Factors",
            "fs_yield",
            "Limit (yield) factor",
            "",
        ));
    }
    if on("check_ultimate") {
        f.push(Field::number(
            "Factors",
            "fs_ultimate",
            "Ultimate factor",
            "",
        ));
    }
    f.push(Field::number("Factors", "fitting", "Fitting factor", ""));
    f.push(Field::number("Factors", "casting", "Casting factor", ""));
    f
}

/// Where the six stress components of one surface are.
struct Source {
    face: &'static str,
    /// Vector names of xx, yy, zz, xy, yz, zx; empty where not printed.
    names: [String; 6],
}

pub struct Isotropic {
    model: Model,
    criterion: Criterion,
    yield_strength: Option<f64>,
    /// Ultimate strength by material id.
    ultimate: Option<BTreeMap<Id, f64>>,
    factors: StrengthFactors,
    elements: BTreeSet<Id>,
    picked_nodes: BTreeSet<Id>,
    /// Materials of the checked elements at each node.
    at_node: BTreeMap<Id, BTreeSet<Id>>,
    sources: BTreeMap<u32, (Location, Vec<Source>)>,
    warnings: Vec<String>,
}

pub fn prepare(def: &CheckDef, model: &Model, inputs: &Inputs) -> Result<Isotropic, String> {
    let Picked { elements, nodes } = def.selection.resolve(model)?;
    let total = elements.len();
    let elements: BTreeSet<Id> = elements
        .into_iter()
        .filter(|e| isotropic_material(model, *e).is_some())
        .collect();
    if elements.is_empty() {
        return Err(
            "no element of the selection is a shell or solid with an isotropic material".into(),
        );
    }
    let mut warnings = Vec::new();
    if elements.len() < total {
        warnings.push(format!(
            "{} selected element(s) are not isotropic shells or solids and are not part of this check.",
            total - elements.len()
        ));
    }
    let (on_yield, on_ultimate) = (inputs.flag("check_yield"), inputs.flag("check_ultimate"));
    if !on_yield && !on_ultimate {
        return Err("neither the yield nor the ultimate margin is switched on".into());
    }
    let yield_strength = if on_yield {
        Some(inputs.positive("yield")?)
    } else {
        None
    };
    let mids: BTreeSet<Id> = elements
        .iter()
        .filter_map(|e| isotropic_material(model, *e))
        .collect();
    let ultimate = if on_ultimate {
        let typed = inputs.opt_positive("ultimate")?;
        let mut map = BTreeMap::new();
        for &mid in &mids {
            let v = typed.or_else(|| tension_allowable(model, mid)).ok_or_else(|| {
                format!("Ultimate strength is missing: material {mid} carries no tension allowable and none is entered in the check")
            })?;
            map.insert(mid, v);
        }
        Some(map)
    } else {
        None
    };
    let factors = StrengthFactors {
        yield_factor: if on_yield {
            inputs.positive("fs_yield")?
        } else {
            1.0
        },
        ultimate_factor: if on_ultimate {
            inputs.positive("fs_ultimate")?
        } else {
            1.0
        },
        fitting: inputs.positive("fitting")?,
        casting: inputs.positive("casting")?,
    };
    let mut at_node: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    for &id in &elements {
        let (Some(e), Some(mid)) = (model.elements.get(&id), isotropic_material(model, id)) else {
            continue;
        };
        for &n in &e.nodes {
            at_node.entry(n).or_default().insert(mid);
        }
    }
    Ok(Isotropic {
        criterion: criterion(inputs.text("criterion")),
        model: model.clone(),
        yield_strength,
        ultimate,
        factors,
        elements,
        picked_nodes: nodes,
        at_node,
        sources: BTreeMap::new(),
        warnings,
    })
}

/// The stress vector families a set holds: MYSTRAN element values or CalculiX
/// global tensors.
fn sources(r: &ResultSet) -> Vec<Source> {
    let mut out = Vec::new();
    let solid: [String; 6] = [
        names::X_NORMAL_STRESS,
        names::Y_NORMAL_STRESS,
        names::Z_NORMAL_STRESS,
        names::XY_SHEAR_STRESS,
        names::YZ_SHEAR_STRESS,
        names::ZX_SHEAR_STRESS,
    ]
    .map(names::solid);
    for (face, label) in [("Top", "Top face (+z)"), ("Bot", "Bottom face (-z)")] {
        let plane = [
            names::X_NORMAL_STRESS,
            names::Y_NORMAL_STRESS,
            "",
            names::XY_SHEAR_STRESS,
            "",
            "",
        ]
        .map(|w| {
            if w.is_empty() {
                String::new()
            } else {
                names::plate(face, w)
            }
        });
        let global = [
            "XX Stress",
            "YY Stress",
            "ZZ Stress",
            "XY Stress",
            "YZ Stress",
            "ZX Stress",
        ]
        .map(|w| names::plate(face, &format!("Global {w}")));
        if r.vector(&plane[0]).is_some() {
            out.push(Source {
                face: label,
                names: plane,
            });
        } else if r.vector(&global[0]).is_some() {
            out.push(Source {
                face: label,
                names: global,
            });
        }
    }
    if r.vector(&solid[0]).is_some() {
        out.push(Source {
            face: "Solid",
            names: solid,
        });
    }
    out
}

impl Isotropic {
    fn allowables(&self, mid: Id) -> Allowables {
        let ultimate = self.ultimate.as_ref().and_then(|u| u.get(&mid).copied());
        // The margin of the switched-off side is discarded, so any positive value does.
        Allowables {
            yield_strength: self.yield_strength.or(ultimate).unwrap_or(1.0),
            ultimate_strength: ultimate.or(self.yield_strength).unwrap_or(1.0),
        }
    }

    /// (margin, strength ratio, index, mode) of one stress state.
    fn margins(&self, c: &StaticCheck, a: &Allowables) -> (f64, f64, f64, &'static str) {
        let mut worst = (f64::INFINITY, f64::INFINITY, 0.0, "Unloaded");
        for (on, margin, allowable, factored, name) in [
            (
                self.yield_strength.is_some(),
                c.yield_margin,
                a.yield_strength,
                c.factored_yield_stress,
                "Yield",
            ),
            (
                self.ultimate.is_some(),
                c.ultimate_margin,
                a.ultimate_strength,
                c.factored_ultimate_stress,
                "Ultimate",
            ),
        ] {
            if !on {
                continue;
            }
            let index = c.stress / allowable;
            worst.2 = f64::max(worst.2, index);
            if let Some(m) = margin {
                if m < worst.0 {
                    let factor = if c.stress > 0.0 {
                        factored / c.stress
                    } else {
                        1.0
                    };
                    worst = (m, (m + 1.0) * factor, worst.2, name);
                }
            }
        }
        worst
    }
}

impl Evaluator for Isotropic {
    fn entities(&mut self, set: u32, r: &ResultSet) -> Result<(Location, Vec<Id>), String> {
        let found = sources(r);
        let Some(first) = found.first() else {
            return Err("it holds no shell face or solid stresses".into());
        };
        let location = r
            .vector(&first.names[0])
            .map(|v| v.location)
            .unwrap_or(Location::Element);
        let mut ids = BTreeSet::new();
        for s in &found {
            if let Some(v) = r.vector(&s.names[0]).filter(|v| v.location == location) {
                ids.extend(v.ids.iter().copied().filter(|id| match location {
                    Location::Element => self.elements.contains(id),
                    Location::Node => {
                        self.picked_nodes.contains(id) && self.at_node.contains_key(id)
                    }
                }));
            }
        }
        // Elements that should have a stress but have none are reported.
        if location == Location::Element {
            ids.extend(self.elements.iter().copied());
        }
        let ids: Vec<Id> = ids.into_iter().collect();
        self.sources.insert(set, (location, found));
        if ids.is_empty() {
            return Err("none of the selected entities has stresses in it".into());
        }
        Ok((location, ids))
    }

    fn eval(
        &mut self,
        set: u32,
        r: &ResultSet,
        id: Id,
        mut trail: Option<&mut Trail>,
    ) -> Result<Eval, String> {
        let (location, sources) = self
            .sources
            .get(&set)
            .ok_or("the output set was not prepared")?;
        let mids: Vec<Id> = match location {
            Location::Element => {
                element(&self.model, id)?;
                isotropic_material(&self.model, id).into_iter().collect()
            }
            Location::Node => self
                .at_node
                .get(&id)
                .into_iter()
                .flatten()
                .copied()
                .collect(),
        };
        if let Some(t) = trail.as_deref_mut() {
            t.head("Stresses");
            t.text(
                "Output set",
                format!("{set} {}", crate::entity::set_name(r)),
            );
        }
        let mut best: Option<(Eval, StaticCheck, Id)> = None;
        for s in sources {
            // A source this entity has no value in does not apply to it.
            if r.vector(&s.names[0]).and_then(|v| v.get(id)).is_none() {
                continue;
            }
            let mut c = [0.0; 6];
            for (v, name) in c.iter_mut().zip(&s.names) {
                if !name.is_empty() {
                    *v = value(r, name, id)?;
                }
            }
            let state = StressState {
                xx: c[0],
                yy: c[1],
                zz: c[2],
                xy: c[3],
                yz: c[4],
                zx: c[5],
            };
            for &mid in &mids {
                let allow = self.allowables(mid);
                let check = check_static(&state, &allow, &self.factors, self.criterion)
                    .map_err(|e| e.to_string())?;
                let (margin, ratio, index, mode) = self.margins(&check, &allow);
                if let Some(t) = trail.as_deref_mut() {
                    t.list(format!("{}: sxx, syy, szz, sxy, syz, szx", s.face), &c);
                    t.list(
                        format!("{}: principal stresses", s.face),
                        &check.invariants.principal,
                    );
                    t.num(format!("{}: von Mises", s.face), check.invariants.von_mises);
                    t.num(format!("{}: stress compared", s.face), check.stress);
                    if let Some(m) = check.yield_margin.filter(|_| self.yield_strength.is_some()) {
                        t.num(format!("{}: yield margin", s.face), m);
                    }
                    if let Some(m) = check.ultimate_margin.filter(|_| self.ultimate.is_some()) {
                        t.num(format!("{}: ultimate margin", s.face), m);
                    }
                }
                let eval = Eval {
                    margin,
                    ratio,
                    index,
                    ply: 0,
                    mode,
                    place: s.face,
                };
                if best.is_none_or(|(b, ..)| {
                    margin < b.margin || (margin == b.margin && index > b.index)
                }) {
                    best = Some((eval, check, mid));
                }
            }
        }
        let (eval, check, mid) = best.ok_or("no stresses in this output set")?;
        if let Some(t) = trail {
            let a = self.allowables(mid);
            t.head("Result");
            t.num("Material", f64::from(mid));
            if self.yield_strength.is_some() {
                t.num("Yield strength", a.yield_strength);
                t.num("Factored yield stress", check.factored_yield_stress);
            }
            if self.ultimate.is_some() {
                t.num("Ultimate strength", a.ultimate_strength);
                t.num("Factored ultimate stress", check.factored_ultimate_stress);
            }
            t.num("Margin of safety", eval.margin);
            t.text("Governing", format!("{}, {}", eval.mode, eval.place));
        }
        Ok(eval)
    }

    fn warnings(&self) -> Vec<String> {
        let mut w = self.warnings.clone();
        match self.sources.values().next().map(|s| s.0) {
            Some(Location::Element) => w.push(
                "Stresses are the solver's element-centre values: the peak at an edge or a corner of an element is higher than what is checked.".into(),
            ),
            Some(Location::Node) => w.push(
                "Stresses are nodal values averaged by the solver reader across adjoining elements.".into(),
            ),
            None => {}
        }
        w
    }
}
