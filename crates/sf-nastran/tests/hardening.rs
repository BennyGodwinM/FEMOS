//! Foreign passthrough, include rules, generation limits and round trips.

#[allow(dead_code)]
mod common;

use std::path::{Path, PathBuf};

use sf_model::*;
use sf_nastran::*;

fn parse_line(r: Result<Imported, Error>) -> (usize, String) {
    match r {
        Err(Error::Parse { line, message, .. }) => (line, message),
        other => panic!("expected a line error, got {other:?}"),
    }
}

#[test]
fn text_of_another_solver_is_left_out_and_named() {
    let kept = |dialect, text: &str| Passthrough {
        dialect,
        text: text.into(),
    };
    let mut model = read_bdf("GRID,1,,0.,0.,0.\n").unwrap().model;
    model.passthrough = vec![
        kept(Dialect::CalculiX, "*AMPLITUDE, NAME=Z\n0., 1."),
        kept(Dialect::CalculiX, "** SF-STEP: 1\n*CONTACT PRINT\nCDIS"),
        kept(Dialect::Nastran, "AELIST,1,2"),
    ];
    let extra = [
        "MODEL:*TIME POINTS, NAME=T",
        "** a CalculiX comment",
        "*NODE PRINT, NSET=SF_NALL",
        "U, RF",
        "PARAM,MyFlag,Keep",
        "$ user note",
    ];
    let analysis = Analysis {
        id: 1,
        title: String::new(),
        solver: "calculix".into(),
        kind: AnalysisKind::Static,
        subcases: Vec::new(),
        outputs: Default::default(),
        params: Default::default(),
        extra_lines: extra[..4].iter().map(|s| s.to_string()).collect(),
        solution: Default::default(),
        settings: Default::default(),
    };
    let w = write_bdf_with_warnings(&model, Some(&analysis), &Options::default()).unwrap();
    assert!(
        !w.text.lines().any(|l| l.starts_with('*'))
            && !w.text.contains("U, RF")
            && !w.text.contains("CDIS"),
        "{}",
        w.text
    );
    assert!(w.text.contains("AELIST,1,2"));
    let warning = w
        .warnings
        .iter()
        .find(|w| w.contains("another solver"))
        .unwrap();
    for name in [
        "*AMPLITUDE (1)",
        "*CONTACT PRINT (1)",
        "*TIME POINTS (1)",
        "*NODE PRINT (1)",
    ] {
        assert!(warning.contains(name), "{warning}");
    }
    read_bdf(&w.text).unwrap();

    // The user's own Nastran lines still go out.
    let own = Analysis {
        solver: "mystran".into(),
        extra_lines: extra[4..].iter().map(|s| s.to_string()).collect(),
        ..analysis
    };
    model.passthrough.clear();
    let w = write_bdf_with_warnings(&model, Some(&own), &Options::default()).unwrap();
    assert!(w.text.contains("PARAM,MyFlag,Keep") && w.text.contains("$ user note"));
    assert!(
        !w.warnings.iter().any(|w| w.contains("another solver")),
        "{:?}",
        w.warnings
    );
}

/// A scratch folder holding `deck/` and a file outside it.
fn folders(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("sf_nastran_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(root.join("deck/sub")).unwrap();
    std::fs::write(root.join("outside.bdf"), "GRID,9,,0.,0.,0.\n").unwrap();
    root
}

fn deck(root: &Path, text: &str) -> PathBuf {
    let path = root.join("deck/main.bdf");
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn includes_stay_inside_the_deck_folder() {
    let root = folders("include");
    let targets = [
        "../outside.bdf",
        "sub/../../outside.bdf",
        r"\\nohost.invalid\share\a.bdf",
        "//nohost.invalid/share/a.bdf",
        r"\\?\UNC\nohost.invalid\share\a.bdf",
    ];
    let mut targets: Vec<String> = targets.iter().map(|s| s.to_string()).collect();
    targets.push(root.join("outside.bdf").display().to_string());
    if cfg!(windows) {
        targets.extend([
            r"Q:\a.bdf".to_string(),
            "NUL".into(),
            r"sub\com1.bdf".into(),
        ]);
    }
    for target in &targets {
        let path = deck(&root, &format!("$ x\nINCLUDE '{target}'\n"));
        let (line, message) = parse_line(read_bdf_file(&path));
        assert_eq!(line, 2, "{target}");
        assert!(message.contains("refused"), "{target}: {message}");
    }
    let path = deck(&root, "INCLUDE '../outside.bdf'\n");
    for includes in [
        IncludePolicy::Folders(vec![root.clone()]),
        IncludePolicy::Anywhere,
    ] {
        let r = read_bdf_file_with(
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
    assert!(parse_line(read_bdf_file_with(&path, &nothing))
        .1
        .contains("switched off"));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn includes_that_loop_or_nest_too_deep_are_refused() {
    let root = folders("cycle");
    std::fs::write(root.join("deck/sub/a.bdf"), "INCLUDE 'b.bdf'\n").unwrap();
    std::fs::write(root.join("deck/sub/b.bdf"), "$\nINCLUDE 'a.bdf'\n").unwrap();
    let path = deck(&root, "INCLUDE 'sub/a.bdf'\n");
    let (line, message) = parse_line(read_bdf_file(&path));
    assert_eq!(line, 2);
    assert!(message.contains("recursive"), "{message}");

    std::fs::write(root.join("deck/sub/b.bdf"), "GRID,1,,0.,0.,0.\n").unwrap();
    assert_eq!(read_bdf_file(&path).unwrap().model.nodes.len(), 1);
    let shallow = ReadOptions {
        max_include_depth: 1,
        ..Default::default()
    };
    assert!(parse_line(read_bdf_file_with(&path, &shallow))
        .1
        .contains("nested"));
    let small = ReadOptions {
        max_deck_bytes: 30,
        ..Default::default()
    };
    assert!(parse_line(read_bdf_file_with(&path, &small))
        .1
        .contains("size limit"));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn generated_entries_are_capped() {
    let huge = [
        "SPC1,1,123,1,THRU,4294967295\n",
        "PLOAD2,1,1.0,1,THRU,4294967295\n",
        "PLOAD4,1,1,1.0,,,,THRU,4294967295\n",
        "RBE2,1,1,123,2,THRU,4294967295\n",
        "SPC1,1,123,1,THRU,15000000\nSPC1,1,123,1,THRU,15000000\n",
        "SOL 101\nCEND\nSET 1 = 1 THRU 4000000000\nBEGIN BULK\n",
    ];
    for text in huge {
        let (line, message) = parse_line(read_bdf(text));
        assert!(
            line > 0 && message.contains("max_generated"),
            "{text}: {message}"
        );
    }
    // A group comment over the limit is skipped, not fatal.
    let r = read_bdf("$ Stressfield GroupNodes 1 : 1 THRU 4000000000\nGRID,1,,0.,0.,0.\n").unwrap();
    assert!(
        r.warnings.iter().any(|w| w.contains("max_generated")),
        "{:?}",
        r.warnings
    );
    // SPCADD copying SPCADD doubles each time.
    let mut text = String::from("SPC1,1,1,1,THRU,1000\n");
    for k in 2..60 {
        text += &format!("SPCADD,{k},{},{}\n", k - 1, k - 1);
    }
    assert!(parse_line(read_bdf(&text)).1.contains("max_generated"));
    let small = ReadOptions {
        max_generated: 10,
        ..Default::default()
    };
    assert!(read_bdf_with("SPC1,1,1,1,THRU,10\n", &small).is_ok());
    assert!(read_bdf_with("SPC1,1,1,1,THRU,11\n", &small).is_err());
}

#[test]
fn numbers_that_overflow_when_combined_are_refused() {
    for text in [
        "FORCE,1,1,0,1.+308,10.,0.,0.\n",
        "MOMENT,1,1,0,1.+308,10.,0.,0.\n",
        "GRAV,1,0,1.+308,10.,0.,0.\n",
    ] {
        let (line, message) = parse_line(read_bdf(text));
        assert!(
            line == 1 && message.contains("overflow"),
            "{text}: {message}"
        );
    }
}

#[test]
fn lone_carriage_returns_end_lines() {
    let r = read_bdf("GRID,1,,0.,0.,0.\rGRID,2,,1.,0.,0.\r").unwrap();
    assert_eq!(r.model.nodes.len(), 2);
}

#[test]
fn cbush_default_location_fields_import() {
    let grids = "GRID,1,,0.,0.,0.\nGRID,2,,1.,0.,0.\nPBUSH,1,K,1.,1.,1.\n";
    for card in [
        "CBUSH,7,1,1,2,0.,1.,0.\n",
        "CBUSH,7,1,1,2,0.,1.,0.\n,0.5,-1\n",
        "CBUSH,7,1,1,2,0.,1.,0.\n,,,1.,2.,3.\n",
    ] {
        let r = read_bdf(&format!("{grids}{card}")).unwrap();
        assert!(
            r.model.elements.contains_key(&7),
            "{card}: {:?}",
            r.warnings
        );
    }
    // CID, S, OCID and the offset go into the model and come back unchanged.
    for (card, cid, s, ocid, offset) in [
        ("CBUSH,7,1,1,2,,,,0\n", Some(0), None, None, [0.0; 3]),
        (
            "CBUSH,7,1,1,2,0.,1.,0.\n,0.25\n",
            None,
            Some(0.25),
            None,
            [0.0; 3],
        ),
        (
            "CBUSH,7,1,1,2,0.,1.,0.\n,,0,1.,2.,3.\n",
            None,
            None,
            Some(0),
            [1.0, 2.0, 3.0],
        ),
    ] {
        let r = read_bdf(&format!("{grids}{card}")).unwrap();
        let data = &r.model.bush_data[&7];
        assert_eq!(
            (data.cid, data.s, data.ocid, data.offset),
            (cid, s, ocid, offset),
            "{card}: {:?}",
            r.warnings
        );
        let written = write_bdf(&r.model, None, &Options::default()).unwrap();
        let back = read_bdf(&written).unwrap().model;
        assert_eq!(back.bush_data, r.model.bush_data, "{written}");
        assert_eq!(back.elements, r.model.elements, "{written}");
    }
    // Fields after S3 are not CBUSH fields: the card is kept as text.
    let card = "CBUSH,7,1,1,2,0.,1.,0.\n,,0,1.,2.,3.,9.\n";
    let r = read_bdf(&format!("{grids}{card}")).unwrap();
    assert!(!r.model.elements.contains_key(&7) && r.model.passthrough.len() == 1);
}

#[test]
fn psolid_integration_fields_are_read_and_written_back() {
    let text = "MAT1,1,200000.,,0.3\nPSOLID,1,1,,3,GRID,REDUCED\n";
    let model = read_bdf(text).unwrap().model;
    let options = &model.solid_options[&1];
    assert_eq!(options.integration, "3");
    assert_eq!(options.stress, "GRID");
    assert_eq!(options.isop, "REDUCED");
    let written = write_bdf(&model, None, &Options::default()).unwrap();
    let back = read_bdf(&written).unwrap().model;
    assert_eq!(back.solid_options, model.solid_options, "{written}");
}

#[test]
fn solid_pressure_faces_follow_the_convention() {
    // Tetrahedron: a face corner and the corner off the face. Wedge triangle:
    // a face corner and 0.
    let text = "GRID,1,,0.,0.,0.\nGRID,2,,1.,0.,0.\nGRID,3,,0.,1.,0.\nGRID,4,,0.,0.,1.\n\
                GRID,5,,1.,0.,1.\nGRID,6,,0.,1.,1.\n\
                CTETRA,1,1,1,2,3,4\nCPENTA,2,1,1,2,3,4,5,6\n\
                PLOAD4,1,1,5.,,,,1,4\nPLOAD4,1,2,5.,,,,4\n";
    let model = read_bdf(text).unwrap().model;
    let faces: Vec<_> = model.load_sets[&1]
        .loads
        .iter()
        .map(|l| match l {
            Load::Pressure { element, face, .. } => (*element, *face),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(faces, [(1, Some((1, 4))), (2, Some((4, 0)))]);
    let written = write_bdf(&model, None, &Options::default()).unwrap();
    assert_eq!(read_bdf(&written).unwrap().model.load_sets, model.load_sets);
}

fn fixtures(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            fixtures(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("bdf"))
        {
            out.push(path);
        }
    }
}

/// Equality is structural: same entities, ids and text, numbers within 1e-6
/// relative. Each dialect is compared with its own first reading.
#[test]
fn every_fixture_round_trips_in_every_dialect() {
    let mut found = Vec::new();
    fixtures(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures"),
        &mut found,
    );
    assert!(!found.is_empty());
    for path in found {
        let first = read_bdf_file(&path).unwrap().model;
        for flavor in [Flavor::Mystran, Flavor::Nastran95, Flavor::Msc] {
            for field in [FieldFormat::Small, FieldFormat::Large, FieldFormat::Free] {
                println!("{} {flavor:?} {field:?}", path.display());
                let opts = Options {
                    field,
                    flavor,
                    ..Default::default()
                };
                let write = |m: &Model| write_bdf(m, m.analyses.get(&1), &opts).unwrap();
                let once = read_bdf(&write(&first)).unwrap().model;
                if flavor == Flavor::Mystran {
                    common::assert_close(&once, &first, 1e-6);
                } else {
                    // The dialect may add its own executive lines and fields
                    // once; the mesh and the loads must be untouched.
                    assert_eq!(once.nodes, first.nodes);
                    assert_eq!(once.elements, first.elements);
                    assert_eq!(once.load_sets, first.load_sets);
                    assert_eq!(once.constraint_sets, first.constraint_sets);
                    common::assert_close(&read_bdf(&write(&once)).unwrap().model, &once, 1e-6);
                }
            }
        }
    }
}

#[test]
fn replicator_lines_are_written_out() {
    let text = "GRID,1,,0.0,0.,0.\n=,2,,1.0,0.,0.\n=,*1,=,*1.0,==\n=(2)\nCROD,1,9,1,2\n\
                =,*1,=,*1,*1\nPROD,9,1,1.\nMAT1    1       10.4  +6        .3\n";
    let model = read_bdf(text).unwrap().model;
    let x: Vec<(Id, f64)> = model.nodes.values().map(|n| (n.id, n.xyz[0])).collect();
    assert_eq!(x, [(1, 0.0), (2, 1.0), (3, 2.0), (4, 3.0), (5, 4.0)]);
    assert_eq!(model.elements[&2].nodes, [2, 3]);
    assert!(matches!(
        model.materials[&1].data,
        MaterialData::Isotropic { e, .. } if e == Some(10.4e6)
    ));
    // A runaway count is stopped by the generation limit.
    let runaway = read_bdf("GRID,1,,0.,0.,0.\n=,*1,=,==\n=(999999999),\n");
    assert!(runaway.is_err());
}

#[test]
fn nastran95_plates_are_read_as_shells() {
    let text = "GRID,1,,0.,0.,0.\nGRID,2,,1.,0.,0.\nGRID,3,,1.,1.,0.\nMAT1,4,10.,,0.3\n\
                CTRIA1  1       200     1       2       3       .0\n\
                PTRIA1  200     4       2.0     4       1.0                             +PTRIA1*\n\
                +PTRIA1*1.5     -1.5\n";
    let model = read_bdf(text).unwrap().model;
    assert_eq!(model.elements[&1].kind, ElementKind::Tria3);
    match &model.properties[&200].data {
        PropertyData::Shell {
            thickness,
            bend_ratio,
            z1,
            z2,
            ..
        } => assert_eq!(
            (*thickness, *bend_ratio, *z1, *z2),
            (2.0, 1.5, Some(1.5), Some(-1.5))
        ),
        other => panic!("{other:?}"),
    }
}
