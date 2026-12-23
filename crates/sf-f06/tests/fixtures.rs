//! Against the real MYSTRAN 19.0.0 outputs under `fixtures/`.

use sf_f06::{
    eigenvalues, grid_point_weight, job_status, plane_von_mises, read_f06, read_f06_file,
    solid_von_mises,
};
use sf_model::results::names;
use sf_model::{Location, Quantity, ResultKind, ResultSet, Results};
use std::path::PathBuf;

fn path(case: &str, stem: &str, ext: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../fixtures/{case}/mystran/{stem}.{ext}"))
}

fn load(case: &str, stem: &str) -> (Results, Vec<String>) {
    read_f06_file(path(case, stem, "F06"), None).unwrap()
}

#[track_caller]
fn at(set: &ResultSet, name: &str, id: u32) -> f64 {
    set.vector(name)
        .unwrap_or_else(|| panic!("no vector {name}"))
        .get(id)
        .unwrap_or_else(|| panic!("no id {id} in {name}"))
}

#[track_caller]
fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} != {b}");
}

/// Number of vectors of each quantity, in this order: displacement, rotation,
/// constraint force, constraint moment, applied force, applied moment, stress,
/// force, moment.
type Counts = [usize; 9];

const QUANTITIES: [Quantity; 9] = [
    Quantity::Displacement,
    Quantity::Rotation,
    Quantity::ConstraintForce,
    Quantity::ConstraintMoment,
    Quantity::AppliedForce,
    Quantity::AppliedMoment,
    Quantity::Stress,
    Quantity::Force,
    Quantity::Moment,
];

/// (case, stem, result sets, vectors in each set)
const EXPECTED: &[(&str, &str, usize, Counts)] = &[
    (
        "beam_cantilever",
        "beam_cantilever",
        1,
        [4, 4, 4, 4, 4, 4, 13, 3, 5],
    ),
    (
        "beam_cantilever",
        "beam_cantilever_modes",
        6,
        [4, 4, 4, 4, 0, 0, 13, 3, 5],
    ),
    (
        "plate_cantilever",
        "plate_cantilever_static",
        1,
        [4, 4, 4, 4, 4, 4, 12, 5, 3],
    ),
    (
        "plate_cantilever",
        "plate_cantilever_modes",
        6,
        [4, 4, 4, 4, 0, 0, 12, 5, 3],
    ),
    (
        "plate_cantilever",
        "plate_cantilever_buckling",
        4,
        [4, 4, 4, 4, 0, 0, 12, 5, 3],
    ),
    (
        "plate_pressure",
        "plate_pressure",
        1,
        [4, 4, 4, 4, 4, 4, 12, 5, 3],
    ),
    (
        "plate_pressure",
        "plate_pressure_modes",
        6,
        [4, 4, 4, 4, 0, 0, 12, 5, 3],
    ),
    ("solid_block", "solid_block", 1, [4, 4, 4, 4, 4, 4, 7, 0, 0]),
    (
        "solid_block",
        "solid_block_modes",
        6,
        [4, 4, 4, 4, 0, 0, 7, 0, 0],
    ),
    (
        "solid_block_tet",
        "solid_block_tet",
        1,
        [4, 4, 4, 4, 4, 4, 7, 0, 0],
    ),
    (
        "solid_block_tet",
        "solid_block_tet_modes",
        6,
        [4, 4, 4, 4, 0, 0, 7, 0, 0],
    ),
    ("mixed", "mixed_static", 1, [4, 4, 4, 4, 4, 4, 28, 10, 9]),
    ("mixed", "mixed_modes", 6, [4, 4, 4, 4, 0, 0, 28, 10, 9]),
];

#[test]
fn every_fixture_reads_completely() {
    for &(case, stem, sets, counts) in EXPECTED {
        let (results, warnings) = load(case, stem);
        assert_eq!(results.sets.len(), sets, "{stem}");
        for set in &results.sets {
            let got: Vec<usize> = QUANTITIES
                .iter()
                .map(|q| set.vectors.iter().filter(|v| v.quantity == *q).count())
                .collect();
            assert_eq!(got, counts, "{stem} {}", set.title);
            assert_eq!(set.vectors.len(), counts.iter().sum::<usize>(), "{stem}");
            for v in &set.vectors {
                assert_eq!(v.ids.len(), v.values.len());
                assert!(
                    !v.ids.is_empty() && v.ids.windows(2).all(|w| w[0] < w[1]),
                    "{stem} {}",
                    v.name
                );
                assert!(v.values.iter().all(|x| x.is_finite()), "{stem} {}", v.name);
            }
        }
        // Only corner rows may be left out.
        assert!(
            warnings
                .iter()
                .all(|w| w.contains("corner / grid-point rows")),
            "{stem}: {warnings:?}"
        );
    }
}

#[test]
fn every_fixture_run_succeeded() {
    for &(case, stem, ..) in EXPECTED {
        let stdout = std::fs::read_to_string(path(case, stem, "stdout.txt")).unwrap();
        let f06 = std::fs::read_to_string(path(case, stem, "F06")).unwrap();
        let status = job_status(&stdout, Some(&f06));
        assert!(status.ok, "{stem}");
        assert!(status.errors.is_empty(), "{stem}: {:?}", status.errors);
        let mut unique = status.warnings.clone();
        unique.dedup();
        assert_eq!(unique, status.warnings);
    }
}

#[test]
fn warnings_are_collected_with_their_text() {
    let stdout = std::fs::read_to_string(path(
        "plate_cantilever",
        "plate_cantilever_buckling",
        "stdout.txt",
    ))
    .unwrap();
    let f06 = std::fs::read_to_string(path("plate_cantilever", "plate_cantilever_buckling", "F06"))
        .unwrap();
    let status = job_status(&stdout, Some(&f06));
    assert!(
        status.warnings.iter().any(|w| w
            .starts_with("WARNING: CANNOT CALCULATE EPSILON ERROR ESTIMATE")
            && w.contains("CANNOT BE INVERTED")),
        "{:?}",
        status.warnings
    );
}

/// Text as MYSTRAN 19.0.0 printed it for a CBAR with a missing property.
#[test]
fn fatal_run_is_not_ok() {
    let stdout = " CHECK F06 OUTPUT FILE FOR        1 FATAL MESSAGE(S)\n \
                  Processing terminated. Check for error messages in output file:\n bad.F06\n";
    let f06 = " *ERROR  1404: PBAR          99 ON CBAR            1 UNDEFINED\n\
               \x20*ERROR   981: THE FACTORIZATION OF THE MATRIX KLL HAD ERROR WITH INFO =           26.\n\
               \x20              THIS IS FOR ROW AND COL IN THE MATRIX\n\
               \x20*ERROR  1404: PBAR          99 ON CBAR            1 UNDEFINED\n";
    let status = job_status(stdout, Some(f06));
    assert!(!status.ok);
    assert_eq!(
        status.errors,
        [
            "ERROR 1404: PBAR 99 ON CBAR 1 UNDEFINED",
            "ERROR 981: THE FACTORIZATION OF THE MATRIX KLL HAD ERROR WITH INFO = 26. THIS IS FOR ROW AND COL IN THE MATRIX",
        ]
    );
    // Without the F06 the failure still says something; so does an empty log.
    assert_eq!(job_status(stdout, None).errors.len(), 1);
    assert!(!job_status("", None).ok && !job_status("", None).errors.is_empty());
}

#[test]
fn beam() {
    let (r, _) = load("beam_cantilever", "beam_cantilever");
    let s = &r.sets[0];
    assert_eq!(s.title, "Subcase 1: BEAM CANTILEVER STATIC");
    assert_eq!((s.subcase, &s.kind), (1, &ResultKind::Static));
    close(at(s, names::T3, 11), -1.488095, 5e-7);
    close(at(s, names::T_TOTAL, 11), 1.488095, 5e-7);
    assert_eq!(s.translation(11).unwrap()[2], at(s, names::T3, 11));
}

#[test]
fn plate_cantilever() {
    let (r, _) = load("plate_cantilever", "plate_cantilever_static");
    close(at(&r.sets[0], names::T3, 22), -4.671871, 5e-7);

    let (r, _) = load("plate_cantilever", "plate_cantilever_modes");
    match r.sets[0].kind {
        ResultKind::Mode {
            index,
            frequency_hz,
            eigenvalue,
        } => {
            assert_eq!(index, 1);
            close(frequency_hz, 42.109, 5e-4);
            close(
                eigenvalue.sqrt() / std::f64::consts::TAU,
                frequency_hz,
                1e-4,
            );
        }
        ref k => panic!("{k:?}"),
    }
    assert_eq!(r.sets[2].title, "Mode 3, 333.9 Hz");

    let (r, _) = load("plate_cantilever", "plate_cantilever_buckling");
    assert_eq!(r.sets[0].kind, ResultKind::Static);
    assert_eq!(
        (r.sets[1].subcase, r.sets[1].title.as_str()),
        (2, "Buckling 1, factor 350.87")
    );
    match r.sets[1].kind {
        ResultKind::Buckling { index, factor } => {
            assert_eq!(index, 1);
            close(factor, 350.87, 5e-3);
        }
        ref k => panic!("{k:?}"),
    }
    close(at(&r.sets[1], names::T3, 10), 10.70520, 5e-5);
}

#[test]
fn plate_pressure() {
    let (r, _) = load("plate_pressure", "plate_pressure");
    let s = &r.sets[0];
    close(at(s, names::T3, 41), -0.436151, 5e-7);
    close(at(s, names::R2, 41), 4.244200e-6, 1e-12);
    // Late rows of the quad and triangle tables.
    close(
        at(s, &names::plate("Bot", names::X_NORMAL_STRESS), 40),
        9.07286,
        5e-6,
    );
    close(
        at(s, &names::plate("Top", names::MINOR_PRINCIPAL_STRESS), 40),
        -11.0642,
        5e-5,
    );
    close(
        at(s, &names::plate("Bot", names::VON_MISES_STRESS), 17),
        17.3979,
        5e-5,
    );
    close(
        at(s, &names::plate("Top", names::XY_SHEAR_STRESS), 17),
        -4.14226,
        5e-6,
    );

    let (r, _) = load("plate_pressure", "plate_pressure_modes");
    match r.sets[0].kind {
        ResultKind::Mode { frequency_hz, .. } => close(frequency_hz, 241.90, 5e-3),
        ref k => panic!("{k:?}"),
    }
}

#[test]
fn solids() {
    let (r, w) = load("solid_block", "solid_block");
    close(at(&r.sets[0], names::T3, 55), -0.011547, 5e-7);
    close(
        at(&r.sets[0], &names::solid(names::X_NORMAL_STRESS), 1),
        -3.474653,
        5e-7,
    );
    close(
        at(&r.sets[0], &names::solid(names::VON_MISES_STRESS), 1),
        2.879746,
        5e-7,
    );
    assert!(w.iter().any(|w| w.starts_with("320 corner")));

    let (r, _) = load("solid_block_tet", "solid_block_tet");
    let s = &r.sets[0];
    close(at(s, names::T3, 55), -0.012004, 5e-7);
    close(
        at(s, &names::solid(names::ZX_SHEAR_STRESS), 200),
        -0.2453143,
        5e-8,
    );
    close(
        at(s, &names::solid(names::VON_MISES_STRESS), 200),
        1.345505,
        5e-7,
    );
}

#[test]
fn mixed() {
    let (r, _) = load("mixed", "mixed_static");
    let s = &r.sets[0];
    let cf = s.vector(names::CF3).unwrap();
    assert_eq!(cf.location, Location::Node);
    close(cf.values.iter().sum(), 118.3577, 1e-4);
    close(at(s, names::T3, 16), -1.853895e-2, 5e-9);
    close(at(s, names::SPRING_FORCE, 51), -3.361287, 5e-7);
    close(at(s, names::ROD_AXIAL_FORCE, 22), -0.7026937, 5e-8);
    close(at(s, names::ROD_TORQUE, 22), 0.06097902, 5e-9);
    close(at(s, names::ROD_AXIAL_STRESS, 21), -6.899472e-3, 5e-10);
    close(at(s, names::BAR_AXIAL_STRESS, 8), -5.370607e-2, 5e-9);
    close(at(s, names::BAR_B_MIN_STRESS, 8), -5.370607e-2, 5e-9);
    close(at(s, names::BAR_B_MOMENT_2, 8), 15.49872, 5e-6);
    close(at(s, "Plate XY Moment", 12), 0.1542070, 5e-8);
}

#[test]
fn shell_von_mises_matches_the_printed_value() {
    let mut checked = 0;
    for &(case, stem, ..) in EXPECTED {
        for set in &load(case, stem).0.sets {
            for face in ["Bot", "Top"] {
                let Some(vm) = set.vector(&names::plate(face, names::VON_MISES_STRESS)) else {
                    continue;
                };
                for (&id, &printed) in vm.ids.iter().zip(&vm.values) {
                    let c = |w| at(set, &names::plate(face, w), id);
                    let computed = plane_von_mises(
                        c(names::X_NORMAL_STRESS),
                        c(names::Y_NORMAL_STRESS),
                        c(names::XY_SHEAR_STRESS),
                    );
                    close(computed, printed, 1e-4 * printed.abs() + 1e-12);
                    checked += 1;
                }
            }
            if let Some(vm) = set.vector(&names::solid(names::VON_MISES_STRESS)) {
                for (&id, &printed) in vm.ids.iter().zip(&vm.values) {
                    let c = |w| at(set, &names::solid(w), id);
                    let s = [
                        c(names::X_NORMAL_STRESS),
                        c(names::Y_NORMAL_STRESS),
                        c(names::Z_NORMAL_STRESS),
                        c(names::XY_SHEAR_STRESS),
                        c(names::YZ_SHEAR_STRESS),
                        c(names::ZX_SHEAR_STRESS),
                    ];
                    close(solid_von_mises(s), printed, 1e-4 * printed.abs() + 1e-9);
                }
            }
        }
    }
    assert!(checked > 500, "{checked}");
}

#[test]
fn weight_and_eigenvalue_table() {
    let f06 = std::fs::read_to_string(path("mixed", "mixed_modes", "F06")).unwrap();
    let w = grid_point_weight(&f06).unwrap();
    close(w.mass, 1.2065e-2, 1e-9);
    assert_eq!(w.cg, [200.0, 100.0, 264.1152]);
    assert!(grid_point_weight("").is_none());

    let e = eigenvalues(&f06);
    assert_eq!(e.len(), 6);
    assert_eq!(e[5].mode, 6);
    assert_eq!(e[0].eigenvalue, 4.899565e5);
    assert_eq!(e[0].radians, Some(6.999689e2));
    assert_eq!(e[0].cycles_hz, Some(1.114035e2));
    assert_eq!(e[0].generalized_mass, Some(1.0));
    assert_eq!(e[0].generalized_stiffness, Some(4.899565e5));
}

#[test]
fn text_that_is_not_an_f06() {
    assert!(read_f06("hello\nworld\n", None).is_err());
    let (r, w) = read_f06(" MYSTRAN Version 19.0.0\n *ERROR  1: X\n", None).unwrap();
    assert!(r.sets.is_empty() && !w.is_empty());
}

/// Every grid's rows of the force balance sum to zero, and the beam's support
/// row is the hand value: 100 N up and 100 x 1000 = 1.0e5 N mm.
#[test]
fn the_grid_point_force_balance_is_read() {
    for &(case, stem, ..) in EXPECTED {
        let f06 = std::fs::read_to_string(path(case, stem, "F06")).unwrap();
        if !f06.contains("G R I D   P O I N T   F O R C E") {
            continue;
        }
        let (results, _) = read_f06(&f06, None).unwrap();
        for set in &results.sets {
            assert!(!set.grid_forces.is_empty(), "{stem}");
            let mut sums = std::collections::BTreeMap::<u32, ([f64; 6], f64)>::new();
            for row in &set.grid_forces {
                let entry = sums.entry(row.node).or_default();
                for (i, v) in row.force.iter().chain(&row.moment).enumerate() {
                    entry.0[i] += v;
                    entry.1 = entry.1.max(v.abs());
                }
            }
            for (node, (sum, largest)) in sums {
                for v in sum {
                    assert!(
                        v.abs() <= 1e-5 * largest.max(1.0),
                        "{stem} grid {node}: {v}"
                    );
                }
            }
        }
    }
    let f06 = std::fs::read_to_string(path("beam_cantilever", "beam_cantilever", "F06")).unwrap();
    let (results, _) = read_f06(&f06, None).unwrap();
    let support = results.sets[0]
        .grid_forces
        .iter()
        .find(|r| r.node == 1 && r.source == sf_model::ForceSource::Constraint)
        .unwrap();
    assert_eq!(support.force, [0.0, 0.0, 100.0]);
    assert_eq!(support.moment, [0.0, -100000.0, 0.0]);
}
