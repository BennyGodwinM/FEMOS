//! The solver's maturity and how a result's provenance states it.

use sf_model::Provenance;
use sf_solve::{Maturity, Registry};

#[test]
fn only_nastran95_is_marked_experimental_with_its_reason() {
    for def in Registry::builtin().iter() {
        if def.key == "nastran95" {
            assert_eq!(def.maturity.badge(), Some("experimental"));
            let reason = def.maturity.reason().unwrap_or_default();
            for part in ["patch 06", "14% too stiff", "d14011a"] {
                assert!(reason.contains(part), "{reason}");
            }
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
