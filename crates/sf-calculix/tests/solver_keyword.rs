//! The `SOLVER=` parameter of `write_inp_solver`.

use sf_calculix::{write_inp, write_inp_solver, Options};
use sf_model::{Analysis, AnalysisKind, Model, Subcase};

#[test]
fn solver_is_added_to_the_procedure_card() {
    let (model, options) = (Model::default(), Options::default());
    for (kind, card) in [
        (AnalysisKind::Static, "*STATIC"),
        (AnalysisKind::Buckling { count: 2 }, "*BUCKLE"),
    ] {
        let a = Analysis {
            id: 1,
            title: String::new(),
            solver: "calculix".into(),
            kind,
            subcases: vec![Subcase {
                id: 1,
                ..Subcase::default()
            }],
            outputs: Default::default(),
            params: Default::default(),
            extra_lines: Vec::new(),
            solution: Default::default(),
            settings: Default::default(),
        };
        let deck = write_inp_solver(&model, Some(&a), &options, Some("ITERATIVE SCALING"))
            .unwrap()
            .text;
        assert!(
            deck.lines()
                .any(|l| l.starts_with(card) && l.ends_with("SOLVER=ITERATIVE SCALING")),
            "{deck}"
        );
        let plain = write_inp(&model, Some(&a), &options).unwrap().text;
        assert_eq!(
            plain,
            write_inp_solver(&model, Some(&a), &options, None)
                .unwrap()
                .text
        );
        assert!(!plain.contains("SOLVER="));
    }
}
