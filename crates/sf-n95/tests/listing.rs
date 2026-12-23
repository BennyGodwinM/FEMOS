//! The listing reader against listings NASA printed (`fixtures/nastran95`):
//! the numbers read must be the numbers printed.

use std::path::PathBuf;

use sf_model::{ResultKind, ResultSet, Results};
use sf_n95::{eigenvalues, job_status, read_listing};

fn listing(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/nastran95")
        .join(name);
    String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned()
}

fn read(name: &str) -> Results {
    let text = listing(name);
    assert!(job_status(&text).ok || name == "excerpts.out", "{name}");
    let (results, warnings) = read_listing(&text, None).unwrap();
    let unexpected: Vec<&String> = warnings
        .iter()
        .filter(|w| !w.contains("(CELBOW) is not read"))
        .filter(|w| !w.contains("CURVEDBEAMELEMENTS"))
        .collect();
    assert!(unexpected.is_empty(), "{name}: {unexpected:?}");
    results
}

fn value(set: &ResultSet, name: &str, id: u32) -> f64 {
    let v = set
        .vectors
        .iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("no {name} in {}", set.title));
    let at = v.ids.binary_search(&id).unwrap_or_else(|_| {
        panic!("no {id} in {name} of {}", set.title);
    });
    v.values[at]
}

fn check(set: &ResultSet, id: u32, expected: &[(&str, f64)]) {
    for &(name, v) in expected {
        assert_eq!(value(set, name, id), v, "{name} of {id} in {}", set.title);
    }
}

/// Every grid point row `id G v1..v6` of the listing is in one of the sets,
/// found by scanning the text with no knowledge of the reader.
fn every_grid_row_is_read(name: &str, results: &Results, at_least: usize) {
    let groups = [
        [
            "T1 Translation",
            "T2 Translation",
            "T3 Translation",
            "R1 Rotation",
            "R2 Rotation",
            "R3 Rotation",
        ],
        [
            "T1 Constraint Force",
            "T2 Constraint Force",
            "T3 Constraint Force",
            "R1 Constraint Moment",
            "R2 Constraint Moment",
            "R3 Constraint Moment",
        ],
        [
            "T1 Applied Force",
            "T2 Applied Force",
            "T3 Applied Force",
            "R1 Applied Moment",
            "R2 Applied Moment",
            "R3 Applied Moment",
        ],
    ];
    let mut rows = 0;
    for line in listing(name).lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.len() != 8 || words[1] != "G" {
            continue;
        }
        let id: u32 = words[0].parse().unwrap();
        let printed: Vec<f64> = words[2..].iter().map(|w| w.parse().unwrap()).collect();
        let found = results.sets.iter().any(|set| {
            groups.iter().any(|names| {
                names.iter().zip(&printed).all(|(n, p)| {
                    set.vectors.iter().any(|v| {
                        v.name == *n && v.ids.binary_search(&id).is_ok_and(|i| v.values[i] == *p)
                    })
                })
            })
        });
        assert!(found, "{name}: {line}");
        rows += 1;
    }
    assert!(rows >= at_least, "{name}: only {rows} rows");
}

#[test]
fn statics_d01011a() {
    let r = read("d01011a.out");
    assert_eq!(r.sets.len(), 1);
    assert_eq!(r.sets[0].kind, ResultKind::Static);
    every_grid_row_is_read("d01011a.out", &r, 50);
    check(&r.sets[0], 11, &[("T3 Translation", 3.889221e-2)]);
    check(&r.sets[0], 1, &[("Plate X Membrane Stress", 1.067032e3)]);
    check(
        &r.sets[0],
        18,
        &[("Shear Panel Max Shear Stress", 9.765625e-4)],
    );
}

#[test]
fn modes_d03011a() {
    let text = listing("d03011a.out");
    let roots = eigenvalues(&text);
    assert_eq!(roots.len(), 3);
    assert_eq!(roots[0].eigenvalue, 3.237408e1);
    assert_eq!(roots[0].cycles_hz, 9.055634e-1);
    assert_eq!(roots[1].order, 1);
    assert_eq!(roots[2].generalized_mass, 5.601166e3);
    assert_eq!(roots[2].generalized_stiffness, 4.543440e6);
    let r = read("d03011a.out");
    assert_eq!(r.sets.len(), 3);
    for (set, root) in r.sets.iter().zip(&roots) {
        assert_eq!(
            set.kind,
            ResultKind::Mode {
                index: root.mode,
                frequency_hz: root.cycles_hz,
                eigenvalue: root.eigenvalue
            }
        );
    }
    every_grid_row_is_read("d03011a.out", &r, 200);
    check(&r.sets[0], 34, &[("T3 Translation", 4.539905e-1)]);
    check(&r.sets[0], 1, &[("T3 Constraint Force", -1.433884e4)]);
    check(&r.sets[2], 1, &[("R2 Constraint Moment", 2.243875e4)]);
}

#[test]
fn buckling_d05011a() {
    let r = read("d05011a.out");
    assert_eq!(r.sets.len(), 5);
    assert_eq!(
        (r.sets[0].kind.clone(), r.sets[0].subcase),
        (ResultKind::Static, 1)
    );
    let factors = [0.9942567, 1.274364, 2.006962, 2.288906];
    for (k, (set, factor)) in r.sets[1..].iter().zip(factors).enumerate() {
        let index = u32::try_from(k).unwrap() + 1;
        assert_eq!(set.kind, ResultKind::Buckling { index, factor });
        assert_eq!(set.subcase, 2);
    }
    every_grid_row_is_read("d05011a.out", &r, 200);
    let statics = &r.sets[0];
    check(statics, 1, &[("T3 Applied Force", 9.487250e2)]);
    check(
        statics,
        2,
        &[
            ("Plate X Moment", 2.861937),
            ("Plate Y Moment", -6.261730e-1),
            ("Plate XY Moment", 1.466327e-1),
            ("Plate XZ Shear Force", 3.596048e-1),
            ("Plate YZ Shear Force", 1.992508),
            ("Plate Bot X Normal Stress", -1.845371e2),
            ("Plate Bot Y Normal Stress", 1.046941),
            ("Plate Bot XY Shear Stress", -2.400795e-1),
            ("Plate Bot MajorPrn Stress", 1.047249),
            ("Plate Bot MinorPrn Stress", -1.845374e2),
            ("Plate Top X Normal Stress", -1.812177e2),
        ],
    );
}

#[test]
fn bars_and_springs_t01181a() {
    let r = read("t01181a.out");
    let s = &r.sets[0];
    every_grid_row_is_read("t01181a.out", &r, 30);
    check(
        s,
        1,
        &[
            ("Bar EndA Plane1 Moment", -1.974457e5),
            ("Bar EndA Plane2 Moment", 9.032763e5),
            ("Bar EndB Plane1 Moment", 9.981820e4),
            ("Bar EndB Plane2 Moment", -1.897681e5),
            ("Bar Plane1 Shear Force", -2.831085e3),
            ("Bar Plane2 Shear Force", 1.040995e4),
            ("Bar Axial Force", -4.062500e3),
            ("Bar Torque", -1.495861e5),
            ("Bar Axial Stress", -2.525645e2),
            ("Bar EndB Min Comb Stress", -2.525645e2),
        ],
    );
    check(
        s,
        101,
        &[("Spring Force", -5.337444e3), ("Spring Stress", 0.0)],
    );
    check(s, 102, &[("Spring Force", 3.850545e3)]);
}

#[test]
fn quadrilaterals_t01301a() {
    let r = read("t01301a.out");
    check(
        &r.sets[0],
        2,
        &[
            ("Plate X Membrane Force", 6.09027),
            ("Plate XY Moment", -2.67614),
            ("Plate YZ Shear Force", -10.4571),
            ("Plate Bot X Normal Stress", 5.193671e2),
            ("Plate Top Y Normal Stress", 3.1e3),
            ("Plate Top XY Shear Stress", 1.705682e3),
        ],
    );
}

#[test]
fn solids_and_rods() {
    let r = read("excerpts.out");
    let by = |name: &str| {
        r.sets
            .iter()
            .find(|s| s.vectors.iter().any(|v| v.name == name))
            .unwrap()
    };
    let rods = by("Rod Axial Stress");
    assert_eq!(rods.subcase, 10);
    check(rods, 102, &[("Rod Axial Stress", 8.219414e2)]);
    check(rods, 105, &[("Rod Torsional Stress", 0.0)]);
    // CHEXA1 prints YZ, XZ, XY; element 1 of the CIHEX1 table shares its id,
    // so look at element 2 for the former and the centre point for the latter.
    let hexa = by("Solid X Normal Stress");
    check(
        hexa,
        2,
        &[
            ("Solid X Normal Stress", -4.543242),
            ("Solid YZ Shear Stress", 2.509910e-2),
            ("Solid ZX Shear Stress", -2.434309e-1),
            ("Solid XY Shear Stress", -4.949611e-2),
        ],
    );
    let iso = r
        .sets
        .iter()
        .find(|s| {
            s.vectors
                .iter()
                .any(|v| v.name == "Solid X Normal Stress" && v.values.contains(&-6.863837))
        })
        .unwrap();
    check(
        iso,
        1,
        &[
            ("Solid Y Normal Stress", 4.244949e1),
            ("Solid Z Normal Stress", 1.067571e1),
            ("Solid XY Shear Stress", 9.464784),
            ("Solid YZ Shear Stress", 0.0),
        ],
    );
}

/// Modes past the count of warning 2399 failed FEER's accuracy test.
#[test]
fn modes_that_failed_feers_accuracy_test_are_left_out() {
    let mode = |k: u32| {
        format!(
            "0  SUBCASE 1\n      EIGENVALUE =  {k}.0E+00\n\
             R E A L   E I G E N V E C T O R   N O .  {k}\n\
             \x20     1  G  0.0  0.0  1.0  0.0  0.0  0.0\n1\n"
        )
    };
    let text = format!(
        "NASTRAN\n0*** USER WARNING MESSAGE 2399\n     ONLY THE FIRST    1 EIGENSOLUTIONS CLOSEST\n1\n\
         R E A L   E I G E N V A L U E S\n\
         \x20   1 1 1.0E+00 1.0E+00 1.591549E-01 1.0E+00 1.0E+00\n\
         \x20   2 2 2.0E+00 1.414214E+00 2.250791E-01 1.0E+00 2.0E+00\n1\n{}{}",
        mode(1),
        mode(2)
    );
    let (results, warnings) = read_listing(&text, None).unwrap();
    assert_eq!(results.sets.len(), 1, "{warnings:?}");
    assert!(
        warnings.iter().any(|w| w.contains("1 further mode")),
        "{warnings:?}"
    );
}
