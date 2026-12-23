//! Laminate-level checks: first ply failure and load-case envelopes.

use serde::{Deserialize, Serialize};

use crate::error::invalid;
use crate::{
    evaluate, recover_from_resultants, CriterionResult, FailureSettings, LamError, Laminate,
    PlyLocation, Recovery,
};

/// The critical point of one ply.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PlyStrength {
    /// Ply index, 0 = bottom.
    pub ply: usize,
    /// Point of the ply with the smallest strength ratio.
    pub location: PlyLocation,
    /// The criterion working at that point.
    pub result: CriterionResult,
}

/// First-ply-failure result for one load state.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct LaminateStrength {
    /// Critical point of every ply, bottom to top.
    pub plies: Vec<PlyStrength>,
    /// Index of the critical ply.
    pub critical_ply: usize,
    /// First-ply-failure factor on the applied load.
    pub load_factor: f64,
    /// Margin of the critical ply.
    pub margin: f64,
}

/// Apply the criterion at the bottom, middle and top of every ply of a
/// recovered state. Every ply needs strengths.
pub fn check_recovery(
    lam: &Laminate,
    rec: &Recovery,
    settings: &FailureSettings,
) -> Result<LaminateStrength, LamError> {
    if rec.plies.len() != lam.plies.len() || lam.plies.is_empty() {
        return invalid("recovery does not belong to this laminate");
    }
    let mut plies = Vec::with_capacity(rec.plies.len());
    for (state, layer) in rec.plies.iter().zip(&lam.plies) {
        let Some(strengths) = layer.def.strengths else {
            return Err(LamError::MissingData(format!(
                "strengths of ply {}",
                state.ply + 1
            )));
        };
        let check = |i: usize| -> Result<PlyStrength, LamError> {
            let p = &state.points[i];
            let result = evaluate(
                &layer.def.lamina,
                &strengths,
                settings,
                p.load_stress_12,
                p.residual_stress_12,
            )?;
            Ok(PlyStrength {
                ply: state.ply,
                location: p.location,
                result,
            })
        };
        let mut worst = check(0)?;
        for i in 1..3 {
            let c = check(i)?;
            if worse(&c.result, &worst.result) {
                worst = c;
            }
        }
        plies.push(worst);
    }
    Ok(summary(plies))
}

/// Apply the criterion to ply stresses a solver reports, one station per ply,
/// bottom ply first, each in its own material axes (1, 2, 12).
pub fn check_ply_stresses(
    lam: &Laminate,
    stresses: &[[f64; 3]],
    settings: &FailureSettings,
) -> Result<LaminateStrength, LamError> {
    if stresses.len() != lam.plies.len() || lam.plies.is_empty() {
        return invalid("the number of ply stresses is not the number of plies");
    }
    let mut plies = Vec::with_capacity(stresses.len());
    for (ply, (stress, layer)) in stresses.iter().zip(&lam.plies).enumerate() {
        let Some(strengths) = layer.def.strengths else {
            return Err(LamError::MissingData(format!(
                "strengths of ply {}",
                ply + 1
            )));
        };
        let result = evaluate(&layer.def.lamina, &strengths, settings, *stress, [0.0; 3])?;
        plies.push(PlyStrength {
            ply,
            location: PlyLocation::Middle,
            result,
        });
    }
    Ok(summary(plies))
}

fn summary(plies: Vec<PlyStrength>) -> LaminateStrength {
    let mut crit = 0;
    for i in 1..plies.len() {
        if worse(&plies[i].result, &plies[crit].result) {
            crit = i;
        }
    }
    let (load_factor, margin) = (plies[crit].result.strength_ratio, plies[crit].result.margin);
    LaminateStrength {
        plies,
        critical_ply: crit,
        load_factor,
        margin,
    }
}

fn worse(a: &CriterionResult, b: &CriterionResult) -> bool {
    a.strength_ratio < b.strength_ratio
        || (a.strength_ratio == b.strength_ratio && a.failure_index > b.failure_index)
}

/// One load case for [`envelope`].
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct LoadCase {
    /// User's case id.
    pub id: u32,
    /// (Nx, Ny, Nxy).
    pub n: [f64; 3],
    /// (Mx, My, Mxy).
    pub m: [f64; 3],
    /// Uniform temperature change from stress-free (does not scale).
    pub delta_t: f64,
}

/// Recover and check a laminate under resultants: first ply failure.
pub fn check_laminate(
    lam: &Laminate,
    case: &LoadCase,
    settings: &FailureSettings,
) -> Result<LaminateStrength, LamError> {
    let rec = recover_from_resultants(lam, case.n, case.m, case.delta_t)?;
    check_recovery(lam, &rec, settings)
}

/// Worst result of one ply over all cases.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct PlyEnvelope {
    /// Governing load case id.
    pub case_id: u32,
    /// The ply result in that case.
    pub strength: PlyStrength,
}

/// Envelope over load cases.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Envelope {
    /// Worst case of every ply, bottom to top.
    pub plies: Vec<PlyEnvelope>,
    /// Overall critical ply.
    pub critical_ply: usize,
    /// Overall governing case id.
    pub governing_case: u32,
    /// Overall smallest margin.
    pub margin: f64,
}

/// Worst margin per ply and overall over many load cases; the first case wins a tie.
pub fn envelope(
    lam: &Laminate,
    cases: &[LoadCase],
    settings: &FailureSettings,
) -> Result<Envelope, LamError> {
    let mut plies: Vec<PlyEnvelope> = Vec::new();
    for case in cases {
        let res = check_laminate(lam, case, settings)?;
        if plies.is_empty() {
            plies = res
                .plies
                .into_iter()
                .map(|strength| PlyEnvelope {
                    case_id: case.id,
                    strength,
                })
                .collect();
        } else {
            for (e, strength) in plies.iter_mut().zip(res.plies) {
                if worse(&strength.result, &e.strength.result) {
                    *e = PlyEnvelope {
                        case_id: case.id,
                        strength,
                    };
                }
            }
        }
    }
    if plies.is_empty() {
        return invalid("no load cases");
    }
    let mut crit = 0;
    for i in 1..plies.len() {
        if worse(&plies[i].strength.result, &plies[crit].strength.result) {
            crit = i;
        }
    }
    let (governing_case, margin) = (plies[crit].case_id, plies[crit].strength.result.margin);
    Ok(Envelope {
        plies,
        critical_ply: crit,
        governing_case,
        margin,
    })
}
