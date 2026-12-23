//! NASA's own demonstration decks through the modern Nastran reader: what
//! imports and what does not. This records the gap; it is not the writer.

use std::path::PathBuf;

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/nastran95")
        .join(name)
}

/// The cards reported as "not recognised".
fn unknown(warnings: &[String]) -> Vec<&str> {
    warnings
        .iter()
        .filter_map(|w| w.split_once(": card not recognised").map(|p| p.0))
        .collect()
}

#[test]
fn demonstration_decks_import_as_recorded() {
    for (name, nodes, elements, cards) in [
        (
            "d03011a.n95",
            231,
            0,
            &["CNGRNT", "CQUAD1", "PLOTEL", "PQUAD1"][..],
        ),
        (
            "d05011a.n95",
            53,
            0,
            &["CNGRNT", "CTRIA1", "PTRIA1", "SEQGP"],
        ),
        ("t01181a.n95", 18, 11, &["CELBOW", "PELBOW"]),
        // `=` repeats the previous card: COSMIC shorthand.
        ("t01301a.n95", 1, 2, &["="]),
    ] {
        let imported = sf_nastran::read_bdf_file(path(name)).unwrap();
        assert_eq!(imported.model.nodes.len(), nodes, "{name}");
        assert_eq!(imported.model.elements.len(), elements, "{name}");
        assert_eq!(unknown(&imported.warnings), cards, "{name}");
    }
    // A blank inside a number (`10.4  +6`) is legal to NASTRAN-95 only.
    let error = sf_nastran::read_bdf_file(path("d01011a.n95")).unwrap_err();
    assert!(error.to_string().contains("10.4  +6"), "{error}");
}
