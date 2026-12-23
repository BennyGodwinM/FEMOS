mod common;

use common::{assert_close, full_model};
use sf_model::*;
use sf_nastran::*;

fn round_trip(model: &Model, opts: &Options) -> (String, Imported) {
    let written = write_bdf_with_warnings(model, model.analyses.get(&1), opts).unwrap();
    let read = read_bdf(&written.text).unwrap_or_else(|e| panic!("{e}\n{}", written.text));
    (written.text, read)
}

fn options(field: FieldFormat) -> Options {
    Options {
        field,
        ..Default::default()
    }
}

#[test]
fn small_field() {
    let model = full_model(1.0 / 3.0);
    let (text, read) = round_trip(&model, &options(FieldFormat::Small));
    assert_close(&read.model, &model, 1e-6);
    assert!(text.contains("\nGRID    1 "), "{text}");
}

#[test]
fn small_field_without_large_fallback() {
    // Values that 8 characters hold.
    let model = full_model(0.375);
    let opts = Options {
        auto_large: false,
        ..Default::default()
    };
    let mut model = model;
    // These cannot be: a 9 digit id, and derived shape or stiffness constants.
    model.nodes.remove(&123_456_789);
    let written = write_bdf(&model, model.analyses.get(&1), &opts).unwrap();
    assert!(!written.lines().any(|l| l.starts_with('*')
        || l.split_whitespace()
            .next()
            .is_some_and(|w| w.ends_with('*'))));
    assert!(
        written
            .lines()
            .all(|l| l.starts_with('$') || l.len() <= 80 || l.contains(" = ")),
        "{written}"
    );
    let read = read_bdf(&written).unwrap();
    // MAT9 stiffness terms lose digits in 8 characters.
    assert_close(&read.model, &model, 1e-4);
}

#[test]
fn large_field() {
    let model = full_model(1.0 / 3.0);
    let (text, read) = round_trip(&model, &options(FieldFormat::Large));
    assert_close(&read.model, &model, 1e-12);
    assert!(text.contains("\nGRID*   1 "), "{text}");
}

#[test]
fn free_field() {
    let model = full_model(1.0 / 3.0);
    let (text, read) = round_trip(&model, &options(FieldFormat::Free));
    assert_close(&read.model, &model, 1e-6);
    assert!(text.contains("\nCQUAD4,21,7,1,2,3,4,1,"), "{text}");
}

#[test]
fn second_pass_is_stable() {
    for field in [FieldFormat::Small, FieldFormat::Large, FieldFormat::Free] {
        let model = full_model(1.0 / 3.0);
        let (_, first) = round_trip(&model, &options(field));
        let (text_a, second) = round_trip(&first.model, &options(field));
        let (text_b, _) = round_trip(&second.model, &options(field));
        assert_eq!(text_a, text_b);
    }
}

#[test]
fn named_continuations_round_trip() {
    // NASTRAN-95 names every continuation; structure must survive that too.
    for field in [FieldFormat::Small, FieldFormat::Large, FieldFormat::Free] {
        let mut model = full_model(0.375);
        // Without PBARL the shape names cannot survive, and STRAIN is dropped.
        for id in [3, 4] {
            match &mut model.properties.get_mut(&id).unwrap().data {
                PropertyData::Bar { shape, .. } | PropertyData::Beam { shape, .. } => *shape = None,
                _ => unreachable!(),
            }
        }
        // PBEAM has shear factors: blank ones read back as "no shear flexibility".
        model.analyses.get_mut(&1).unwrap().outputs.strain = false;
        let opts = Options {
            field,
            flavor: Flavor::Nastran95,
            ..Default::default()
        };
        let written = write_bdf_with_warnings(&model, model.analyses.get(&1), &opts).unwrap();
        assert!(written.text.contains("S000001"), "{}", written.text);
        let read = read_bdf(&written.text).unwrap();
        assert_close(&read.model, &model, 1e-6);
    }
}

#[test]
fn nastran95_flavour() {
    let model = full_model(0.375);
    let opts = Options {
        flavor: Flavor::Nastran95,
        ..Default::default()
    };
    let written = write_bdf_with_warnings(&model, model.analyses.get(&1), &opts).unwrap();
    let text = &written.text;
    for want in [
        "ID STRESSFIELD,DECK\nAPP DISPLACEMENT\nDIAG 8\nSOL 1,0\nTIME 60\nCEND",
        "PBAR ",
        "PLOAD2 ",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    for unwanted in ["PBARL", "PBEAML", "STRAIN"] {
        assert!(!text.contains(unwanted), "{unwanted}");
    }
    for card in ["CHEXA", "RBE3", "CBUSH", "PBARL", "STRAIN"] {
        assert!(
            written.warnings.iter().any(|w| w.contains(card)),
            "{card}: {:?}",
            written.warnings
        );
    }
}

#[test]
fn mystran_solver_limits() {
    let mut model = full_model(0.375);
    // The defaults of the writer are under test, not the deck's own PSOLID fields.
    model.solid_options.clear();
    let written =
        write_bdf_with_warnings(&model, model.analyses.get(&1), &Options::default()).unwrap();
    for word in ["CBEAM", "CTRIA6", "grounded spring"] {
        assert!(
            written.warnings.iter().any(|w| w.contains(word)),
            "{word}: {:?}",
            written.warnings
        );
    }
    // MYSTRAN refuses 8-node hexa and 6-node penta without PSOLID IN.
    let psolid = |text: &str| {
        text.lines()
            .find(|l| l.starts_with("PSOLID  9"))
            .map(str::to_string)
            .unwrap()
    };
    assert_eq!(
        psolid(&written.text).split_whitespace().collect::<Vec<_>>(),
        ["PSOLID", "9", "1", "0", "2"]
    );
    let opts = Options {
        mystran_solid_in: None,
        ..Default::default()
    };
    assert!(!psolid(&write_bdf(&model, None, &opts).unwrap()).ends_with('2'));
    let msc = Options {
        flavor: Flavor::Msc,
        ..Default::default()
    };
    assert!(!psolid(&write_bdf(&model, None, &msc).unwrap()).ends_with('2'));
}

#[test]
fn modes_and_buckling() {
    let base = full_model(0.375);
    let kinds = [
        AnalysisKind::Modes {
            count: 10,
            f_min: None,
            f_max: None,
            method: "LANCZOS".into(),
        },
        AnalysisKind::Modes {
            count: 0,
            f_min: Some(1.0),
            f_max: Some(2000.0),
            method: "GIV".into(),
        },
        AnalysisKind::Buckling { count: 3 },
    ];
    for kind in kinds {
        for flavor in [Flavor::Mystran, Flavor::Msc] {
            let mut model = base.clone();
            let analysis = model.analyses.get_mut(&1).unwrap();
            analysis.kind = kind.clone();
            if !matches!(kind, AnalysisKind::Buckling { .. }) {
                for s in &mut analysis.subcases {
                    s.load_set = None;
                }
            }
            if flavor == Flavor::Msc {
                analysis.subcases.truncate(1);
            }
            let (text, read) = round_trip(
                &model,
                &Options {
                    flavor,
                    ..Default::default()
                },
            );
            assert_close(&read.model, &model, 1e-6);
            assert!(text.contains("METHOD = 1"), "{text}");
        }
    }
    // No subcases at all.
    let mut model = base.clone();
    let analysis = model.analyses.get_mut(&1).unwrap();
    analysis.kind = AnalysisKind::Modes {
        count: 5,
        f_min: None,
        f_max: None,
        method: "LANCZOS".into(),
    };
    analysis.subcases.clear();
    let (_, read) = round_trip(&model, &Options::default());
    assert_close(&read.model, &model, 1e-6);
}

#[test]
fn nastran95_eigen_cards_read_back() {
    let mut model = Model::default();
    let analysis = |kind| Analysis {
        id: 1,
        title: String::new(),
        solver: "mystran".into(),
        kind,
        subcases: vec![],
        outputs: OutputRequests::default(),
        params: Default::default(),
        extra_lines: vec![],
        solution: Default::default(),
        settings: Default::default(),
    };
    let opts = Options {
        flavor: Flavor::Nastran95,
        ..Default::default()
    };
    for (kind, card, sol) in [
        (
            AnalysisKind::Modes {
                count: 4,
                f_min: None,
                f_max: None,
                method: "FEER".into(),
            },
            "EIGR ",
            "SOL 3,0",
        ),
        (AnalysisKind::Buckling { count: 2 }, "EIGB ", "SOL 5,0"),
    ] {
        model.analyses.insert(1, analysis(kind));
        let (text, read) = round_trip(&model, &opts);
        assert!(text.contains(card) && text.contains(sol), "{text}");
        assert_close(&read.model, &model, 1e-6);
    }
}

#[test]
fn bulk_only_and_extra_lines() {
    let mut model = full_model(0.375);
    model.analyses.clear();
    for field in [FieldFormat::Small, FieldFormat::Large, FieldFormat::Free] {
        let text = write_bdf(&model, None, &options(field)).unwrap();
        assert!(
            !text.contains("CEND") && text.contains("BEGIN BULK") && text.ends_with("ENDDATA\n")
        );
        let read = read_bdf(&text).unwrap();
        assert_close(&read.model, &model, 1e-6);
    }

    let mut analysis = full_model(0.375).analyses.remove(&1).unwrap();
    analysis.extra_lines = vec!["PARAM,MyFlag,Keep".into(), "$ user note".into()];
    let text = write_bdf(&model, Some(&analysis), &Options::default()).unwrap();
    assert!(
        text.contains("\nPARAM,MyFlag,Keep\n$ user note\n"),
        "{text}"
    );
}

#[test]
fn write_errors() {
    let mut model = full_model(0.375);
    model.nodes.get_mut(&1).unwrap().xyz[0] = f64::NAN;
    assert!(matches!(
        write_bdf(&model, None, &Options::default()),
        Err(Error::Write(_))
    ));
    let mut model = full_model(0.375);
    model.elements.get_mut(&21).unwrap().nodes.pop();
    assert!(matches!(
        write_bdf(&model, None, &Options::default()),
        Err(Error::Write(_))
    ));
    let mut model = full_model(0.375);
    model.elements.get_mut(&2).unwrap().extra = ElementExtra::None;
    assert!(matches!(
        write_bdf(&model, None, &Options::default()),
        Err(Error::Write(_))
    ));
    let mut analysis = full_model(0.375).analyses.remove(&1).unwrap();
    analysis.kind = AnalysisKind::SteadyHeat;
    assert!(write_bdf(&Model::default(), Some(&analysis), &Options::default()).is_err());
}
