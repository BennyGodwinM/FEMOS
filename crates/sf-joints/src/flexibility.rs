//! Fastener shear flexibility (compliance, deflection/load), axial stiffness
//! and the six stiffnesses of a bush element.

use crate::{non_negative, poisson, positive, JointError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Geometry and materials of a fastened lap joint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JointGeometry {
    /// Plate 1 thickness (Huth double shear: the centre plate).
    pub t1: f64,
    /// Plate 1 modulus.
    pub e1: f64,
    /// Plate 2 thickness (Huth double shear: each outer plate).
    pub t2: f64,
    /// Plate 2 modulus.
    pub e2: f64,
    /// Fastener shank diameter.
    pub d: f64,
    /// Fastener modulus.
    pub ef: f64,
    /// Fastener Poisson ratio (used by Tate-Rosenfeld and rotational terms).
    pub nu_f: f64,
}

impl JointGeometry {
    fn validate(&self) -> Result<(), JointError> {
        positive("plate 1 thickness", self.t1)?;
        positive("plate 1 modulus", self.e1)?;
        positive("plate 2 thickness", self.t2)?;
        positive("plate 2 modulus", self.e2)?;
        positive("fastener diameter", self.d)?;
        positive("fastener modulus", self.ef)?;
        poisson("fastener Poisson ratio", self.nu_f)
    }
}

/// Number of shear planes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ShearPlanes {
    #[default]
    Single,
    Double,
}

/// Constants of the Huth formula.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HuthConstants {
    pub a: f64,
    pub b: f64,
}

impl HuthConstants {
    pub fn bolted_metallic() -> Self {
        HuthConstants {
            a: 2.0 / 3.0,
            b: 3.0,
        }
    }
    pub fn riveted_metallic() -> Self {
        HuthConstants { a: 0.4, b: 2.2 }
    }
    pub fn bolted_composite() -> Self {
        HuthConstants {
            a: 2.0 / 3.0,
            b: 4.2,
        }
    }
}

impl Default for HuthConstants {
    /// Bolted metallic.
    fn default() -> Self {
        Self::bolted_metallic()
    }
}

/// Swift (Douglas) constants: `C = a/(d Ef) + b (1/(t1 E1) + 1/(t2 E2))`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SwiftConstants {
    pub a: f64,
    pub b: f64,
}

impl Default for SwiftConstants {
    fn default() -> Self {
        SwiftConstants { a: 5.0, b: 0.8 }
    }
}

/// Multipliers of the Tate-Rosenfeld fastener shear and bending terms.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TateRosenfeldConstants {
    /// Fastener shear term multiplier, default 32/9.
    pub shear: f64,
    /// Fastener bending term multiplier, default 8/5.
    pub bending: f64,
}

impl Default for TateRosenfeldConstants {
    fn default() -> Self {
        TateRosenfeldConstants {
            shear: 32.0 / 9.0,
            bending: 8.0 / 5.0,
        }
    }
}

/// Constants of the Boeing formula.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoeingConstants {
    /// Base of the thickness factor, default 2.
    pub base: f64,
    /// Exponent on t/d, default 0.85.
    pub exponent: f64,
    /// Weight of 1/Ef, default 3/8.
    pub fastener: f64,
}

impl Default for BoeingConstants {
    fn default() -> Self {
        BoeingConstants {
            base: 2.0,
            exponent: 0.85,
            fastener: 3.0 / 8.0,
        }
    }
}

/// Constants of the Grumman formula.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GrummanConstants {
    /// Multiplier of `(t1+t2)^2/(Ef d^3)`, default 1.
    pub fastener: f64,
    /// Multiplier of the plate terms, default 3.72.
    pub plate: f64,
}

impl Default for GrummanConstants {
    fn default() -> Self {
        GrummanConstants {
            fastener: 1.0,
            plate: 3.72,
        }
    }
}

/// Selectable flexibility formula with its constants.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum FlexibilityMethod {
    /// Huth (1986). The only method here with a double-shear form.
    Huth {
        constants: HuthConstants,
        planes: ShearPlanes,
    },
    /// Swift / Douglas (1971), single shear.
    Swift(SwiftConstants),
    /// Tate and Rosenfeld, NACA TN 1051 (1946), single shear.
    TateRosenfeld(TateRosenfeldConstants),
    /// Boeing company method, single shear.
    Boeing(BoeingConstants),
    /// Grumman company method, single shear.
    Grumman(GrummanConstants),
}

/// One named contribution to a result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Term {
    pub name: String,
    pub value: f64,
}

fn term(name: &str, value: f64) -> Term {
    Term {
        name: name.to_string(),
        value,
    }
}

/// Fastener shear flexibility and its working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flexibility {
    pub method: FlexibilityMethod,
    /// Compliance C, length/force.
    pub compliance: f64,
    /// Stiffness 1/C, force/length.
    pub stiffness: f64,
    /// Intermediate values. Terms of additive formulas sum to `compliance`;
    /// for Huth the terms are the geometry factor, b/n and the bracket sum.
    pub terms: Vec<Term>,
}

/// Shear compliance of one fastener by the chosen method.
///
/// * Huth: `C = ((t1+t2)/(2d))^a (b/n) [1/(t1 E1) + 1/(n t2 E2) + 1/(2 t1 Ef) + 1/(2 n t2 Ef)]`
/// * Swift: `C = 5/(d Ef) + 0.8 [1/(t1 E1) + 1/(t2 E2)]`
/// * Tate-Rosenfeld: `C = Σ 1/(Ef ti) + Σ 1/(Ei ti) + 32 (t1+t2)(1+ν)/(9 Ef π d²)
///   + 8 (t2³ + 5 t2² t1 + 5 t2 t1² + t1³)/(5 Ef π d⁴)`
/// * Boeing: `C = Σ 2^((ti/d)^0.85)/ti [1/Ei + 3/(8 Ef)]`
/// * Grumman: `C = (t1+t2)²/(Ef d³) + 3.72 [1/(E1 t1) + 1/(E2 t2)]`
pub fn shear_flexibility(
    j: &JointGeometry,
    method: FlexibilityMethod,
) -> Result<Flexibility, JointError> {
    j.validate()?;
    let JointGeometry {
        t1,
        e1,
        t2,
        e2,
        d,
        ef,
        nu_f,
    } = *j;
    let (compliance, terms) = match method {
        FlexibilityMethod::Huth { constants, planes } => {
            non_negative("Huth exponent a", constants.a)?;
            positive("Huth constant b", constants.b)?;
            let n = match planes {
                ShearPlanes::Single => 1.0,
                ShearPlanes::Double => 2.0,
            };
            let geometry = ((t1 + t2) / (2.0 * d)).powf(constants.a);
            let joint = constants.b / n;
            let bracket = 1.0 / (t1 * e1)
                + 1.0 / (n * t2 * e2)
                + 1.0 / (2.0 * t1 * ef)
                + 1.0 / (2.0 * n * t2 * ef);
            (
                geometry * joint * bracket,
                vec![
                    term("geometry factor ((t1+t2)/2d)^a", geometry),
                    term("b/n", joint),
                    term("bracket sum", bracket),
                ],
            )
        }
        FlexibilityMethod::Swift(c) => {
            non_negative("Swift constant a", c.a)?;
            positive("Swift constant b", c.b)?;
            let terms = vec![
                term("fastener a/(d Ef)", c.a / (d * ef)),
                term("plate 1 b/(t1 E1)", c.b / (t1 * e1)),
                term("plate 2 b/(t2 E2)", c.b / (t2 * e2)),
            ];
            (sum(&terms), terms)
        }
        FlexibilityMethod::TateRosenfeld(c) => {
            non_negative("Tate-Rosenfeld shear constant", c.shear)?;
            non_negative("Tate-Rosenfeld bending constant", c.bending)?;
            let cubic = t2.powi(3) + 5.0 * t2 * t2 * t1 + 5.0 * t2 * t1 * t1 + t1.powi(3);
            let terms = vec![
                term("fastener bearing in plate 1", 1.0 / (ef * t1)),
                term("fastener bearing in plate 2", 1.0 / (ef * t2)),
                term("plate 1 bearing", 1.0 / (e1 * t1)),
                term("plate 2 bearing", 1.0 / (e2 * t2)),
                term(
                    "fastener shear",
                    c.shear * (t1 + t2) * (1.0 + nu_f) / (ef * PI * d * d),
                ),
                term(
                    "fastener bending",
                    c.bending * cubic / (ef * PI * d.powi(4)),
                ),
            ];
            (sum(&terms), terms)
        }
        FlexibilityMethod::Boeing(c) => {
            positive("Boeing base", c.base)?;
            positive("Boeing exponent", c.exponent)?;
            non_negative("Boeing fastener weight", c.fastener)?;
            let plate = |t: f64, e: f64| {
                c.base.powf((t / d).powf(c.exponent)) / t * (1.0 / e + c.fastener / ef)
            };
            let terms = vec![
                term("plate 1", plate(t1, e1)),
                term("plate 2", plate(t2, e2)),
            ];
            (sum(&terms), terms)
        }
        FlexibilityMethod::Grumman(c) => {
            non_negative("Grumman fastener constant", c.fastener)?;
            positive("Grumman plate constant", c.plate)?;
            let terms = vec![
                term(
                    "fastener",
                    c.fastener * (t1 + t2).powi(2) / (ef * d.powi(3)),
                ),
                term("plate 1", c.plate / (e1 * t1)),
                term("plate 2", c.plate / (e2 * t2)),
            ];
            (sum(&terms), terms)
        }
    };
    positive("computed compliance", compliance)?;
    Ok(Flexibility {
        method,
        compliance,
        stiffness: 1.0 / compliance,
        terms,
    })
}

fn sum(terms: &[Term]) -> f64 {
    terms.iter().map(|t| t.value).sum()
}

/// Axial stiffness of the fastener shank, `k = Ef (π d²/4) / length`.
///
/// `length` is the user's effective stretching length (often the grip, t1+t2);
/// head, nut and washer compliance are not included.
pub fn axial_stiffness(modulus: f64, diameter: f64, length: f64) -> Result<f64, JointError> {
    positive("fastener modulus", modulus)?;
    positive("fastener diameter", diameter)?;
    positive("fastener length", length)?;
    Ok(modulus * PI * diameter * diameter / 4.0 / length)
}

/// Which element axis lies along the fastener.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Axis {
    #[default]
    X,
    Y,
    Z,
}

/// Source of the axial stiffness of a bush.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum AxialModel {
    /// `EA/L` with this effective length.
    Length(f64),
    /// A user-given stiffness, force/length.
    Given(f64),
}

/// Source of the rotational stiffnesses of a bush (moment/radian).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum RotationModel {
    /// User-given torsion (about the fastener axis) and the two bending values.
    Given { torsion: f64, bending: f64 },
    /// Shank treated as a beam segment: torsion `G J / L`, bending `E I / L`,
    /// `G = Ef/(2(1+ν))`. An engineering estimate, not a joint test method.
    Beam { length: f64 },
}

/// The six stiffnesses of a bush element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BushStiffness {
    /// `[Tx, Ty, Tz, Rx, Ry, Rz]` in element axes.
    pub k: [f64; 6],
    pub shear: Flexibility,
    pub axial: f64,
    pub torsion: f64,
    pub bending: f64,
}

/// Turns a flexibility method into the six stiffnesses of a bush element:
/// shear `1/C` in the two directions normal to `axis`, axial along it,
/// torsion about it and bending about the other two.
pub fn bush_stiffness(
    j: &JointGeometry,
    method: FlexibilityMethod,
    axial: AxialModel,
    rotation: RotationModel,
    axis: Axis,
) -> Result<BushStiffness, JointError> {
    let shear = shear_flexibility(j, method)?;
    let ka = match axial {
        AxialModel::Length(l) => axial_stiffness(j.ef, j.d, l)?,
        AxialModel::Given(k) => {
            non_negative("axial stiffness", k)?;
            k
        }
    };
    let (torsion, bending) = match rotation {
        RotationModel::Given { torsion, bending } => {
            non_negative("torsional stiffness", torsion)?;
            non_negative("bending stiffness", bending)?;
            (torsion, bending)
        }
        RotationModel::Beam { length } => {
            positive("fastener length", length)?;
            let i = PI * j.d.powi(4) / 64.0;
            let g = j.ef / (2.0 * (1.0 + j.nu_f));
            (g * 2.0 * i / length, j.ef * i / length)
        }
    };
    let along = match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    };
    let mut k = [
        shear.stiffness,
        shear.stiffness,
        shear.stiffness,
        bending,
        bending,
        bending,
    ];
    k[along] = ka;
    k[along + 3] = torsion;
    Ok(BushStiffness {
        k,
        shear,
        axial: ka,
        torsion,
        bending,
    })
}
