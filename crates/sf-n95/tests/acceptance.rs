//! Compares the listings of a newly built NASTRAN-95 with those NASA printed.
//! Run by hand after `tools/build-nastran95.ps1 -RunDemos`:
//!
//! `$env:N95_LISTINGS = '<folder>'; cargo test -p sf-n95 --test acceptance -- --ignored`

use std::path::{Path, PathBuf};

use sf_model::{ResultKind, Results};
use sf_n95::read_listing;

/// Difference allowed, relative to the largest value of the same vector.
const TOLERANCE: f64 = 1e-3;

fn read(folder: &Path, name: &str) -> Results {
    let bytes = std::fs::read(folder.join(name))
        .unwrap_or_else(|e| panic!("{}: {e}", folder.join(name).display()));
    read_listing(&String::from_utf8_lossy(&bytes), None)
        .unwrap()
        .0
}

fn root(kind: &ResultKind) -> Option<f64> {
    match *kind {
        ResultKind::Mode { eigenvalue, .. } => Some(eigenvalue),
        ResultKind::Buckling { factor, .. } => Some(factor),
        _ => None,
    }
}

/// Every difference of `new` from `reference`.
fn differences(name: &str, new: &Results, reference: &Results) -> Vec<String> {
    let mut out = Vec::new();
    if new.sets.len() != reference.sets.len() {
        out.push(format!(
            "{name}: {} result sets, NASA has {}",
            new.sets.len(),
            reference.sets.len()
        ));
    }
    for (a, b) in new.sets.iter().zip(&reference.sets) {
        if let (Some(x), Some(y)) = (root(&a.kind), root(&b.kind)) {
            if (x - y).abs() > TOLERANCE * y.abs() {
                out.push(format!("{name} {}: root {x}, NASA {y}", b.title));
            }
        }
        for want in &b.vectors {
            let Some(got) = a.vector(&want.name).filter(|v| v.ids == want.ids) else {
                out.push(format!(
                    "{name} {}: {} missing or other ids",
                    b.title, want.name
                ));
                continue;
            };
            let scale = want.values.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            // A mode shape may come out with the opposite sign.
            let dot: f64 = got
                .values
                .iter()
                .zip(&want.values)
                .map(|(x, y)| x * y)
                .sum();
            let sign = if root(&b.kind).is_some() && dot < 0.0 {
                -1.0
            } else {
                1.0
            };
            let worst = got
                .values
                .iter()
                .zip(&want.values)
                .fold(0.0f64, |m, (x, y)| m.max((sign * x - y).abs()));
            // Vectors of round-off only (below 1e-6) are not compared.
            if scale > 1e-6 && worst > TOLERANCE * scale {
                out.push(format!(
                    "{name} {}: {} differs by {worst:e} (largest value {scale:e})",
                    b.title, want.name
                ));
            }
        }
    }
    out
}

fn references() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/nastran95")
}

#[test]
fn a_listing_agrees_with_itself_and_a_change_is_seen() {
    let reference = read(&references(), "t01301a.out");
    assert!(differences("t01301a", &reference, &reference).is_empty());
    let mut changed = reference.clone();
    for v in &mut changed.sets[0].vectors {
        v.values.iter_mut().for_each(|x| *x *= 1.01);
    }
    assert!(!differences("t01301a", &changed, &reference).is_empty());
}

#[test]
#[ignore = "needs listings from a built NASTRAN-95 (N95_LISTINGS)"]
fn new_listings_match_nasa() {
    let folder = PathBuf::from(std::env::var("N95_LISTINGS").expect("set N95_LISTINGS"));
    let mut all = Vec::new();
    for name in ["d01011a", "d03011a", "d05011a", "t01181a", "t01301a"] {
        let file = format!("{name}.out");
        let found = differences(name, &read(&folder, &file), &read(&references(), &file));
        println!("{name}: {} difference(s)", found.len());
        all.extend(found);
    }
    assert!(all.is_empty(), "{}", all.join("\n"));
}
