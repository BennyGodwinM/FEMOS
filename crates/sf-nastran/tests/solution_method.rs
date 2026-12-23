//! The buckling eigenvalue method of `write_bdf_solution`.

use sf_model::{Analysis, AnalysisKind, Model};
use sf_nastran::{write_bdf, write_bdf_solution, Options};

fn buckling() -> Analysis {
    let kind = AnalysisKind::Buckling { count: 3 };
    Analysis {
        id: 1,
        title: String::new(),
        solver: "mystran".into(),
        kind,
        subcases: Vec::new(),
        outputs: Default::default(),
        params: Default::default(),
        extra_lines: Vec::new(),
        solution: Default::default(),
        settings: Default::default(),
    }
}

#[test]
fn another_buckling_method_writes_eigr() {
    let (model, a, options) = (Model::default(), buckling(), Options::default());
    let deck = write_bdf_solution(&model, Some(&a), &options, Some("MGIV"))
        .unwrap()
        .text;
    assert!(
        deck.lines()
            .any(|l| l.starts_with("EIGR ") && l.contains("MGIV")),
        "{deck}"
    );
}

#[test]
fn no_method_leaves_the_deck_as_before() {
    let (model, a, options) = (Model::default(), buckling(), Options::default());
    let deck = write_bdf_solution(&model, Some(&a), &options, None)
        .unwrap()
        .text;
    assert_eq!(deck, write_bdf(&model, Some(&a), &options).unwrap());
    assert!(!deck.contains("MGIV"));
}
