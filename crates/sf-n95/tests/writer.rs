//! The deck writer, compared field by field with decks written out by hand from
//! the card pages of the NASTRAN-95 user's manual (um/BULK.TXT §2.4.2).

use std::path::PathBuf;

use sf_model::{ElementKind, Model};
use sf_n95::{refusals, write_deck, Options, Written};

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    std::fs::read_to_string(&path).unwrap()
}

fn import(deck: &str) -> (Model, sf_model::Analysis) {
    let model = sf_nastran::read_bdf(deck).unwrap().model;
    let analysis = model.analyses.values().next().unwrap().clone();
    (model, analysis)
}

fn written(deck: &str) -> Written {
    let (model, analysis) = import(deck);
    write_deck(&model, &analysis, &Options::default()).unwrap()
}

/// Bulk lines as comma separated 8-column fields, continuations joined and the
/// markers dropped; control lines unchanged.
fn fields(deck: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut bulk = false;
    for line in deck.lines() {
        if !bulk {
            out.push(line.trim().to_string());
            bulk = line == "BEGIN BULK";
            continue;
        }
        if line == "ENDDATA" {
            out.push(line.into());
            continue;
        }
        assert!(line.len() <= 80, "{line}");
        let chunks: Vec<String> = line
            .as_bytes()
            .chunks(8)
            .map(|c| String::from_utf8_lossy(c).trim().to_string())
            .collect();
        let data = &chunks[..chunks.len().min(9)];
        if line.starts_with('+') {
            let previous = out.last_mut().unwrap();
            previous.push(',');
            previous.push_str(&data[1..].join(","));
        } else {
            out.push(data.join(","));
        }
    }
    out
}

fn assert_deck(actual: &str, expected: &str) {
    let actual = fields(actual);
    let expected: Vec<&str> = expected.lines().map(str::trim).collect();
    for (k, (a, e)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(a, e, "line {}", k + 1);
    }
    assert_eq!(actual.len(), expected.len(), "{actual:#?}");
}

#[test]
fn beam_cantilever() {
    let w = written(&fixture("beam_cantilever/beam_cantilever.bdf"));
    let grids: String = (1..=11)
        .map(|n| {
            let x = match n {
                1 => "0.0".to_string(),
                _ => format!("{}00.", n - 1),
            };
            format!("GRID,{n},,{x},0.0,0.0\n")
        })
        .collect();
    let bars: String = (1..=10)
        .map(|n| format!("CBAR,{n},1,{n},{},0.0,0.0,1.,1\n", n + 1))
        .collect();
    let expected = format!(
        "ID STRESSFI,SOLVE
APP DISPLACEMENT
SOL 1
TIME 60
CEND
TITLE = BEAM CANTILEVER static
ECHO = UNSORT
MAXLINES = 99999999
DISPLACEMENT = ALL
SPCFORCES = ALL
OLOAD = ALL
STRESS = ALL
FORCE = ALL
SUBCASE 1
LOAD = 2
SPC = 1
BEGIN BULK
PARAM,AUTOSPC,1
PARAM,GRDPNT,0
{grids}{bars}PBAR,1,1,800.,106666.7,26666.67,73241.6
MAT1,1,210000.,,.3,7.85-9
SPC1,1,123456,1
FORCE,2,11,0,1.,0.0,0.0,-100.
ENDDATA"
    );
    assert_deck(&w.text, &expected);
    assert_eq!(
        w.warnings,
        ["grid point force balance is not read from NASTRAN-95 and is not requested"]
    );
}

#[test]
fn mixed_frame() {
    let w = written(&fixture("mixed/mixed_static.bdf"));
    let all = fields(&w.text);
    let bulk: Vec<&str> = all
        .iter()
        .map(String::as_str)
        .skip_while(|l| !l.starts_with("CBAR"))
        .collect();
    let expected = "CBAR,1,1,1,5,1.,0.0,0.0,1
CBAR,2,1,5,11,1.,0.0,0.0,1
CBAR,3,1,2,6,1.,0.0,0.0,1
CBAR,4,1,6,12,1.,0.0,0.0,1
CBAR,5,1,3,7,1.,0.0,0.0,1
CBAR,6,1,7,13,1.,0.0,0.0,1
CBAR,7,1,4,8,1.,0.0,0.0,1
CBAR,8,1,8,14,1.,0.0,0.0,1
CQUAD4,11,2,11,15,16,14
CQUAD4,12,2,15,12,13,16
CROD,21,3,1,12
CROD,22,3,3,14
CRBE2,31,20,123456,11,12,13,14
CRBE3,32,,30,123,1.,123,5,6,7,8
CONM2,41,20,0,.005
CELAS2,51,1000.,15,3,40,3
PBAR,1,1,400.,13333.33,13333.33,22496.
PSHELL,2,1,4.,1,,1
PROD,3,1,100.,1406.
MAT1,1,210000.,,.3,7.85-9
SPC1,1,123456,40,1,2,3,4
GRAV,2,0,1.,0.0,0.0,-9810.
ENDDATA";
    assert_eq!(bulk, expected.lines().collect::<Vec<_>>());
}

#[test]
fn modes_and_buckling_control() {
    let w = written(&fixture("mixed/mixed_modes.bdf"));
    assert!(w.text.contains("\nSOL 3\n"));
    assert!(w.text.contains("\n  METHOD = 1\n"));
    assert!(fields(&w.text).contains(&"EIGR,1,FEER,,,,6,,,MASS".to_string()));
    assert_eq!(
        w.warnings,
        ["NASTRAN-95 has no Lanczos method: FEER is used"]
    );

    let w = written(&fixture("plate_cantilever/plate_cantilever_buckling.bdf"));
    assert!(w.text.contains("\nSOL 5\n"));
    assert!(w
        .text
        .contains("SUBCASE 1\n  LOAD = 2\n  SPC = 1\nSUBCASE 2\n  SPC = 1\n  METHOD = 1\n"));
    assert!(fields(&w.text).contains(&"EIGB,1,FEER,,,3,,,,MAX".to_string()));
}

#[test]
fn shells_pressures_and_hexahedra() {
    let plate = fields(&written(&fixture("plate_pressure/plate_pressure.bdf")).text);
    for line in [
        "CTRIA3,9,1,10,11,20",
        "PSHELL,1,1,2.,1,,1",
        "PLOAD4,2,44,-.01",
    ] {
        assert!(plate.contains(&line.to_string()), "{line}");
    }
    let block = fields(&written(&fixture("solid_block/solid_block.bdf")).text);
    for line in ["PIHEX,1,1", "CIHEX1,1,1,1,2,13,12,34,35,46,45"] {
        assert!(block.contains(&line.to_string()), "{line}: {block:#?}");
    }
}

#[test]
fn kinds_without_a_counterpart_are_refused_by_name() {
    let (model, analysis) = import(&fixture("solid_block_tet/solid_block_tet.bdf"));
    let why = refusals(&model, &analysis);
    assert_eq!(why.len(), model.elements.len());
    assert!(why[0].message.contains("Tetra10"), "{}", why[0].message);
    assert!(write_deck(&model, &analysis, &Options::default()).is_err());
    let listed: Vec<ElementKind> = sf_n95::UNSUPPORTED_ELEMENTS.iter().map(|u| u.0).collect();
    assert_eq!(
        listed,
        [
            ElementKind::Beam,
            ElementKind::Bush,
            ElementKind::Tria6,
            ElementKind::Quad8,
            ElementKind::Tetra10,
            ElementKind::Penta15
        ]
    );
}

const SMALL: &str = "SOL 101
CEND
SUBCASE 1
  LOAD = 10
  SPC = 1
  MPC = 1
BEGIN BULK
GRID,1,,0.,0.,0.
GRID,2,,1.,0.,0.
GRID,3,,1.,1.,0.
GRID,4,,0.,1.,0.
GRID,5,,0.,0.,1.
GRID,6,,1.,0.,1.
GRID,7,,1.,1.,1.
GRID,8,,0.,1.,1.
CTETRA,1,5,1,2,4,5
CPENTA,2,5,1,2,4,5,6,8
CSHEAR,3,7,1,2,3,4
CELAS1,4,8,7,1
PSOLID,5,1
PSHEAR,7,1,.1
PELAS,8,500.
MAT1,1,1.+7,,.3,.1
FORCE,11,7,0,2.,1.,0.,0.
GRAV,12,0,386.,0.,0.,-1.
LOAD,10,1.,1.,11,1.,12
SPC1,1,123456,1,2,3
SPC,1,4,3,.25
MPC,1,7,1,1.,8,1,-1.,,+M
+M,,6,1,.5
ENDDATA
";

#[test]
fn solids_springs_constraints_and_combined_loads() {
    let w = written(SMALL);
    let all = fields(&w.text);
    for line in [
        "CTETRA,1,1,1,2,4,5",
        "CWEDGE,2,1,1,2,4,5,6,8",
        "CSHEAR,3,7,1,2,3,4",
        "CELAS1,4,8,7,1",
        "PELAS,8,500.",
        "PSHEAR,7,1,.1",
        "MAT1,1,1.+7,,.3,.1",
        "SPC,1,4,3,.25",
        "SPC1,1,123456,1,2,3",
        "MPC,1,7,1,1.,8,1,-1.,,,6,1,.5",
    ] {
        assert!(all.contains(&line.to_string()), "{line}: {all:#?}");
    }
    // LOAD refers to the two sets; GRAV stands alone under its id.
    assert!(all.iter().any(|l| l.starts_with("GRAV,12,0,")));
    assert!(
        all.iter().any(|l| l == "LOAD,10,1.,1.,11,1.,12"),
        "{all:#?}"
    );
}

const HEX20: &str = "SOL 101
CEND
SUBCASE 1
  LOAD = 2
  SPC = 1
BEGIN BULK
GRID,1,,0.,0.,0.
GRID,2,,2.,0.,0.
GRID,3,,2.,2.,0.
GRID,4,,0.,2.,0.
GRID,5,,0.,0.,2.
GRID,6,,2.,0.,2.
GRID,7,,2.,2.,2.
GRID,8,,0.,2.,2.
GRID,9,,1.,0.,0.
GRID,10,,2.,1.,0.
GRID,11,,1.,2.,0.
GRID,12,,0.,1.,0.
GRID,13,,0.,0.,1.
GRID,14,,2.,0.,1.
GRID,15,,2.,2.,1.
GRID,16,,0.,2.,1.
GRID,17,,1.,0.,2.
GRID,18,,2.,1.,2.
GRID,19,,1.,2.,2.
GRID,20,,0.,1.,2.
CHEXA,1,5,1,2,3,4,5,6,+A
+A,7,8,9,10,11,12,13,14,+B
+B,15,16,17,18,19,20
PSOLID,5,1
MAT1,1,1.+7,,.3
SPC1,1,123,1,2,3,4
SPCD,2,4,3,.5
PLOAD4,2,1,100.,,,,5,7
ENDDATA
";

#[test]
fn quadratic_hexahedron_face_pressure_and_enforced_motion() {
    let w = written(HEX20);
    let all = fields(&w.text);
    for line in [
        // Lower ring 1-8, middles 9-12, upper ring 13-20 (CIHEX2).
        "CIHEX2,1,5,1,9,2,10,3,11,4,12,13,14,15,16,5,17,6,18,7,19,8,20",
        "PIHEX,5,1",
        // Positive pressure in the model is inward, PLOAD3 is positive outward.
        "PLOAD3,2,-100.,1,5,7",
        "SPCD,2,4,3,.5",
        // SPCD needs a load entry in its set.
        "FORCE,2,4,0,0.0,1.,0.0,0.0",
    ] {
        assert!(all.contains(&line.to_string()), "{line}: {all:#?}");
    }
    // Without the constraint the enforced motion is refused.
    let (model, analysis) = import(&HEX20.replace("SPC1,1,123,1,2,3,4", "SPC1,1,12,1,2,3,4"));
    let why = refusals(&model, &analysis);
    assert_eq!(why.len(), 1, "{why:?}");
    assert!(why[0].message.contains("enforced displacement"));
}

/// Cards of NASTRAN-95 that the modern reader shares, read back.
#[test]
fn round_trip_through_the_nastran_reader() {
    for name in [
        "beam_cantilever/beam_cantilever.bdf",
        "mixed/mixed_static.bdf",
        "plate_cantilever/plate_cantilever_static.bdf",
        "plate_pressure/plate_pressure.bdf",
    ] {
        let (model, analysis) = import(&fixture(name));
        let deck = write_deck(&model, &analysis, &Options::default()).unwrap();
        let back = sf_nastran::read_bdf(&deck.text).unwrap().model;
        assert_eq!(back.nodes, model.nodes, "{name}");
        assert_eq!(back.materials, model.materials, "{name}");
        assert_eq!(back.load_sets, model.load_sets, "{name}");
        assert_eq!(back.constraint_sets, model.constraint_sets, "{name}");
        let shared = |m: &Model| {
            m.elements
                .values()
                .filter(|e| !matches!(e.kind, ElementKind::Rigid | ElementKind::Interp))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(shared(&back), shared(&model), "{name}");
    }
}
