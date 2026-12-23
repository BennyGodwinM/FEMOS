//! Plastic bending by Cozzone's trapezoidal stress block, and shape factors.

use crate::material::StressStrain;
use crate::{check, positive, MetallicError};
use serde::{Deserialize, Serialize};

/// Properties of a section symmetric about its neutral axis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Second moment of area about the neutral axis.
    pub i: f64,
    /// Extreme fibre distance.
    pub c: f64,
    /// First moment about the neutral axis of the area on one side of it.
    pub q: f64,
    /// Shape factor `k = 2 Q c / I`.
    pub k: f64,
}

impl Section {
    /// From `I`, `c` and `Q`.
    pub fn new(i: f64, c: f64, q: f64) -> Result<Self, MetallicError> {
        positive("second moment of area", i)?;
        positive("extreme fibre distance", c)?;
        positive("first moment of area", q)?;
        Ok(Section {
            i,
            c,
            q,
            k: 2.0 * q * c / i,
        })
    }

    /// Solid rectangle bending about the axis parallel to `b`: `k = 1.5`.
    pub fn rectangle(b: f64, h: f64) -> Result<Self, MetallicError> {
        positive("width", b)?;
        positive("height", h)?;
        Section::new(b * h.powi(3) / 12.0, h / 2.0, b * h * h / 8.0)
    }

    /// Round tube, `inner_diameter = 0` for a solid bar:
    /// `I = pi (D^4 - d^4)/64`, `Q = (D^3 - d^3)/12`.
    pub fn tube(outer_diameter: f64, inner_diameter: f64) -> Result<Self, MetallicError> {
        positive("outer diameter", outer_diameter)?;
        check(
            "inner diameter",
            inner_diameter,
            inner_diameter >= 0.0 && inner_diameter < outer_diameter,
            "from 0 to below the outer diameter",
        )?;
        let (o, n) = (outer_diameter, inner_diameter);
        Section::new(
            std::f64::consts::PI * (o.powi(4) - n.powi(4)) / 64.0,
            o / 2.0,
            (o.powi(3) - n.powi(3)) / 12.0,
        )
    }

    /// Solid circle: `k = 16/(3 pi)`.
    pub fn circle(diameter: f64) -> Result<Self, MetallicError> {
        Section::tube(diameter, 0.0)
    }

    /// Doubly symmetric I, or box (give the total thickness of both webs),
    /// bending about the axis parallel to the flanges.
    pub fn i_beam(
        width: f64,
        height: f64,
        flange_thickness: f64,
        web_thickness: f64,
    ) -> Result<Self, MetallicError> {
        positive("width", width)?;
        positive("height", height)?;
        check(
            "flange thickness",
            flange_thickness,
            flange_thickness > 0.0 && 2.0 * flange_thickness <= height,
            "positive and at most half the height",
        )?;
        check(
            "web thickness",
            web_thickness,
            web_thickness > 0.0 && web_thickness <= width,
            "positive and at most the width",
        )?;
        let (b, h, tf, tw) = (width, height, flange_thickness, web_thickness);
        let hw = h - 2.0 * tf;
        Section::new(
            (b * h.powi(3) - (b - tw) * hw.powi(3)) / 12.0,
            h / 2.0,
            b * tf * (h - tf) / 2.0 + tw * hw * hw / 8.0,
        )
    }
}

/// Working of a Cozzone calculation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Cozzone {
    /// Extreme fibre strain.
    pub extreme_strain: f64,
    /// Extreme fibre stress `fm` on the curve.
    pub fm: f64,
    /// Bending modulus of a rectangle from the true distribution,
    /// `3 integral(s eps d eps) / eps_m^2`.
    pub rectangle_modulus: f64,
    /// Trapezoid intercept `f0 = 2 (rectangle_modulus - fm)`.
    pub f0: f64,
    pub k: f64,
    /// Bending modulus `Fb = fm + f0 (k - 1)`, to compare with `M c / I`.
    pub fb: f64,
}

/// `Fb = fm + f0 (k - 1)` (F. P. Cozzone, J. Aero. Sci. 10, 1943; Bruhn ch.
/// C3). `f0` is defined so that the trapezoid `f0 -> fm` carries the same
/// moment as the true stress distribution on a rectangular section.
pub fn cozzone(
    curve: &impl StressStrain,
    k: f64,
    extreme_strain: f64,
) -> Result<Cozzone, MetallicError> {
    check("shape factor", k, k >= 1.0, "not less than 1")?;
    positive("extreme fibre strain", extreme_strain)?;
    let fm = curve.stress_at(extreme_strain)?;
    let rect = 3.0 * curve.stress_moment(extreme_strain)? / (extreme_strain * extreme_strain);
    let f0 = 2.0 * (rect - fm);
    Ok(Cozzone {
        extreme_strain,
        fm,
        rectangle_modulus: rect,
        f0,
        k,
        fb: fm + f0 * (k - 1.0),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BendingStrength {
    pub cozzone: Cozzone,
    pub section: Section,
    /// Moment `Fb I / c`.
    pub moment: f64,
}

/// Bending strength at a chosen extreme fibre strain. With the ultimate strain
/// this gives the modulus of rupture `fb` and the ultimate moment; with the
/// yield strain `Fy/E + offset`, the bending yield values.
pub fn bending_strength(
    curve: &impl StressStrain,
    section: &Section,
    extreme_strain: f64,
) -> Result<BendingStrength, MetallicError> {
    let c = cozzone(curve, section.k, extreme_strain)?;
    positive("second moment of area", section.i)?;
    positive("extreme fibre distance", section.c)?;
    Ok(BendingStrength {
        cozzone: c,
        section: *section,
        moment: c.fb * section.i / section.c,
    })
}
