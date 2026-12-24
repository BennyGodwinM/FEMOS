//! The listing reader on listings **made by hand** from the layout that
//! U1.05.00 (section 4) and U4.91.01 show. Code_Aster wrote none of them: the
//! wrapping of a wide row and the `CHAR_CRIT` line are assumptions.

#![allow(clippy::unwrap_used)]

use sf_aster::{parse_listing, read_results};
use sf_model::results::names;
use sf_model::*;

fn model() -> Model {
    let mut m = Model::default();
    for id in [1, 2] {
        m.nodes.insert(
            id,
            Node {
                id,
                ..Node::default()
            },
        );
    }
    m
}

const STATICS: &str = "
--------------------------------------------------------------------------------
ASTER 14.04.00 CONCEPT RES CALCULE LE 01/01/2026 A 10:00:00 DE TYPE EVOL_ELAS

CHAMP AUX NOEUDS DE NOM SYMBOLIQUE DEPL

NUMERO D'ORDRE: 1 INST: 0.00000E+00

NOEUD                 DX                    DY                    DZ
                      DRX                   DRY                   DRZ

N1                    3.00000E+00           4.00000E+00           0.00000E+00
                      0.00000E+00           0.00000E+00           1.00000E-03

N2                   -9.95605E-06           1.24077E-23           0.00000E+00
                      0.00000E+00           0.00000E+00           0.00000E+00

CHAMP AUX NOEUDS DE NOM SYMBOLIQUE REAC_NODA

NUMERO D'ORDRE: 1 INST: 0.00000E+00

NOEUD                 DX                    DY                    DZ

N1                    0.00000E+00           0.00000E+00           1.00000E+02

 * IMPR_RESU                 :                      0.08 :   0.02 *
";

#[test]
fn displacements_and_reactions() {
    let analysis = Analysis::default();
    let (results, warnings) = read_results(STATICS, &model(), &analysis).unwrap();
    assert!(warnings.is_empty());
    let set = &results.sets[0];
    let get = |name: &str, id| {
        set.vectors
            .iter()
            .find(|v| v.name == name)
            .and_then(|v| v.get(id))
    };
    assert_eq!(get(names::T_TOTAL, 1), Some(5.0));
    assert_eq!(get(names::T1, 2), Some(-9.95605e-6));
    assert_eq!(get(names::R3, 1), Some(1e-3));
    assert_eq!(get(names::CF3, 1), Some(100.0));
    assert_eq!(get(names::CF3, 2), None);
}

#[test]
fn modes_take_their_frequency_from_the_heading() {
    let listing = "
CHAMP AUX NOEUDS DE NOM SYMBOLIQUE DEPL
NUMERO D'ORDRE 1 NUME_MODE 1
FREQ 5.52739E+00
NOEUD DX DY DZ
N1 0.0 0.0 1.0
CHAMP AUX NOEUDS DE NOM SYMBOLIQUE DEPL
NUMERO D'ORDRE: 2 NUME_MODE: 2 FREQ: 1.20000E+01
NOEUD DX DY DZ
N1 0.0 1.0 0.0
";
    let analysis = Analysis {
        kind: AnalysisKind::Modes {
            count: 2,
            f_min: None,
            f_max: None,
            method: String::new(),
        },
        ..Analysis::default()
    };
    let (results, _) = read_results(listing, &model(), &analysis).unwrap();
    let frequencies: Vec<f64> = results
        .sets
        .iter()
        .filter_map(|s| match s.kind {
            ResultKind::Mode { frequency_hz, .. } => Some(frequency_hz),
            _ => None,
        })
        .collect();
    assert_eq!(frequencies, [5.52739, 12.0]);
}

#[test]
fn buckling_factors_and_temperatures() {
    let buckling = "
CHAMP AUX NOEUDS DE NOM SYMBOLIQUE DEPL
NUMERO D'ORDRE: 1 CHAR_CRIT: -2.50000E+00
NOEUD DX DY DZ
N1 0.0 0.0 1.0
";
    let analysis = Analysis {
        kind: AnalysisKind::Buckling { count: 1 },
        ..Analysis::default()
    };
    let (results, _) = read_results(buckling, &model(), &analysis).unwrap();
    assert!(matches!(
        results.sets[0].kind,
        ResultKind::Buckling { index: 1, factor } if factor == 2.5
    ));
    let heat = "
CHAMP AUX NOEUDS DE NOM SYMBOLIQUE TEMP
NUMERO D'ORDRE: 1 INST: 0.00000E+00
NOEUD TEMP
N2 6.50000E+01
";
    let analysis = Analysis {
        kind: AnalysisKind::SteadyHeat,
        ..Analysis::default()
    };
    let (results, _) = read_results(heat, &model(), &analysis).unwrap();
    assert_eq!(results.sets[0].vectors[0].get(2), Some(65.0));
}

#[test]
fn a_cut_or_empty_listing_is_an_error() {
    let cut = "CHAMP AUX NOEUDS DE NOM SYMBOLIQUE DEPL\nNOEUD DX DY DZ\nN1 1.0 2.0\n";
    assert!(parse_listing(cut).is_err());
    assert!(read_results("nothing here", &model(), &Analysis::default()).is_err());
}
