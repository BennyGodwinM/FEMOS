//! Sandwich panels: two thin faces on a shear-flexible core.
//!
//! Face 1 is the face that a positive bending moment compresses. `x` is the
//! core ribbon (L) direction where the core is orthotropic.

use crate::plate::{Plate, Stiffness};
use crate::ritz::{self, Edges, PanelLoads, RitzOptions};
use crate::{finite, input, non_negative, poisson, positive, PanelError};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// One isotropic (or quasi-isotropic, effective-property) face sheet.
/// Allowables are positive numbers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub thickness: f64,
    pub modulus: f64,
    pub poisson: f64,
    pub tension_allowable: Option<f64>,
    pub compression_allowable: Option<f64>,
    pub shear_allowable: Option<f64>,
}

/// Core properties.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Core {
    pub thickness: f64,
    /// Transverse shear modulus `Gxz`.
    pub shear_modulus_x: f64,
    /// Transverse shear modulus `Gyz`.
    pub shear_modulus_y: f64,
    /// Through-thickness compressive modulus `Ec`.
    pub flatwise_modulus: f64,
    /// Honeycomb cell size `s` (inscribed circle diameter); `None` for foam or
    /// balsa, which switches off intracell dimpling.
    pub cell_size: Option<f64>,
    pub shear_allowable_x: Option<f64>,
    pub shear_allowable_y: Option<f64>,
    pub compression_allowable: Option<f64>,
    /// Flatwise tension allowable of the core or the face bond, the lower.
    pub tension_allowable: Option<f64>,
}

/// Faces and core.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SandwichPanel {
    pub face1: Face,
    pub face2: Face,
    pub core: Core,
}

/// How the faces' modulus is used in bending.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Behaviour {
    /// Wide panel: `E' = E / (1 - nu^2)`.
    #[default]
    Plate,
    /// Narrow beam: `E' = E`.
    Beam,
}

impl SandwichPanel {
    fn validate(&self) -> Result<(), PanelError> {
        for f in [&self.face1, &self.face2] {
            positive("face thickness", f.thickness)?;
            positive("face modulus", f.modulus)?;
            poisson("face Poisson's ratio", f.poisson)?;
            for a in [
                f.tension_allowable,
                f.compression_allowable,
                f.shear_allowable,
            ]
            .into_iter()
            .flatten()
            {
                positive("face allowable", a)?;
            }
        }
        let c = &self.core;
        positive("core thickness", c.thickness)?;
        positive("core shear modulus x", c.shear_modulus_x)?;
        positive("core shear modulus y", c.shear_modulus_y)?;
        positive("core flatwise modulus", c.flatwise_modulus)?;
        if let Some(s) = c.cell_size {
            positive("cell size", s)?;
        }
        for a in [
            c.shear_allowable_x,
            c.shear_allowable_y,
            c.compression_allowable,
            c.tension_allowable,
        ]
        .into_iter()
        .flatten()
        {
            positive("core allowable", a)?;
        }
        Ok(())
    }
}

/// Section stiffnesses per unit width.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SandwichStiffness {
    /// Distance between face mid-planes `d = c + (t1 + t2)/2`.
    pub face_separation: f64,
    /// Neutral axis measured from the mid-plane of face 1.
    pub neutral_axis: f64,
    /// `E'1 t1 + E'2 t2`.
    pub membrane: f64,
    /// Thin-face bending stiffness `E'1 t1 E'2 t2 d^2 / (E'1 t1 + E'2 t2)`.
    pub bending_thin: f64,
    /// Faces about their own mid-planes, `sum E' t^3 / 12`.
    pub face_bending: f64,
    /// Thick-face form, `bending_thin + face_bending`.
    pub bending_thick: f64,
    /// `Gcx d^2 / c`.
    pub shear_x: f64,
    /// `Gcy d^2 / c`.
    pub shear_y: f64,
}

/// Bending and transverse shear stiffness (H. G. Allen, *Analysis and Design of
/// Structural Sandwich Panels*, 1969, chapter 2; Zenkert, *An Introduction to
/// Sandwich Construction*, chapter 3). The core's in-plane stiffness is
/// neglected.
pub fn stiffness(
    panel: &SandwichPanel,
    behaviour: Behaviour,
) -> Result<SandwichStiffness, PanelError> {
    panel.validate()?;
    let eff = |f: &Face| match behaviour {
        Behaviour::Plate => f.modulus / (1.0 - f.poisson * f.poisson),
        Behaviour::Beam => f.modulus,
    };
    let (f1, f2, c) = (&panel.face1, &panel.face2, &panel.core);
    let (e1, e2) = (eff(f1), eff(f2));
    let d = c.thickness + 0.5 * (f1.thickness + f2.thickness);
    let (a1, a2) = (e1 * f1.thickness, e2 * f2.thickness);
    let thin = a1 * a2 * d * d / (a1 + a2);
    let own = (e1 * f1.thickness.powi(3) + e2 * f2.thickness.powi(3)) / 12.0;
    Ok(SandwichStiffness {
        face_separation: d,
        neutral_axis: a2 * d / (a1 + a2),
        membrane: a1 + a2,
        bending_thin: thin,
        face_bending: own,
        bending_thick: thin + own,
        shear_x: c.shear_modulus_x * d * d / c.thickness,
        shear_y: c.shear_modulus_y * d * d / c.thickness,
    })
}

/// Overall buckling of a shear-flexible simply supported panel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShearFlexibleBuckling {
    /// Multiplier on `(nx, ny)` at buckling; `None` if neither is destabilising.
    pub load_factor: Option<f64>,
    pub m: usize,
    pub n: usize,
    /// The same with rigid transverse shear (classical plate theory).
    pub classical_load_factor: Option<f64>,
}

/// First-order shear deformation (Reissner-Mindlin) Navier solution for a
/// simply supported specially orthotropic panel `a x b` under `Nx`, `Ny`
/// (compression positive), with transverse shear stiffnesses `sx`, `sy`:
///
/// `w = W sin sin`, `phi_x = X cos sin`, `phi_y = Y sin cos`; the rotations are
/// condensed out and `lambda = K_w / (Nx alpha^2 + Ny beta^2)` is minimised
/// over `m, n <= max_half_waves` (`alpha = m pi/a`, `beta = n pi/b`). Source:
/// J. N. Reddy, *Mechanics of Laminated Composite Plates and Shells*, chapter
/// on first-order theory. Infinite `sx`, `sy` give the classical plate.
///
/// As `m` grows `lambda` tends to `sx / Nx` (shear crimping), so when crimping
/// governs, the minimum sits at the half-wave limit and `lambda` is slightly
/// above the crimping value; [`check`] reports crimping separately.
pub fn shear_flexible_buckling(
    plate: &Plate,
    sx: f64,
    sy: f64,
    nx: f64,
    ny: f64,
    max_half_waves: usize,
) -> Result<ShearFlexibleBuckling, PanelError> {
    positive("plate length a", plate.a)?;
    positive("plate width b", plate.b)?;
    plate.stiffness.validate_orthotropic()?;
    for (name, s) in [("shear stiffness x", sx), ("shear stiffness y", sy)] {
        if s.is_nan() || s <= 0.0 {
            return Err(input(name, s, "greater than zero"));
        }
    }
    finite("Nx", nx)?;
    finite("Ny", ny)?;
    if max_half_waves == 0 || max_half_waves > 5000 {
        return Err(input(
            "maximum half-waves",
            max_half_waves as f64,
            "between 1 and 5000",
        ));
    }
    let mut best: Option<(f64, usize, usize)> = None;
    let mut classical: Option<f64> = None;
    for m in 1..=max_half_waves {
        for n in 1..=max_half_waves {
            let al = m as f64 * PI / plate.a;
            let be = n as f64 * PI / plate.b;
            let load = nx * al * al + ny * be * be;
            if load <= 0.0 {
                continue;
            }
            let (k_eff, k_classical) = mode_stiffness(&plate.stiffness, sx, sy, al, be);
            let l = k_eff / load;
            if best.is_none_or(|b| l < b.0) {
                best = Some((l, m, n));
            }
            let lc = k_classical / load;
            classical = Some(classical.map_or(lc, |c: f64| c.min(lc)));
        }
    }
    Ok(ShearFlexibleBuckling {
        load_factor: best.map(|b| b.0),
        m: best.map_or(0, |b| b.1),
        n: best.map_or(0, |b| b.2),
        classical_load_factor: classical,
    })
}

/// Modal stiffness of `w` after condensing the rotations, and its classical value.
fn mode_stiffness(d: &Stiffness, sx: f64, sy: f64, al: f64, be: f64) -> (f64, f64) {
    let classical =
        d.d11 * al.powi(4) + 2.0 * (d.d12 + 2.0 * d.d66) * al * al * be * be + d.d22 * be.powi(4);
    // Bending part of the rotation equations.
    let h11 = d.d11 * al * al + d.d66 * be * be;
    let h22 = d.d22 * be * be + d.d66 * al * al;
    let h12 = (d.d12 + d.d66) * al * be;
    let det_h = h11 * h22 - h12 * h12;
    // Condensation written without subtracting large near-equal numbers:
    // K_w = k^T (H^-1 + S^-1)^-1 k, k = (alpha, beta).
    let m11 = h22 / det_h + 1.0 / sx;
    let m22 = h11 / det_h + 1.0 / sy;
    let m12 = -h12 / det_h;
    let k = (m22 * al * al - 2.0 * m12 * al * be + m11 * be * be) / (m11 * m22 - m12 * m12);
    (k, classical)
}

/// Named coefficients `k` of `sigma = k (Ef Ec Gc)^(1/3)` for solid cores.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum SolidWrinkling {
    /// 0.5: Hoff and Mautner (1945), their recommendation fitted to tests.
    #[default]
    HoffMautnerDesign,
    /// 0.78: Allen (1969), theoretical.
    Allen,
    /// 0.825: theoretical. NASA/CR-1999-208994 (eq 9) attributes it to
    /// D. Williams (1947), not to Plantema (1966) as the variant name suggests.
    Plantema,
    /// 0.91: Hoff and Mautner (1945), theoretical.
    HoffMautnerTheory,
    Custom(f64),
}

impl SolidWrinkling {
    pub fn coefficient(self) -> f64 {
        match self {
            SolidWrinkling::HoffMautnerDesign => 0.5,
            SolidWrinkling::Allen => 0.78,
            SolidWrinkling::Plantema => 0.825,
            SolidWrinkling::HoffMautnerTheory => 0.91,
            SolidWrinkling::Custom(k) => k,
        }
    }
}

/// Named coefficients `k` of `sigma = k sqrt(Ec Ef tf / c)` for honeycomb.
///
/// Both presets are theoretical values for a perfect face. Imperfections lower
/// the real stress; put a test-based value in `Custom`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum HoneycombWrinkling {
    /// 0.82, the usual rounding, attributed to Yusuff (NASA/CR-1999-208994,
    /// section on test correlation). The Hexcel HexWeb guide does not give it.
    #[default]
    Rounded,
    /// `sqrt(2/3) = 0.816`: face on an elastic foundation of half the core.
    Theoretical,
    Custom(f64),
}

impl HoneycombWrinkling {
    pub fn coefficient(self) -> f64 {
        match self {
            HoneycombWrinkling::Rounded => 0.82,
            HoneycombWrinkling::Theoretical => (2.0_f64 / 3.0).sqrt(),
            HoneycombWrinkling::Custom(k) => k,
        }
    }
}

/// Which wrinkling formula applies.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum WrinklingModel {
    Solid(SolidWrinkling),
    Honeycomb(HoneycombWrinkling),
}

impl Default for WrinklingModel {
    fn default() -> Self {
        WrinklingModel::Solid(SolidWrinkling::default())
    }
}

/// A local instability stress and the coefficient used.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LocalStress {
    pub stress: f64,
    pub coefficient: f64,
}

/// Face wrinkling on a solid core, `sigma = k (Ef Ec Gc)^(1/3)` (N. J. Hoff and
/// S. E. Mautner, J. Aeronautical Sciences 12, 1945).
pub fn wrinkling_solid(
    k: SolidWrinkling,
    face_modulus: f64,
    flatwise_modulus: f64,
    shear_modulus: f64,
) -> Result<LocalStress, PanelError> {
    let k = k.coefficient();
    positive("wrinkling coefficient", k)?;
    positive("face modulus", face_modulus)?;
    positive("core flatwise modulus", flatwise_modulus)?;
    positive("core shear modulus", shear_modulus)?;
    Ok(LocalStress {
        stress: k * (face_modulus * flatwise_modulus * shear_modulus).cbrt(),
        coefficient: k,
    })
}

/// Symmetric face wrinkling on a honeycomb core,
/// `sigma = k sqrt(Ec Ef tf / c)`.
pub fn wrinkling_honeycomb(
    k: HoneycombWrinkling,
    face_modulus: f64,
    flatwise_modulus: f64,
    face_thickness: f64,
    core_thickness: f64,
) -> Result<LocalStress, PanelError> {
    let k = k.coefficient();
    positive("wrinkling coefficient", k)?;
    positive("face modulus", face_modulus)?;
    positive("core flatwise modulus", flatwise_modulus)?;
    positive("face thickness", face_thickness)?;
    positive("core thickness", core_thickness)?;
    Ok(LocalStress {
        stress: k * (flatwise_modulus * face_modulus * face_thickness / core_thickness).sqrt(),
        coefficient: k,
    })
}

/// Coefficient of [`dimpling`] in common use.
pub const DIMPLING_COEFFICIENT: f64 = 2.0;

/// Intracell dimpling of a face over a honeycomb cell,
/// `sigma = k Ef / (1 - nu^2) (tf/s)^2`, `k = 2` (C. B. Norris, Forest Products
/// Laboratory, as quoted in NASA CR-1457, section 2.1.1, which cites the 1964
/// note FPL-026). The Hexcel HexWeb guide prints `2 Ef (tf/s)^2`, without
/// `1 - nu^2`.
pub fn dimpling(
    coefficient: f64,
    face_modulus: f64,
    nu: f64,
    face_thickness: f64,
    cell_size: f64,
) -> Result<LocalStress, PanelError> {
    positive("dimpling coefficient", coefficient)?;
    positive("face modulus", face_modulus)?;
    poisson("face Poisson's ratio", nu)?;
    positive("face thickness", face_thickness)?;
    positive("cell size", cell_size)?;
    Ok(LocalStress {
        stress: coefficient * face_modulus / (1.0 - nu * nu) * (face_thickness / cell_size).powi(2),
        coefficient,
    })
}

/// Loads on a sandwich section.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct SandwichLoads {
    /// Running loads, `Nx`, `Ny` compression positive.
    pub nx: f64,
    pub ny: f64,
    pub nxy: f64,
    /// Running moments; positive compresses face 1.
    pub mx: f64,
    pub my: f64,
    pub mxy: f64,
    /// Transverse shear per unit width.
    pub vx: f64,
    pub vy: f64,
    /// Local through-thickness force, positive pulls the faces apart.
    pub flatwise_force: f64,
    /// Area that carries `flatwise_force`.
    pub flatwise_area: f64,
}

/// Choices of a sandwich check.
///
/// Defaults: plate moduli; solid-core wrinkling with `k = 0.5`; dimpling
/// `k = 2`; factor of safety 1; core shear interaction exponent 2; no overall
/// buckling (`panel_size = None`); 60 half-waves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SandwichOptions {
    pub behaviour: Behaviour,
    pub wrinkling: WrinklingModel,
    pub dimpling_coefficient: f64,
    pub safety_factor: f64,
    /// Exponent `p` of `(tx/Fx)^p + (ty/Fy)^p = 1`.
    pub core_shear_exponent: f64,
    /// `(a, b)` of a simply supported flat panel, to check overall buckling.
    pub panel_size: Option<(f64, f64)>,
    /// Use thin-face bending stiffness for buckling instead of the thick form.
    pub thin_face_buckling: bool,
    pub max_half_waves: usize,
    /// Series used for overall buckling when `Nxy` is not zero.
    pub ritz: RitzOptions,
}

impl Default for SandwichOptions {
    fn default() -> Self {
        SandwichOptions {
            behaviour: Behaviour::Plate,
            wrinkling: WrinklingModel::default(),
            dimpling_coefficient: DIMPLING_COEFFICIENT,
            safety_factor: 1.0,
            core_shear_exponent: 2.0,
            panel_size: None,
            thin_face_buckling: false,
            max_half_waves: 60,
            ritz: RitzOptions::default(),
        }
    }
}

/// Failure mode of a sandwich panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureMode {
    FaceTension,
    FaceCompression,
    FaceShear,
    OverallBuckling,
    ShearCrimping,
    Wrinkling,
    Dimpling,
    CoreShear,
    FlatwiseTension,
    CoreCrushing,
}

/// One mode of a check. `applied` is unfactored.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModeResult {
    pub mode: FailureMode,
    /// 1 or 2 for face modes.
    pub face: Option<u8>,
    pub applied: f64,
    pub allowable: f64,
    /// `allowable / (safety_factor * applied) - 1`.
    pub margin: f64,
}

/// Face stresses, tension positive.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct FaceStress {
    pub x: f64,
    pub y: f64,
    pub xy: f64,
    /// Algebraically smallest principal stress.
    pub min_principal: f64,
}

/// Working and margins of a sandwich check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SandwichCheck {
    pub stiffness: SandwichStiffness,
    pub face_stress: [FaceStress; 2],
    /// Core shear stresses `V/d`.
    pub core_shear: [f64; 2],
    pub modes: Vec<ModeResult>,
    /// Index into `modes` of the smallest margin.
    pub governing: Option<usize>,
    /// Loaded modes that were not checked, with the reason.
    pub not_checked: Vec<String>,
}

/// Checks every failure mode and finds the governing one.
///
/// Face stresses: membrane load shared in proportion to `E' t`, moments as a
/// couple `M/(d t)`. Wrinkling and dimpling use the largest compressive
/// principal stress of each face and the smaller core shear modulus
/// (conservative). Core shear `tau = V/d`. Crimping compares the largest
/// compressive principal running load with `min(Sx, Sy)`. Overall buckling uses
/// [`shear_flexible_buckling`], or with `Nxy` the classical Ritz load reduced by
/// [`crate::plate::transverse_shear_correction`] with `min(Sx, Sy)`; face
/// material is treated as isotropic with face 1's Poisson's ratio.
pub fn check(
    panel: &SandwichPanel,
    loads: &SandwichLoads,
    options: &SandwichOptions,
) -> Result<SandwichCheck, PanelError> {
    let st = stiffness(panel, options.behaviour)?;
    let l = loads;
    for (name, v) in [
        ("Nx", l.nx),
        ("Ny", l.ny),
        ("Nxy", l.nxy),
        ("Mx", l.mx),
        ("My", l.my),
        ("Mxy", l.mxy),
        ("Vx", l.vx),
        ("Vy", l.vy),
        ("flatwise force", l.flatwise_force),
    ] {
        finite(name, v)?;
    }
    non_negative("flatwise area", l.flatwise_area)?;
    positive("factor of safety", options.safety_factor)?;
    positive("core shear exponent", options.core_shear_exponent)?;
    let fs = options.safety_factor;
    let c = &panel.core;
    let faces = [&panel.face1, &panel.face2];
    let d = st.face_separation;
    let mut modes = Vec::new();
    let mut not_checked = Vec::new();
    let mut add = |mode, face, applied: f64, allowable: f64| {
        if applied > 0.0 {
            modes.push(ModeResult {
                mode,
                face,
                applied,
                allowable,
                margin: allowable / (fs * applied) - 1.0,
            });
        }
    };

    let mut face_stress = [FaceStress::default(); 2];
    for (i, f) in faces.iter().enumerate() {
        let id = Some(i as u8 + 1);
        let e = match options.behaviour {
            Behaviour::Plate => f.modulus / (1.0 - f.poisson * f.poisson),
            Behaviour::Beam => f.modulus,
        };
        let share = e / st.membrane;
        let couple = if i == 0 { -1.0 } else { 1.0 } / (d * f.thickness);
        let x = -l.nx * share + l.mx * couple;
        let y = -l.ny * share + l.my * couple;
        let xy = l.nxy * share + l.mxy * couple;
        let min_principal = 0.5 * (x + y) - (0.5 * (x - y)).hypot(xy);
        face_stress[i] = FaceStress {
            x,
            y,
            xy,
            min_principal,
        };
        for (mode, applied, allowable) in [
            (FailureMode::FaceTension, x.max(y), f.tension_allowable),
            (
                FailureMode::FaceCompression,
                -x.min(y),
                f.compression_allowable,
            ),
            (FailureMode::FaceShear, xy.abs(), f.shear_allowable),
        ] {
            match allowable {
                Some(a) => add(mode, id, applied, a),
                None if applied > 0.0 => {
                    not_checked.push(format!("{mode:?} of face {}: no allowable", i + 1))
                }
                None => {}
            }
        }
        let compression = -min_principal;
        if compression > 0.0 {
            let w = match options.wrinkling {
                WrinklingModel::Solid(k) => wrinkling_solid(
                    k,
                    f.modulus,
                    c.flatwise_modulus,
                    c.shear_modulus_x.min(c.shear_modulus_y),
                )?,
                WrinklingModel::Honeycomb(k) => {
                    wrinkling_honeycomb(k, f.modulus, c.flatwise_modulus, f.thickness, c.thickness)?
                }
            };
            add(FailureMode::Wrinkling, id, compression, w.stress);
            if let Some(s) = c.cell_size {
                let dm = dimpling(
                    options.dimpling_coefficient,
                    f.modulus,
                    f.poisson,
                    f.thickness,
                    s,
                )?;
                add(FailureMode::Dimpling, id, compression, dm.stress);
            }
        }
    }

    // Largest compressive principal running load.
    let principal = 0.5 * (l.nx + l.ny) + (0.5 * (l.nx - l.ny)).hypot(l.nxy);
    let s_min = st.shear_x.min(st.shear_y);
    add(FailureMode::ShearCrimping, None, principal, s_min);

    if principal > 0.0 {
        if let Some((a, b)) = options.panel_size {
            let bending = if options.thin_face_buckling {
                st.bending_thin
            } else {
                st.bending_thick
            };
            let plate = Plate {
                a,
                b,
                stiffness: Stiffness::isotropic(bending, panel.face1.poisson),
            };
            let factor = if l.nxy == 0.0 {
                shear_flexible_buckling(
                    &plate,
                    st.shear_x,
                    st.shear_y,
                    l.nx,
                    l.ny,
                    options.max_half_waves,
                )?
                .load_factor
            } else {
                let loads = PanelLoads {
                    nx: l.nx,
                    ny: l.ny,
                    nxy: l.nxy,
                };
                ritz::buckling(&plate, &Edges::default(), &loads, &options.ritz)?
                    .load_factor
                    // N_bend and N_shear on the same principal load.
                    .map(|f| 1.0 / (1.0 / f + principal / s_min))
            };
            if let Some(f) = factor {
                add(FailureMode::OverallBuckling, None, principal, f * principal);
            }
        } else {
            not_checked.push("overall buckling: no panel size".to_string());
        }
    }

    let tau = [l.vx / d, l.vy / d];
    if tau[0] != 0.0 || tau[1] != 0.0 {
        let ratio = |t: f64, a: Option<f64>| {
            if t == 0.0 {
                Some(0.0)
            } else {
                a.map(|a| t.abs() / a)
            }
        };
        match (
            ratio(tau[0], c.shear_allowable_x),
            ratio(tau[1], c.shear_allowable_y),
        ) {
            (Some(rx), Some(ry)) => {
                let p = options.core_shear_exponent;
                let r = (rx.powf(p) + ry.powf(p)).powf(1.0 / p);
                let applied = tau[0].hypot(tau[1]);
                add(FailureMode::CoreShear, None, applied, applied / r);
            }
            _ => not_checked.push("core shear: no allowable".to_string()),
        }
    }

    if l.flatwise_force != 0.0 {
        positive("flatwise area", l.flatwise_area)?;
        let stress = l.flatwise_force.abs() / l.flatwise_area;
        let (mode, allowable) = if l.flatwise_force > 0.0 {
            (FailureMode::FlatwiseTension, c.tension_allowable)
        } else {
            (FailureMode::CoreCrushing, c.compression_allowable)
        };
        match allowable {
            Some(a) => add(mode, None, stress, a),
            None => not_checked.push(format!("{mode:?}: no allowable")),
        }
    }

    let governing = modes
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.margin.total_cmp(&b.1.margin))
        .map(|(i, _)| i);
    Ok(SandwichCheck {
        stiffness: st,
        face_stress,
        core_shear: tau,
        modes,
        governing,
        not_checked,
    })
}
