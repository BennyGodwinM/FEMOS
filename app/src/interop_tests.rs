use super::*;
use crate::commands::{self, Command};
use crate::document;
use sf_model::results::names;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures")
}

/// Every deck under `fixtures/`, with its format.
fn decks() -> Vec<(PathBuf, Format)> {
    let mut out = Vec::new();
    for case in std::fs::read_dir(fixtures()).expect("fixtures folder") {
        let case = case.expect("entry").path();
        if !case.is_dir() {
            continue;
        }
        for f in std::fs::read_dir(case).expect("case folder") {
            let f = f.expect("entry").path();
            if let FileType::Deck(format) = file_type(&f) {
                out.push((f, format));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(
        out.iter().any(|d| d.1 == Format::Nastran) && out.iter().any(|d| d.1 == Format::CalculiX)
    );
    out
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("stressfield-interop-{}-{name}", std::process::id()))
}

fn state() -> AppState {
    AppState::new(crate::settings::Settings::default(), None)
}

#[test]
fn every_fixture_deck_imports() {
    for (path, format) in decks() {
        let d = import_deck(&path, format).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            !d.model.nodes.is_empty() && !d.model.elements.is_empty(),
            "{}",
            path.display()
        );
        assert!(
            d.log
                .iter()
                .any(|l| l.1.starts_with("Imported ") && l.1.contains("nodes")),
            "{}",
            path.display()
        );
    }
}

#[test]
fn fixture_results_attach_to_their_decks() {
    let mut attached = [0, 0];
    for (deck, format) in decks() {
        let stem = deck
            .file_stem()
            .expect("stem")
            .to_string_lossy()
            .into_owned();
        let case = deck.parent().expect("case folder");
        let output = match format {
            Format::Nastran => case.join("mystran").join(format!("{stem}.F06")),
            Format::CalculiX => case.join("calculix").join(format!("{stem}.frd")),
        };
        if !output.exists() {
            continue;
        }
        let model = import_deck(&deck, format)
            .unwrap_or_else(|e| panic!("{e}"))
            .model;
        let (results, _) =
            load_results(&output, &model).unwrap_or_else(|e| panic!("{}: {e}", output.display()));
        let found = results.sets.iter().any(|s| {
            s.vector(names::T3)
                .is_some_and(|v| v.ids.iter().any(|i| model.nodes.contains_key(i)))
        });
        assert!(found, "{}: no displacement vector", output.display());
        attached[usize::from(format == Format::CalculiX)] += 1;
    }
    assert!(attached[0] >= 8 && attached[1] >= 8, "{attached:?}");
}

#[test]
fn results_of_another_model_or_a_bad_file_are_refused() {
    let output = fixtures().join("beam_cantilever/mystran/beam_cantilever.F06");
    let mut s = state();
    commands::dispatch(&mut s, Command::LoadResults(output.clone()));
    assert!(s.doc.results.sets.is_empty());

    let mut other = Model::default();
    other.nodes.insert(
        9999,
        sf_model::Node {
            id: 9999,
            ..Default::default()
        },
    );
    assert!(load_results(&output, &other).is_err_and(|e| e.contains("another model")));
    assert!(load_results(&fixtures().join("README.md"), &other).is_err());
    assert!(load_results(Path::new("no-such.frd"), &other).is_err());
}

/// Nodes, elements, materials, properties, loads, constraints.
fn tally(m: &Model) -> [usize; 6] {
    [
        m.nodes.len(),
        m.elements.len(),
        m.materials.len(),
        m.properties.len(),
        m.load_sets.values().map(|s| s.loads.len()).sum(),
        m.constraint_sets.values().map(|s| s.spcs.len()).sum(),
    ]
}

/// Every constrained (node, dof), however the records are grouped.
fn held(m: &Model) -> BTreeSet<(Id, u8)> {
    let spcs = m.constraint_sets.values().flat_map(|s| &s.spcs);
    spcs.flat_map(|c| (1..=6).filter(|&d| c.dofs.has(d)).map(|d| (c.node, d)))
        .collect()
}

/// Exceptions allowed when changing format: CalculiX may need one more property
/// (a spring with its stiffness on the element becomes a property) and merges
/// constraint records of one node. Same format: nothing may differ.
#[test]
fn export_and_import_again_in_both_formats() {
    let settings = ExportSettings::default();
    for (deck, from) in decks() {
        let model = import_deck(&deck, from)
            .unwrap_or_else(|e| panic!("{e}"))
            .model;
        let analysis = model.analyses.keys().next().copied();
        for to in [Format::Nastran, Format::CalculiX] {
            let name = deck
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            let out = temp(&format!("{name}.{}", to.extensions()[0]));
            let log = export(&out, &model, analysis, to, &settings)
                .unwrap_or_else(|e| panic!("{name} to {to:?}: {e}"));
            let back = import_deck(&out, to)
                .unwrap_or_else(|e| panic!("{name} to {to:?}: {e}"))
                .model;
            std::fs::remove_file(&out).ok();
            let (a, b) = (tally(&model), tally(&back));
            let context = format!("{name} -> {to:?}: {a:?} became {b:?}; {log:?}");
            assert_eq!(
                [a[0], a[1], a[2], a[4]],
                [b[0], b[1], b[2], b[4]],
                "{context}"
            );
            assert_eq!(held(&model), held(&back), "{context}");
            if from == to {
                assert_eq!(a, b, "{context}");
            } else {
                assert!(b[3] == a[3] || b[3] == a[3] + 1, "{context}");
                assert!(b[5] <= a[5], "{context}");
            }
        }
    }
}

#[test]
fn an_unknown_card_is_written_back_byte_for_byte() {
    let card = "XYZZY,  7, 1.50,+x  , keep me";
    let fixed = "PLUGH          3     4.0             abc";
    let deck = format!("SOL 101\nCEND\nBEGIN BULK\nGRID,1,,0.,0.,0.\n{card}\n{fixed}\nENDDATA\n");
    let (input, output) = (temp("unknown.bdf"), temp("unknown-out.bdf"));
    std::fs::write(&input, deck).expect("write");
    let d = import_deck(&input, Format::Nastran).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        d.log
            .iter()
            .any(|l| l.1.contains("XYZZY x1") && l.1.contains("PLUGH x1")),
        "{:?}",
        d.log
    );
    export(
        &output,
        &d.model,
        None,
        Format::Nastran,
        &ExportSettings::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let text = std::fs::read_to_string(&output).expect("read");
    for line in [card, fixed] {
        assert!(
            text.lines().any(|l| l == line),
            "{line} missing from:\n{text}"
        );
    }
    std::fs::remove_file(input).ok();
    std::fs::remove_file(output).ok();
}

#[test]
fn a_bad_deck_is_reported_with_its_line() {
    let input = temp("bad.bdf");
    std::fs::write(
        &input,
        "BEGIN BULK\nGRID,1,,0.,0.,0.\nGRID,two,,0.,0.,0.\nENDDATA\n",
    )
    .expect("write");
    let mut s = state();
    commands::dispatch(&mut s, Command::OpenExample);
    let before = s.doc.model.clone();
    commands::dispatch(&mut s, Command::OpenPath(input.clone()));
    assert!(s
        .log
        .entries
        .iter()
        .any(|e| e.level == Level::Error && e.text.contains("line 3")));
    assert_eq!(s.doc.model, before);
    std::fs::remove_file(input).ok();
}

#[test]
fn import_results_save_and_open() {
    let deck = fixtures().join("plate_cantilever/plate_cantilever_static.bdf");
    let output = fixtures().join("plate_cantilever/mystran/plate_cantilever_static.F06");
    let saved = temp("trip.sfm");
    let mut s = state();
    commands::dispatch(&mut s, Command::OpenPath(deck.clone()));
    assert!(!s.doc.dirty() && s.doc.path.is_none());
    assert_eq!(s.doc.file_name(), "plate_cantilever_static.bdf");
    assert_eq!(s.settings.recent.first(), Some(&deck));
    commands::dispatch(&mut s, commands::command_for(output));
    assert!(s.doc.dirty() && s.doc.active.output_set == Some(1));

    let (model, results) = (s.doc.model.clone(), s.doc.results.clone());
    commands::dispatch(&mut s, Command::SaveAsPath(saved.clone()));
    assert!(
        !s.doc.dirty(),
        "{:?}",
        s.log.entries.last().map(|e| &e.text)
    );
    commands::run(&mut s, Command::New);
    commands::dispatch(&mut s, Command::OpenPath(saved.clone()));
    assert_eq!((&s.doc.model, &s.doc.results), (&model, &results));
    std::fs::remove_file(document::results_path(&saved)).ok();
    std::fs::remove_file(saved).ok();
}

#[test]
fn an_old_model_file_is_refused_with_a_reason() {
    let path = temp("old.sfm");
    std::fs::write(
        &path,
        serde_json::to_string(&Model::default()).expect("json"),
    )
    .expect("write");
    assert!(document::read_model(&path).is_err_and(|e| e.contains("early development builds")));
    std::fs::remove_file(path).ok();
}

#[test]
fn a_dat_file_is_sorted_by_its_content() {
    let results = fixtures().join("beam_cantilever/calculix/beam_cantilever.dat");
    assert_eq!(file_type(&results), FileType::Results);
    let deck = temp("deck.dat");
    std::fs::write(&deck, "BEGIN BULK\nGRID,1,,0.,0.,0.\nENDDATA\n").expect("write");
    assert_eq!(file_type(&deck), FileType::Deck(Format::Nastran));
    std::fs::remove_file(deck).ok();
}

#[test]
fn export_choices_survive_the_settings_file() {
    let mut s = crate::settings::Settings::default();
    s.export.nastran.field = FieldFormat::Free;
    s.export.nastran.mystran_solid_in = None;
    s.export.calculix.bar = BarType::B32R;
    s.export.calculix.precision = Some(7);
    let path = temp("settings.json");
    assert_eq!(s.save(&path), Ok(()));
    assert_eq!(crate::settings::Settings::load(&path), (s, None));
    std::fs::remove_file(path).ok();
}

/// A mesh exported without an analysis gets the formulation an analysis would.
#[test]
fn export_without_analysis_writes_the_analysis_default_hexa8() {
    let deck = fixtures().join("solid_block/solid_block.inp");
    let model = import_deck(&deck, Format::CalculiX)
        .unwrap_or_else(|e| panic!("{e}"))
        .model;
    let default =
        sf_solve::formulation("calculix", sf_model::ElementKind::Hexa8).map(|f| f.default);
    let (text, _) = deck_text(&model, None, Format::CalculiX, &ExportSettings::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let written = text.lines().find_map(|l| {
        let kind = l.strip_prefix("*ELEMENT, TYPE=")?.split(',').next()?;
        kind.starts_with("C3D8").then_some(kind)
    });
    assert_eq!(written, default, "{text}");
}
