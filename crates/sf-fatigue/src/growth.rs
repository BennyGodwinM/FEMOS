//! Fatigue crack growth: rate laws, Wheeler retardation and integration from an
//! initial to a final or critical crack length.

use crate::numeric::{bisect, integrate};
use crate::sif::Geometry;
use crate::spectrum::LoadCycle;
use crate::{check, finite, non_negative, positive, unsolvable, Result};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Threshold stress intensity range for the NASGRO equation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Threshold {
    None,
    Constant(f64),
    /// NASGRO 2.0: `dKth = dK0 (4/pi) atan(1 - R) sqrt(a/(a + a0))`, with `R`
    /// held at `r_cut` above it. `a0` is a length in the user's units.
    Nasgro2 {
        dk0: f64,
        a0: f64,
        r_cut: f64,
    },
}

/// Crack opening function `f = Kop/Kmax` for the NASGRO equation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Closure {
    /// No closure: `f = R`, so the effective range is the whole range.
    None,
    /// Newman: constraint factor `alpha` and ratio of peak stress to flow
    /// stress.
    Newman { alpha: f64, smax_over_flow: f64 },
    /// User polynomial: `max(R, A0 + A1 R + A2 R^2 + A3 R^3)` for `R >= 0`,
    /// `A0 + A1 R` below.
    Coefficients { a0: f64, a1: f64, a2: f64, a3: f64 },
}

/// Newman's coefficients `[A0, A1, A2, A3]`.
pub fn newman_coefficients(alpha: f64, smax_over_flow: f64) -> Result<[f64; 4]> {
    positive("constraint factor alpha", alpha)?;
    check(
        "Smax/flow stress",
        smax_over_flow,
        (0.0..=1.0).contains(&smax_over_flow),
        "between 0 and 1",
    )?;
    // cos(pi/2) is not exactly zero in floating point, and its small root is not.
    let cos = if smax_over_flow == 1.0 {
        0.0
    } else {
        (0.5 * PI * smax_over_flow).cos()
    };
    let a0 = (0.825 - 0.34 * alpha + 0.05 * alpha * alpha) * cos.powf(1.0 / alpha);
    let a1 = (0.415 - 0.071 * alpha) * smax_over_flow;
    let a3 = 2.0 * a0 + a1 - 1.0;
    let a2 = 1.0 - a0 - a1 - a3;
    Ok([a0, a1, a2, a3])
}

impl Closure {
    /// `f` at stress ratio `r`; `r` below -2 is held at -2.
    pub fn opening(&self, r: f64) -> Result<f64> {
        check("stress ratio", r, r <= 1.0, "at most 1")?;
        let [a0, a1, a2, a3] = match *self {
            Closure::None => return Ok(r),
            Closure::Newman {
                alpha,
                smax_over_flow,
            } => newman_coefficients(alpha, smax_over_flow)?,
            Closure::Coefficients { a0, a1, a2, a3 } => [a0, a1, a2, a3],
        };
        let r = r.max(-2.0);
        Ok(if r >= 0.0 {
            (a0 + r * (a1 + r * (a2 + r * a3))).max(r)
        } else {
            a0 + a1 * r
        })
    }
}

/// How Paris, Walker and Forman treat the compressive part of a cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Compression {
    /// Negative `Kmin` is set to zero (so `R >= 0`).
    Clip,
    /// The full range and the negative `R` are used.
    Keep,
}

/// Crack growth rate law. `C` is unit-dependent: it gives length per cycle from
/// stress intensities in the user's units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum GrowthLaw {
    /// `da/dN = C dK^m`.
    Paris {
        c: f64,
        m: f64,
        compression: Compression,
    },
    /// `da/dN = C (dK / (1 - R)^(1 - g))^m`.
    Walker {
        c: f64,
        m: f64,
        gamma: f64,
        compression: Compression,
    },
    /// `da/dN = C dK^n / ((1 - R) Kc - dK)`.
    Forman {
        c: f64,
        n: f64,
        kc: f64,
        compression: Compression,
    },
    /// `da/dN = C ((1-f)/(1-R) dK)^n (1 - dKth/dK)^p / (1 - Kmax/Kc)^q`.
    Nasgro {
        c: f64,
        n: f64,
        p: f64,
        q: f64,
        kc: f64,
        threshold: Threshold,
        closure: Closure,
    },
}

/// Growth rate of one cycle and how it was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub k_max: f64,
    pub k_min: f64,
    pub delta_k: f64,
    pub r: f64,
    /// Opening function (NASGRO only).
    pub closure: Option<f64>,
    /// Effective range that enters the power law.
    pub delta_k_effective: f64,
    pub threshold: f64,
    /// Length per cycle; `None` when `Kmax` reaches `Kc` (unstable).
    pub da_dn: Option<f64>,
}

impl GrowthLaw {
    fn validate(&self) -> Result<()> {
        match *self {
            GrowthLaw::Paris { c, m, .. } => {
                positive("Paris C", c)?;
                positive("Paris m", m)
            }
            GrowthLaw::Walker { c, m, gamma, .. } => {
                positive("Walker C", c)?;
                positive("Walker m", m)?;
                check(
                    "Walker gamma",
                    gamma,
                    (0.0..=1.0).contains(&gamma),
                    "between 0 and 1",
                )
            }
            GrowthLaw::Forman { c, n, kc, .. } => {
                positive("Forman C", c)?;
                positive("Forman n", n)?;
                positive("Forman Kc", kc)
            }
            GrowthLaw::Nasgro {
                c,
                n,
                p,
                q,
                kc,
                threshold,
                ..
            } => {
                positive("NASGRO C", c)?;
                positive("NASGRO n", n)?;
                non_negative("NASGRO p", p)?;
                non_negative("NASGRO q", q)?;
                positive("NASGRO Kc", kc)?;
                match threshold {
                    Threshold::None => Ok(()),
                    Threshold::Constant(v) => non_negative("threshold", v),
                    Threshold::Nasgro2 { dk0, a0, r_cut } => {
                        non_negative("threshold dK0", dk0)?;
                        non_negative("intrinsic crack length a0", a0)?;
                        check("threshold cut-off R", r_cut, r_cut < 1.0, "below 1")
                    }
                }
            }
        }
    }

    /// The law's own toughness, if it has one.
    fn kc(&self) -> Option<f64> {
        match *self {
            GrowthLaw::Forman { kc, .. } | GrowthLaw::Nasgro { kc, .. } => Some(kc),
            _ => None,
        }
    }

    /// Rate for a cycle between `k_min` and `k_max` at crack length `a` (used
    /// by the NASGRO small-crack threshold).
    pub fn rate(&self, k_max: f64, k_min: f64, a: f64) -> Result<Rate> {
        self.validate()?;
        finite("Kmax", k_max)?;
        finite("Kmin", k_min)?;
        check("Kmax", k_max, k_max >= k_min, "not below Kmin")?;
        non_negative("crack length", a)?;
        let mut out = Rate {
            k_max,
            k_min,
            delta_k: k_max - k_min,
            r: 0.0,
            closure: None,
            delta_k_effective: 0.0,
            threshold: 0.0,
            da_dn: Some(0.0),
        };
        // A cycle wholly in compression does not grow the crack.
        if k_max <= 0.0 {
            return Ok(out);
        }
        let low = match *self {
            GrowthLaw::Paris { compression, .. }
            | GrowthLaw::Walker { compression, .. }
            | GrowthLaw::Forman { compression, .. }
                if compression == Compression::Clip =>
            {
                k_min.max(0.0)
            }
            _ => k_min,
        };
        let dk = k_max - low;
        let r = low / k_max;
        out.delta_k = dk;
        out.r = r;
        if self.kc().is_some_and(|kc| k_max >= kc) {
            out.da_dn = None;
            return Ok(out);
        }
        if dk == 0.0 {
            return Ok(out);
        }
        match *self {
            GrowthLaw::Paris { c, m, .. } => {
                out.delta_k_effective = dk;
                out.da_dn = Some(c * dk.powf(m));
            }
            GrowthLaw::Walker { c, m, gamma, .. } => {
                out.delta_k_effective = dk / (1.0 - r).powf(1.0 - gamma);
                out.da_dn = Some(c * out.delta_k_effective.powf(m));
            }
            GrowthLaw::Forman { c, n, kc, .. } => {
                out.delta_k_effective = dk;
                out.da_dn = Some(c * dk.powf(n) / ((1.0 - r) * kc - dk));
            }
            GrowthLaw::Nasgro {
                c,
                n,
                p,
                q,
                kc,
                threshold,
                closure,
            } => {
                let f = closure.opening(r)?;
                out.closure = Some(f);
                out.delta_k_effective = (1.0 - f) / (1.0 - r) * dk;
                out.threshold = match threshold {
                    Threshold::None => 0.0,
                    Threshold::Constant(v) => v,
                    Threshold::Nasgro2 { dk0, a0, r_cut } => {
                        let size = if a0 == 0.0 {
                            1.0
                        } else {
                            (a / (a + a0)).sqrt()
                        };
                        dk0 * 4.0 / PI * (1.0 - r.min(r_cut)).atan() * size
                    }
                };
                if out.threshold > 0.0 && dk <= out.threshold {
                    return Ok(out);
                }
                out.da_dn = Some(
                    c * out.delta_k_effective.powf(n) * (1.0 - out.threshold / dk).powf(p)
                        / (1.0 - k_max / kc).powf(q),
                );
            }
        }
        Ok(out)
    }
}

/// Wheeler retardation: after an overload the rate is multiplied by
/// `(rp / (a_ol + rp_ol - a))^m` while the current plastic zone lies inside the
/// overload zone, with `rp = k (Kmax / yield)^2`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Wheeler {
    pub exponent: f64,
    pub yield_strength: f64,
    /// `k`: typically `1/(2 pi)` in plane stress, `1/(6 pi)` in plane strain.
    pub zone_coefficient: f64,
}

/// Controls of the block integration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GrowthOptions {
    /// Largest crack extension per step as a fraction of the crack length.
    pub max_step_fraction: f64,
    /// Never step more than one cycle.
    pub cycle_by_cycle: bool,
    /// Passes through the spectrum before giving up.
    pub max_blocks: u64,
    /// Integration steps before giving up.
    pub max_steps: u64,
    /// Fracture when `Kmax` reaches this, in addition to the law's own `Kc`.
    pub toughness: Option<f64>,
    pub retardation: Option<Wheeler>,
}

impl Default for GrowthOptions {
    fn default() -> Self {
        GrowthOptions {
            max_step_fraction: 0.01,
            cycle_by_cycle: false,
            max_blocks: 1_000_000,
            max_steps: 20_000_000,
            toughness: None,
            retardation: None,
        }
    }
}

/// Why the integration stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    FinalLength,
    /// A cycle's `Kmax` reached the toughness.
    Fracture,
    /// A whole pass of the spectrum produced no growth.
    NoGrowth,
    BlockLimit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrowthResult {
    pub initial_length: f64,
    pub final_length: f64,
    /// Cycles applied up to the end.
    pub cycles: f64,
    /// Passes of the spectrum, fractional in the last one.
    pub blocks: f64,
    pub end: End,
    /// `[cycles, a]` along the integration and at the end (thinned to at most
    /// about 4000 points).
    pub history: Vec<[f64; 2]>,
    pub steps: u64,
}

struct Problem<'a> {
    law: GrowthLaw,
    geometry: &'a Geometry,
    options: GrowthOptions,
}

impl Problem<'_> {
    fn k(&self, a: f64, stress: f64) -> Result<f64> {
        Ok(self.geometry.beta(a)? * stress * (PI * a).sqrt())
    }

    /// Unretarded rate, `None` at fracture.
    fn rate(&self, a: f64, load: &LoadCycle) -> Result<Option<f64>> {
        let (hi, lo) = (self.k(a, load.max)?, self.k(a, load.min)?);
        if self.options.toughness.is_some_and(|kc| hi >= kc) {
            return Ok(None);
        }
        Ok(self.law.rate(hi, lo, a)?.da_dn)
    }
}

/// Integrate crack growth through a spectrum of remote stresses applied
/// repeatedly, in order, until the crack reaches `final_length`, fractures or
/// stops growing. Steps are explicit midpoint (second order) with the
/// extension limited to `max_step_fraction` of the crack length.
pub fn grow(
    law: GrowthLaw,
    geometry: &Geometry,
    spectrum: &[LoadCycle],
    initial_length: f64,
    final_length: f64,
    options: GrowthOptions,
) -> Result<GrowthResult> {
    law.validate()?;
    positive("initial crack length", initial_length)?;
    check(
        "final crack length",
        final_length,
        final_length > initial_length,
        "larger than the initial length",
    )?;
    check(
        "step fraction",
        options.max_step_fraction,
        options.max_step_fraction > 0.0 && options.max_step_fraction <= 0.5,
        "between 0 and 0.5",
    )?;
    if let Some(kc) = options.toughness {
        positive("toughness", kc)?;
    }
    if let Some(w) = options.retardation {
        non_negative("Wheeler exponent", w.exponent)?;
        positive("yield strength", w.yield_strength)?;
        positive("plastic zone coefficient", w.zone_coefficient)?;
    }
    if spectrum.is_empty() {
        return Err(unsolvable("the spectrum is empty"));
    }
    for load in spectrum {
        load.validate()?;
    }
    let problem = Problem {
        law,
        geometry,
        options,
    };
    let mut a = initial_length;
    let mut cycles = 0.0;
    let mut steps = 0u64;
    let mut overload_edge = 0.0f64;
    let mut history = vec![[0.0, a]];
    let mut stride = 1u64;
    let per_block: f64 = spectrum.iter().map(|c| c.count).sum();
    positive("cycles in the spectrum", per_block)?;

    let finish = |a: f64, cycles: f64, blocks: f64, end, mut history: Vec<[f64; 2]>, steps| {
        history.push([cycles, a]);
        Ok(GrowthResult {
            initial_length,
            final_length: a,
            cycles,
            blocks,
            end,
            history,
            steps,
        })
    };

    for block in 0..options.max_blocks {
        let start_length = a;
        let mut done_in_block = 0.0;
        for load in spectrum {
            let mut left = load.count;
            while left > 0.0 {
                let blocks = block as f64 + done_in_block / per_block;
                let Some(mut rate) = problem.rate(a, load)? else {
                    return finish(a, cycles, blocks, End::Fracture, history, steps);
                };
                steps += 1;
                if steps > options.max_steps {
                    return Err(unsolvable(format!(
                        "more than {} steps needed (crack length {a} after {cycles} cycles)",
                        options.max_steps
                    )));
                }
                let mut factor = 1.0;
                if let Some(w) = options.retardation {
                    let k = problem.k(a, load.max)?.max(0.0);
                    let rp = w.zone_coefficient * (k / w.yield_strength).powi(2);
                    if a + rp >= overload_edge {
                        overload_edge = a + rp;
                    } else {
                        factor = (rp / (overload_edge - a)).powf(w.exponent);
                    }
                }
                rate *= factor;
                let limit = options.max_step_fraction * a;
                let mut dn = left;
                if rate * dn > limit {
                    dn = limit / rate;
                }
                if options.cycle_by_cycle || options.retardation.is_some() {
                    dn = dn.min(1.0);
                }
                // Explicit midpoint step.
                let middle = a + 0.5 * rate * dn;
                let mid_rate = if middle < final_length {
                    problem.rate(middle, load)?.map(|r| r * factor)
                } else {
                    Some(rate)
                };
                let mid_rate = mid_rate.unwrap_or(rate);
                let mut next = a + mid_rate * dn;
                if next >= final_length {
                    let used = (final_length - a) / mid_rate;
                    // Fracture may come before the requested length.
                    if problem.rate(final_length, load)?.is_some() {
                        let total = (done_in_block + used) / per_block;
                        return finish(
                            final_length,
                            cycles + used,
                            block as f64 + total,
                            End::FinalLength,
                            history,
                            steps,
                        );
                    }
                    next = final_length;
                    dn = used;
                }
                if problem.rate(next, load)?.is_none() {
                    // Locate the length at which this load becomes critical.
                    let critical = bisect(a, next, |x| {
                        Ok(if problem.rate(x, load)?.is_some() {
                            -1.0
                        } else {
                            1.0
                        })
                    })?;
                    let used = if mid_rate > 0.0 {
                        (critical - a) / mid_rate
                    } else {
                        dn
                    };
                    let total = (done_in_block + used) / per_block;
                    return finish(
                        critical,
                        cycles + used,
                        block as f64 + total,
                        End::Fracture,
                        history,
                        steps,
                    );
                }
                a = next;
                cycles += dn;
                done_in_block += dn;
                left -= dn;
                if left <= 1e-9 * load.count {
                    left = 0.0;
                }
                if steps.is_multiple_of(stride) {
                    history.push([cycles, a]);
                    if history.len() > 4000 {
                        let mut i = 0;
                        history.retain(|_| {
                            i += 1;
                            i % 2 == 1
                        });
                        stride *= 2;
                    }
                }
            }
        }
        if a == start_length {
            return finish(a, cycles, (block + 1) as f64, End::NoGrowth, history, steps);
        }
    }
    finish(
        a,
        cycles,
        options.max_blocks as f64,
        End::BlockLimit,
        history,
        steps,
    )
}

/// Life under one repeated cycle, by quadrature.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConstantAmplitudeLife {
    pub initial_length: f64,
    /// `a_final`, or the critical length if fracture comes first.
    pub final_length: f64,
    pub critical: bool,
    /// `None` when the crack does not grow (below threshold).
    pub cycles: Option<f64>,
}

/// `N = integral da / (da/dN)` for constant-amplitude loading without
/// retardation, to relative tolerance `tolerance`.
pub fn life_constant_amplitude(
    law: GrowthLaw,
    geometry: &Geometry,
    max_stress: f64,
    min_stress: f64,
    initial_length: f64,
    final_length: f64,
    tolerance: f64,
) -> Result<ConstantAmplitudeLife> {
    positive("initial crack length", initial_length)?;
    check(
        "final crack length",
        final_length,
        final_length > initial_length,
        "larger than the initial length",
    )?;
    positive("tolerance", tolerance)?;
    let load = LoadCycle {
        max: max_stress,
        min: min_stress,
        count: 1.0,
    };
    load.validate()?;
    let problem = Problem {
        law,
        geometry,
        options: GrowthOptions::default(),
    };
    let mut out = ConstantAmplitudeLife {
        initial_length,
        final_length,
        critical: false,
        cycles: None,
    };
    // Scan for fracture or arrest before integrating.
    const SCAN: u32 = 400;
    let at = |i: u32| {
        initial_length * (final_length / initial_length).powf(f64::from(i) / f64::from(SCAN))
    };
    let mut previous = initial_length;
    for i in 0..=SCAN {
        let a = if i == SCAN { final_length } else { at(i) };
        match problem.rate(a, &load)? {
            None => {
                out.critical = true;
                out.final_length = if i == 0 {
                    a
                } else {
                    bisect(previous, a, |x| {
                        Ok(if problem.rate(x, &load)?.is_some() {
                            -1.0
                        } else {
                            1.0
                        })
                    })?
                };
                break;
            }
            Some(r) if r <= 0.0 => return Ok(out),
            Some(_) => previous = a,
        }
    }
    if out.final_length <= initial_length {
        out.cycles = Some(0.0);
        return Ok(out);
    }
    // Integrate in ln(a); just short of a critical length the rate diverges and
    // the integrand goes to zero.
    let cycles = integrate(initial_length.ln(), out.final_length.ln(), tolerance, |x| {
        let a = x.exp();
        Ok(match problem.rate(a, &load)? {
            Some(r) => a / r,
            None => 0.0,
        })
    })?;
    out.cycles = Some(cycles);
    Ok(out)
}

/// Inspection interval from the life between a detectable and a critical size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Inspection {
    pub cycles_at_detectable: f64,
    pub cycles_at_critical: f64,
    pub crack_growth_life: f64,
    pub factor: f64,
    pub interval: f64,
}

/// Interval `= (N(critical) - N(detectable)) / factor`, both read from a growth
/// history that runs from below the detectable size.
pub fn inspection_interval(
    result: &GrowthResult,
    detectable: f64,
    critical: f64,
    factor: f64,
) -> Result<Inspection> {
    positive("inspection factor", factor)?;
    check(
        "detectable length",
        detectable,
        detectable >= result.initial_length,
        "at least the initial length of the history",
    )?;
    check(
        "critical length",
        critical,
        critical > detectable && critical <= result.final_length * (1.0 + 1e-9),
        "above the detectable length and reached by the history",
    )?;
    let cycles_at = |a: f64| {
        for w in result.history.windows(2) {
            if a <= w[1][1] && w[1][1] > w[0][1] {
                return w[0][0] + (a - w[0][1]) / (w[1][1] - w[0][1]) * (w[1][0] - w[0][0]);
            }
        }
        result.cycles
    };
    let (n1, n2) = (cycles_at(detectable), cycles_at(critical));
    Ok(Inspection {
        cycles_at_detectable: n1,
        cycles_at_critical: n2,
        crack_growth_life: n2 - n1,
        factor,
        interval: (n2 - n1) / factor,
    })
}
