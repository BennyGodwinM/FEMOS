//! Newman-Raju stress intensity factors for semi-elliptical surface cracks and
//! quarter-elliptical corner cracks in finite plates under tension and bending.
//!
//! Source: J.C. Newman Jr. and I.S. Raju, "Stress-intensity factor equations
//! for cracks in three-dimensional finite bodies subjected to tension and
//! bending loads", NASA TM-85793, 1984. Equation numbers are those of the
//! report.
//!
//! `a` is the crack depth (through the thickness `t`), `c` the half length of a
//! surface crack or the length of a corner crack along the face. The angle
//! `phi` (degrees) is the ellipse parameter measured from the plate face that
//! `c` lies in: for a surface crack 0 is the surface point and 90 the deepest.

use crate::{check, finite, positive, Result};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Loads and geometry of a part-through crack.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PartCrack {
    pub a: f64,
    pub c: f64,
    pub thickness: f64,
    /// Surface crack: half the plate width. Corner crack: the plate width.
    pub b: f64,
    /// Remote tension stress.
    pub tension: f64,
    /// Remote outer-fibre bending stress (tension on the cracked face).
    pub bending: f64,
}

/// Stress intensity at one point of the crack front, with its factors.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PartCrackSif {
    pub phi: f64,
    /// Shape factor (square of the elliptic integral, approximated).
    pub q: f64,
    pub m1: f64,
    pub m2: f64,
    pub m3: f64,
    /// `g` (surface) or `g1 g2` (corner).
    pub g: f64,
    pub f_phi: f64,
    pub f_w: f64,
    /// Bending multiplier.
    pub h: f64,
    /// Boundary correction `F`.
    pub f: f64,
    pub k: f64,
}

fn validate(p: &PartCrack, phi: f64, phi_max: f64) -> Result<()> {
    positive("crack depth a", p.a)?;
    positive("crack length c", p.c)?;
    positive("thickness", p.thickness)?;
    positive("width b", p.b)?;
    finite("tension stress", p.tension)?;
    finite("bending stress", p.bending)?;
    check(
        "phi",
        phi,
        (0.0..=phi_max).contains(&phi),
        "inside the crack front range",
    )?;
    check("c/b", p.c / p.b, p.c / p.b < 0.5, "below 0.5")
}

/// `Q = 1 + 1.464 (a/c)^1.65` (with `c/a` when `a > c`), eq. 2.
fn shape_factor(ac: f64) -> f64 {
    1.0 + 1.464 * ac.min(1.0 / ac).powf(1.65)
}

/// Eqs. 10 and 13.
fn angle_factor(ac: f64, sin: f64, cos: f64) -> f64 {
    if ac <= 1.0 {
        (ac * ac * cos * cos + sin * sin).powf(0.25)
    } else {
        (sin * sin / (ac * ac) + cos * cos).powf(0.25)
    }
}

/// Bending multiplier, eqs. 20-25, 30-36, 46 and 52.
fn bending(ac: f64, at: f64, sin: f64, corner: bool) -> f64 {
    let (p, h1, g21, g22);
    if ac <= 1.0 {
        p = 0.2 + ac + 0.6 * at;
        h1 = 1.0 - 0.34 * at - 0.11 * ac * at;
        g21 = -1.22 - 0.12 * ac;
        let first = if corner { 0.64 } else { 0.55 };
        g22 = first - 1.05 * ac.powf(0.75) + 0.47 * ac.powf(1.5);
    } else {
        let ca = 1.0 / ac;
        p = 0.2 + ca + 0.6 * at;
        let g11 = -0.04 - 0.41 * ca;
        let g12 = 0.55 - 1.93 * ca.powf(0.75) + 1.38 * ca.powf(1.5);
        h1 = 1.0 + g11 * at + g12 * at * at;
        g21 = -2.11 + 0.77 * ca;
        let first = if corner { 0.64 } else { 0.55 };
        g22 = first - 0.72 * ca.powf(0.75) + 0.14 * ca.powf(1.5);
    }
    let h2 = 1.0 + g21 * at + g22 * at * at;
    h1 + (h2 - h1) * sin.powf(p)
}

fn finish(p: &PartCrack, mut out: PartCrackSif) -> PartCrackSif {
    let at = p.a / p.thickness;
    out.f = (out.m1 + out.m2 * at.powi(2) + out.m3 * at.powi(4)) * out.g * out.f_phi * out.f_w;
    out.k = (p.tension + out.h * p.bending) * (PI * p.a / out.q).sqrt() * out.f;
    out
}

/// Semi-elliptical surface crack (eqs. 14-36). Range: `0 < a/c <= 2`,
/// `c/b < 0.5`, `0 <= phi <= 180`, `a/t < 1` (and `< 1.25 (a/c + 0.6)` for
/// `a/c <= 0.2`).
pub fn surface_crack(p: PartCrack, phi: f64) -> Result<PartCrackSif> {
    validate(&p, phi, 180.0)?;
    let (ac, at) = (p.a / p.c, p.a / p.thickness);
    check("a/c", ac, ac <= 2.0, "at most 2")?;
    let limit = if ac <= 0.2 {
        (1.25 * (ac + 0.6)).min(1.0)
    } else {
        1.0
    };
    check("a/t", at, at < limit, "below the validity limit (eq. 4)")?;
    let (sin, cos) = phi.to_radians().sin_cos();
    let sin = sin.max(0.0);
    let (m1, m2, m3, g);
    if ac <= 1.0 {
        m1 = 1.13 - 0.09 * ac;
        m2 = -0.54 + 0.89 / (0.2 + ac);
        m3 = 0.5 - 1.0 / (0.65 + ac) + 14.0 * (1.0 - ac).powi(24);
        g = 1.0 + (0.1 + 0.35 * at * at) * (1.0 - sin).powi(2);
    } else {
        let ca = 1.0 / ac;
        m1 = ca.sqrt() * (1.0 + 0.04 * ca);
        m2 = 0.2 * ca.powi(4);
        m3 = -0.11 * ca.powi(4);
        g = 1.0 + (0.1 + 0.35 * ca * at * at) * (1.0 - sin).powi(2);
    }
    // Eq. 11.
    let f_w = (1.0 / (PI * p.c / (2.0 * p.b) * at.sqrt()).cos()).sqrt();
    Ok(finish(
        &p,
        PartCrackSif {
            phi,
            q: shape_factor(ac),
            m1,
            m2,
            m3,
            g,
            f_phi: angle_factor(ac, sin, cos),
            f_w,
            h: bending(ac, at, sin, false),
            f: 0.0,
            k: 0.0,
        },
    ))
}

/// Quarter-elliptical corner crack (eqs. 37-52). Range: `0.2 <= a/c <= 2`,
/// `a/t < 1`, `c/b < 0.5`, `0 <= phi <= 90`.
pub fn corner_crack(p: PartCrack, phi: f64) -> Result<PartCrackSif> {
    validate(&p, phi, 90.0)?;
    let (ac, at) = (p.a / p.c, p.a / p.thickness);
    check("a/c", ac, (0.2..=2.0).contains(&ac), "between 0.2 and 2")?;
    check("a/t", at, at < 1.0, "below 1")?;
    let (sin, cos) = phi.to_radians().sin_cos();
    let (sin, cos) = (sin.max(0.0), cos.max(0.0));
    let (m1, m2, m3, depth);
    if ac <= 1.0 {
        m1 = 1.08 - 0.03 * ac;
        m2 = -0.44 + 1.06 / (0.3 + ac);
        m3 = -0.5 + 0.25 * ac + 14.8 * (1.0 - ac).powi(15);
        depth = at * at;
    } else {
        let ca = 1.0 / ac;
        m1 = ca.sqrt() * (1.08 - 0.03 * ca);
        m2 = 0.375 * ca * ca;
        m3 = -0.25 * ca * ca;
        depth = (ca * at).powi(2); // (c/t)^2
    }
    let g1 = 1.0 + (0.08 + 0.4 * depth) * (1.0 - sin).powi(3);
    let g2 = 1.0 + (0.08 + 0.15 * depth) * (1.0 - cos).powi(3);
    // Eq. 44.
    let l = p.c / p.b * at.sqrt();
    let f_w = 1.0 - 0.2 * l + 9.4 * l.powi(2) - 19.4 * l.powi(3) + 27.1 * l.powi(4);
    Ok(finish(
        &p,
        PartCrackSif {
            phi,
            q: shape_factor(ac),
            m1,
            m2,
            m3,
            g: g1 * g2,
            f_phi: angle_factor(ac, sin, cos),
            f_w,
            h: bending(ac, at, sin, true),
            f: 0.0,
            k: 0.0,
        },
    ))
}
