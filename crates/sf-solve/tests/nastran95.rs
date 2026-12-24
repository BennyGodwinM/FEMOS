//! NASTRAN-95 through the whole chain, each element family and load type that
//! the writer offers, against closed forms. Skipped, visibly, when no built
//! `nastran95.exe` is found (`docs/NASTRAN95-BUILD.md`).

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use sf_model::results::names;
use sf_model::*;
use sf_solve::{find_executable, JobSettings, Registry};

/// Runs a small deck (bulk data in free field) on NASTRAN-95.
fn run(case: &str, bulk: &str) -> Option<Results> {
    let config = config("nastran95")?;
    let text = format!("SOL {case}\nBEGIN BULK\n{bulk}ENDDATA\n");
    let imported = sf_nastran::read_bdf(&text).unwrap();
    let analysis = imported.model.analyses.values().next().unwrap().clone();
    Some(solve(&config, &imported.model, &analysis, JobSettings::default()).results)
}

fn statics(bulk: &str) -> Option<Results> {
    run(
        "101\nCEND\nSPC = 1\nLOAD = 1\nDISP = ALL\nSTRESS = ALL\nFORCE = ALL",
        bulk,
    )
}

fn near(results: &Results, name: &str, id: Id, expected: f64) {
    let got = results.sets[0]
        .vector(name)
        .and_then(|v| v.get(id))
        .unwrap_or_else(|| panic!("no {name} of {id}"));
    assert!(
        (got - expected).abs() <= 1e-4 * expected.abs().max(1e-12),
        "{name} of {id}: {got}, closed form {expected}"
    );
}

/// Four hexahedra in a row, uniaxial compression by a pressure on the end face
/// (checks the sign of PLOAD3).
#[test]
fn hexa8_under_end_pressure() {
    let mut bulk = String::from("MAT1,1,200000.,,0.\nPSOLID,1,1\n");
    for i in 0..5u32 {
        let x = f64::from(i) * 25.0;
        for (k, (y, z)) in [(0, 0), (10, 0), (10, 10), (0, 10)].iter().enumerate() {
            let id = i * 4 + u32::try_from(k).unwrap() + 1;
            bulk.push_str(&format!("GRID,{id},,{x:.1},{y}.,{z}.\n"));
        }
    }
    for e in 0..4u32 {
        let a = e * 4;
        bulk.push_str(&format!(
            "CHEXA,{},1,{},{},{},{},{},{},+\n+,{},{}\n",
            e + 1,
            a + 1,
            a + 5,
            a + 6,
            a + 2,
            a + 4,
            a + 8,
            a + 7,
            a + 3,
        ));
    }
    bulk.push_str("SPC1,1,123,1,2,3,4\nPLOAD4,1,4,100.,,,,17,19\n");
    let Some(r) = statics(&bulk) else { return };
    for node in [17, 18, 19, 20] {
        near(&r, names::T1, node, -0.05);
    }
    near(&r, &names::solid(names::X_NORMAL_STRESS), 2, -100.0);
}

/// One 20-node hexahedron: the node order of CIHEX2 is checked by the
/// displacements of the mid-height nodes.
#[test]
fn hexa20_under_end_pressure() {
    let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    let mut bulk = String::from("MAT1,1,200000.,,0.\nPSOLID,1,1\n");
    let mut id = 0;
    let mut grid = |x: f64, y: f64, z: f64, bulk: &mut String| {
        id += 1;
        bulk.push_str(&format!("GRID,{id},,{x:.1},{y:.1},{z:.1}\n"));
    };
    for z in [0.0, 100.0] {
        for (x, y) in corners {
            grid(x, y, z, &mut bulk);
        }
    }
    let middle = |k: usize| {
        let (a, b) = (corners[k], corners[(k + 1) % 4]);
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    };
    for k in 0..4 {
        grid(middle(k).0, middle(k).1, 0.0, &mut bulk); // 9..12
    }
    for (x, y) in corners {
        grid(x, y, 50.0, &mut bulk); // 13..16
    }
    for k in 0..4 {
        grid(middle(k).0, middle(k).1, 100.0, &mut bulk); // 17..20
    }
    bulk.push_str("CHEXA,1,1,1,2,3,4,5,6,+\n+,7,8,9,10,11,12,13,14,+\n+,15,16,17,18,19,20\n");
    bulk.push_str("SPC1,1,123,1,2,3,4,9,10,+\n+,11,12\nPLOAD4,1,1,100.,,,,5,7\n");
    let Some(r) = statics(&bulk) else { return };
    for node in [5, 7, 17, 20] {
        near(&r, names::T3, node, -0.05);
    }
    for node in [13, 15] {
        near(&r, names::T3, node, -0.025);
    }
}

#[test]
fn tetra4_and_penta6() {
    // One tetrahedron pulled along z: uz = 6 F / E.
    let bulk = "MAT1,1,200000.,,0.\nPSOLID,1,1\n\
                GRID,1,,0.,0.,0.\nGRID,2,,1.,0.,0.\nGRID,3,,0.,1.,0.\nGRID,4,,0.,0.,1.\n\
                CTETRA,1,1,1,2,3,4\nSPC1,1,123,1,2,3\nFORCE,1,4,,1000.,0.,0.,1.\n";
    let Some(r) = statics(bulk) else { return };
    near(&r, names::T3, 4, 6.0 * 1000.0 / 200000.0);
    // One wedge, 100 long: uz = F L / (E A), A = 50.
    let bulk = "MAT1,1,200000.,,0.\nPSOLID,1,1\n\
                GRID,1,,0.,0.,0.\nGRID,2,,10.,0.,0.\nGRID,3,,0.,10.,0.\n\
                GRID,4,,0.,0.,100.\nGRID,5,,10.,0.,100.\nGRID,6,,0.,10.,100.\n\
                CPENTA,1,1,1,2,3,4,5,6\nSPC1,1,123,1,2,3\n\
                FORCE,1,4,,100.,0.,0.,1.\nFORCE,1,5,,100.,0.,0.,1.\nFORCE,1,6,,100.,0.,0.,1.\n";
    let r = statics(bulk).unwrap();
    for node in [4, 5, 6] {
        near(&r, names::T3, node, 300.0 * 100.0 / (200000.0 * 50.0));
    }
}

const ROD: &str = "MAT1,1,200000.,,0.3,7.85-9,1.2-5\nPROD,1,1,100.\n\
                   GRID,1,,0.,0.,0.\nGRID,2,,1000.,0.,0.,,23456\nCROD,1,1,1,2\nSPC1,1,123456,1\n";

#[test]
fn rod_force_enforced_temperature_and_spin() {
    let Some(r) = statics(&format!("{ROD}FORCE,1,2,,1000.,1.,0.,0.\n")) else {
        return;
    };
    near(&r, names::T1, 2, 0.05);
    near(&r, names::ROD_AXIAL_STRESS, 1, 10.0);
    near(&r, names::ROD_AXIAL_FORCE, 1, 1000.0);
    // A free end under a temperature rise of 100: alpha dT L.
    let r = run(
        "101\nCEND\nDISP = ALL\nSPC = 1\nTEMPERATURE(LOAD) = 2",
        &format!("{ROD}TEMPD,2,100.\n"),
    )
    .unwrap();
    near(&r, names::T1, 2, 1.2);
    // Enforced end displacement: the middle node moves half of it.
    let r = run(
        "101\nCEND\nDISP = ALL\nSPC = 1",
        "MAT1,1,200000.,,0.3\nPROD,1,1,100.\nGRID,1,,0.,0.,0.\n\
         GRID,2,,500.,0.,0.,,23456\nGRID,3,,1000.,0.,0.,,23456\n\
         CROD,1,1,1,2\nCROD,2,1,2,3\nSPC1,1,123456,1\nSPC,1,3,1,0.1\n",
    )
    .unwrap();
    near(&r, names::T1, 2, 0.05);
    // 10 rev per unit time about z, point mass 0.001 at the end: m w^2 r.
    let r = statics(&format!(
        "{ROD}CONM2,2,2,,0.001\nRFORCE,1,1,,10.,0.,0.,1.\n"
    ))
    .unwrap();
    let w = 2.0 * std::f64::consts::PI * 10.0;
    near(
        &r,
        names::T1,
        2,
        (0.001 + 7.85e-9 * 100.0 * 1000.0 / 2.0) * w * w * 1000.0 * 1000.0 / 2.0e7,
    );
}

#[test]
fn gravity_on_a_hanging_rod() {
    let bulk = "MAT1,1,200000.,,0.3,7.85-9\nPROD,1,1,100.\n\
                GRID,1,,0.,0.,0.\nGRID,2,,0.,0.,-1000.,,12456\nCROD,1,1,1,2\n\
                SPC1,1,123456,1\nGRAV,1,,9810.,0.,0.,-1.\n";
    let Some(r) = statics(bulk) else { return };
    near(
        &r,
        names::T3,
        2,
        -7.85e-9 * 9810.0 * 1.0e6 / (2.0 * 200000.0),
    );
}

#[test]
fn springs_and_a_point_mass() {
    // A spring carrying its own stiffness (CELAS2) and one with a property.
    let bulk = "GRID,1,,0.,0.,0.,,23456\nGRID,2,,0.,0.,0.,,23456\n\
                CELAS2,1,500.,1,1\nPELAS,7,250.\nCELAS1,2,7,2,1\n\
                SPC1,1,23456,1\nFORCE,1,1,,10.,1.,0.,0.\nFORCE,1,2,,10.,1.,0.,0.\n";
    let Some(r) = statics(bulk) else { return };
    near(&r, names::T1, 1, 0.02);
    near(&r, names::T1, 2, 0.04);
    let r = run(
        "103\nCEND\nDISP = ALL\nSPC = 1\nMETHOD = 1",
        "EIGRL,1,,,2\nGRID,1,,0.,0.,0.,,23456\nCELAS2,1,500.,1,1\nCONM2,2,1,,0.001\n\
         GRID,2,,0.,0.,0.,,23456\nCELAS2,3,2000.,2,1\nCONM2,4,2,,0.001\n\
         SPC1,1,23456,1,2\n",
    )
    .unwrap();
    assert!((frequency(&r, 1) - (500.0f64 / 0.001).sqrt() / std::f64::consts::TAU).abs() < 1e-3);
}

#[test]
fn rigid_interpolation_and_constraint_equations() {
    let two = "MAT1,1,200000.,,0.3\nPROD,1,1,100.\n\
               GRID,1,,0.,0.,0.\nGRID,2,,1000.,0.,0.,,23456\n\
               GRID,3,,0.,10.,0.\nGRID,4,,1000.,10.,0.,,23456\n\
               CROD,1,1,1,2\nCROD,2,1,3,4\nSPC1,1,123456,1,3\n";
    // RBE2: node 4 follows node 2, so two rods share the load.
    let Some(r) = statics(&format!("{two}RBE2,3,2,1,4\nFORCE,1,2,,2000.,1.,0.,0.\n")) else {
        return;
    };
    near(&r, names::T1, 4, 0.05);
    // RBE3: a load at the centroid of three points is shared equally. (The
    // points must fix all six motions: NASTRAN-95 finds two in T1 only singular.)
    let r = statics(&format!(
        "{two}GRID,6,,0.,0.,10.\nGRID,7,,1000.,0.,10.,,23456\nCROD,4,1,6,7\nSPC1,1,123456,6\n\
         GRID,5,,1000.,3.333333,3.333333,,456\nRBE3,3,,5,123,1.,123,2,4,+\n+,7\n\
         FORCE,1,5,,3000.,1.,0.,0.\n"
    ))
    .unwrap();
    for node in [2, 4, 7, 5] {
        near(&r, names::T1, node, 0.05);
    }
    // MPC: u4 = 2 u2, so F u2 = E A / L (1 + 4) u2^2 balances F on node 2.
    let r = run(
        "101\nCEND\nDISP = ALL\nSPC = 1\nMPC = 5\nLOAD = 1",
        &format!("{two}MPC,5,4,1,1.0,2,1,-2.0\nFORCE,1,2,,1000.,1.,0.,0.\n"),
    )
    .unwrap();
    near(&r, names::T1, 2, 0.01);
    near(&r, names::T1, 4, 0.02);
}

/// Membrane triangles in uniaxial tension, and a shear panel in pure shear.
#[test]
fn triangle_and_shear_panel() {
    let square = "MAT1,1,200000.,,0.\nGRID,1,,0.,0.,0.\nGRID,2,,100.,0.,0.\n\
                  GRID,3,,100.,100.,0.\nGRID,4,,0.,100.,0.\n";
    let Some(r) = statics(&format!(
        "{square}PSHELL,1,1,1.,1\nCTRIA3,1,1,1,2,3\nCTRIA3,2,1,1,3,4\n\
         SPC1,1,123456,1,4\nSPC1,1,3456,2,3\nFORCE,1,2,,500.,1.,0.,0.\nFORCE,1,3,,500.,1.,0.,0.\n"
    )) else {
        return;
    };
    near(&r, names::T1, 2, 1000.0 * 100.0 / (200000.0 * 100.0));
    near(&r, names::T1, 3, 1000.0 * 100.0 / (200000.0 * 100.0));
    // Shear: G = E / 2, v = P a / (G t b).
    let r = statics(&format!(
        "{square}PSHEAR,1,1,1.\nCSHEAR,1,1,1,2,3,4\n\
         SPC1,1,123456,1,4\nSPC1,1,13456,2,3\nFORCE,1,2,,100.,0.,1.,0.\nFORCE,1,3,,100.,0.,1.,0.\n"
    ))
    .unwrap();
    // The two forces are unequal in what each node does; the mean is the
    // shear strain.
    let v = r.sets[0].vector(names::T2).unwrap();
    let mean = (v.get(2).unwrap() + v.get(3).unwrap()) / 2.0;
    assert!((mean - 0.002).abs() < 1e-6, "{mean}");
}

/// A bar cantilever under an end moment: M L^2 / (2 E I).
#[test]
fn bar_under_an_end_moment() {
    let bulk = "MAT1,1,200000.,,0.3\nPBAR,1,1,100.,1000.,1000.,2000.\n\
                GRID,1,,0.,0.,0.\nGRID,2,,1000.,0.,0.\nCBAR,1,1,1,2,0.,1.,0.\n\
                SPC1,1,123456,1\nMOMENT,1,2,,1.+5,0.,0.,1.\n";
    let Some(r) = statics(bulk) else { return };
    near(&r, names::T2, 2, 1.0e5 * 1.0e6 / (2.0 * 200000.0 * 1000.0));
}

/// The listing must not be cut at 20000 lines (USER FATAL MESSAGE 3019).
#[test]
fn a_long_listing_is_complete() {
    let Some(config) = config("nastran95") else {
        return;
    };
    let (model, analysis) = (block(40, 8, 8), analysis("nastran95", AnalysisKind::Static));
    let mut analysis = analysis;
    analysis.outputs.stress = true;
    let out = solve(&config, &model, &analysis, JobSettings::default());
    assert_eq!(
        out.results.sets[0].vector(names::T3).unwrap().ids.len(),
        41 * 9 * 9
    );
}

/// The buckling of the column fixture: locking puts CIHEX1 above the closed
/// form, as CalculiX C3D8 and MYSTRAN with full integration.
#[test]
fn column_buckling_factor() {
    let Some(config) = config("nastran95") else {
        return;
    };
    let (model, analysis) = fixture("solid_block", "solid_block_buckling_v2");
    let out = solve(&config, &model, &analysis, JobSettings::default());
    let factor = buckling_factor(&out.results, 1);
    assert!((factor - 673.6).abs() < 0.08 * 673.6, "{factor}");
}

/// Plate stresses are in the element's own axes: with the first side along
/// global y, a tension along global x is the element's y stress.
#[test]
fn plate_stress_is_in_element_axes() {
    let square = "MAT1,1,200000.,,0.\nPSHELL,1,1,1.,1\nGRID,1,,0.,0.,0.\nGRID,2,,100.,0.,0.\n\
                  GRID,3,,100.,100.,0.\nGRID,4,,0.,100.,0.\n\
                  SPC1,1,123456,1,4\nSPC1,1,3456,2,3\nFORCE,1,2,,500.,1.,0.,0.\nFORCE,1,3,,500.,1.,0.,0.\n";
    for elements in [
        "CQUAD4,1,1,2,3,4,1\n",
        "CTRIA3,1,1,2,3,1\nCTRIA3,2,1,4,1,3\n",
    ] {
        let Some(r) = statics(&format!("{square}{elements}")) else {
            return;
        };
        let set = &r.sets[0];
        let at = |name: &str| {
            set.vector(&names::plate("Top", name))
                .and_then(|v| v.get(1))
                .unwrap_or_else(|| panic!("no {name}"))
        };
        assert!(
            (at(names::Y_NORMAL_STRESS) - 10.0).abs() < 1e-3,
            "{elements}"
        );
        assert!(at(names::X_NORMAL_STRESS).abs() < 1e-3, "{elements}");
    }
}

/// The stress tables of the 4-node tetrahedron and the wedge.
#[test]
fn tetra_and_wedge_stress() {
    // Uniaxial stress state along z: the tetrahedron's base carries the load.
    let bulk = "MAT1,1,200000.,,0.\nPSOLID,1,1\n\
                GRID,1,,0.,0.,0.\nGRID,2,,1.,0.,0.\nGRID,3,,0.,1.,0.\nGRID,4,,0.,0.,1.\n\
                CTETRA,1,1,1,2,3,4\nSPC1,1,123,1,2,3\nFORCE,1,4,,1000.,0.,0.,1.\n";
    let Some(r) = statics(bulk) else { return };
    near(&r, &names::solid(names::Z_NORMAL_STRESS), 1, 6000.0);
    let bulk = "MAT1,1,200000.,,0.\nPSOLID,1,1\n\
                GRID,1,,0.,0.,0.\nGRID,2,,10.,0.,0.\nGRID,3,,0.,10.,0.\n\
                GRID,4,,0.,0.,100.\nGRID,5,,10.,0.,100.\nGRID,6,,0.,10.,100.\n\
                CPENTA,1,1,1,2,3,4,5,6\nSPC1,1,123,1,2,3\n\
                FORCE,1,4,,100.,0.,0.,1.\nFORCE,1,5,,100.,0.,0.,1.\nFORCE,1,6,,100.,0.,0.,1.\n";
    let r = statics(bulk).unwrap();
    near(&r, &names::solid(names::Z_NORMAL_STRESS), 1, 6.0);
}

/// The program takes 72 characters of rigid format folder; a longer one, as
/// under a long user name, is copied into the job folder.
#[test]
fn a_deeply_nested_solvers_folder_still_runs() {
    let Some(mut config) = config("nastran95") else {
        return;
    };
    let Ok(program) = find_executable(Registry::builtin().get("nastran95").unwrap().def(), &config)
    else {
        return;
    };
    let installed = program.parent().unwrap().join("rf");
    let deep = scratch("deep").join("a folder name long enough to pass the limit of the program");
    let rf = deep.join("rf");
    std::fs::create_dir_all(&rf).unwrap();
    assert!(rf.display().to_string().len() > 72);
    for entry in std::fs::read_dir(installed).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), rf.join(entry.file_name())).unwrap();
    }
    config
        .env
        .insert("RFDIR".to_string(), rf.display().to_string());
    let (model, analysis) = fixture("plate_cantilever", "plate_cantilever_static");
    let out = solve(&config, &model, &analysis, JobSettings::default());
    let tip = displacement(&out.results, 22, 2).abs();
    assert!((tip - 4.66).abs() < 0.05, "tip {tip}");
    let _ = std::fs::remove_dir_all(deep.parent().unwrap());
}
