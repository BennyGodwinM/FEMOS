//! From a model property and FE shell resultants to ply results.
//!
//! The application supplies, per element: `Nxx, Nyy, Nxy`, `Mxx, Myy, Mxy`,
//! `Qx, Qy` in element axes, the material angle, and optionally a temperature.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sf_model::types::{Id, MaterialData, PropertyData};

use crate::error::require_finite;
use crate::laminate::{cos_sin, stress_transform};
use crate::math::mul;
use crate::{
    check_recovery, expand_layup, interlaminar_shear, recover_from_resultants, Criterion,
    FailureSettings, IlsResult, LamError, Lamina, Laminate, LaminateStrength, PlyDef, Recovery,
    Strengths,
};
use crate::{recover_from_strains, ShellStrain};

/// Sign of the moments in the source of the resultants.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MomentSign {
    /// Positive moment puts the +z face in tension (this crate's convention).
    PositiveTensionTop,
    /// Positive moment puts the +z face in compression (MYSTRAN F06
    /// `ELEMENT ENGINEERING FORCES`).
    PositiveCompressionTop,
}

/// Plane about which the source takes its moments.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum MomentPlane {
    /// The reference (grid) plane, from which z0 is measured.
    #[default]
    Reference,
    /// The laminate mid-plane.
    MidPlane,
}

/// Shell resultants per unit width, element axes, as the source reports them.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ShellResultants {
    /// (Nxx, Nyy, Nxy).
    pub n: [f64; 3],
    /// (Mxx, Myy, Mxy).
    pub m: [f64; 3],
    /// (Qx, Qy).
    pub q: [f64; 2],
}

impl ShellResultants {
    /// Components in axes turned `angle` degrees counter-clockwise about +z.
    pub fn rotated(&self, angle: f64) -> ShellResultants {
        let t = stress_transform(angle);
        let (c, s) = cos_sin(angle);
        ShellResultants {
            n: mul(&t, &self.n),
            m: mul(&t, &self.m),
            q: [
                c * self.q[0] + s * self.q[1],
                -s * self.q[0] + c * self.q[1],
            ],
        }
    }
}

/// Everything the bridge needs besides the property, materials and forces.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BridgeOptions {
    /// Moment sign of the source. There is no default: a wrong sign swaps faces.
    pub moment_sign: MomentSign,
    /// Plane of the source moments.
    pub moment_plane: MomentPlane,
    /// Angle of the material x axis from the element x axis, degrees (default 0).
    pub material_angle: f64,
    /// Failure settings. The criterion field is replaced by the property's
    /// failure theory when `criterion_from_property` is true.
    pub failure: FailureSettings,
    /// Use PCOMP FT (HILL, HOFF, TSAI, STRN) if the property names one.
    pub criterion_from_property: bool,
    /// Strengths by material id, overriding those on the material.
    pub strengths: BTreeMap<Id, Strengths>,
    /// Interlaminar shear allowable; `None` uses the PCOMP SB value if non-zero.
    pub ils_allowable: Option<f64>,
}

impl BridgeOptions {
    /// Defaults: reference-plane moments, material angle 0, the property's
    /// failure theory when given (else `criterion`), no overrides.
    pub fn new(moment_sign: MomentSign, criterion: Criterion) -> BridgeOptions {
        BridgeOptions {
            moment_sign,
            moment_plane: MomentPlane::Reference,
            material_angle: 0.0,
            failure: FailureSettings::new(criterion),
            criterion_from_property: true,
            strengths: BTreeMap::new(),
            ils_allowable: None,
        }
    }
}

/// What gives the smallest margin of an element.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum GoverningCheck {
    /// A ply failure criterion (index of the ply, 0 = bottom).
    Ply(usize),
    /// Interlaminar shear.
    InterlaminarShear,
}

/// Results of one laminate shell element.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ElementResult {
    /// The laminate built from the property.
    pub laminate: Laminate,
    /// Resultants converted to material axes, reference plane, crate sign convention.
    pub resultants: ShellResultants,
    /// Ply stresses and strains.
    pub recovery: Recovery,
    /// Ply failure results.
    pub strength: LaminateStrength,
    /// Interlaminar shear; its margin is `None` without an allowable.
    pub ils: IlsResult,
    /// Smallest margin.
    pub margin: f64,
    /// Where it comes from.
    pub governing: GoverningCheck,
}

/// Build the laminate of a `PropertyData::Laminate`. `output` flags are not
/// used: every ply is analysed.
pub fn laminate_from_property<'a>(
    property: &PropertyData,
    materials: impl Fn(Id) -> Option<&'a MaterialData>,
    strength_overrides: &BTreeMap<Id, Strengths>,
) -> Result<Laminate, LamError> {
    let PropertyData::Laminate {
        plies, z0, layup, ..
    } = property
    else {
        return Err(LamError::InvalidInput("property is not a laminate".into()));
    };
    let mut defs = Vec::with_capacity(plies.len());
    for p in plies {
        let data = materials(p.mid).ok_or(LamError::MissingMaterial(p.mid))?;
        defs.push(PlyDef {
            lamina: Lamina::from_material(data)?,
            strengths: strength_overrides
                .get(&p.mid)
                .copied()
                .or_else(|| Strengths::from_material(data)),
            thickness: p.thickness,
            angle: p.angle,
        });
    }
    Laminate::new(&expand_layup(&defs, layup)?, *z0)
}

/// The criterion and factors of one element: those of the options, with the
/// property's failure theory where the options ask for it.
pub fn failure_settings(
    property: &PropertyData,
    options: &BridgeOptions,
) -> Result<FailureSettings, LamError> {
    let PropertyData::Laminate { failure_theory, .. } = property else {
        return Err(LamError::InvalidInput("property is not a laminate".into()));
    };
    let mut failure = options.failure;
    if options.criterion_from_property {
        match failure_theory.trim().to_ascii_uppercase().as_str() {
            "" => {}
            "HILL" => failure.criterion = Criterion::TsaiHill,
            "HOFF" => failure.criterion = Criterion::Hoffman,
            "TSAI" => failure.criterion = Criterion::TsaiWu,
            "STRN" => failure.criterion = Criterion::MaxStrain,
            other => return Err(LamError::Unsupported(format!("failure theory {other}"))),
        }
    }
    Ok(failure)
}

/// Ply results of one element from the strains of its reference surface in
/// element axes (see [`crate::shell_strain`]). The resultants of the result are
/// those of classical lamination theory. Nothing gives the transverse shear, so
/// interlaminar shear is not checked.
pub fn analyze_element_strains<'a>(
    property: &PropertyData,
    materials: impl Fn(Id) -> Option<&'a MaterialData>,
    strain: ShellStrain,
    temperature: Option<f64>,
    options: &BridgeOptions,
) -> Result<ElementResult, LamError> {
    let laminate = laminate_from_property(property, materials, &options.strengths)?;
    let failure = failure_settings(property, options)?;
    let PropertyData::Laminate { tref, .. } = property else {
        return Err(LamError::InvalidInput("property is not a laminate".into()));
    };
    require_finite(&[options.material_angle], "material angle")?;
    let strain = strain.rotated(options.material_angle);
    let delta_t = temperature.map_or(0.0, |t| t - tref);
    let recovery = recover_from_strains(&laminate, strain.eps0, strain.kappa, delta_t)?;
    let strength = check_recovery(&laminate, &recovery, &failure)?;
    let ils = interlaminar_shear(&laminate, 0.0, 0.0, None, failure.factor_of_safety)?;
    let resultants = ShellResultants {
        n: recovery.n,
        m: recovery.m,
        q: [0.0; 2],
    };
    let margin = strength.margin;
    let governing = GoverningCheck::Ply(strength.critical_ply);
    Ok(ElementResult {
        laminate,
        resultants,
        recovery,
        strength,
        ils,
        margin,
        governing,
    })
}

/// Ply results, interlaminar shear and governing margin of one element.
/// `temperature` is the element temperature; the change is taken from the
/// property's TREF. `None` means no thermal effect.
pub fn analyze_element<'a>(
    property: &PropertyData,
    materials: impl Fn(Id) -> Option<&'a MaterialData>,
    forces: &ShellResultants,
    temperature: Option<f64>,
    options: &BridgeOptions,
) -> Result<ElementResult, LamError> {
    let laminate = laminate_from_property(property, materials, &options.strengths)?;
    let PropertyData::Laminate {
        allowable_shear,
        tref,
        ..
    } = property
    else {
        return Err(LamError::InvalidInput("property is not a laminate".into()));
    };
    require_finite(&[options.material_angle], "material angle")?;
    require_finite(&forces.q, "Q")?;

    let failure = failure_settings(property, options)?;

    let mut r = *forces;
    if options.moment_sign == MomentSign::PositiveCompressionTop {
        r.m = r.m.map(|v| -v);
    }
    let mut r = r.rotated(options.material_angle);
    if options.moment_plane == MomentPlane::MidPlane {
        let z_mid = laminate.z0 + laminate.thickness / 2.0;
        r.m = std::array::from_fn(|i| r.m[i] + z_mid * r.n[i]);
    }

    let delta_t = temperature.map_or(0.0, |t| t - tref);
    let recovery = recover_from_resultants(&laminate, r.n, r.m, delta_t)?;
    let strength = check_recovery(&laminate, &recovery, &failure)?;
    let allowable = options
        .ils_allowable
        .or((*allowable_shear != 0.0).then_some(*allowable_shear));
    let ils = interlaminar_shear(
        &laminate,
        r.q[0],
        r.q[1],
        allowable,
        failure.factor_of_safety,
    )?;

    let mut margin = strength.margin;
    let mut governing = GoverningCheck::Ply(strength.critical_ply);
    if let Some(m) = ils.margin {
        if m < margin {
            margin = m;
            governing = GoverningCheck::InterlaminarShear;
        }
    }
    Ok(ElementResult {
        laminate,
        resultants: r,
        recovery,
        strength,
        ils,
        margin,
        governing,
    })
}
