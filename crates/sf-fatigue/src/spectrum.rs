//! Load histories, cycle counting (ASTM E1049) and spectrum operations.

use crate::{check, finite, non_negative, unsolvable, Result};
use serde::{Deserialize, Serialize};

/// A counted cycle. `count` is 1.0 for a cycle and 0.5 for a half cycle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Cycle {
    pub range: f64,
    pub mean: f64,
    pub count: f64,
}

impl Cycle {
    fn between(a: f64, b: f64, count: f64) -> Cycle {
        Cycle {
            range: (b - a).abs(),
            mean: 0.5 * (a + b),
            count,
        }
    }
    /// The same cycle as a maximum, minimum and number of repetitions.
    pub fn load_cycle(&self) -> LoadCycle {
        LoadCycle {
            max: self.mean + 0.5 * self.range,
            min: self.mean - 0.5 * self.range,
            count: self.count,
        }
    }
}

/// `count` cycles between `min` and `max`: the entry of a load spectrum.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LoadCycle {
    pub max: f64,
    pub min: f64,
    pub count: f64,
}

impl LoadCycle {
    pub fn range(&self) -> f64 {
        self.max - self.min
    }
    pub fn mean(&self) -> f64 {
        0.5 * (self.max + self.min)
    }
    pub fn amplitude(&self) -> f64 {
        0.5 * (self.max - self.min)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        finite("cycle maximum", self.max)?;
        finite("cycle minimum", self.min)?;
        check(
            "cycle maximum",
            self.max,
            self.max >= self.min,
            "not below the cycle minimum",
        )?;
        non_negative("cycle count", self.count)
    }
}

/// Peaks and valleys of a history: the first and last points are kept, and so
/// is every point where the direction reverses. Repeated values are merged.
pub fn turning_points(history: &[f64]) -> Result<Vec<f64>> {
    let mut out: Vec<f64> = Vec::new();
    for &x in history {
        finite("history value", x)?;
        let n = out.len();
        if n > 0 && x == out[n - 1] {
            continue;
        }
        if n > 1 && (out[n - 1] - out[n - 2] > 0.0) == (x - out[n - 1] > 0.0) {
            out[n - 1] = x;
        } else {
            out.push(x);
        }
    }
    Ok(out)
}

/// Hysteresis-gate filter: turning points whose excursion from the previous
/// kept extreme is smaller than `gate` are removed.
pub fn gate_filter(history: &[f64], gate: f64) -> Result<Vec<f64>> {
    non_negative("gate", gate)?;
    let points = turning_points(history)?;
    let Some(&first) = points.first() else {
        return Ok(points);
    };
    let mut out = vec![first];
    let (mut hi, mut lo, mut direction) = (first, first, 0i8);
    for &x in &points[1..] {
        match direction {
            0 => {
                hi = hi.max(x);
                lo = lo.min(x);
                if x - lo >= gate && x > first {
                    direction = 1;
                    hi = x;
                } else if hi - x >= gate && x < first {
                    direction = -1;
                    lo = x;
                }
            }
            1 => {
                if x > hi {
                    hi = x;
                } else if hi - x >= gate {
                    out.push(hi);
                    direction = -1;
                    lo = x;
                }
            }
            _ => {
                if x < lo {
                    lo = x;
                } else if x - lo >= gate {
                    out.push(lo);
                    direction = 1;
                    hi = x;
                }
            }
        }
    }
    match direction {
        1 => out.push(hi),
        -1 => out.push(lo),
        _ => {}
    }
    Ok(out)
}

/// Which rainflow procedure to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RainflowMethod {
    /// ASTM E1049 section 5.4.4 (three-point rule with starting point). Default.
    #[default]
    ThreePoint,
    /// Four-point rule; the residue is counted as half cycles.
    FourPoint,
    /// ASTM E1049 section 5.4.5 for a repeating history: rearrange to start at
    /// the largest absolute value, so that only full cycles result.
    Repeating,
}

/// Output of a counting method.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountResult {
    pub turning_points: Vec<f64>,
    pub cycles: Vec<Cycle>,
}

impl CountResult {
    /// Total count of cycles whose range equals `range` within `tol`.
    pub fn count_of_range(&self, range: f64, tol: f64) -> f64 {
        self.cycles
            .iter()
            .filter(|c| (c.range - range).abs() <= tol)
            .map(|c| c.count)
            .sum()
    }
}

/// Rainflow cycle counting.
pub fn rainflow(history: &[f64], method: RainflowMethod) -> Result<CountResult> {
    let mut points = turning_points(history)?;
    if method == RainflowMethod::Repeating {
        points = rearrange_repeating(&points)?;
    }
    let cycles = match method {
        RainflowMethod::ThreePoint => three_point(&points),
        RainflowMethod::FourPoint => four_point(&points),
        // No starting-point rule: every counted range is a full cycle.
        RainflowMethod::Repeating => full_cycle_pass(&points, &mut Vec::new()),
    };
    Ok(CountResult {
        turning_points: points,
        cycles,
    })
}

/// Turning points of one period of a repeating history, started at its largest
/// absolute value and closed by returning to it (ASTM E1049 5.4.5).
pub fn rearrange_repeating(history: &[f64]) -> Result<Vec<f64>> {
    let points = turning_points(history)?;
    let mut start = 0;
    for (i, x) in points.iter().enumerate() {
        if x.abs() > points[start].abs() {
            start = i;
        }
    }
    let mut out: Vec<f64> = points[start..].to_vec();
    out.extend_from_slice(&points[..=start.min(points.len().saturating_sub(1))]);
    turning_points(&out)
}

fn three_point(points: &[f64]) -> Vec<Cycle> {
    let mut cycles = Vec::new();
    // Index 0 of the stack is the starting point S of the standard.
    let mut s: Vec<f64> = Vec::new();
    for &p in points {
        s.push(p);
        while s.len() >= 3 {
            let n = s.len();
            let x = (s[n - 1] - s[n - 2]).abs();
            let y = (s[n - 2] - s[n - 3]).abs();
            if x < y {
                break;
            }
            if n == 3 {
                cycles.push(Cycle::between(s[0], s[1], 0.5));
                s.remove(0);
            } else {
                cycles.push(Cycle::between(s[n - 3], s[n - 2], 1.0));
                s.drain(n - 3..n - 1);
            }
        }
    }
    for w in s.windows(2) {
        cycles.push(Cycle::between(w[0], w[1], 0.5));
    }
    cycles
}

fn four_point(points: &[f64]) -> Vec<Cycle> {
    let mut cycles = Vec::new();
    let mut s: Vec<f64> = Vec::new();
    for &p in points {
        s.push(p);
        while s.len() >= 4 {
            let n = s.len();
            let first = (s[n - 3] - s[n - 4]).abs();
            let inner = (s[n - 2] - s[n - 3]).abs();
            let last = (s[n - 1] - s[n - 2]).abs();
            if inner > first || inner > last {
                break;
            }
            cycles.push(Cycle::between(s[n - 3], s[n - 2], 1.0));
            s.drain(n - 3..n - 1);
        }
    }
    for w in s.windows(2) {
        cycles.push(Cycle::between(w[0], w[1], 0.5));
    }
    cycles
}

/// Result of range-pair counting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RangePairResult {
    pub cycles: Vec<Cycle>,
    /// Points that could not be paired into a cycle.
    pub residue: Vec<f64>,
}

/// Range-pair counting (ASTM E1049 section 5.3): a range `Y` not larger than
/// the following range `X` is counted as one cycle and removed. What is left is
/// then worked through again from the end of the history.
pub fn range_pair(history: &[f64]) -> Result<RangePairResult> {
    let points = turning_points(history)?;
    let mut forward = Vec::new();
    let mut cycles = full_cycle_pass(&points, &mut forward);
    forward.reverse();
    let mut residue = Vec::new();
    cycles.extend(full_cycle_pass(&forward, &mut residue));
    residue.reverse();
    Ok(RangePairResult { cycles, residue })
}

/// Count `Y` as one cycle whenever the following range `X` is not smaller;
/// uncounted points are left in `stack`.
fn full_cycle_pass(points: &[f64], stack: &mut Vec<f64>) -> Vec<Cycle> {
    let mut cycles = Vec::new();
    for &p in points {
        stack.push(p);
        while stack.len() >= 3 {
            let n = stack.len();
            if (stack[n - 1] - stack[n - 2]).abs() < (stack[n - 2] - stack[n - 3]).abs() {
                break;
            }
            cycles.push(Cycle::between(stack[n - 3], stack[n - 2], 1.0));
            stack.drain(n - 3..n - 1);
        }
    }
    cycles
}
/// Which crossings a level-crossing count records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CrossingRule {
    /// ASTM E1049 5.1: rising crossings at and above the reference level,
    /// falling crossings below it. Default.
    #[default]
    AwayFromReference,
    /// Every rising crossing.
    Rising,
    /// Rising and falling crossings.
    Both,
}

/// Number of crossings of one level.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LevelCount {
    pub level: f64,
    pub count: f64,
}

/// Level-crossing count. A level is crossed when the history passes from one
/// side to beyond it; a peak that only touches a level does not count.
pub fn level_crossings(
    history: &[f64],
    levels: &[f64],
    reference: f64,
    rule: CrossingRule,
) -> Result<Vec<LevelCount>> {
    finite("reference level", reference)?;
    let points = turning_points(history)?;
    let mut out = Vec::new();
    for &level in levels {
        finite("level", level)?;
        let mut count = 0.0;
        for w in points.windows(2) {
            let rising = w[0] <= level && w[1] > level;
            let falling = w[0] >= level && w[1] < level;
            let counted = match rule {
                CrossingRule::AwayFromReference => {
                    (rising && level >= reference) || (falling && level < reference)
                }
                CrossingRule::Rising => rising,
                CrossingRule::Both => rising || falling,
            };
            if counted {
                count += 1.0;
            }
        }
        out.push(LevelCount { level, count });
    }
    Ok(out)
}

/// Multiply every load by `factor` and add `offset`. A negative factor swaps
/// maximum and minimum.
pub fn scale(spectrum: &[LoadCycle], factor: f64, offset: f64) -> Result<Vec<LoadCycle>> {
    finite("scale factor", factor)?;
    finite("offset", offset)?;
    spectrum
        .iter()
        .map(|c| {
            c.validate()?;
            let (a, b) = (c.max * factor + offset, c.min * factor + offset);
            Ok(LoadCycle {
                max: a.max(b),
                min: a.min(b),
                count: c.count,
            })
        })
        .collect()
}

/// Spectrum after truncation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Truncated {
    pub kept: Vec<LoadCycle>,
    pub removed: Vec<LoadCycle>,
    pub removed_count: f64,
}

/// Omit cycles whose range is below `min_range`.
pub fn truncate(spectrum: &[LoadCycle], min_range: f64) -> Result<Truncated> {
    non_negative("minimum range", min_range)?;
    let mut out = Truncated {
        kept: Vec::new(),
        removed: Vec::new(),
        removed_count: 0.0,
    };
    for c in spectrum {
        c.validate()?;
        if c.range() < min_range {
            out.removed_count += c.count;
            out.removed.push(*c);
        } else {
            out.kept.push(*c);
        }
    }
    Ok(out)
}

/// Limit all peaks and valleys to `[low, high]`. Counts are unchanged.
pub fn clip(spectrum: &[LoadCycle], low: f64, high: f64) -> Result<Vec<LoadCycle>> {
    finite("lower clipping level", low)?;
    finite("upper clipping level", high)?;
    check(
        "upper clipping level",
        high,
        high >= low,
        "not below the lower clipping level",
    )?;
    spectrum
        .iter()
        .map(|c| {
            c.validate()?;
            Ok(LoadCycle {
                max: c.max.clamp(low, high),
                min: c.min.clamp(low, high),
                count: c.count,
            })
        })
        .collect()
}

/// The spectrum applied `times` times: the counts are multiplied.
pub fn repeat(spectrum: &[LoadCycle], times: f64) -> Result<Vec<LoadCycle>> {
    non_negative("number of repetitions", times)?;
    spectrum
        .iter()
        .map(|c| {
            c.validate()?;
            Ok(LoadCycle {
                count: c.count * times,
                ..*c
            })
        })
        .collect()
}

/// The quantity an exceedance curve is drawn against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExceedanceOf {
    Maximum,
    Range,
}

/// Cumulative number of cycles at or above `level`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Exceedance {
    pub level: f64,
    pub cumulative: f64,
}

/// Exceedance curve, ordered from the highest level down.
pub fn exceedance(spectrum: &[LoadCycle], of: ExceedanceOf) -> Result<Vec<Exceedance>> {
    let mut items = Vec::new();
    for c in spectrum {
        c.validate()?;
        let level = match of {
            ExceedanceOf::Maximum => c.max,
            ExceedanceOf::Range => c.range(),
        };
        items.push((level, c.count));
    }
    if items.is_empty() {
        return Err(unsolvable("the spectrum is empty"));
    }
    items.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<Exceedance> = Vec::new();
    let mut sum = 0.0;
    for (level, count) in items {
        sum += count;
        match out.last_mut() {
            Some(last) if last.level == level => last.cumulative = sum,
            _ => out.push(Exceedance {
                level,
                cumulative: sum,
            }),
        }
    }
    Ok(out)
}
