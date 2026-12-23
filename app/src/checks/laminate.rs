//! Ply failure, interlaminar shear and interlaminar tension of laminate shell
//! elements from their force and moment resultants.

use super::geometry::Geometry;
use super::{
    element, format_number as num, margin_of, value, CheckDef, Eval, Evaluator, Field, Inputs,
    Picked, Trail,
};
use sf_laminate::{
    analyze_element, analyze_element_strains, check_corner, BridgeOptions, Criterion, CurvedBeam,
    FailureMode, FailureSettings, GoverningCheck, InterlaminarAllowables, MomentPlane, MomentSign,
    PlyLocation, ShellResultants, Strengths,
};
use sf_model::{Id, Location, MaterialData, Model, PropertyData, ResultSet};
use std::collections::BTreeMap;
use std::collections::BTreeSet;

mod routes;
use routes::{Route, SOURCES};

pub const CRITERIA: &[&str] = &[
    "Max stress",
    "Max strain",
    "Tsai-Hill",
    "Tsai-Wu",
    "Hoffman",
    "Hashin",
];
pub const MOMENT_SIGNS: &[&str] = &[
    "From the solver",
    "Positive M: +z face in tension",
    "Positive M: +z face in compression",
];
const PLANES: &[&str] = &["Reference plane", "Laminate mid-plane"];
const DIRECTIONS: &[&str] = &["Element X", "Element Y"];
const FACES: &[&str] = &["Top (+z)", "Bottom (-z)"];
const STRENGTH_KEYS: [(&str, &str); 5] = [
    ("xt", "Xt, tension along fibre"),
    ("xc", "Xc, compression along fibre"),
    ("yt", "Yt, tension across fibre"),
    ("yc", "Yc, compression across fibre"),
    ("s", "S, in-plane shear"),
];
const MEMBRANE: [&str; 3] = [
    "Plate X Membrane Force",
    "Plate Y Membrane Force",
    "Plate XY Membrane Force",
];
const MOMENT: [&str; 3] = ["Plate X Moment", "Plate Y Moment", "Plate XY Moment"];
const SHEAR: [&str; 2] = ["Plate XZ Shear Force", "Plate YZ Shear Force"];

fn criterion(name: &str) -> Criterion {
    match name {
        "Max strain" => Criterion::MaxStrain,
        "Tsai-Hill" => Criterion::TsaiHill,
        "Tsai-Wu" => Criterion::TsaiWu,
        "Hoffman" => Criterion::Hoffman,
        "Hashin" => Criterion::Hashin,
        _ => Criterion::MaxStress,
    }
}

fn mode_name(m: FailureMode) -> &'static str {
    match m {
        FailureMode::FibreTension => "Fibre tension",
        FailureMode::FibreCompression => "Fibre compression",
        FailureMode::MatrixTension => "Matrix tension",
        FailureMode::MatrixCompression => "Matrix compression",
        FailureMode::Shear => "In-plane shear",
    }
}

fn place_name(p: PlyLocation) -> &'static str {
    match p {
        PlyLocation::Bottom => "Ply bottom",
        PlyLocation::Middle => "Ply middle",
        PlyLocation::Top => "Ply top",
    }
}

fn material_title(model: &Model, mid: Id) -> String {
    model.materials.get(&mid).map_or_else(
        || format!("material {mid}"),
        |_| {
            let title = crate::entity::shown_title(model, crate::entity::Kind::Material, mid);
            format!("material {mid} {title}")
        },
    )
}

/// The allowables the material entity itself carries (0 means not given).
fn material_strengths(data: &MaterialData) -> [f64; 5] {
    match data {
        MaterialData::Orthotropic2d { allowables, .. } => *allowables,
        MaterialData::Isotropic {
            allowables: [t, c, s],
            ..
        } => [*t, *c, *t, *c, *s],
        _ => [0.0; 5],
    }
}

/// Ply materials of the laminate properties used in the selection.
fn ply_materials(def: &CheckDef, model: &Model) -> BTreeSet<Id> {
    let Ok(picked) = def.selection.resolve(model) else {
        return BTreeSet::new();
    };
    let properties: BTreeSet<Id> = picked
        .elements
        .iter()
        .filter_map(|e| model.elements.get(e))
        .map(|e| e.pid)
        .collect();
    let mut mids = BTreeSet::new();
    for p in properties.iter().filter_map(|p| model.properties.get(p)) {
        if let PropertyData::Laminate { plies, .. } = &p.data {
            mids.extend(plies.iter().map(|p| p.mid));
        }
    }
    mids
}

pub fn fields(def: &CheckDef, model: &Model) -> Vec<Field> {
    let mut f = vec![
        Field::choice("Criterion", "criterion", "Failure criterion", CRITERIA),
        Field::choice("Criterion", "source", "Ply stresses from", SOURCES),
        Field::flag(
            "Criterion",
            "property_theory",
            "Use property failure theory",
            false,
        ),
    ];
    let mut chosen = def
        .values
        .get("criterion")
        .map_or("Max stress", String::as_str)
        .to_string();
    if def.values.get("property_theory").map(String::as_str) == Some("yes") {
        chosen = "any".into();
    }
    if matches!(chosen.as_str(), "Tsai-Wu" | "any") {
        f.push(Field::number(
            "Criterion",
            "f12",
            "Tsai-Wu F12 (blank: F12* rule)",
            "",
        ));
        let f12_star = FailureSettings::new(criterion("Tsai-Wu"))
            .f12_star
            .to_string();
        f.push(Field::number(
            "Criterion",
            "f12_star",
            "Tsai-Wu F12* (normalised)",
            f12_star,
        ));
    }
    if matches!(chosen.as_str(), "Hashin" | "any") {
        let alpha = FailureSettings::new(criterion("Hashin"))
            .hashin_alpha
            .to_string();
        f.push(Field::number(
            "Criterion",
            "hashin_alpha",
            "Hashin shear weight alpha",
            alpha,
        ));
    }
    f.extend([
        Field::number("Factors", "fs", "Factor of safety", ""),
        Field::number("Factors", "fitting", "Fitting factor", ""),
        Field::number("Factors", "knockdown", "Knock-down on all allowables", ""),
        Field::choice(
            "Conventions",
            "moment_sign",
            "Shell moment sign",
            MOMENT_SIGNS,
        ),
        Field::choice("Conventions", "moment_plane", "Moments are about", PLANES),
        Field::number(
            "Conventions",
            "temperature",
            "Element temperature (blank: none)",
            "",
        ),
        Field::flag(
            "Interlaminar shear",
            "ils",
            "Check interlaminar shear",
            true,
        ),
    ]);
    if def.values.get("ils").map(String::as_str) != Some("no") {
        let property: BTreeSet<String> = def
            .selection
            .resolve(model)
            .ok()
            .into_iter()
            .flat_map(|p| p.elements)
            .filter_map(|e| model.elements.get(&e))
            .filter_map(|e| match model.properties.get(&e.pid).map(|p| &p.data) {
                Some(PropertyData::Laminate {
                    allowable_shear, ..
                }) if *allowable_shear != 0.0 => Some(num(*allowable_shear)),
                _ => None,
            })
            .collect();
        let mut field = Field::number(
            "Interlaminar shear",
            "ils_allowable",
            "Interlaminar shear allowable",
            "",
        );
        field.from_model = (property.len() == 1).then(|| property.into_iter().collect());
        f.push(field);
    }
    f.push(Field::flag(
        "Interlaminar tension",
        "ilt",
        "Check a curved corner (ILT)",
        false,
    ));
    if def.values.get("ilt").map(String::as_str) == Some("yes") {
        f.extend([
            Field::number(
                "Interlaminar tension",
                "ilt_ri",
                "Inner radius of the corner",
                "",
            ),
            Field::choice(
                "Interlaminar tension",
                "ilt_dir",
                "Moment that bends the corner",
                DIRECTIONS,
            ),
            Field::choice(
                "Interlaminar tension",
                "ilt_inner",
                "Inner face of the corner",
                FACES,
            ),
            Field::number(
                "Interlaminar tension",
                "ilt_er",
                "Through-thickness modulus Er",
                "",
            ),
            Field::number(
                "Interlaminar tension",
                "ilt_g",
                "Interlaminar shear modulus of the corner",
                "",
            ),
            Field::number(
                "Interlaminar tension",
                "ilt_allow",
                "Interlaminar tension allowable",
                "",
            ),
            Field::number(
                "Interlaminar tension",
                "ilt_ils",
                "Interlaminar shear allowable (corner)",
                "",
            ),
            Field::number(
                "Interlaminar tension",
                "ilt_m",
                "Interaction exponent on tension",
                ilt_defaults().m.to_string(),
            ),
            Field::number(
                "Interlaminar tension",
                "ilt_n",
                "Interaction exponent on shear",
                ilt_defaults().n.to_string(),
            ),
        ]);
    }
    for mid in ply_materials(def, model) {
        let given = model
            .materials
            .get(&mid)
            .map_or([0.0; 5], |m| material_strengths(&m.data));
        for ((key, label), given) in STRENGTH_KEYS.iter().zip(given) {
            let mut field = Field::number(
                "Ply allowables",
                format!("{key}.{mid}"),
                format!("{label}, {}", material_title(model, mid)),
                "",
            );
            field.from_model = (given != 0.0).then(|| num(given.abs()));
            f.push(field);
        }
    }
    f
}

/// The crate's default interlaminar exponents (the strengths given here are not used).
fn ilt_defaults() -> InterlaminarAllowables {
    InterlaminarAllowables::new(1.0, 1.0)
}

struct Ilt {
    ri: f64,
    direction: usize,
    inner_bottom: bool,
    er: f64,
    g: f64,
    allow: InterlaminarAllowables,
}

pub struct Laminate {
    model: Model,
    geometry: Geometry,
    elements: BTreeSet<Id>,
    options: BridgeOptions,
    sign: Option<MomentSign>,
    check_ils: bool,
    ils_input: Option<f64>,
    knockdown: f64,
    factor: f64,
    temperature: Option<f64>,
    ilt: Option<Ilt>,
    warnings: Vec<String>,
    notes: BTreeSet<String>,
    source: String,
    routes: BTreeMap<u32, Route>,
}

pub fn prepare(def: &CheckDef, model: &Model, inputs: &Inputs) -> Result<Laminate, String> {
    let Picked { elements, .. } = def.selection.resolve(model)?;
    let total = elements.len();
    let elements: BTreeSet<Id> = elements
        .into_iter()
        .filter(|e| {
            model.elements.get(e).is_some_and(|e| {
                matches!(
                    model.properties.get(&e.pid).map(|p| &p.data),
                    Some(PropertyData::Laminate { .. })
                )
            })
        })
        .collect();
    if elements.is_empty() {
        return Err("no element of the selection has a laminate property".into());
    }
    let mut warnings = Vec::new();
    if elements.len() < total {
        warnings.push(format!(
            "{} selected element(s) have no laminate property and are not part of this check.",
            total - elements.len()
        ));
    }

    let fs = inputs.positive("fs")?;
    let fitting = inputs.positive("fitting")?;
    let knockdown = inputs.positive("knockdown")?;
    let chosen = criterion(inputs.text("criterion"));
    let mut options = BridgeOptions::new(MomentSign::PositiveTensionTop, chosen);
    options.criterion_from_property = inputs.flag("property_theory");
    options.failure.factor_of_safety = fs * fitting;
    options.failure.knockdown = knockdown;
    if inputs.fields.contains_key("f12") {
        options.failure.f12 = inputs.opt("f12")?;
        options.failure.f12_star = inputs.num("f12_star")?;
    }
    if inputs.fields.contains_key("hashin_alpha") {
        options.failure.hashin_alpha = inputs.num("hashin_alpha")?;
    }
    options.moment_plane = if inputs.text("moment_plane") == PLANES[1] {
        MomentPlane::MidPlane
    } else {
        MomentPlane::Reference
    };

    for mid in ply_materials(def, model) {
        let material = model
            .materials
            .get(&mid)
            .ok_or_else(|| format!("material {mid} used by a ply is not in the model"))?;
        let given = material_strengths(&material.data);
        let mut v = [0.0; 5];
        for (i, (key, label)) in STRENGTH_KEYS.iter().enumerate() {
            v[i] = if given[i] != 0.0 {
                given[i].abs()
            } else {
                match inputs.opt_positive(&format!("{key}.{mid}"))? {
                    Some(x) => x,
                    None => {
                        return Err(format!(
                            "allowable {label} of {} is missing: enter it in the material or in the check",
                            material_title(model, mid)
                        ))
                    }
                }
            };
        }
        let [xt, xc, yt, yc, s] = v;
        options
            .strengths
            .insert(mid, Strengths::new(xt, xc, yt, yc, s));
    }

    let check_ils = inputs.flag("ils");
    let ils_input = if check_ils {
        inputs.opt_positive("ils_allowable")?
    } else {
        None
    };
    if check_ils && ils_input.is_none() {
        let missing = elements
            .iter()
            .filter_map(|e| model.elements.get(e))
            .find_map(|e| match model.properties.get(&e.pid) {
                Some(p) => match &p.data {
                    PropertyData::Laminate {
                        allowable_shear, ..
                    } if *allowable_shear == 0.0 => Some(p.id),
                    _ => None,
                },
                None => None,
            });
        if let Some(pid) = missing {
            return Err(format!(
                "Interlaminar shear allowable is missing: property {pid} gives none; enter it in the check or switch the interlaminar shear check off"
            ));
        }
    }

    let ilt = if inputs.flag("ilt") {
        let mut allow =
            InterlaminarAllowables::new(inputs.positive("ilt_allow")?, inputs.positive("ilt_ils")?);
        allow.m = inputs.positive("ilt_m")?;
        allow.n = inputs.positive("ilt_n")?;
        allow.knockdown = knockdown;
        allow.factor_of_safety = fs * fitting;
        warnings.push(
            "Interlaminar tension uses a curved-beam solution of unit width with the hoop modulus of the laminate; the interaction exponents and the curved-beam formulas are unverified against print (docs/theory/SOURCES.md).".into(),
        );
        Some(Ilt {
            ri: inputs.positive("ilt_ri")?,
            direction: usize::from(inputs.text("ilt_dir") == DIRECTIONS[1]),
            inner_bottom: inputs.text("ilt_inner") == FACES[1],
            er: inputs.positive("ilt_er")?,
            g: inputs.positive("ilt_g")?,
            allow,
        })
    } else {
        None
    };

    match chosen {
        Criterion::Hashin => warnings.push(
            "Hashin: the default S23 = Yc/2 has no source that was read; treat matrix-compression results as unverified.".into(),
        ),
        Criterion::TsaiWu if options.failure.f12.is_none() => warnings.push(format!(
            "Tsai-Wu: the interaction term comes from F12* = {}, which has no test value and no source that was read.",
            num(options.failure.f12_star)
        )),
        _ => {}
    }
    let sign = match inputs.text("moment_sign") {
        t if t == MOMENT_SIGNS[1] => Some(MomentSign::PositiveTensionTop),
        t if t == MOMENT_SIGNS[2] => Some(MomentSign::PositiveCompressionTop),
        _ => None,
    };
    Ok(Laminate {
        geometry: Geometry::new(model),
        model: model.clone(),
        elements,
        options,
        sign,
        check_ils,
        ils_input,
        knockdown,
        factor: fs * fitting,
        temperature: inputs.opt("temperature")?,
        ilt,
        warnings,
        notes: BTreeSet::new(),
        source: inputs.text("source").to_string(),
        routes: BTreeMap::new(),
    })
}

impl Evaluator for Laminate {
    fn entities(&mut self, set: u32, r: &ResultSet) -> Result<(Location, Vec<Id>), String> {
        let route = routes::choose(&self.source, r)?;
        if route != Route::Resultants && self.ilt.is_some() {
            return Err(
                "the curved-corner check needs element force resultants (MYSTRAN ELFORCE on non-composite shells, or typed-in values)".into(),
            );
        }
        self.routes.insert(set, route);
        let ids: Vec<Id> = self
            .elements
            .iter()
            .copied()
            .filter(|&e| self.has(route, r, e))
            .collect();
        if ids.len() < self.elements.len() {
            self.notes.insert(format!(
                "{} laminate element(s) have no results in output set '{}'.",
                self.elements.len() - ids.len(),
                r.title
            ));
        }
        self.notes.insert(format!(
            "Output set '{}': ply stresses from {}.",
            r.title,
            route.describe()
        ));
        match route {
            Route::Plies => {
                self.notes.insert(
                    "The solver reports one station per ply, so ply surfaces, where bending stresses peak, are not evaluated; choose \"Nodal displacements\" to check bottom, middle and top of every ply.".into(),
                );
            }
            Route::Resultants if self.sign.is_none() => {
                self.notes.insert(
                    "Shell moment sign taken from the solver: the results are MYSTRAN-style resultants, which print a positive moment with the +z face in compression. Override it in the check if they came from elsewhere.".into(),
                );
            }
            Route::Displacements if self.check_ils => {
                self.notes.insert(
                    "Interlaminar shear is not checked from displacements: they give no transverse shear force.".into(),
                );
            }
            _ => {}
        }
        if ids.is_empty() {
            return Err("none of the selected elements has results in it".into());
        }
        Ok((Location::Element, ids))
    }

    fn eval(
        &mut self,
        set: u32,
        r: &ResultSet,
        id: Id,
        trail: Option<&mut Trail>,
    ) -> Result<Eval, String> {
        let route = self.routes.get(&set).copied().unwrap_or(Route::Resultants);
        if route == Route::Plies {
            return self.check_plies(set, r, id, trail);
        }
        let e = element(&self.model, id)?;
        let property = self
            .model
            .properties
            .get(&e.pid)
            .ok_or_else(|| format!("property {} is missing", e.pid))?;
        let mut forces = ShellResultants::default();
        if route == Route::Resultants {
            for i in 0..3 {
                forces.n[i] = value(r, MEMBRANE[i], id)?;
                forces.m[i] = value(r, MOMENT[i], id)?;
            }
            let want_shear = self.check_ils || self.ilt.is_some() || r.vector(SHEAR[0]).is_some();
            if want_shear {
                forces.q = [value(r, SHEAR[0], id)?, value(r, SHEAR[1], id)?];
            }
        }
        let frame = self.geometry.shell(e)?;
        let mut options = self.options.clone();
        options.material_angle = self.geometry.material_angle(e, &frame)?;
        options.moment_sign = self.sign.unwrap_or(MomentSign::PositiveCompressionTop);
        let own = match &property.data {
            PropertyData::Laminate {
                allowable_shear, ..
            } => (*allowable_shear != 0.0).then(|| allowable_shear.abs()),
            _ => None,
        };
        let ils_wanted = self.check_ils && route == Route::Resultants;
        options.ils_allowable = self
            .ils_input
            .or(own)
            .filter(|_| ils_wanted)
            .map(|a| a * self.knockdown);
        let materials = |mid: Id| self.model.materials.get(&mid).map(|m| &m.data);
        let mut result = if route == Route::Displacements {
            analyze_element_strains(
                &property.data,
                materials,
                self.strains(r, id)?,
                self.temperature,
                &options,
            )
        } else {
            analyze_element(
                &property.data,
                materials,
                &forces,
                self.temperature,
                &options,
            )
        }
        .map_err(|e| e.to_string())?;
        // Without a shear check the crate may still report one from the property.
        if !ils_wanted {
            result.ils.allowable = None;
            result.ils.margin = None;
            result.margin = result.strength.margin;
            result.governing = GoverningCheck::Ply(result.strength.critical_ply);
        }
        let critical = result
            .strength
            .plies
            .get(result.strength.critical_ply)
            .ok_or("the laminate has no plies")?;
        let ply = result.strength.critical_ply as u32 + 1;
        let c = &critical.result;
        let mut eval = Eval {
            margin: result.margin,
            ratio: c.strength_ratio,
            index: c.failure_index,
            ply,
            mode: mode_name(c.mode),
            place: place_name(critical.location),
        };
        if let GoverningCheck::InterlaminarShear = result.governing {
            let ratio = result.ils.strength_ratio.unwrap_or(f64::INFINITY);
            let at = result
                .ils
                .stations
                .iter()
                .find(|s| s.z == result.ils.peak.z)
                .map_or(0, |s| s.ply);
            eval = Eval {
                ratio,
                index: 1.0 / ratio,
                ply: at as u32 + 1,
                mode: "Interlaminar shear",
                place: "Through thickness",
                ..eval
            };
        }

        let corner = match &self.ilt {
            Some(ilt) => {
                // Hoop modulus: the laminate's membrane modulus along the element direction.
                let a = &result.laminate.compliance.a;
                let angle = ((ilt.direction as f64) * 90.0 - options.material_angle).to_radians();
                let (sn, cs) = angle.sin_cos();
                let a11 = a[0][0] * cs.powi(4)
                    + a[1][1] * sn.powi(4)
                    + (2.0 * a[0][1] + a[2][2]) * sn * sn * cs * cs
                    + 2.0 * a[0][2] * cs.powi(3) * sn
                    + 2.0 * a[1][2] * cs * sn.powi(3);
                let e_hoop = 1.0 / (result.laminate.thickness * a11);
                let element_forces = result.resultants.rotated(-options.material_angle);
                let m = element_forces.m[ilt.direction];
                let n = element_forces.n[ilt.direction];
                let q = element_forces.q[ilt.direction];
                let mut beam = CurvedBeam::bending(
                    ilt.ri,
                    ilt.ri + result.laminate.thickness,
                    e_hoop,
                    ilt.er,
                    0.0,
                );
                beam.moment = if ilt.inner_bottom { -m } else { m };
                beam.hoop_force = n;
                beam.shear_force = q;
                beam.g_r_theta = Some(ilt.g);
                let check = check_corner(&beam, &ilt.allow).map_err(|e| e.to_string())?;
                let margin = check.at_critical.margin;
                if margin < eval.margin {
                    let ratio = check.at_critical.strength_ratio;
                    eval = Eval {
                        margin,
                        ratio,
                        index: check.at_critical.interaction,
                        ply: 0,
                        mode: "Interlaminar tension",
                        place: "Corner radius",
                    };
                }
                Some(check)
            }
            None => None,
        };

        if let Some(t) = trail {
            t.head("Loads");
            t.text(
                "Output set",
                format!("{set} {}", crate::entity::set_name(r)),
            );
            t.text("Stresses from", route.describe());
            t.list("Nxx, Nyy, Nxy (element axes, as read)", &forces.n);
            t.list("Mxx, Myy, Mxy (element axes, as read)", &forces.m);
            t.list("Qx, Qy (element axes, as read)", &forces.q);
            t.text(
                "Moment sign used",
                match options.moment_sign {
                    MomentSign::PositiveTensionTop => MOMENT_SIGNS[1],
                    MomentSign::PositiveCompressionTop => MOMENT_SIGNS[2],
                },
            );
            t.num("Material axis from element x (deg)", options.material_angle);
            t.list(
                "N in laminate axes, +z tension convention",
                &result.resultants.n,
            );
            t.list(
                "M in laminate axes, +z tension convention",
                &result.resultants.m,
            );
            t.head("Laminate");
            t.num("Thickness", result.laminate.thickness);
            t.num("z of bottom face", result.laminate.z0);
            for (name, m) in [
                ("A", &result.laminate.abd.a),
                ("B", &result.laminate.abd.b),
                ("D", &result.laminate.abd.d),
            ] {
                for (i, row) in m.iter().enumerate() {
                    t.list(format!("{name} row {}", i + 1), row);
                }
            }
            t.list("Mid-plane strain", &result.recovery.eps0);
            t.list("Curvature", &result.recovery.kappa);
            t.head("Plies (critical location of each)");
            for (p, layer) in result.strength.plies.iter().zip(&result.laminate.plies) {
                let state = result
                    .recovery
                    .plies
                    .get(p.ply)
                    .and_then(|s| s.points.iter().find(|x| x.location == p.location));
                let Some(state) = state else { continue };
                let k = p.ply + 1;
                t.text(
                    format!("Ply {k}"),
                    format!(
                        "angle {} deg, t = {}, z = {}, {}",
                        num(layer.def.angle),
                        num(layer.def.thickness),
                        num(state.z),
                        place_name(p.location)
                    ),
                );
                t.list(format!("Ply {k} stress 1, 2, 12"), &state.stress_12);
                t.list(format!("Ply {k} strain 1, 2, 12"), &state.strain_12);
                t.num(format!("Ply {k} failure index"), p.result.failure_index);
                t.num(format!("Ply {k} strength ratio"), p.result.strength_ratio);
                t.text(format!("Ply {k} mode"), mode_name(p.result.mode));
            }
            let st = &c.strengths;
            t.head("Critical ply allowables (after knock-down)");
            t.list("Xt, Xc, Yt, Yc, S", &[st.xt, st.xc, st.yt, st.yc, st.s]);
            t.head("Interlaminar shear");
            t.num("Peak transverse shear stress", result.ils.peak.resultant);
            t.num("z of the peak", result.ils.peak.z);
            match result.ils.allowable {
                Some(a) => t.num("Allowable (after knock-down)", a),
                None => t.text("Allowable", "not checked"),
            }
            if let Some(m) = result.ils.margin {
                t.num("Interlaminar shear margin", m);
            }
            if let Some(c) = &corner {
                t.head("Interlaminar tension in the corner");
                t.num("Inner radius", c.solution.input.ri);
                t.num("Outer radius", c.solution.input.ro);
                t.num("Hoop modulus", c.solution.input.e_theta);
                t.num("Corner opening moment", c.solution.input.moment);
                t.num("Peak radial stress", c.solution.max_sigma_r);
                t.num("Peak shear stress", c.solution.max_tau);
                t.num(
                    "Interaction at the critical radius",
                    c.at_critical.interaction,
                );
                t.num("Corner margin", c.at_critical.margin);
            }
            t.head("Result");
            t.num("Factor of safety x fitting factor", self.factor);
            t.num("First ply strength ratio", c.strength_ratio);
            t.num("First ply margin", margin_of(c.strength_ratio, self.factor));
            t.num("Margin of safety", eval.margin);
            t.text(
                "Governing",
                format!("{}, ply {}, {}", eval.mode, eval.ply, eval.place),
            );
        }
        Ok(eval)
    }

    fn warnings(&self) -> Vec<String> {
        let mut w = self.warnings.clone();
        w.extend(self.notes.iter().cloned());
        w
    }
}
