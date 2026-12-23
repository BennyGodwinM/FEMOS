//! Strain-life fatigue: cyclic stress-strain curve, Neuber and Glinka notch
//! rules, hysteresis-loop tracking and Coffin-Manson-Basquin life.

use crate::numeric::bisect;
use crate::spectrum::turning_points;
use crate::{check, finite, non_negative, positive, unsolvable, Result};
use serde::{Deserialize, Serialize};

/// Cyclic Ramberg-Osgood curve `e = s/E + (s/K')^(1/n')`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CyclicCurve {
    pub e: f64,
    pub k: f64,
    pub n: f64,
}

/// Coffin-Manson-Basquin constants: `ea = (sf/E) (2N)^b + ef (2N)^c`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrainLife {
    pub sf: f64,
    pub b: f64,
    pub ef: f64,
    pub c: f64,
}

/// Local stress and strain at a notch root.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LocalPoint {
    /// `Kt S`: the stress the root would have if it stayed elastic.
    pub elastic_stress: f64,
    pub stress: f64,
    pub strain: f64,
}

/// Rule relating elastic notch stress to local elastic-plastic response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotchRule {
    /// `s e = (Kt S)^2 / E`.
    Neuber,
    /// Equivalent strain-energy density (Molski-Glinka):
    /// `s^2/(2E) + s/(n'+1) (s/K')^(1/n') = (Kt S)^2/(2E)`.
    Glinka,
}

impl CyclicCurve {
    fn validate(&self) -> Result<()> {
        positive("elastic modulus", self.e)?;
        positive("cyclic strength coefficient", self.k)?;
        positive("cyclic hardening exponent", self.n)
    }

    fn plastic(&self, s: f64) -> f64 {
        (s / self.k).powf(1.0 / self.n)
    }

    /// Strain at `stress` on the cyclic curve (odd in the stress).
    pub fn strain(&self, stress: f64) -> Result<f64> {
        self.validate()?;
        finite("stress", stress)?;
        let a = stress.abs();
        Ok((a / self.e + self.plastic(a)).copysign(stress))
    }

    /// Stress at `strain` on the cyclic curve.
    pub fn stress(&self, strain: f64) -> Result<f64> {
        self.validate()?;
        finite("strain", strain)?;
        let a = strain.abs();
        if a == 0.0 {
            return Ok(0.0);
        }
        // The stress is below both the elastic and the pure plastic value.
        let hi = (a * self.e).min(self.k * a.powf(self.n));
        let s = bisect(0.0, hi * (1.0 + 1e-9), |s| {
            Ok(s / self.e + self.plastic(s) - a)
        })?;
        Ok(s.copysign(strain))
    }

    /// Local point on the initial (virgin) loading curve for nominal stress
    /// `nominal`, assumed elastic remote from the notch.
    pub fn notch(&self, rule: NotchRule, kt: f64, nominal: f64) -> Result<LocalPoint> {
        self.validate()?;
        check("Kt", kt, kt >= 1.0, "at least 1")?;
        finite("nominal stress", nominal)?;
        let elastic = kt * nominal;
        let a = elastic.abs();
        let mut stress = 0.0;
        if a > 0.0 {
            stress = bisect(0.0, a, |s| {
                Ok(match rule {
                    NotchRule::Neuber => s * (s / self.e + self.plastic(s)) - a * a / self.e,
                    NotchRule::Glinka => {
                        s * s / (2.0 * self.e) + s / (self.n + 1.0) * self.plastic(s)
                            - a * a / (2.0 * self.e)
                    }
                })
            })?;
        }
        let stress = stress.copysign(elastic);
        Ok(LocalPoint {
            elastic_stress: elastic,
            stress,
            strain: self.strain(stress)?,
        })
    }
}

/// State at one reversal of the nominal history.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Reversal {
    pub nominal: f64,
    pub local: LocalPoint,
}

/// A closed hysteresis loop (`count` 1) or an unclosed half loop (0.5).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Loop {
    pub from: Reversal,
    pub to: Reversal,
    pub strain_amplitude: f64,
    pub stress_amplitude: f64,
    pub mean_stress: f64,
    pub max_stress: f64,
    pub count: f64,
}

impl Loop {
    fn new(from: Reversal, to: Reversal, count: f64) -> Loop {
        let (a, b) = (from.local, to.local);
        Loop {
            from,
            to,
            strain_amplitude: 0.5 * (a.strain - b.strain).abs(),
            stress_amplitude: 0.5 * (a.stress - b.stress).abs(),
            mean_stress: 0.5 * (a.stress + b.stress),
            max_stress: a.stress.max(b.stress),
            count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tracked {
    /// Local state at every turning point, in order.
    pub reversals: Vec<Reversal>,
    pub loops: Vec<Loop>,
}

/// Follow the local stress-strain path of a nominal history, starting unloaded.
///
/// Branches follow the Masing assumption (the cyclic curve doubled, from the
/// last reversal) and material memory: when a branch passes the reversal that
/// opened the loop it is on, the loop closes and the earlier branch resumes.
/// For a repeating block pass the output of
/// [`crate::spectrum::rearrange_repeating`]; then only closed loops result.
pub fn track(curve: CyclicCurve, rule: NotchRule, kt: f64, history: &[f64]) -> Result<Tracked> {
    curve.validate()?;
    let points = turning_points(history)?;
    let mut reversals = Vec::new();
    let mut loops = Vec::new();
    let mut stack: Vec<Reversal> = Vec::new();
    for &s in &points {
        if stack.is_empty() && s == 0.0 {
            let local = curve.notch(rule, kt, 0.0)?;
            reversals.push(Reversal { nominal: s, local });
            continue;
        }
        // Set when the point lies on the initial loading curve.
        let mut virgin = false;
        loop {
            let n = stack.len();
            if n >= 2 {
                let previous = (stack[n - 1].nominal - stack[n - 2].nominal).abs();
                if (s - stack[n - 1].nominal).abs() >= previous * (1.0 - 1e-12) {
                    loops.push(Loop::new(stack[n - 2], stack[n - 1], 1.0));
                    stack.truncate(n - 2);
                    continue;
                }
            } else if n == 1 {
                let first = stack[0];
                if s * first.nominal < 0.0 && s.abs() > first.nominal.abs() * (1.0 + 1e-12) {
                    let mirror = Reversal {
                        nominal: -first.nominal,
                        local: curve.notch(rule, kt, -first.nominal)?,
                    };
                    loops.push(Loop::new(first, mirror, 0.5));
                    stack.clear();
                    virgin = true;
                }
            } else {
                virgin = true;
            }
            break;
        }
        let local = match stack.last() {
            Some(top) if !virgin => {
                let delta = s - top.nominal;
                // Masing: the branch is the initial curve with stress and
                // strain doubled, evaluated at half the nominal change.
                let half = curve.notch(rule, kt, 0.5 * delta)?;
                LocalPoint {
                    elastic_stress: kt * s,
                    stress: top.local.stress + 2.0 * half.stress,
                    strain: top.local.strain + 2.0 * half.strain,
                }
            }
            _ => curve.notch(rule, kt, s)?,
        };
        let r = Reversal { nominal: s, local };
        stack.push(r);
        reversals.push(r);
    }
    for w in stack.windows(2) {
        loops.push(Loop::new(w[0], w[1], 0.5));
    }
    Ok(Tracked { reversals, loops })
}

/// Mean-stress form of the strain-life equation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrainMeanStress {
    /// Fully reversed Coffin-Manson-Basquin.
    None,
    /// `ea = ((sf - sm)/E) (2N)^b + ef (2N)^c`.
    Morrow,
    /// Manson-Halford: Morrow with the plastic coefficient also reduced,
    /// `ef ((sf - sm)/sf)^(c/b)`.
    ModifiedMorrow,
    /// `smax ea = (sf^2/E) (2N)^(2b) + sf ef (2N)^(b+c)`.
    Swt,
}

/// Life of a strain cycle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrainLifeResult {
    pub strain_amplitude: f64,
    pub mean_stress: f64,
    pub max_stress: f64,
    /// Reversals `2N`; `None` for no damage.
    pub reversals: Option<f64>,
    pub cycles: Option<f64>,
    pub elastic_strain_part: f64,
    pub plastic_strain_part: f64,
}

impl StrainLife {
    fn validate(&self) -> Result<()> {
        positive("fatigue strength coefficient", self.sf)?;
        positive("fatigue ductility coefficient", self.ef)?;
        check("strength exponent b", self.b, self.b < 0.0, "negative")?;
        check("ductility exponent c", self.c, self.c < 0.0, "negative")
    }

    /// Elastic and plastic strain amplitude at `2N` reversals with no mean stress.
    pub fn strain_parts(&self, modulus: f64, reversals: f64) -> Result<(f64, f64)> {
        self.validate()?;
        positive("elastic modulus", modulus)?;
        positive("reversals", reversals)?;
        Ok((
            self.sf / modulus * reversals.powf(self.b),
            self.ef * reversals.powf(self.c),
        ))
    }

    /// Reversals at which the elastic and plastic parts are equal.
    pub fn transition_reversals(&self, modulus: f64) -> Result<f64> {
        self.validate()?;
        positive("elastic modulus", modulus)?;
        check(
            "exponent difference b - c",
            self.b - self.c,
            self.b != self.c,
            "non-zero",
        )?;
        Ok((self.ef * modulus / self.sf).powf(1.0 / (self.b - self.c)))
    }

    /// Solve the chosen strain-life equation for life. `max_stress` is used by
    /// SWT only and `mean_stress` by the Morrow forms only.
    pub fn life(
        &self,
        modulus: f64,
        strain_amplitude: f64,
        mean_stress: f64,
        max_stress: f64,
        form: StrainMeanStress,
    ) -> Result<StrainLifeResult> {
        self.validate()?;
        positive("elastic modulus", modulus)?;
        non_negative("strain amplitude", strain_amplitude)?;
        finite("mean stress", mean_stress)?;
        finite("maximum stress", max_stress)?;
        let mut out = StrainLifeResult {
            strain_amplitude,
            mean_stress,
            max_stress,
            reversals: None,
            cycles: None,
            elastic_strain_part: 0.0,
            plastic_strain_part: 0.0,
        };
        if strain_amplitude == 0.0 || (form == StrainMeanStress::Swt && max_stress <= 0.0) {
            return Ok(out);
        }
        let (mut elastic, mut plastic) = (self.sf / modulus, self.ef);
        if matches!(
            form,
            StrainMeanStress::Morrow | StrainMeanStress::ModifiedMorrow
        ) {
            if mean_stress >= self.sf {
                return Err(unsolvable(
                    "the mean stress reaches the fatigue strength coefficient",
                ));
            }
            elastic = (self.sf - mean_stress) / modulus;
            if form == StrainMeanStress::ModifiedMorrow {
                plastic *= ((self.sf - mean_stress) / self.sf).powf(self.c / self.b);
            }
        }
        // Solved for ln(2N); the right-hand side falls monotonically.
        let residual = |x: f64| {
            let e = elastic * (self.b * x).exp();
            let p = plastic * (self.c * x).exp();
            Ok(match form {
                StrainMeanStress::Swt => {
                    (self.sf * (self.b * x).exp() * (e + p)).ln()
                        - (max_stress * strain_amplitude).ln()
                }
                _ => (e + p).ln() - strain_amplitude.ln(),
            })
        };
        let (lo, hi) = (-50.0, 150.0);
        if residual(hi)? > 0.0 {
            return Ok(out);
        }
        let x = bisect(lo, hi, residual)?;
        let reversals = x.exp();
        out.reversals = Some(reversals);
        out.cycles = Some(0.5 * reversals);
        out.elastic_strain_part = elastic * reversals.powf(self.b);
        out.plastic_strain_part = plastic * reversals.powf(self.c);
        Ok(out)
    }
}

/// Damage of one block of a strain history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrainBlockLife {
    pub tracked: Tracked,
    /// Life of each loop, in the order of `tracked.loops`.
    pub lives: Vec<StrainLifeResult>,
    pub miner: crate::stress_life::MinerResult,
}

/// Notch analysis, loop tracking and Miner summation for a nominal history that
/// repeats. The block is rearranged to start at its largest absolute value.
#[allow(clippy::too_many_arguments)]
pub fn block_life(
    curve: CyclicCurve,
    constants: StrainLife,
    rule: NotchRule,
    kt: f64,
    block: &[f64],
    form: StrainMeanStress,
    critical_damage: f64,
    scatter_factor: f64,
) -> Result<StrainBlockLife> {
    let history = crate::spectrum::rearrange_repeating(block)?;
    let tracked = track(curve, rule, kt, &history)?;
    let mut lives = Vec::new();
    let mut pairs = Vec::new();
    for l in &tracked.loops {
        let life = constants.life(
            curve.e,
            l.strain_amplitude,
            l.mean_stress,
            l.max_stress,
            form,
        )?;
        pairs.push((l.count, life.cycles));
        lives.push(life);
    }
    Ok(StrainBlockLife {
        miner: crate::stress_life::miner(&pairs, critical_damage, scatter_factor)?,
        tracked,
        lives,
    })
}
