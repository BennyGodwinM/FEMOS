//! Foreign passthrough, include rules, generation limits and round trips.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sf_calculix::*;
use sf_model::*;

#[test]
fn text_of_another_solver_is_left_out_and_named() {
    let kept = |dialect, text: &str| Passthrough {
        dialect,
        text: text.into(),
    };
    let mut model = read_inp("*NODE\n1,0,0,0\n").unwrap().model;
    model.passthrough = vec![
        kept(Dialect::Nastran, "AELIST,1,2"),
        kept(
            Dialect::Nastran,
            "$ note\nTABLED1*               1\n*       1.",
        ),
        kept(Dialect::CalculiX, "*AMPLITUDE, NAME=Z\n0., 1."),
    ];
    let lines = |list: &[&str]| list.iter().map(|s| s.to_string()).collect();
    let analysis = Analysis {
        id: 1,
        title: String::new(),
        solver: "mystran".into(),
        kind: AnalysisKind::Static,
        subcases: vec![Subcase {
            id: 1,
            ..Default::default()
        }],
        outputs: Default::default(),
        params: Default::default(),
        extra_lines: lines(&[
            "EXEC:TIME 5",
            "CASE:SET 1 = 1",
            "PARAM,MyFlag,Keep",
            "$ user note",
            "MODEL:*TIME POINTS, NAME=T",
            "** my own line",
            "*CONTACT PRINT",
            "CDIS",
        ]),
        solution: Default::default(),
        settings: Default::default(),
    };
    let w = write_inp(&model, Some(&analysis), &Options::default()).unwrap();
    for foreign in [
        "EXEC:", "CASE:", "TIME 5", "PARAM", "$ ", "AELIST", "TABLED1",
    ] {
        assert!(!w.text.contains(foreign), "{foreign}\n{}", w.text);
    }
    for own in [
        "*TIME POINTS",
        "** my own line",
        "*CONTACT PRINT\nCDIS",
        "*AMPLITUDE, NAME=Z",
    ] {
        assert!(w.text.contains(own), "{own}\n{}", w.text);
    }
    let warning = w
        .warnings
        .iter()
        .find(|w| w.contains("another solver"))
        .unwrap();
    for name in [
        "AELIST (1)",
        "TABLED1 (1)",
        "EXEC TIME (1)",
        "CASE SET (1)",
        "PARAM (1)",
        "$ (1)",
    ] {
        assert!(warning.contains(name), "{warning}");
    }
    read_inp(&w.text).unwrap();
}

/// A scratch folder holding `deck/` and a file outside it.
fn folders(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("sf_calculix_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(root.join("deck/sub")).unwrap();
    std::fs::write(root.join("outside.inp"), "*NODE\n9,0,0,0\n").unwrap();
    root
}

fn deck(root: &Path, text: &str) -> PathBuf {
    let path = root.join("deck/main.inp");
    std::fs::write(&path, text).unwrap();
    path
}

fn message(r: Result<Imported, Error>) -> String {
    match r {
        Err(e) => e.to_string(),
        Ok(_) => panic!("expected an error"),
    }
}

#[test]
fn includes_stay_inside_the_deck_folder() {
    let root = folders("refusal");
    let mut targets: Vec<String> = [
        "../outside.inp",
        "sub/../../outside.inp",
        r"\\nohost.invalid\share\a.inp",
        "//nohost.invalid/share/a.inp",
        r"\\?\UNC\nohost.invalid\share\a.inp",
    ]
    .map(String::from)
    .to_vec();
    targets.push(root.join("outside.inp").display().to_string());
    if cfg!(windows) {
        targets.extend([
            r"Q:\a.inp".to_string(),
            "NUL".into(),
            r"sub\com1.inp".into(),
        ]);
    }
    for target in &targets {
        let path = deck(&root, &format!("** x\n*INCLUDE, INPUT={target}\n"));
        let text = message(read_inp_file(&path));
        assert!(
            text.contains("line 2") && text.contains("refused"),
            "{target}: {text}"
        );
    }
    let path = deck(&root, "*INCLUDE, INPUT=../outside.inp\n");
    for includes in [
        IncludePolicy::Folders(vec![root.clone()]),
        IncludePolicy::Anywhere,
    ] {
        let r = read_inp_file_with(
            &path,
            &ReadOptions {
                includes,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(r.model.nodes.contains_key(&9));
    }
    let nothing = ReadOptions {
        includes: IncludePolicy::Nothing,
        ..Default::default()
    };
    assert!(message(read_inp_file_with(&path, &nothing)).contains("switched off"));

    std::fs::write(root.join("deck/sub/a.inp"), "*INCLUDE, INPUT=b.inp\n").unwrap();
    std::fs::write(root.join("deck/sub/b.inp"), "**\n*INCLUDE, INPUT=a.inp\n").unwrap();
    let path = deck(&root, "*INCLUDE, INPUT=sub/a.inp\n");
    let text = message(read_inp_file(&path));
    assert!(
        text.contains("line 2") && text.contains("recursive"),
        "{text}"
    );
    let shallow = ReadOptions {
        max_include_depth: 1,
        ..Default::default()
    };
    assert!(message(read_inp_file_with(&path, &shallow)).contains("nested"));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn generated_entries_are_capped() {
    let mut steps = String::from(
        "*NODE, NSET=N\n1,0,0,0\n*NSET, NSET=A, GENERATE\n1, 3000000\n*BOUNDARY\nA, 1, 6\n",
    );
    steps += &"*STEP\n*STATIC\n*END STEP\n".repeat(20);
    let mut nested = String::from("*NSET, NSET=A, GENERATE\n1, 2000000\n*NSET, NSET=B\n");
    nested += &"A, A, A, A, A, A, A, A\n".repeat(4);
    for text in [
        "*NSET, NSET=A, GENERATE\n1, 4294967295\n",
        "*ELSET, ELSET=A, GENERATE\n1, 4294967295, 1\n",
        &steps,
        &nested,
    ] {
        match read_inp(text) {
            Err(Error::Parse { line, message, .. }) => {
                assert!(line > 0 && message.contains("max_generated"), "{message}")
            }
            other => panic!("{:?}", other.map(|r| r.warnings)),
        }
    }
    let small = ReadOptions {
        max_generated: 10,
        ..Default::default()
    };
    assert!(read_inp_with("*NSET, NSET=A, GENERATE\n1, 1000\n", &small).is_err());
}

#[test]
fn numbers_that_overflow_when_combined_are_refused() {
    let nodes = "*NODE\n1,0,0,0\n";
    let r = read_inp(&format!(
        "{nodes}*STEP\n*STATIC\n*CLOAD\n1,1,1e308\n1,1,1e308\n*END STEP\n"
    ));
    assert!(
        matches!(r, Err(Error::Parse { line: 7, .. })),
        "{:?}",
        r.map(|r| r.warnings)
    );
}

#[test]
fn lone_carriage_returns_end_lines() {
    assert_eq!(
        read_inp("*NODE\r1,0,0,0\r2,1,0,0\r")
            .unwrap()
            .model
            .nodes
            .len(),
        2
    );
}

/// Same entities, ids and text; numbers within 1e-6 relative.
fn close(got: &Value, want: &Value, path: &str, differences: &mut Vec<String>) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (
                a.as_f64().unwrap_or(f64::NAN),
                b.as_f64().unwrap_or(f64::NAN),
            );
            if (a - b).abs() > 1e-6 * a.abs().max(b.abs()) {
                differences.push(format!("{path}: {a} for {b}"));
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                close(a, b, &format!("{path}[{i}]"), differences);
            }
        }
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => {
            for (k, v) in a {
                close(v, &b[k], &format!("{path}.{k}"), differences);
            }
        }
        _ if got == want => {}
        _ => differences.push(format!("{path}: {got} for {want}")),
    }
}

fn differences(got: &Model, want: &Model) -> Vec<String> {
    let value = |m: &Model| serde_json::to_value(m).unwrap();
    let mut out = Vec::new();
    close(&value(got), &value(want), "model", &mut out);
    out
}

fn fixtures(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            fixtures(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("inp"))
        {
            out.push(path);
        }
    }
}

/// Removes from `got` and `want` the only differences a CalculiX round trip is
/// allowed to make to a model:
///
/// 1. Each property is written under an element set `P<pid>`, which keeps its
///    id. That set comes back as an extra group, and group ids move up.
/// 2. For the same reason a property's title becomes `P<pid>`.
/// 3. With beams, CalculiX gives stresses or section forces, not both, so an
///    element force request beside a stress request is dropped.
///
/// A second round trip changes nothing.
fn allow_known_changes(got: &mut Model, want: &mut Model) {
    let added: Vec<String> = got
        .properties
        .keys()
        .map(|pid| format!("P{pid}"))
        .filter(|name| !want.groups.values().any(|g| g.title == *name))
        .collect();
    got.groups.retain(|_, g| !added.contains(&g.title));
    for model in [got, want] {
        let groups = std::mem::take(&mut model.groups);
        model.groups = groups
            .into_values()
            .zip(1..)
            .map(|(g, id)| (id, Group { id, ..g }))
            .collect();
        model.properties.values_mut().for_each(|p| p.title.clear());
        for a in model.analyses.values_mut() {
            if a.outputs.stress {
                a.outputs.element_forces = false;
            }
        }
    }
}

/// Equality is structural: same entities, ids and text, numbers within 1e-6
/// relative, apart from [`allow_known_changes`].
#[test]
fn every_fixture_round_trips() {
    let mut found = Vec::new();
    fixtures(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures"),
        &mut found,
    );
    assert!(!found.is_empty());
    let mut all = Vec::new();
    for path in found {
        let first = read_inp_file(&path).unwrap().model;
        let write = |m: &Model| {
            write_inp(m, m.analyses.values().next(), &Options::default())
                .unwrap()
                .text
        };
        let once = read_inp(&write(&first)).unwrap().model;
        let twice = read_inp(&write(&once)).unwrap().model;
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        all.extend(
            differences(&twice, &once)
                .into_iter()
                .map(|d| format!("{name} second: {d}")),
        );
        let (mut got, mut want) = (once, first);
        allow_known_changes(&mut got, &mut want);
        all.extend(
            differences(&got, &want)
                .into_iter()
                .map(|d| format!("{name} first: {d}")),
        );
    }
    assert!(
        all.is_empty(),
        "{} differences\n{}",
        all.len(),
        all.join("\n")
    );
}
