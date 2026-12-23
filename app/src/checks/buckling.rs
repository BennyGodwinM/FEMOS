//! Buckling of one flat rectangular panel loaded by the average membrane
//! forces of its elements.
//!
//! Panel axes: x is the element x axis of the lowest-numbered element (turned
//! by the panel angle), y completes the right-handed set about its normal. `a`
//! is along x, `b` along y. Compression is positive inside this module.

use super::geometry::{dot, Geometry, ShellFrame};
use super::{
    element, format_number as num, margin_of, value, CheckDef, Eval, Evaluator, Field, Inputs,
    Picked, Trail,
};
use sf_laminate::{laminate_from_property, ShellResultants};
use sf_metallic::material::{Plasticity, PlasticityReduction, RambergOsgood};
use sf_metallic::plate as mp;
use sf_metallic::strength::{interaction, Term};
use sf_model::topology::Shape;
use sf_model::{Id, Location, Model, PropertyData, ResultSet};
use sf_panels::plate::{biaxial_compression, Plate, Stiffness};
use sf_panels::ritz;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

const MATERIALS: &[&str] = &["Metallic (isotropic)", "Laminate or orthotropic"];
const EDGES: &[&str] = &["Simply supported", "Clamped", "Free"];
const REDUCTIONS: &[&str] = &[
    "None (elastic)",
    "Long plate, simply supported",
    "Long plate, clamped",
    "Long flange, clamped",
];
const MEMBRANE: [&str; 3] = [
    "Plate X Membrane Force",
    "Plate Y Membrane Force",
    "Plate XY Membrane Force",
];
/// Half-waves tried by the simply supported closed form.
const HALF_WAVES: usize = 60;

pub const CLAMPED_FLANGE_WARNING: &str = "UNCONSERVATIVE: the plasticity reduction for a clamped flange is high by up to 5.1 % (docs/theory/metallic.md).";
pub const BENDING_SHEAR_WARNING: &str = "UNCONSERVATIVE: the bending + shear buckling interaction (exponent 2 on both) is high by up to 4.9 % at a/b = 1 (docs/theory/metallic.md).";
const RITZ_NOTE: &str = "Solved by Rayleigh-Ritz: clamped and free edges use polynomial functions, and convergence is from above.";

pub fn fields(def: &CheckDef, model: &Model) -> Vec<Field> {
    let text = |key: &str| def.values.get(key).map_or("", String::as_str);
    let mut f = vec![
        Field::choice("Panel", "plate", "Plate type", MATERIALS),
        Field::number(
            "Panel",
            "a",
            "Length a along panel x (blank: from the elements)",
            "",
        ),
        Field::number(
            "Panel",
            "b",
            "Width b along panel y (blank: from the elements)",
            "",
        ),
        Field::number("Panel", "angle", "Panel x from element x (deg)", "0"),
        Field::choice("Edges", "edge_x0", "Edge x = 0", EDGES),
        Field::choice("Edges", "edge_x1", "Edge x = a", EDGES),
        Field::choice("Edges", "edge_y0", "Edge y = 0", EDGES),
        Field::choice("Edges", "edge_y1", "Edge y = b", EDGES),
    ];
    let metallic = text("plate") != MATERIALS[1];
    if metallic {
        let found = section(def, model).ok();
        for (key, label, v) in [
            ("t", "Thickness", found.as_ref().and_then(|s| s.t)),
            ("e", "Young's modulus", found.as_ref().and_then(|s| s.e)),
            ("nu", "Poisson's ratio", found.as_ref().and_then(|s| s.nu)),
        ] {
            let mut field = Field::number("Material", key, label, "");
            field.from_model = v.map(num);
            f.push(field);
        }
        f.push(Field::choice(
            "Plasticity",
            "reduction",
            "Plasticity reduction",
            REDUCTIONS,
        ));
        if !matches!(text("reduction"), "" | "None (elastic)") {
            f.push(Field::number(
                "Plasticity",
                "yield",
                "Compressive yield strength",
                "",
            ));
            f.push(Field::number(
                "Plasticity",
                "ro_n",
                "Ramberg-Osgood exponent n",
                "",
            ));
        }
        f.push(Field::number(
            "In-plane bending",
            "bending_stress",
            "In-plane bending stress (blank: none)",
            "",
        ));
        if !text("bending_stress").is_empty() {
            let k = mp::BENDING_K_SIMPLY_SUPPORTED.to_string();
            f.push(Field::number(
                "In-plane bending",
                "bending_k",
                "Bending buckling coefficient on b",
                k,
            ));
            let q = mp::PlateInteraction::default().bending.to_string();
            f.push(Field::number(
                "In-plane bending",
                "q",
                "Interaction exponent on bending",
                q,
            ));
        }
    }
    f.extend([
        Field::number(
            "Interaction",
            "p",
            "Exponent on compression",
            mp::PlateInteraction::default().compression.to_string(),
        ),
        Field::number(
            "Interaction",
            "r",
            "Exponent on shear",
            mp::PlateInteraction::default().shear.to_string(),
        ),
        Field::number("Factors", "fs", "Factor of safety", ""),
        Field::number("Factors", "fitting", "Fitting factor", ""),
    ]);
    f
}

#[derive(Default)]
struct Section {
    t: Option<f64>,
    e: Option<f64>,
    nu: Option<f64>,
}

fn panel_elements(def: &CheckDef, model: &Model) -> Result<BTreeSet<Id>, String> {
    let Picked { elements, .. } = def.selection.resolve(model)?;
    let shells: BTreeSet<Id> = elements
        .into_iter()
        .filter(|e| {
            model
                .elements
                .get(e)
                .is_some_and(|e| e.kind.shape() == Shape::Surface)
        })
        .collect();
    if shells.is_empty() {
        return Err("the panel selection holds no shell elements".into());
    }
    Ok(shells)
}

/// Thickness and elastic constants, where every element of the panel agrees.
fn section(def: &CheckDef, model: &Model) -> Result<Section, String> {
    let mut found: BTreeSet<(u64, u64, u64)> = BTreeSet::new();
    for id in panel_elements(def, model)? {
        let Some(PropertyData::Shell { mid, thickness, .. }) = model
            .elements
            .get(&id)
            .and_then(|e| model.properties.get(&e.pid))
            .map(|p| &p.data)
        else {
            return Ok(Section::default());
        };
        let Some(c) = model
            .materials
            .get(mid)
            .and_then(|m| m.data.isotropic_constants())
        else {
            return Ok(Section::default());
        };
        found.insert((thickness.to_bits(), c.e.to_bits(), c.nu.to_bits()));
    }
    let mut it = found.into_iter();
    Ok(match (it.next(), it.next()) {
        (Some((t, e, nu)), None) => Section {
            t: Some(f64::from_bits(t)),
            e: Some(f64::from_bits(e)),
            nu: Some(f64::from_bits(nu)),
        },
        _ => Section::default(),
    })
}

fn edge(name: &str) -> ritz::Edge {
    match name {
        "Clamped" => ritz::Edge::Clamped,
        "Free" => ritz::Edge::Free,
        _ => ritz::Edge::Simple,
    }
}

fn metallic_edge(e: ritz::Edge) -> mp::Edge {
    match e {
        ritz::Edge::Simple => mp::Edge::SimplySupported,
        ritz::Edge::Clamped => mp::Edge::Clamped,
        ritz::Edge::Free => mp::Edge::Free,
    }
}

struct Metal {
    t: f64,
    mat: mp::PlateMaterial,
    plasticity: Option<Plasticity>,
    bending: Option<(f64, f64, f64)>,
}

pub struct Buckling {
    elements: Vec<Id>,
    frames: BTreeMap<Id, ShellFrame>,
    panel_x: [f64; 3],
    panel_y: [f64; 3],
    a: f64,
    b: f64,
    edges: ritz::Edges,
    stiffness: Stiffness,
    metal: Option<Metal>,
    p: f64,
    r: f64,
    factor: f64,
    angle: f64,
    warnings: BTreeSet<String>,
    /// The panel's answer in each output set, computed once.
    cache: BTreeMap<u32, Result<(Eval, Trail), String>>,
}

pub fn prepare(def: &CheckDef, model: &Model, inputs: &Inputs) -> Result<Buckling, String> {
    let ids = panel_elements(def, model)?;
    let geometry = Geometry::new(model);
    let mut warnings = BTreeSet::new();
    let mut frames = BTreeMap::new();
    for &id in &ids {
        frames.insert(
            id,
            geometry
                .shell(element(model, id)?)
                .map_err(|e| format!("element {id}: {e}"))?,
        );
    }
    let first = *frames.values().next().ok_or("the panel is empty")?;
    let angle = inputs.num("angle")?;
    let (sn, cs) = angle.to_radians().sin_cos();
    let panel_x: [f64; 3] = std::array::from_fn(|i| cs * first.x[i] + sn * first.y[i]);
    let panel_y: [f64; 3] = std::array::from_fn(|i| -sn * first.x[i] + cs * first.y[i]);
    // cos 5 degrees: beyond that the panel is reported as not flat.
    if frames.values().any(|f| dot(f.z, first.z).abs() < 0.9962) {
        warnings.insert(
            "The panel is not flat (element normals differ by more than 5 degrees or are reversed): the flat-plate result does not apply.".to_string(),
        );
    }
    if frames.values().any(|f| dot(f.z, first.z) < 0.0) {
        return Err(
            "the panel's element normals point both ways; its forces cannot be averaged".into(),
        );
    }

    let (mut a, mut b) = (inputs.opt_positive("a")?, inputs.opt_positive("b")?);
    if a.is_none() || b.is_none() {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for &id in &ids {
            for p in geometry.corners(element(model, id)?)? {
                for (k, axis) in [panel_x, panel_y].iter().enumerate() {
                    let v = dot(p, *axis);
                    lo[k] = lo[k].min(v);
                    hi[k] = hi[k].max(v);
                }
            }
        }
        a = a.or(Some(hi[0] - lo[0]));
        b = b.or(Some(hi[1] - lo[1]));
        warnings.insert(
            "Panel dimensions left blank were taken from the extent of the selected elements."
                .to_string(),
        );
    }
    let (Some(a), Some(b)) = (a, b) else {
        return Err("panel dimensions are missing".into());
    };
    if !(a > 0.0 && b > 0.0) {
        return Err("the panel has no size in one direction".into());
    }

    let edges = ritz::Edges {
        x0: edge(inputs.text("edge_x0")),
        x1: edge(inputs.text("edge_x1")),
        y0: edge(inputs.text("edge_y0")),
        y1: edge(inputs.text("edge_y1")),
    };

    let (stiffness, metal) = if inputs.text("plate") == MATERIALS[1] {
        let pids: BTreeSet<Id> = ids
            .iter()
            .filter_map(|e| model.elements.get(e))
            .map(|e| e.pid)
            .collect();
        let [pid] = pids.iter().copied().collect::<Vec<_>>()[..] else {
            return Err("a laminate panel needs one property over all its elements".into());
        };
        let property = model
            .properties
            .get(&pid)
            .ok_or_else(|| format!("property {pid} is missing"))?;
        let materials = |mid: Id| model.materials.get(&mid).map(|m| &m.data);
        let lam = laminate_from_property(&property.data, materials, &Default::default())
            .map_err(|e| e.to_string())?;
        // Reduced bending stiffness D - B A^-1 B, which is the inverse of the d block.
        let d =
            invert3(lam.compliance.d).ok_or("the laminate bending stiffness cannot be inverted")?;
        if lam.engineering_constants().is_ok_and(|c| !c.symmetric) {
            warnings.insert("The laminate is not symmetric: buckling uses the reduced stiffness D - B A^-1 B, an approximation.".into());
        }
        warnings.insert("Panel laminate buckling is classical plate theory: transverse shear flexibility is not included.".into());
        // The laminate axis must run along panel x for D to be in panel axes.
        let turn = angle_between(&geometry, model, &frames, &ids, panel_x)?;
        let stiffness = Stiffness {
            d11: d[0][0],
            d12: d[0][1],
            d22: d[1][1],
            d66: d[2][2],
            d16: d[0][2],
            d26: d[1][2],
        };
        (rotate(stiffness, turn), None)
    } else {
        let found = section(def, model)?;
        let get = |key: &str, from_model: Option<f64>| -> Result<f64, String> {
            match inputs.opt_positive(key)?.or(from_model) {
                Some(v) => Ok(v),
                None => Err(format!(
                    "{} is required: the panel's properties do not give one value",
                    inputs.label(key)
                )),
            }
        };
        let t = get("t", found.t)?;
        let e = get("e", found.e)?;
        let nu = match inputs.opt("nu")?.or(found.nu) {
            Some(v) if v > -1.0 && v < 0.5 + 1e-9 => v,
            Some(_) => return Err("Poisson's ratio must be between -1 and 0.5".into()),
            None => {
                return Err(
                    "Poisson's ratio is required: the panel's properties do not give one value"
                        .into(),
                )
            }
        };
        let reduction = match inputs.text("reduction") {
            x if x == REDUCTIONS[1] => Some(PlasticityReduction::LongPlateSimplySupported),
            x if x == REDUCTIONS[2] => Some(PlasticityReduction::LongPlateClamped),
            x if x == REDUCTIONS[3] => {
                warnings.insert(CLAMPED_FLANGE_WARNING.to_string());
                Some(PlasticityReduction::LongFlangeClamped)
            }
            _ => None,
        };
        let plasticity = match reduction {
            Some(reduction) => {
                let curve =
                    RambergOsgood::new(e, inputs.positive("yield")?, inputs.positive("ro_n")?)
                        .map_err(|e| e.to_string())?;
                Some(Plasticity::new(curve, reduction))
            }
            None => None,
        };
        let bending = match inputs.opt_positive("bending_stress")? {
            Some(f) => Some((f, inputs.positive("bending_k")?, inputs.positive("q")?)),
            None => None,
        };
        let d = e * t.powi(3) / (12.0 * (1.0 - nu * nu));
        (
            Stiffness::isotropic(d, nu),
            Some(Metal {
                t,
                mat: mp::PlateMaterial { e, nu },
                plasticity,
                bending,
            }),
        )
    };

    let fs = inputs.positive("fs")?;
    let fitting = inputs.positive("fitting")?;
    Ok(Buckling {
        elements: ids.into_iter().collect(),
        frames,
        panel_x,
        panel_y,
        a,
        b,
        edges,
        stiffness,
        metal,
        p: inputs.positive("p")?,
        r: inputs.positive("r")?,
        factor: fs * fitting,
        angle,
        warnings,
        cache: BTreeMap::new(),
    })
}

/// Angle from the material axis of the elements to panel x, which must be the
/// same for all of them.
fn angle_between(
    geometry: &Geometry,
    model: &Model,
    frames: &BTreeMap<Id, ShellFrame>,
    ids: &BTreeSet<Id>,
    panel_x: [f64; 3],
) -> Result<f64, String> {
    let mut first: Option<f64> = None;
    for &id in ids {
        let frame = frames.get(&id).ok_or("element frame missing")?;
        let to_panel = Geometry::angle_in(frame, panel_x)?;
        let turn = to_panel - geometry.material_angle(element(model, id)?, frame)?;
        match first {
            None => first = Some(turn),
            Some(f) => {
                let d = (turn - f + 180.0).rem_euclid(360.0) - 180.0;
                if d.abs() > 1.0 {
                    return Err(
                        "the material axes of the panel's elements differ by more than 1 degree"
                            .into(),
                    );
                }
            }
        }
    }
    first.ok_or_else(|| "the panel is empty".into())
}

/// Bending stiffness seen in axes turned by `angle` degrees.
fn rotate(d: Stiffness, angle: f64) -> Stiffness {
    let (s, c) = angle.to_radians().sin_cos();
    if s.abs() < 1e-9 {
        return clean(d);
    }
    // Curvature transformation; stiffness follows by congruence.
    let t = [
        [c * c, s * s, -c * s],
        [s * s, c * c, c * s],
        [2.0 * c * s, -2.0 * c * s, c * c - s * s],
    ];
    let m = [
        [d.d11, d.d12, d.d16],
        [d.d12, d.d22, d.d26],
        [d.d16, d.d26, d.d66],
    ];
    let out = |i: usize, j: usize| {
        let mut v = 0.0;
        for k in 0..3 {
            for l in 0..3 {
                v += t[k][i] * m[k][l] * t[l][j];
            }
        }
        v
    };
    clean(Stiffness {
        d11: out(0, 0),
        d12: out(0, 1),
        d22: out(1, 1),
        d66: out(2, 2),
        d16: out(0, 2),
        d26: out(1, 2),
    })
}

/// Drops coupling terms that are only rounding.
fn clean(mut d: Stiffness) -> Stiffness {
    let scale = d.d11.abs().max(d.d22.abs()) * 1e-9;
    if d.d16.abs() < scale {
        d.d16 = 0.0;
    }
    if d.d26.abs() < scale {
        d.d26 = 0.0;
    }
    d
}

fn invert3(m: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let cof = |i: usize, j: usize| {
        let (a, b) = ((i + 1) % 3, (i + 2) % 3);
        let (c, d) = ((j + 1) % 3, (j + 2) % 3);
        m[a][c] * m[b][d] - m[a][d] * m[b][c]
    };
    let det: f64 = (0..3).map(|j| m[0][j] * cof(0, j)).sum();
    (det != 0.0 && det.is_finite())
        .then(|| std::array::from_fn(|i| std::array::from_fn(|j| cof(j, i) / det)))
}

impl Buckling {
    /// Critical load of the given unit loading by Rayleigh-Ritz; `None` when
    /// these loads cannot buckle the plate.
    fn ritz(&self, loads: ritz::PanelLoads) -> Result<Option<f64>, String> {
        let plate = Plate {
            a: self.a,
            b: self.b,
            stiffness: self.stiffness,
        };
        let r = ritz::buckling(&plate, &self.edges, &loads, &ritz::RitzOptions::default())
            .map_err(|e| e.to_string())?;
        Ok(r.load_factor)
    }

    /// Compression and shear panel loads to the interaction and the margin.
    /// `n` is Nx, Ny (compression positive) and Nxy.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // `!(x > 0.0)` also rejects NaN
    fn solve(&mut self, n: [f64; 3], t: &mut Trail) -> Result<Eval, String> {
        let [nx, ny, nxy] = n;
        let plate = Plate {
            a: self.a,
            b: self.b,
            stiffness: self.stiffness,
        };
        let e = self.edges;
        let simple = e == ritz::Edges::all(ritz::Edge::Simple);
        let orthotropic = self.stiffness.d16 == 0.0 && self.stiffness.d26 == 0.0;
        let metallic = self.metal.is_some();

        // Compression: the ratio Rc = 1 / (load factor on the applied Nx, Ny).
        let mut rc = 0.0;
        if nx > 0.0 || ny > 0.0 {
            let lambda = if simple && orthotropic {
                t.text(
                    "Compression method",
                    "Simply supported closed form (sf-panels)",
                );
                biaxial_compression(&plate, nx, ny, HALF_WAVES)
                    .map_err(|e| e.to_string())?
                    .load_factor
            } else if metallic
                && ny <= 0.0
                && e.x0 == ritz::Edge::Simple
                && e.x1 == ritz::Edge::Simple
            {
                t.text(
                    "Compression method",
                    "Levy solution coefficient (sf-metallic)",
                );
                let k = mp::compression_coefficient(
                    self.a,
                    self.b,
                    [metallic_edge(e.y0), metallic_edge(e.y1)],
                    self.metal.as_ref().map_or(0.3, |m| m.mat.nu),
                )
                .map_err(|e| e.to_string())?;
                t.num("Compression coefficient k on b", k.k);
                Some(k.k * PI * PI * self.stiffness.d11 / (self.b * self.b) / nx)
            } else if metallic
                && nx <= 0.0
                && e.y0 == ritz::Edge::Simple
                && e.y1 == ritz::Edge::Simple
            {
                t.text(
                    "Compression method",
                    "Levy solution coefficient (sf-metallic), loaded along y",
                );
                let k = mp::compression_coefficient(
                    self.b,
                    self.a,
                    [metallic_edge(e.x0), metallic_edge(e.x1)],
                    self.metal.as_ref().map_or(0.3, |m| m.mat.nu),
                )
                .map_err(|e| e.to_string())?;
                t.num("Compression coefficient k on a", k.k);
                Some(k.k * PI * PI * self.stiffness.d11 / (self.a * self.a) / ny)
            } else {
                t.text("Compression method", "Rayleigh-Ritz (sf-panels)");
                self.warnings.insert(RITZ_NOTE.to_string());
                self.ritz(ritz::PanelLoads { nx, ny, nxy: 0.0 })?
            };
            if let Some(l) = lambda {
                if !(l > 0.0) {
                    return Err("no positive compression buckling factor was found".into());
                }
                t.num("Compression buckling factor", l);
                rc = 1.0 / l;
            }
        }
        // Shear.
        let mut rs = 0.0;
        if nxy != 0.0 {
            let all_clamped = e == ritz::Edges::all(ritz::Edge::Clamped);
            let critical = if metallic && (simple || all_clamped) {
                let c = if simple {
                    mp::ShearCoefficients::simply_supported()
                } else {
                    mp::ShearCoefficients::clamped()
                };
                let ks = c.k(self.a, self.b).map_err(|e| e.to_string())?;
                let short = self.a.min(self.b);
                t.text(
                    "Shear method",
                    "ks = constant + term (short/long)^2 (sf-metallic)",
                );
                t.num("Shear coefficient ks on the short side", ks);
                Some(ks * PI * PI * self.stiffness.d11 / (short * short))
            } else {
                t.text("Shear method", "Rayleigh-Ritz (sf-panels)");
                self.warnings.insert(RITZ_NOTE.to_string());
                self.ritz(ritz::PanelLoads {
                    nx: 0.0,
                    ny: 0.0,
                    nxy: nxy.abs(),
                })?
                .map(|l| l * nxy.abs())
            };
            if let Some(c) = critical {
                rs = nxy.abs() / c;
                t.num("Critical Nxy alone (elastic)", c);
            }
        }

        let mut rb = 0.0;
        let mut q = 1.0;
        if let Some(m) = &self.metal {
            let thickness = m.t;
            // Plasticity: each elastic ratio is re-expressed as a coefficient and reduced.
            if let Some(p) = &m.plasticity {
                let side = self.b;
                let scale = PI * PI * m.mat.e / (12.0 * (1.0 - m.mat.nu * m.mat.nu))
                    * (thickness / side).powi(2);
                if rc > 0.0 {
                    let applied = nx.max(ny) / thickness;
                    let k = applied / rc / scale;
                    let r = mp::buckling_stress(k, side, thickness, m.mat, Some(p), None)
                        .map_err(|e| e.to_string())?;
                    t.num("Compression plasticity factor eta", r.eta);
                    rc = applied / r.stress;
                }
                if rs > 0.0 {
                    let applied = nxy.abs() / thickness;
                    let k = applied / rs / scale;
                    let r = mp::shear_buckling_stress(k, side, thickness, m.mat, Some(p), None)
                        .map_err(|e| e.to_string())?;
                    t.num("Shear plasticity factor eta", r.eta);
                    rs = applied / r.stress;
                }
            }
            if let Some((f, k, exponent)) = m.bending {
                let r =
                    mp::buckling_stress(k, self.b, thickness, m.mat, m.plasticity.as_ref(), None)
                        .map_err(|e| e.to_string())?;
                t.num("Critical in-plane bending stress", r.stress);
                rb = f / r.stress;
                q = exponent;
                if rs > 0.0 && exponent >= 2.0 && self.r >= 2.0 {
                    self.warnings.insert(BENDING_SHEAR_WARNING.to_string());
                }
            }
        }
        t.num("Compression ratio Rc", rc);
        if rb > 0.0 {
            t.num("Bending ratio Rb", rb);
        }
        t.num("Shear ratio Rs", rs);
        let mut terms = vec![Term::new(rc, self.p), Term::new(rs, self.r)];
        if rb > 0.0 {
            terms.push(Term::new(rb, q));
        }
        let i = interaction(&terms).map_err(|e| e.to_string())?;
        let ratio = i.strength_ratio.unwrap_or(f64::INFINITY);
        t.num("Interaction value", i.value);
        t.num("Strength ratio (load factor to buckling)", ratio);
        t.num("Factor of safety x fitting factor", self.factor);
        let margin = margin_of(ratio, self.factor);
        t.num("Margin of safety", margin);
        let largest = [
            (rc, "Compression buckling"),
            (rs, "Shear buckling"),
            (rb, "Bending buckling"),
        ]
        .into_iter()
        .fold((0.0, "No compression or shear"), |best, x| {
            if x.0 > best.0 {
                x
            } else {
                best
            }
        });
        let combined = [rc, rs, rb].iter().filter(|r| **r > 0.0).count() > 1;
        let mode = if combined && largest.0 < 0.9 * i.value {
            "Combined buckling"
        } else {
            largest.1
        };
        Ok(Eval {
            margin,
            ratio,
            index: i.value,
            ply: 0,
            mode,
            place: "Panel",
        })
    }

    #[allow(clippy::neg_cmp_op_on_partial_ord)] // `!(x > 0.0)` also rejects NaN
    fn panel(&mut self, set: u32, r: &ResultSet) -> Result<(Eval, Trail), String> {
        let mut trail = Trail::default();
        let mut sum = [0.0; 3];
        let mut area = 0.0;
        for &id in &self.elements {
            let frame = *self.frames.get(&id).ok_or("element frame missing")?;
            let mut forces = ShellResultants::default();
            for (v, name) in forces.n.iter_mut().zip(MEMBRANE) {
                *v = value(r, name, id).map_err(|e| format!("element {id}: {e}"))?;
            }
            let turn = Geometry::angle_in(&frame, self.panel_x)?;
            let n = forces.rotated(turn).n;
            for i in 0..3 {
                sum[i] += n[i] * frame.area;
            }
            area += frame.area;
        }
        if !(area > 0.0) {
            return Err("the panel has no area".into());
        }
        let mean = sum.map(|v| v / area);
        trail.head("Panel");
        trail.text(
            "Output set",
            format!("{set} {}", crate::entity::set_name(r)),
        );
        trail.num("Elements", self.elements.len() as f64);
        trail.num("a (along panel x)", self.a);
        trail.num("b (along panel y)", self.b);
        trail.num("Panel x from element x (deg)", self.angle);
        trail.list("Panel x direction", &self.panel_x);
        trail.list("Panel y direction", &self.panel_y);
        trail.text(
            "Edges x=0, x=a, y=0, y=b",
            format!(
                "{:?}, {:?}, {:?}, {:?}",
                self.edges.x0, self.edges.x1, self.edges.y0, self.edges.y1
            ),
        );
        let d = self.stiffness;
        trail.list(
            "D11, D12, D22, D66, D16, D26",
            &[d.d11, d.d12, d.d22, d.d66, d.d16, d.d26],
        );
        if let Some(m) = &self.metal {
            trail.num("Thickness", m.t);
            trail.num("Young's modulus", m.mat.e);
            trail.num("Poisson's ratio", m.mat.nu);
        }
        trail.head("Loads (area-weighted average, tension positive)");
        trail.list("Nx, Ny, Nxy", &mean);
        trail.head("Buckling");
        let eval = self.solve([-mean[0], -mean[1], mean[2]], &mut trail)?;
        Ok((eval, trail))
    }
}

impl Evaluator for Buckling {
    fn entities(&mut self, set: u32, r: &ResultSet) -> Result<(Location, Vec<Id>), String> {
        if MEMBRANE.iter().any(|n| r.vector(n).is_none()) {
            return Err("it holds no shell membrane forces (CalculiX results do not; MYSTRAN needs ELFORCE output)".into());
        }
        let answer = self.panel(set, r);
        if let Err(why) = &answer {
            return Err(why.clone());
        }
        self.cache.insert(set, answer);
        Ok((Location::Element, self.elements.clone()))
    }

    fn eval(
        &mut self,
        set: u32,
        _r: &ResultSet,
        _id: Id,
        trail: Option<&mut Trail>,
    ) -> Result<Eval, String> {
        let (eval, working) = self
            .cache
            .get(&set)
            .ok_or("the output set was not prepared")?
            .as_ref()
            .map_err(Clone::clone)?;
        if let Some(t) = trail {
            t.0.clone_from(&working.0);
        }
        Ok(*eval)
    }

    fn warnings(&self) -> Vec<String> {
        self.warnings.iter().cloned().collect()
    }
}
