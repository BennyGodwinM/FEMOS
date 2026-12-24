//! Crippling, inter-rivet buckling and effective width of skin.

use crate::material::Plasticity;
use crate::{check, non_negative, poisson, positive, MetallicError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Coefficients of Gerard's method
/// `Fcs/Fcy = beta [(g t^2 / A) (E/Fcy)^q]^m` (NACA TN 3784, 1957; Bruhn
/// ch. C7). The presets are quoted from memory of those references.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GerardCoefficients {
    pub beta: f64,
    pub m: f64,
    /// Exponent `q` on `E/Fcy`.
    pub q: f64,
}

impl GerardCoefficients {
    /// Sections with distorted unloaded edges (angles, tubes, V-grooves,
    /// multi-corner sections, stiffened panels): 0.56, 0.85, 1/2.
    pub fn distorted_edges() -> Self {
        GerardCoefficients {
            beta: 0.56,
            m: 0.85,
            q: 0.5,
        }
    }

    /// Sections with straight unloaded edges (plates, T, cruciform, H):
    /// 0.67, 0.40, 1/2.
    pub fn straight_edges() -> Self {
        GerardCoefficients {
            beta: 0.67,
            m: 0.40,
            q: 0.5,
        }
    }

    /// Two-corner sections (Z, J, channel): 3.2, 0.75, 1/3, used with `g = 1`.
    pub fn two_corner() -> Self {
        GerardCoefficients {
            beta: 3.2,
            m: 0.75,
            q: 1.0 / 3.0,
        }
    }
}

/// Cross-section data for Gerard's method.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GerardSection {
    /// Number of flanges plus number of cuts needed to separate them.
    pub g: f64,
    pub thickness: f64,
    pub area: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Crippling {
    /// `Fcs/Fcy` before the cut-off.
    pub ratio: f64,
    pub stress: f64,
    pub cutoff_stress: f64,
    pub cutoff_applied: bool,
}

fn cut(ratio: f64, fcy: f64, cutoff_ratio: f64) -> Crippling {
    Crippling {
        ratio,
        stress: fcy * ratio.min(cutoff_ratio),
        cutoff_stress: fcy * cutoff_ratio,
        cutoff_applied: ratio > cutoff_ratio,
    }
}

/// Gerard crippling stress. `cutoff_ratio` limits `Fcs/Fcy`; 1.0 is cut-off at
/// yield, and design manuals give lower values for some shapes.
pub fn gerard(
    section: &GerardSection,
    coefficients: GerardCoefficients,
    e: f64,
    fcy: f64,
    cutoff_ratio: f64,
) -> Result<Crippling, MetallicError> {
    positive("g", section.g)?;
    positive("thickness", section.thickness)?;
    positive("area", section.area)?;
    positive("beta", coefficients.beta)?;
    positive("m", coefficients.m)?;
    positive("q", coefficients.q)?;
    positive("elastic modulus", e)?;
    positive("compressive yield", fcy)?;
    positive("cut-off ratio", cutoff_ratio)?;
    let x = section.g * section.thickness.powi(2) / section.area * (e / fcy).powf(coefficients.q);
    Ok(cut(
        coefficients.beta * x.powf(coefficients.m),
        fcy,
        cutoff_ratio,
    ))
}

/// Edge support of one angle unit in Needham's method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FreeEdges {
    Two,
    One,
    None,
}

/// One angle unit: leg widths `a`, `b` and thickness `t`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AngleElement {
    pub a: f64,
    pub b: f64,
    pub t: f64,
    pub edges: FreeEdges,
}

/// `Fcs = Ce sqrt(Fcy E) / (b'/t)^exponent` with `b' = (a + b)/2` (R. A.
/// Needham, J. Aero. Sci. 21, 1954; Bruhn ch. C7). Default `Ce`: 0.316 two
/// edges free, 0.342 one, 0.366 none; exponent 0.75.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NeedhamCoefficients {
    pub two_free: f64,
    pub one_free: f64,
    pub none_free: f64,
    pub exponent: f64,
}

impl Default for NeedhamCoefficients {
    fn default() -> Self {
        NeedhamCoefficients {
            two_free: 0.316,
            one_free: 0.342,
            none_free: 0.366,
            exponent: 0.75,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NeedhamResult {
    /// Each unit, with the cut-off applied to it.
    pub elements: Vec<Crippling>,
    /// `t (a + b)` of each unit.
    pub areas: Vec<f64>,
    pub area: f64,
    pub load: f64,
    /// Section crippling stress `load / area`.
    pub stress: f64,
}

/// Needham crippling of a section split into angle units.
pub fn needham(
    elements: &[AngleElement],
    coefficients: NeedhamCoefficients,
    e: f64,
    fcy: f64,
    cutoff_ratio: f64,
) -> Result<NeedhamResult, MetallicError> {
    positive("elastic modulus", e)?;
    positive("compressive yield", fcy)?;
    positive("cut-off ratio", cutoff_ratio)?;
    positive("Needham exponent", coefficients.exponent)?;
    positive("number of angle units", elements.len() as f64)?;
    let mut out = NeedhamResult {
        elements: Vec::new(),
        areas: Vec::new(),
        area: 0.0,
        load: 0.0,
        stress: 0.0,
    };
    for el in elements {
        positive("leg a", el.a)?;
        positive("leg b", el.b)?;
        positive("thickness", el.t)?;
        let ce = match el.edges {
            FreeEdges::Two => coefficients.two_free,
            FreeEdges::One => coefficients.one_free,
            FreeEdges::None => coefficients.none_free,
        };
        positive("Needham Ce", ce)?;
        let slender = 0.5 * (el.a + el.b) / el.t;
        let ratio = ce * (e / fcy).sqrt() / slender.powf(coefficients.exponent);
        let c = cut(ratio, fcy, cutoff_ratio);
        let area = el.t * (el.a + el.b);
        out.area += area;
        out.load += c.stress * area;
        out.areas.push(area);
        out.elements.push(c);
    }
    out.stress = out.load / out.area;
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct InterRivet {
    pub elastic_stress: f64,
    pub eta: f64,
    pub stress: f64,
    pub cutoff_applied: bool,
}

/// Buckling of skin between fasteners as a wide column:
/// `s = eta c pi^2 E / (12 (1 - nu^2)) (t/p)^2` (Bruhn ch. C7). `fixity` `c`
/// depends on the fastener; values quoted there are about 4 for flat heads,
/// 3.5 spot welds, 3 brazier heads and 1 countersunk or dimpled. `nu = 0`
/// gives the plain column form. `TangentRatio` is the usual plasticity choice.
#[allow(clippy::too_many_arguments)]
pub fn inter_rivet(
    pitch: f64,
    thickness: f64,
    e: f64,
    nu: f64,
    fixity: f64,
    plasticity: Option<&Plasticity>,
    cutoff: Option<f64>,
) -> Result<InterRivet, MetallicError> {
    positive("fastener pitch", pitch)?;
    positive("skin thickness", thickness)?;
    positive("elastic modulus", e)?;
    poisson("Poisson ratio", nu)?;
    positive("end fixity", fixity)?;
    let elastic = fixity * PI * PI * e / (12.0 * (1.0 - nu * nu)) * (thickness / pitch).powi(2);
    let (mut stress, eta) = match plasticity {
        Some(p) => p.solve(elastic, nu, 1.0)?,
        None => (elastic, 1.0),
    };
    let mut applied = false;
    if let Some(c) = cutoff {
        positive("cut-off stress", c)?;
        applied = stress > c;
        stress = stress.min(c);
    }
    Ok(InterRivet {
        elastic_stress: elastic,
        eta,
        stress,
        cutoff_applied: applied,
    })
}

/// Effective width of a buckled skin. `sigma` is the stiffener (edge) stress
/// and `scr` the buckling stress of the full width.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum EffectiveWidth {
    /// `w = C t sqrt(E/sigma)` (von Karman, Sechler). `C = 1.90` for edges
    /// simply supported (`k = 4`, `nu = 0.3`); 1.7 is a common conservative
    /// choice; 0.62 for a one-edge-free strip.
    VonKarman { c: f64 },
    /// `w/b = (scr/sigma)^(1/3)` (Marguerre).
    Marguerre,
    /// `w/b = (1 - a/l)/l`, `l = sqrt(sigma/scr)` (Winter; `a = 0.22` in the
    /// AISI specification). The full width holds only up to
    /// `l = 1/2 + sqrt(1/4 - a)` (0.673 for 0.22), where the curve reaches 1:
    /// between there and `l = 1` the width is already reduced although the
    /// edge stress is below `scr`. `a` is at most 0.25; above that the curve
    /// never reaches the full width.
    Winter { a: f64 },
    /// `w/b = 1.2 x^0.4 - 0.65 x^0.8 + 0.45 x^1.2`, `x = scr/sigma` (Koiter).
    Koiter,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EffectiveWidthResult {
    /// Total effective width, never more than `b`.
    pub width: f64,
    /// `width / b`.
    pub ratio: f64,
}

/// Effective width of a skin of width `b`. `scr` is used by every method but
/// `VonKarman`; `t` and `e` only by `VonKarman`.
pub fn effective_width(
    method: EffectiveWidth,
    b: f64,
    t: f64,
    e: f64,
    sigma: f64,
    scr: f64,
) -> Result<EffectiveWidthResult, MetallicError> {
    positive("skin width", b)?;
    positive("edge stress", sigma)?;
    let ratio = match method {
        EffectiveWidth::VonKarman { c } => {
            positive("effective width coefficient", c)?;
            positive("skin thickness", t)?;
            positive("elastic modulus", e)?;
            c * t * (e / sigma).sqrt() / b
        }
        EffectiveWidth::Winter { a } => {
            positive("skin buckling stress", scr)?;
            non_negative("Winter coefficient", a)?;
            check(
                "Winter coefficient",
                a,
                a <= 0.25,
                "at most 0.25 (above it the curve never reaches the full width)",
            )?;
            // Not cut off at sigma = scr as the others are: the curve joins
            // the full width at a lower stress, without a step.
            let lambda = (sigma / scr).sqrt();
            if lambda <= 0.5 + (0.25 - a).sqrt() {
                1.0
            } else {
                (1.0 - a / lambda) / lambda
            }
        }
        other => {
            positive("skin buckling stress", scr)?;
            let x = scr / sigma;
            if x >= 1.0 {
                1.0
            } else {
                match other {
                    EffectiveWidth::Marguerre => x.cbrt(),
                    _ => 1.2 * x.powf(0.4) - 0.65 * x.powf(0.8) + 0.45 * x.powf(1.2),
                }
            }
        }
    }
    .min(1.0);
    Ok(EffectiveWidthResult {
        width: ratio * b,
        ratio,
    })
}
