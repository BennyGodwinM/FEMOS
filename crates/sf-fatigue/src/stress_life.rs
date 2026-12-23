//! Stress-life fatigue: S-N curves, mean-stress corrections, stress-ratio
//! conversions and Miner's linear damage rule.

use crate::spectrum::LoadCycle;
use crate::{check, finite, non_negative, positive, unsolvable, Result};
use serde::{Deserialize, Serialize};

/// All the descriptions of one constant-amplitude stress cycle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StressState {
    pub max: f64,
    pub min: f64,
    pub amplitude: f64,
    pub mean: f64,
    pub range: f64,
    /// `min / max`; `None` when `max` is zero.
    pub r: Option<f64>,
}

impl StressState {
    pub fn from_max_min(max: f64, min: f64) -> Result<StressState> {
        finite("maximum stress", max)?;
        finite("minimum stress", min)?;
        check(
            "maximum stress",
            max,
            max >= min,
            "not below the minimum stress",
        )?;
        Ok(StressState {
            max,
            min,
            amplitude: 0.5 * (max - min),
            mean: 0.5 * (max + min),
            range: max - min,
            r: (max != 0.0).then(|| min / max),
        })
    }
    pub fn from_amplitude_mean(amplitude: f64, mean: f64) -> Result<StressState> {
        non_negative("stress amplitude", amplitude)?;
        finite("mean stress", mean)?;
        Self::from_max_min(mean + amplitude, mean - amplitude)
    }
    pub fn from_max_r(max: f64, r: f64) -> Result<StressState> {
        finite("stress ratio", r)?;
        finite("maximum stress", max)?;
        Self::from_max_min(max, r * max)
    }
    /// `Smax = 2 Sa / (1 - R)`, for `R < 1`.
    pub fn from_amplitude_r(amplitude: f64, r: f64) -> Result<StressState> {
        non_negative("stress amplitude", amplitude)?;
        check("stress ratio", r, r < 1.0, "below 1")?;
        Self::from_max_r(2.0 * amplitude / (1.0 - r), r)
    }
    /// `Smax = 2 Sm / (1 + R)`, for `R` other than -1.
    pub fn from_mean_r(mean: f64, r: f64) -> Result<StressState> {
        finite("mean stress", mean)?;
        check("stress ratio", r, r != -1.0, "different from -1")?;
        Self::from_max_r(2.0 * mean / (1.0 + r), r)
    }
    /// `Smax = Smin / R`, for `R` other than 0.
    pub fn from_min_r(min: f64, r: f64) -> Result<StressState> {
        finite("minimum stress", min)?;
        check("stress ratio", r, r != 0.0 && r.is_finite(), "non-zero")?;
        Self::from_max_min(min / r, min)
    }
}

/// What the S-N curve does below its endurance limit or past its last point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BelowCurve {
    /// No damage (run-out).
    Infinite,
    /// Continue the last slope.
    Extrapolate,
}

/// A fully reversed (R = -1) S-N curve; life is in cycles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SnCurve {
    /// `Sa = sf (2N)^b` (Basquin), with an optional endurance limit below which
    /// life is infinite.
    Basquin {
        sf: f64,
        b: f64,
        endurance_limit: Option<f64>,
    },
    /// Points `[N, Sa]`, N increasing and Sa decreasing, joined by straight
    /// lines in log-log.
    Table {
        points: Vec<[f64; 2]>,
        endurance_limit: Option<f64>,
        /// Past the last point (when no endurance limit cuts in first).
        below: BelowCurve,
        /// Whether to extend the first segment above the highest stress; when
        /// false such a stress is an error.
        extrapolate_above: bool,
    },
}

/// Life at one stress amplitude.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SnLife {
    pub amplitude: f64,
    /// Cycles to failure; `None` is run-out (infinite life).
    pub cycles: Option<f64>,
    /// True when the value lies outside the curve's data.
    pub extrapolated: bool,
}

impl SnCurve {
    fn validate(&self) -> Result<()> {
        match self {
            SnCurve::Basquin {
                sf,
                b,
                endurance_limit,
            } => {
                positive("fatigue strength coefficient", *sf)?;
                check("Basquin exponent", *b, *b < 0.0, "negative")?;
                endurance_limit.map_or(Ok(()), |e| positive("endurance limit", e))
            }
            SnCurve::Table {
                points,
                endurance_limit,
                ..
            } => {
                if points.len() < 2 {
                    return Err(unsolvable("an S-N table needs at least two points"));
                }
                for p in points {
                    positive("S-N table life", p[0])?;
                    positive("S-N table stress", p[1])?;
                }
                for w in points.windows(2) {
                    check(
                        "S-N table life",
                        w[1][0],
                        w[1][0] > w[0][0],
                        "increasing along the table",
                    )?;
                    check(
                        "S-N table stress",
                        w[1][1],
                        w[1][1] < w[0][1],
                        "decreasing along the table",
                    )?;
                }
                endurance_limit.map_or(Ok(()), |e| positive("endurance limit", e))
            }
        }
    }

    /// Cycles to failure at fully reversed amplitude `sa`.
    pub fn life(&self, sa: f64) -> Result<SnLife> {
        self.validate()?;
        non_negative("stress amplitude", sa)?;
        let out = |cycles, extrapolated| {
            Ok(SnLife {
                amplitude: sa,
                cycles,
                extrapolated,
            })
        };
        if sa == 0.0 {
            return out(None, false);
        }
        match self {
            SnCurve::Basquin {
                sf,
                b,
                endurance_limit,
            } => {
                if endurance_limit.is_some_and(|e| sa <= e) {
                    return out(None, false);
                }
                out(Some(0.5 * (sa / sf).powf(1.0 / b)), false)
            }
            SnCurve::Table {
                points,
                endurance_limit,
                below,
                extrapolate_above,
            } => {
                if endurance_limit.is_some_and(|e| sa <= e) {
                    return out(None, false);
                }
                let n = points.len();
                let (segment, extrapolated) = if sa > points[0][1] {
                    if !extrapolate_above {
                        return Err(unsolvable(format!(
                            "amplitude {sa} is above the highest S-N point {}",
                            points[0][1]
                        )));
                    }
                    (0, true)
                } else if sa < points[n - 1][1] {
                    if *below == BelowCurve::Infinite {
                        return out(None, true);
                    }
                    (n - 2, true)
                } else {
                    let i = points
                        .windows(2)
                        .position(|w| sa >= w[1][1])
                        .unwrap_or(n - 2);
                    (i, false)
                };
                let (p, q) = (points[segment], points[segment + 1]);
                let t = (sa / p[1]).ln() / (q[1] / p[1]).ln();
                out(Some(p[0] * (q[0] / p[0]).powf(t)), extrapolated)
            }
        }
    }
}

/// Mean-stress correction producing an equivalent fully reversed amplitude.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum MeanStress {
    /// No correction.
    None,
    /// `Sar = Sa / (1 - Sm/Su)`.
    Goodman { ultimate: f64 },
    /// `Sar = Sa / (1 - (Sm/Su)^2)`.
    Gerber { ultimate: f64 },
    /// `Sar = Sa / (1 - Sm/Sy)`.
    Soderberg { yield_strength: f64 },
    /// `Sar = Sa / (1 - Sm/sf)`, `sf` the fatigue strength coefficient or true
    /// fracture strength.
    Morrow { sf: f64 },
    /// `Sar = sqrt(Smax Sa)` (Smith, Watson and Topper).
    Swt,
    /// `Sar = Smax^(1-g) Sa^g` (Walker), `g` between 0 and 1.
    Walker { gamma: f64 },
}

/// How a compressive mean stress is treated by Goodman, Gerber, Soderberg and
/// Morrow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompressiveMean {
    /// Use the equation as written (the parabola of Gerber then penalises
    /// compression, a known shortcoming).
    Equation,
    /// Treat a negative mean stress as zero.
    Ignore,
}

/// Equivalent fully reversed amplitude of one cycle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Equivalent {
    pub state: StressState,
    /// Mean stress used in the equation.
    pub mean_used: f64,
    pub amplitude: f64,
}

/// Apply a mean-stress correction.
pub fn equivalent_amplitude(
    state: StressState,
    model: MeanStress,
    compressive: CompressiveMean,
) -> Result<Equivalent> {
    let mean = match compressive {
        CompressiveMean::Ignore => state.mean.max(0.0),
        CompressiveMean::Equation => state.mean,
    };
    let sa = state.amplitude;
    let divide = |reference: f64, name: &str, power: i32| {
        positive(name, reference)?;
        let denominator = 1.0 - (mean / reference).powi(power);
        if denominator > 0.0 {
            Ok(sa / denominator)
        } else {
            Err(unsolvable(format!(
                "the mean stress {mean} reaches the {name} {reference}"
            )))
        }
    };
    // Smax <= 0: the cycle never opens in tension, so it is taken as harmless.
    let amplitude = match model {
        MeanStress::None => sa,
        MeanStress::Goodman { ultimate } => divide(ultimate, "ultimate strength", 1)?,
        MeanStress::Gerber { ultimate } => divide(ultimate, "ultimate strength", 2)?,
        MeanStress::Soderberg { yield_strength } => divide(yield_strength, "yield strength", 1)?,
        MeanStress::Morrow { sf } => divide(sf, "fatigue strength coefficient", 1)?,
        MeanStress::Swt => (state.max.max(0.0) * sa).sqrt(),
        MeanStress::Walker { gamma } => {
            check(
                "Walker exponent",
                gamma,
                (0.0..=1.0).contains(&gamma),
                "between 0 and 1",
            )?;
            if state.max > 0.0 {
                state.max.powf(1.0 - gamma) * sa.powf(gamma)
            } else {
                0.0
            }
        }
    };
    Ok(Equivalent {
        state,
        mean_used: mean,
        amplitude,
    })
}

/// Damage of one spectrum entry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DamageEntry {
    pub cycles: f64,
    /// `None` is run-out.
    pub life: Option<f64>,
    pub damage: f64,
}

/// Miner summation for one block of loading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MinerResult {
    pub entries: Vec<DamageEntry>,
    pub damage_per_block: f64,
    pub critical_damage: f64,
    /// `critical_damage / damage_per_block`; `None` when nothing is damaging.
    pub blocks_to_failure: Option<f64>,
    pub scatter_factor: f64,
    /// `blocks_to_failure / scatter_factor`.
    pub factored_blocks: Option<f64>,
}

/// Linear damage `D = sum n_i/N_i` from `(n_i, N_i)` pairs, `N_i = None` for
/// run-out. Failure at `D = critical_damage` (Miner: 1).
pub fn miner(
    pairs: &[(f64, Option<f64>)],
    critical_damage: f64,
    scatter_factor: f64,
) -> Result<MinerResult> {
    positive("critical damage sum", critical_damage)?;
    positive("scatter factor", scatter_factor)?;
    let mut entries = Vec::new();
    let mut total = 0.0;
    for &(cycles, life) in pairs {
        non_negative("applied cycles", cycles)?;
        let damage = match life {
            Some(n) => {
                positive("cycles to failure", n)?;
                cycles / n
            }
            None => 0.0,
        };
        total += damage;
        entries.push(DamageEntry {
            cycles,
            life,
            damage,
        });
    }
    let blocks = (total > 0.0).then(|| critical_damage / total);
    Ok(MinerResult {
        entries,
        damage_per_block: total,
        critical_damage,
        blocks_to_failure: blocks,
        scatter_factor,
        factored_blocks: blocks.map(|b| b / scatter_factor),
    })
}

/// Damage of a spectrum on an S-N curve with a mean-stress correction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrumLife {
    pub equivalents: Vec<Equivalent>,
    pub miner: MinerResult,
}

pub fn spectrum_life(
    spectrum: &[LoadCycle],
    curve: &SnCurve,
    mean_stress: MeanStress,
    compressive: CompressiveMean,
    critical_damage: f64,
    scatter_factor: f64,
) -> Result<SpectrumLife> {
    let mut equivalents = Vec::new();
    let mut pairs = Vec::new();
    for c in spectrum {
        c.validate()?;
        let state = StressState::from_max_min(c.max, c.min)?;
        let eq = equivalent_amplitude(state, mean_stress, compressive)?;
        pairs.push((c.count, curve.life(eq.amplitude)?.cycles));
        equivalents.push(eq);
    }
    Ok(SpectrumLife {
        equivalents,
        miner: miner(&pairs, critical_damage, scatter_factor)?,
    })
}
