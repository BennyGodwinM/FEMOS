//! Material stress-strain curves and plasticity reduction factors.

use crate::numeric::bisect;
use crate::{check, finite, non_negative, poisson, positive, MetallicError};
use serde::{Deserialize, Serialize};

/// A uniaxial stress-strain curve, symmetric in tension and compression.
pub trait StressStrain {
    /// Stress at a total strain.
    fn stress_at(&self, strain: f64) -> Result<f64, MetallicError>;
    /// `integral(sigma * eps d eps)` from 0 to `strain` (not negative), the
    /// quantity needed for the moment carried by a plane section.
    fn stress_moment(&self, strain: f64) -> Result<f64, MetallicError>;
}

/// Ramberg-Osgood curve (NACA TN 902, 1943) in the offset form of Hill:
/// `eps = s/E + p0 (|s|/s0)^n sign(s)`, where `s0` is the yield stress at the
/// plastic strain offset `p0`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RambergOsgood {
    /// Elastic modulus `E`.
    pub e: f64,
    /// Yield stress `s0` at the offset.
    pub yield_stress: f64,
    /// Plastic strain `p0` that defines the yield stress. Usually 0.002.
    pub offset: f64,
    /// Shape parameter `n`, not less than 1.
    pub n: f64,
}

/// One point of the curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub stress: f64,
    pub strain: f64,
    pub plastic_strain: f64,
    pub tangent_modulus: f64,
    pub secant_modulus: f64,
}

impl RambergOsgood {
    /// Curve with the default 0.2 % offset (`offset = 0.002`).
    pub fn new(e: f64, yield_stress: f64, n: f64) -> Result<Self, MetallicError> {
        let r = RambergOsgood {
            e,
            yield_stress,
            offset: 0.002,
            n,
        };
        r.validate()?;
        Ok(r)
    }

    /// `n = ln(p_u / p0) / ln(Fu / Fy)`, so that the curve passes through the
    /// yield point and through (`ultimate_strain`, `ultimate_stress`), where
    /// `ultimate_strain` is the *total* strain at the ultimate stress and
    /// `p_u = ultimate_strain - Fu/E`.
    pub fn from_yield_and_ultimate(
        e: f64,
        yield_stress: f64,
        offset: f64,
        ultimate_stress: f64,
        ultimate_strain: f64,
    ) -> Result<Self, MetallicError> {
        positive("elastic modulus", e)?;
        positive("yield stress", yield_stress)?;
        positive("offset strain", offset)?;
        check(
            "ultimate stress",
            ultimate_stress,
            ultimate_stress > yield_stress,
            "greater than the yield stress",
        )?;
        let plastic = ultimate_strain - ultimate_stress / e;
        check(
            "ultimate strain",
            ultimate_strain,
            plastic > offset,
            "a total strain above Fu/E + offset",
        )?;
        let r = RambergOsgood {
            e,
            yield_stress,
            offset,
            n: (plastic / offset).ln() / (ultimate_stress / yield_stress).ln(),
        };
        r.validate()?;
        Ok(r)
    }

    pub fn validate(&self) -> Result<(), MetallicError> {
        positive("elastic modulus", self.e)?;
        positive("yield stress", self.yield_stress)?;
        positive("offset strain", self.offset)?;
        check("Ramberg-Osgood n", self.n, self.n >= 1.0, "not less than 1")
    }

    fn plastic(&self, s: f64) -> f64 {
        self.offset * (s / self.yield_stress).powf(self.n)
    }

    fn total(&self, s: f64) -> f64 {
        s / self.e + self.plastic(s)
    }

    fn tangent(&self, s: f64) -> f64 {
        let slope =
            self.offset * self.n / self.yield_stress * (s / self.yield_stress).powf(self.n - 1.0);
        1.0 / (1.0 / self.e + slope)
    }

    fn secant(&self, s: f64) -> f64 {
        if s == 0.0 {
            self.tangent(0.0)
        } else {
            s / self.total(s)
        }
    }

    /// Stress magnitude for a strain magnitude.
    fn invert(&self, eps: f64) -> f64 {
        if eps == 0.0 {
            return 0.0;
        }
        // Each term alone bounds the stress from above.
        let hi = (self.e * eps).min(self.yield_stress * (eps / self.offset).powf(1.0 / self.n));
        bisect(0.0, hi, |s| self.total(s) > eps)
    }

    /// Total strain at a stress.
    pub fn strain(&self, stress: f64) -> Result<f64, MetallicError> {
        self.validate()?;
        finite("stress", stress)?;
        Ok(self.total(stress.abs()).copysign(stress))
    }

    /// Stress at a total strain, by bisection.
    pub fn stress(&self, strain: f64) -> Result<f64, MetallicError> {
        self.validate()?;
        finite("strain", strain)?;
        Ok(self.invert(strain.abs()).copysign(strain))
    }

    /// `Et = 1 / (1/E + (p0 n / s0) (s/s0)^(n-1))`.
    pub fn tangent_modulus(&self, stress: f64) -> Result<f64, MetallicError> {
        self.validate()?;
        finite("stress", stress)?;
        Ok(self.tangent(stress.abs()))
    }

    /// `Es = s / eps`.
    pub fn secant_modulus(&self, stress: f64) -> Result<f64, MetallicError> {
        self.validate()?;
        finite("stress", stress)?;
        Ok(self.secant(stress.abs()))
    }

    /// All curve quantities at a stress.
    pub fn point(&self, stress: f64) -> Result<CurvePoint, MetallicError> {
        let strain = self.strain(stress)?;
        let s = stress.abs();
        Ok(CurvePoint {
            stress,
            strain,
            plastic_strain: self.plastic(s).copysign(stress),
            tangent_modulus: self.tangent(s),
            secant_modulus: self.secant(s),
        })
    }

    /// Poisson ratio in the elastic-plastic range,
    /// `nu = nu_p - (nu_p - nu_e) Es/E` (Gerard and Becker, NACA TN 3781).
    /// The usual fully plastic value `nu_p` is 0.5.
    pub fn poisson_ratio(&self, stress: f64, nu_e: f64, nu_p: f64) -> Result<f64, MetallicError> {
        poisson("elastic Poisson ratio", nu_e)?;
        poisson("plastic Poisson ratio", nu_p)?;
        Ok(nu_p - (nu_p - nu_e) * self.secant_modulus(stress)? / self.e)
    }
}

impl StressStrain for RambergOsgood {
    fn stress_at(&self, strain: f64) -> Result<f64, MetallicError> {
        self.stress(strain)
    }

    /// Exact: by parts, `f eps_f^2 / 2 - (1/2) integral(eps^2 ds)`.
    fn stress_moment(&self, strain: f64) -> Result<f64, MetallicError> {
        non_negative("strain", strain)?;
        let f = self.stress(strain)?;
        let (e, p, n) = (self.e, self.offset, self.n);
        let r = (f / self.yield_stress).powf(n);
        let tail = f.powi(3) / (3.0 * e * e)
            + 2.0 * p * f * f * r / (e * (n + 2.0))
            + p * p * f * r * r / (2.0 * n + 1.0);
        Ok(0.5 * (f * strain * strain - tail))
    }
}

/// Elastic, perfectly plastic curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ElasticPlastic {
    pub e: f64,
    pub yield_stress: f64,
}

impl ElasticPlastic {
    fn validate(&self) -> Result<(), MetallicError> {
        positive("elastic modulus", self.e)?;
        positive("yield stress", self.yield_stress)
    }
}

impl StressStrain for ElasticPlastic {
    fn stress_at(&self, strain: f64) -> Result<f64, MetallicError> {
        self.validate()?;
        finite("strain", strain)?;
        Ok((self.e * strain.abs())
            .min(self.yield_stress)
            .copysign(strain))
    }

    fn stress_moment(&self, strain: f64) -> Result<f64, MetallicError> {
        self.validate()?;
        non_negative("strain", strain)?;
        let ey = self.yield_stress / self.e;
        let el = strain.min(ey);
        Ok(self.e * el.powi(3) / 3.0 + self.yield_stress * (strain * strain - el * el) / 2.0)
    }
}

/// Plasticity reduction factor `eta` applied to an elastic buckling stress.
///
/// The plate and cylinder forms are those collected by Gerard and Becker
/// (NACA TN 3781, 1957) from Stowell (NACA TR 898) and Gerard. They use
/// `eta1 = (Es/E) (1 - nu_e^2) / (1 - nu^2)` with `nu` from
/// [`RambergOsgood::poisson_ratio`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlasticityReduction {
    /// `eta = 1`.
    Elastic,
    /// `Et/E` (Engesser; long columns).
    TangentRatio,
    /// `Es/E`.
    SecantRatio,
    /// `sqrt(Et/E)`.
    SqrtTangentRatio,
    /// Long flange, supported edge simply supported: `eta1`.
    LongFlangeSimplySupported,
    /// Long flange, supported edge clamped: `eta1 (0.330 + 0.335 sqrt(1 + 3 Et/Es))`.
    LongFlangeClamped,
    /// Long plate, both unloaded edges simply supported:
    /// `eta1 (0.500 + 0.250 sqrt(1 + 3 Et/Es))`.
    LongPlateSimplySupported,
    /// Long plate, both unloaded edges clamped:
    /// `eta1 (0.352 + 0.324 sqrt(1 + 3 Et/Es))`.
    LongPlateClamped,
    /// Short plate loaded as a column (`a/b << 1`): `eta1 (1/4 + 3/4 Et/Es)`.
    ShortPlateColumn,
    /// Square plate loaded as a column: `eta1 (0.114 + 0.886 Et/Es)`.
    SquarePlateColumn,
    /// Plate in shear: `eta1 (0.83 + 0.17 Et/Es)`, evaluated at the equivalent
    /// stress `sqrt(3) tau`.
    Shear,
    /// Cylinder in axial compression, Gerard's form:
    /// `sqrt(Es Et)/E * sqrt((1 - nu_e^2)/(1 - nu^2))`. With an elastic
    /// Poisson ratio of 0.3 it is up to 10% above
    /// [`PlasticityReduction::CylinderCompressionSp8007`].
    CylinderCompression,
    /// Cylinder in axial compression as NASA SP-8007 gives it (equation 11):
    /// `sqrt(Es Et)/E`, without the Poisson term. The lower of the two.
    CylinderCompressionSp8007,
}

/// A reduction factor with the values it was computed from.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ReductionFactor {
    pub eta: f64,
    pub tangent_modulus: f64,
    pub secant_modulus: f64,
    pub poisson_ratio: f64,
}

/// Plasticity correction of a buckling calculation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Plasticity {
    pub curve: RambergOsgood,
    pub reduction: PlasticityReduction,
    /// Fully plastic Poisson ratio, usually 0.5.
    pub plastic_poisson: f64,
}

impl Plasticity {
    /// With `plastic_poisson = 0.5`.
    pub fn new(curve: RambergOsgood, reduction: PlasticityReduction) -> Self {
        Plasticity {
            curve,
            reduction,
            plastic_poisson: 0.5,
        }
    }

    /// The factor at a stress (magnitude; the equivalent stress for shear).
    pub fn factor(&self, stress: f64, nu_e: f64) -> Result<ReductionFactor, MetallicError> {
        let c = &self.curve;
        let et = c.tangent_modulus(stress)?;
        let es = c.secant_modulus(stress)?;
        let nu = c.poisson_ratio(stress, nu_e, self.plastic_poisson)?;
        let nu_ratio = (1.0 - nu_e * nu_e) / (1.0 - nu * nu);
        let eta1 = es / c.e * nu_ratio;
        let root = (1.0 + 3.0 * et / es).sqrt();
        use PlasticityReduction as R;
        let eta = match self.reduction {
            R::Elastic => 1.0,
            R::TangentRatio => et / c.e,
            R::SecantRatio => es / c.e,
            R::SqrtTangentRatio => (et / c.e).sqrt(),
            R::LongFlangeSimplySupported => eta1,
            R::LongFlangeClamped => eta1 * (0.330 + 0.335 * root),
            R::LongPlateSimplySupported => eta1 * (0.500 + 0.250 * root),
            R::LongPlateClamped => eta1 * (0.352 + 0.324 * root),
            R::ShortPlateColumn => eta1 * (0.25 + 0.75 * et / es),
            R::SquarePlateColumn => eta1 * (0.114 + 0.886 * et / es),
            R::Shear => eta1 * (0.83 + 0.17 * et / es),
            R::CylinderCompression => (es * et).sqrt() / c.e * nu_ratio.sqrt(),
            R::CylinderCompressionSp8007 => (es * et).sqrt() / c.e,
        };
        Ok(ReductionFactor {
            eta,
            tangent_modulus: et,
            secant_modulus: es,
            poisson_ratio: nu,
        })
    }

    /// Solves `s = eta(equivalent * s) * elastic` and returns `(s, eta)`.
    pub(crate) fn solve(
        &self,
        elastic: f64,
        nu_e: f64,
        equivalent: f64,
    ) -> Result<(f64, f64), MetallicError> {
        self.factor(0.0, nu_e)?;
        let eta = |s: f64| self.factor(equivalent * s, nu_e).map_or(0.0, |r| r.eta);
        // eta falls with stress and never exceeds the small factor allowed here.
        let s = bisect(0.0, 2.0 * elastic, |s| s > eta(s) * elastic);
        Ok((s, eta(s)))
    }
}
