//! The solver's maturity and how a result's provenance states it.

use sf_model::Provenance;
use sf_solve::{Maturity, Registry};

/// A translator that has never been run against its program is experimental
/// and says so; a solver whose results have been checked is not. NASTRAN-95
/// carried the mark until 2026-12-23 and Elmer until 2026-12-31
/// (docs/SOLVERS.md has what lifted each).
#[test]
fn only_the_never_run_translators_are_marked_experimental_with_their_reason() {
    for def in Registry::builtin().iter() {
        if def.key == "code_aster" {
            assert_eq!(def.maturity.badge(), Some("experimental"));
            let reason = def.maturity.reason().unwrap_or_default();
            assert!(reason.contains("has not been run"), "{reason}");
        } else {
            assert_eq!(def.maturity, Maturity::Established, "{}", def.key);
            assert_eq!(def.maturity.badge(), None);
        }
    }
}

#[test]
fn provenance_says_when_the_solver_is_experimental() {
    let mut p = Provenance {
        solver: "NASA NASTRAN-95".into(),
        experimental: "a reason".into(),
        ..Provenance::default()
    };
    assert_eq!(p.summary(), "NASA NASTRAN-95 (experimental)");
    let rows = p.rows();
    assert!(rows.contains(&("Solver", "NASA NASTRAN-95 (experimental)".into())));
    assert!(rows.contains(&("Experimental", "a reason".into())));
    p.experimental.clear();
    assert!(!p.summary().contains("experimental"));
    assert!(p.rows().iter().all(|(label, _)| *label != "Experimental"));
}
