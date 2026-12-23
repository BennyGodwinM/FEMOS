//! Checks of the plate at a fastener hole: bearing, net section, shear-out and
//! composite bearing/bypass interaction.

use crate::{finite, margin, non_negative, positive, Factors, JointError};
use serde::{Deserialize, Serialize};

/// Result of a single stress-against-allowable check.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StressCheck {
    /// Area the load is divided by.
    pub area: f64,
    pub stress: f64,
    pub load_factor: f64,
    pub factored_stress: f64,
    pub allowable: f64,
    /// `allowable/factored - 1`; `None` when unloaded.
    pub margin: Option<f64>,
}

fn stress_check(
    load: f64,
    area: f64,
    concentration: f64,
    allowable: f64,
    factors: Factors,
) -> Result<StressCheck, JointError> {
    finite("load", load)?;
    positive("allowable", allowable)?;
    let f = factors.total()?;
    let stress = concentration * load.abs() / area;
    Ok(StressCheck {
        area,
        stress,
        load_factor: f,
        factored_stress: f * stress,
        allowable,
        margin: margin(allowable, f * stress),
    })
}

/// Bearing: `σbr = P/(d t)`.
pub fn bearing(
    load: f64,
    diameter: f64,
    thickness: f64,
    allowable: f64,
    factors: Factors,
) -> Result<StressCheck, JointError> {
    positive("hole diameter", diameter)?;
    positive("thickness", thickness)?;
    stress_check(load, diameter * thickness, 1.0, allowable, factors)
}

/// Net-section tension: `σ = Kt P / ((w - n d) t)`.
///
/// `load` is the whole load crossing the section (bearing plus bypass),
/// `holes` the number of holes across width `width`, and `concentration` the
/// user's stress-concentration or efficiency factor (1.0 = plain net stress).
#[allow(clippy::too_many_arguments)]
pub fn net_section(
    load: f64,
    width: f64,
    diameter: f64,
    holes: u32,
    thickness: f64,
    concentration: f64,
    allowable: f64,
    factors: Factors,
) -> Result<StressCheck, JointError> {
    positive("width", width)?;
    positive("hole diameter", diameter)?;
    positive("thickness", thickness)?;
    positive("concentration factor", concentration)?;
    let net = width - f64::from(holes) * diameter;
    positive("net width (width - holes * diameter)", net)?;
    stress_check(load, net * thickness, concentration, allowable, factors)
}

/// Length of each of the two shear-out planes, from the edge distance `e`
/// (hole centre to free edge).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum ShearOutLength {
    /// `e - d/2` (hole edge to plate edge). Default, the conservative choice.
    #[default]
    HoleEdge,
    /// `e` (hole centre to plate edge).
    HoleCentre,
    /// `e - (d/2) cos θ`: planes start at angle θ from the load line.
    /// The customary θ is 40 degrees.
    Angle(f64),
}

/// Shear-out on two planes: `τ = P / (2 L t)` with `L` from [`ShearOutLength`].
pub fn shear_out(
    load: f64,
    edge_distance: f64,
    diameter: f64,
    thickness: f64,
    length: ShearOutLength,
    allowable: f64,
    factors: Factors,
) -> Result<StressCheck, JointError> {
    positive("edge distance", edge_distance)?;
    positive("hole diameter", diameter)?;
    positive("thickness", thickness)?;
    positive(
        "edge distance minus hole radius",
        edge_distance - 0.5 * diameter,
    )?;
    let l = match length {
        ShearOutLength::HoleEdge => edge_distance - 0.5 * diameter,
        ShearOutLength::HoleCentre => edge_distance,
        ShearOutLength::Angle(deg) => {
            finite("shear-out angle", deg)?;
            edge_distance - 0.5 * diameter * deg.to_radians().cos()
        }
    };
    stress_check(load, 2.0 * l * thickness, 1.0, allowable, factors)
}

/// Bypass running load left after a fastener takes `fastener_load` out of a
/// strip of width `width`: `N_bypass = N_total - P/width`.
pub fn bypass_running_load(
    total_running_load: f64,
    fastener_load: f64,
    width: f64,
) -> Result<f64, JointError> {
    finite("total running load", total_running_load)?;
    finite("fastener load", fastener_load)?;
    positive("width", width)?;
    Ok(total_running_load - fastener_load / width)
}

/// How the bypass running load is turned into the envelope's abscissa.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BypassMeasure {
    /// Gross-section stress `N/t`.
    Stress,
    /// Gross-section strain `N/(t E)` with this laminate modulus.
    Strain { modulus: f64 },
}

/// Margin of a bearing/bypass pair against an interaction envelope.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BearingBypass {
    pub bearing_stress: f64,
    /// Bypass stress or strain, tension positive.
    pub bypass: f64,
    pub load_factor: f64,
    pub factored_bearing: f64,
    pub factored_bypass: f64,
    /// Multiplier on the factored pair that reaches the envelope.
    pub strength_ratio: Option<f64>,
    pub margin: Option<f64>,
    /// The envelope point `[bypass, bearing]` that is reached.
    pub limit_point: Option<[f64; 2]>,
    /// Index of the envelope segment that is reached.
    pub segment: Option<usize>,
}

/// Composite bearing/bypass interaction.
///
/// `envelope` is a piecewise-linear curve of `[bypass, bearing stress]` points
/// (tension bypass positive, bearing not negative) in the order they are
/// joined. The margin is taken along the proportional-load ray from the origin:
/// the smallest `s > 0` with `s * (bypass, bearing)` on the curve gives
/// margin `= s - 1`.
#[allow(clippy::too_many_arguments)]
pub fn bearing_bypass(
    fastener_load: f64,
    diameter: f64,
    thickness: f64,
    bypass_running_load: f64,
    measure: BypassMeasure,
    envelope: &[[f64; 2]],
    factors: Factors,
) -> Result<BearingBypass, JointError> {
    finite("fastener load", fastener_load)?;
    finite("bypass running load", bypass_running_load)?;
    positive("hole diameter", diameter)?;
    positive("thickness", thickness)?;
    if envelope.len() < 2 {
        return Err(JointError::Unsolvable(
            "the bearing/bypass envelope needs at least two points".into(),
        ));
    }
    for p in envelope {
        finite("envelope bypass value", p[0])?;
        non_negative("envelope bearing value", p[1])?;
    }
    let f = factors.total()?;
    let bearing_stress = fastener_load.abs() / (diameter * thickness);
    let bypass = match measure {
        BypassMeasure::Stress => bypass_running_load / thickness,
        BypassMeasure::Strain { modulus } => {
            positive("laminate modulus", modulus)?;
            bypass_running_load / (thickness * modulus)
        }
    };
    let mut out = BearingBypass {
        bearing_stress,
        bypass,
        load_factor: f,
        factored_bearing: f * bearing_stress,
        factored_bypass: f * bypass,
        strength_ratio: None,
        margin: None,
        limit_point: None,
        segment: None,
    };
    let (dx, dy) = (out.factored_bypass, out.factored_bearing);
    if dx == 0.0 && dy == 0.0 {
        return Ok(out);
    }
    for (i, w) in envelope.windows(2).enumerate() {
        let (p, q) = (w[0], w[1]);
        let (ex, ey) = (q[0] - p[0], q[1] - p[1]);
        let det = ex * dy - dx * ey;
        if det.abs() <= 1e-14 * ex.hypot(ey) * dx.hypot(dy) {
            continue; // segment parallel to the load ray
        }
        let s = (ex * p[1] - p[0] * ey) / det;
        let along = (dx * p[1] - dy * p[0]) / det;
        if s > 0.0
            && (-1e-9..=1.0 + 1e-9).contains(&along)
            && out.strength_ratio.is_none_or(|b| s < b)
        {
            out.strength_ratio = Some(s);
            out.margin = Some(s - 1.0);
            out.limit_point = Some([s * dx, s * dy]);
            out.segment = Some(i);
        }
    }
    if out.strength_ratio.is_none() {
        return Err(JointError::Unsolvable(format!(
            "the envelope does not cross the load ray through bypass {dx}, bearing {dy}"
        )));
    }
    Ok(out)
}
