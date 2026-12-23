use std::path::PathBuf;

use sf_model::*;
use sf_nastran::{read_bdf, read_bdf_file, write_bdf, Error, Options};

fn model(bulk: &str) -> Model {
    read_bdf(bulk).unwrap_or_else(|e| panic!("{e}")).model
}

fn error(bulk: &str) -> (usize, String, String) {
    match read_bdf(bulk) {
        Err(Error::Parse {
            line,
            card,
            message,
            ..
        }) => (line, card, message),
        other => panic!("expected a parse error, got {other:?}"),
    }
}

#[test]
fn number_forms_in_cards() {
    let table = [
        ("1.0", 1.0),
        (".5", 0.5),
        ("1.", 1.0),
        ("1.0E3", 1e3),
        ("1.0+3", 1e3),
        ("1.-3", 1e-3),
        ("1.0D3", 1e3),
        ("-1.5-2", -0.015),
        ("7", 7.0),
    ];
    for (text, want) in table {
        let m = model(&format!("GRID,1,,{text},0.,0.\n"));
        assert_eq!(m.nodes[&1].xyz[0], want, "{text}");
    }
}

#[test]
fn errors_carry_line_and_card() {
    let (line, card, message) = error("$ c\nBEGIN BULK\nGRID,1,,1.0,x,0.\n");
    assert_eq!((line, card.as_str()), (3, "GRID"));
    assert!(
        message.contains("field 5") && message.contains('X'),
        "{message}"
    );
    assert_eq!(error("GRID,1.5\n").0, 1);
    assert_eq!(error("GRID,0\n").1, "GRID");
    assert_eq!(error("\nCQUAD4,1,1,1,2,3\n").0, 2);
    assert_eq!(error("GRID,1\nGRID,1,,2.0\n").0, 2);
    assert_eq!(error("SOL 101\nCEND\nLOAD = two\nBEGIN BULK\n").0, 3);
    assert_eq!(error("SOL 101\nCEND\nGRID,1\n").1, "BEGIN BULK");
    assert_eq!(error("CORD1R,5,1,2,3\n").1, "CORD1R");
    let shown = read_bdf("\n\nFORCE,1,x\n").unwrap_err().to_string();
    assert!(shown.starts_with("line 3: FORCE: "), "{shown}");
}

#[test]
fn hostile_input_does_not_panic() {
    for text in [
        "",
        ",",
        "+",
        "*",
        "GRID",
        "GRID*",
        "CBAR",
        "RBE2",
        "RBE3,1,,2,3,1.0",
        "SPC1,1,1,1,THRU",
        "PCOMP,1",
        "PBARL,1,1,,BAR",
        "PBEAM,1,1",
        "CHEXA,1,1",
        "MPC,1",
        "LOAD,1",
        "INCLUDE '",
        "GRID    é€漢\n",
        "SPC1,1,1,1,THRU,4000000000",
        "PLOAD4,1,1,1.,,,,THRU,4000000000",
        "SPC1,1,1,-9223372036854775808,THRU,9223372036854775807",
        "SOL\nCEND\nSET 1 =\nSUBCASE\nBEGIN BULK\n",
        "PARAM",
        "CONM2,1,1,-1",
        "MAT9,1",
    ] {
        let _ = read_bdf(text);
    }
}

#[test]
fn thru_and_by_lists() {
    let grids: String = (1..=20).map(|i| format!("GRID,{i}\n")).collect();
    let m = model(&format!(
        "{grids}SPC1,1,1,1,THRU,5\nSPC1,2,1,2,THRU,10,BY,4,15\nSPC1,3,1,18,THRU,30\n"
    ));
    let ids = |set: Id| {
        m.constraint_sets[&set]
            .spcs
            .iter()
            .map(|s| s.node)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(1), [1, 2, 3, 4, 5]);
    assert_eq!(ids(2), [2, 6, 10, 15]);
    // Grids that do not exist are skipped inside a range.
    assert_eq!(ids(3), [18, 19, 20]);

    let tria: String = (1..=4).map(|i| format!("CTRIA3,{i},1,1,2,3\n")).collect();
    let m = model(&format!("{grids}{tria}PLOAD4  7       2       3.0                             THRU    9\nPLOAD2,8,1.0,1,THRU,3\n"));
    assert_eq!(m.load_sets[&7].loads.len(), 3);
    assert_eq!(m.load_sets[&8].loads.len(), 3);
}

#[test]
fn defaults_and_conversions() {
    // CORD1R from grids given in a cylindrical CORD2C; SPCADD; CONM2 CID -1.
    let out = read_bdf(
        "CORD2C,1,0,0.,0.,0.,0.,0.,1.,+\n+,1.,0.,0.\n\
         GRID,1\nGRID,2,1,10.,90.,0.\nGRID,3,,0.,0.,5.\nGRID,4,,1.,0.,0.\n\
         CORD1R,2,1,3,4\nCONM2,5,3,-1,2.0,1.,1.,5.\n\
         SPC1,11,1,1\nSPC,12,2,3,0.5\nSPCADD,13,11,12\nMPC,20,1,1,1.0,2,1,-1.0\nMPCADD,21,20\n\
         BEAMOR,,8,,,0.,1.,0.\nCBEAM,9,,1,3\nPELAS,30,5.,,,31,6.\n",
    )
    .unwrap();
    let m = out.model;
    let y = m.node_positions()[&2];
    assert!(y[0].abs() < 1e-12 && (y[1] - 10.0).abs() < 1e-12);
    let cs = &m.coord_systems[&2];
    assert_eq!(
        (cs.ref_cs, cs.origin, cs.z_point, cs.xz_point),
        (0, [0.0; 3], [0.0, 0.0, 5.0], [1.0, 0.0, 0.0])
    );
    assert!(
        matches!(m.elements[&5].extra, ElementExtra::Mass { cs: 0, offset, .. } if offset == [1.0, 1.0, 0.0])
    );
    assert_eq!(m.constraint_sets[&13].spcs.len(), 2);
    assert_eq!(m.constraint_sets[&21].equations.len(), 1);
    assert_eq!(m.elements[&9].pid, 8);
    assert!(matches!(m.properties[&31].data, PropertyData::Spring { k, .. } if k == 6.0));
    for word in ["CORD1x", "SPCADD", "MPCADD", "CID -1"] {
        assert!(
            out.warnings.iter().any(|w| w.contains(word)),
            "{word}: {:?}",
            out.warnings
        );
    }
}

#[test]
fn unrepresentable_cards_are_kept_and_written_back() {
    let cards = [
        "CBUSH,1,1,1,2,0.,1.,0.,,+b\n+b,,,,,,9.",
        "RBE3,2,,1,123,1.0,123,2,,+a\n+a,UM,3,123",
        "MAT9,4,10.,1.,1.,2.,,,10.,+\n+,1.,,,,10.",
        "AELIST,7,1001,THRU,1010",
    ];
    let out = read_bdf(&format!("GRID,1\nGRID,2\n{}\n", cards.join("\n"))).unwrap();
    assert_eq!(
        out.model.passthrough.len(),
        cards.len(),
        "{:?}",
        out.warnings
    );
    assert!(out.model.elements.is_empty() && out.model.materials.is_empty());
    let text = write_bdf(&out.model, None, &Options::default()).unwrap();
    for c in cards {
        assert!(text.contains(c), "{c}\n{text}");
    }
    assert_eq!(read_bdf(&text).unwrap().model, out.model);
}

#[test]
fn case_control_sets_become_groups() {
    let m = model(
        "SOL 101\nCEND\nSET 5 = 1,\n 2\nDISPLACEMENT = 5\nSPC = 1\nBEGIN BULK\nGRID,1\nGRID,2\nGRID,3\n",
    );
    assert_eq!(
        m.groups[&5].nodes.iter().copied().collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(m.analyses[&1].outputs.displacement);
}

#[test]
fn bulk_only_deck() {
    let out = read_bdf("GRID,1\nPARAM,POST,-1\nEIGRL,1,,,5\n").unwrap();
    assert!(out.model.analyses.is_empty());
    assert_eq!(out.model.nodes.len(), 1);
    assert_eq!(out.model.passthrough.len(), 2);
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-nastran-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub dir")).unwrap();
    dir
}

#[test]
fn includes_resolve_relative_to_the_including_file() {
    let dir = scratch("include");
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write(
        "main.bdf",
        "SOL 101\nCEND\ninclude 'case.inc'\nBEGIN BULK\nINCLUDE 'sub dir/\n  grids.blk'\nENDDATA\n",
    );
    write("case.inc", "SPC = 1\n");
    write(
        "sub dir/grids.blk",
        "GRID,1\nINCLUDE more.blk\nGRID,3\nENDDATA\n",
    );
    write("sub dir/more.blk", "GRID,2\n");
    let out = read_bdf_file(dir.join("main.bdf")).unwrap();
    assert_eq!(
        out.model.nodes.keys().copied().collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(out.model.analyses[&1].subcases[0].constraint_set, Some(1));

    // Errors name the included file and its own line number.
    write("sub dir/more.blk", "GRID,2\nGRID,bad\n");
    match read_bdf_file(dir.join("main.bdf")) {
        Err(Error::Parse {
            file: Some(f),
            line: 2,
            ..
        }) => assert!(f.ends_with("more.blk")),
        other => panic!("{other:?}"),
    }
    write("loop.bdf", "INCLUDE 'loop.bdf'\n");
    assert!(matches!(
        read_bdf_file(dir.join("loop.bdf")),
        Err(Error::Parse { .. })
    ));
    write("gone.bdf", "INCLUDE 'nowhere.blk'\n");
    assert!(matches!(
        read_bdf_file(dir.join("gone.bdf")),
        Err(Error::Parse { .. })
    ));
    assert!(matches!(
        read_bdf_file(dir.join("absent.bdf")),
        Err(Error::Io { .. })
    ));
    std::fs::remove_dir_all(&dir).unwrap();

    // Without a file the statement is kept.
    let out = read_bdf("BEGIN BULK\nINCLUDE 'a.blk'\nGRID,1\n").unwrap();
    assert_eq!(out.model.passthrough[0].text, "INCLUDE 'a.blk'");
}
