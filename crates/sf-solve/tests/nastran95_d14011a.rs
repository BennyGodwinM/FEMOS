//! NASA demonstration problem d14011a (a circular plate solved with dihedral
//! cyclic symmetry). Our NASTRAN-95 build's listing differs from the one NASA
//! ships where the plate's segments join; these are two answers that do not use
//! cyclic symmetry. Recorded in `docs/SOLVERS.md`.
mod common;

use common::*;
use sf_model::results::names;
use sf_model::*;
use sf_solve::{find_executable, Registry};

const RADII: [f64; 6] = [1.0, 0.68, 0.46, 0.31, 0.21, 0.14];
/// Stations of 15 degrees round the plate.
const AROUND: u32 = 24;

fn id(ring: u32, k: u32) -> Id {
    1000 * (ring + 1) + k % AROUND
}

/// The part of the pressure on the elements at angle station `k`. The load is
/// on the second 60 degree segment (stations 4 to 7).
fn share(truncated: bool, k: u32) -> f64 {
    match (truncated, (k / 4 + 5) % 6) {
        (false, 0) => 1.0,
        (false, _) => 0.0,
        (true, 0) => 5.0 / 6.0,
        (true, 1 | 3 | 5) => 1.0 / 6.0,
        (true, _) => -1.0 / 6.0,
    }
}

/// The plate the deck's twelve half segments describe: a rim that may only
/// rotate about its tangent, six radial stiffeners (each both halves' bar) and
/// pressure on the second 60 degree segment.
///
/// `truncated` leaves the third harmonic over the six segments out of the
/// load, as the deck's `PARAM KMAX 2` does.
fn plate(truncated: bool) -> Model {
    let mut m = Model::default();
    m.coord_systems.insert(
        1,
        CoordSys {
            id: 1,
            title: "plate axis".into(),
            kind: CoordKind::Cylindrical,
            ref_cs: 0,
            origin: [0.0; 3],
            z_point: [0.0, 0.0, 1.0],
            xz_point: [1.0, 0.0, 0.0],
        },
    );
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "ALUMINIUM".into(),
            data: MaterialData::Isotropic {
                e: Some(10.6e6),
                g: None,
                nu: Some(0.325),
                rho: 2.59e-4,
                alpha: 12.9e-6,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: None,
        },
    );
    let mut spcs = Vec::new();
    for (ring, radius) in (0..).zip(RADII) {
        for k in 0..AROUND {
            let node = id(ring, k);
            m.nodes.insert(
                node,
                Node {
                    id: node,
                    cs: 1,
                    xyz: [radius, 15.0 * f64::from(k), 0.0],
                    out_cs: 1,
                    ..Node::default()
                },
            );
            // 123456 as bit flags: the rim keeps rotation 5 (about the
            // tangent), the plate inside it keeps 3, 4 and 5.
            let dofs = if ring == 0 { 0b10_1111 } else { 0b10_0011 };
            spcs.push(Spc {
                node,
                dofs: Dofs(dofs),
                value: 0.0,
            });
        }
    }
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            spcs,
            ..ConstraintSet::default()
        },
    );
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: "plate".into(),
            data: PropertyData::Shell {
                mid: 1,
                thickness: 0.01,
                mid_bend: Some(1),
                bend_ratio: 1.0,
                mid_shear: None,
                shear_ratio: 5.0 / 6.0,
                nsm: 0.0,
                z1: None,
                z2: None,
                mid_coupling: None,
            },
        },
    );
    // Two bars of the deck: a square of side 0.06.
    m.properties.insert(
        2,
        Property {
            id: 2,
            title: "stiffener".into(),
            data: PropertyData::Bar {
                mid: 1,
                section: BarSection {
                    area: 3.6e-3,
                    i1: 1.08e-6,
                    i2: 1.08e-6,
                    i12: 0.0,
                    j: 2.0e-6,
                    nsm: 0.0,
                    stress_points: [[0.03, 0.03], [-0.03, 0.03], [-0.03, -0.03], [0.03, -0.03]],
                },
                k1: None,
                k2: None,
                shape: Some(SectionShape {
                    kind: "BAR".into(),
                    dims: vec![0.06, 0.06],
                }),
            },
        },
    );
    let mut loads = Vec::new();
    let mut element = 0;
    for ring in 0..5 {
        for k in 0..AROUND {
            element += 1;
            m.elements.insert(
                element,
                Element {
                    id: element,
                    kind: ElementKind::Quad4,
                    pid: 1,
                    nodes: vec![
                        id(ring, k),
                        id(ring, k + 1),
                        id(ring + 1, k + 1),
                        id(ring + 1, k),
                    ],
                    extra: ElementExtra::Shell {
                        material_angle: MaterialAngle::Theta(0.0),
                        z_offset: 0.0,
                        corner_thickness: None,
                    },
                },
            );
            // 60 degree segments counted from the loaded one, the second.
            let share = share(truncated, k);
            if share != 0.0 {
                loads.push(Load::Pressure {
                    element,
                    pressure: 200.0 * share,
                    face: None,
                    direction: None,
                });
            }
        }
        for k in (0..AROUND).step_by(4) {
            element += 1;
            m.elements.insert(
                element,
                Element {
                    id: element,
                    kind: ElementKind::Bar,
                    pid: 2,
                    nodes: vec![id(ring, k), id(ring + 1, k)],
                    extra: ElementExtra::Line {
                        orient: Orient::Vector([0.0, 0.0, 1.0]),
                        offset_a: [0.0; 3],
                        offset_b: [0.0; 3],
                        pins_a: Dofs(0),
                        pins_b: Dofs(0),
                    },
                },
            );
        }
    }
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: "segment 2".into(),
            loads,
        },
    );
    m
}

fn say(line: std::fmt::Arguments) {
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), line);
}

/// The same plate in the demonstration deck's own cards (`CQUAD2`, `PLOAD2`).
fn deck() -> String {
    let card = |fields: &[String]| -> String {
        let mut line: String = fields.iter().map(|f| format!("{f:<8}")).collect();
        line.push('\n');
        line
    };
    let mut out = String::from(
        "ID    D14011A,FULL\nAPP   DISPLACEMENT\nSOL   1,0\nTIME  15\nCEND\n   LOAD = 102\n   \
         DISP = ALL\nBEGIN BULK\n\
         CORD2C  1       0       .0      .0      .0      .0      .0      1.      +C1\n\
         +C1     1.      .0      .0\n\
         PQUAD2  1       1       .01\n\
         MAT1    1       10.6+6          .325    2.59-4\n\
         PBAR    2       1       3.6-3   1.08-6  1.08-6  2.0-6\n",
    );
    for (ring, radius) in (0..).zip(RADII) {
        for k in 0..AROUND {
            let angle = 15 * k;
            let held = if ring == 0 { "12346" } else { "126" };
            out.push_str(&card(&[
                "GRID".into(),
                id(ring, k).to_string(),
                "1".into(),
                format!("{radius:?}"),
                format!("{angle}."),
                ".0".into(),
                "1".into(),
                held.into(),
            ]));
        }
    }
    let mut element = 0;
    for ring in 0..5 {
        for k in 0..AROUND {
            element += 1;
            let mut fields = vec!["CQUAD2".to_string(), element.to_string(), "1".into()];
            fields.extend(
                [
                    id(ring, k),
                    id(ring, k + 1),
                    id(ring + 1, k + 1),
                    id(ring + 1, k),
                ]
                .map(|n| n.to_string()),
            );
            out.push_str(&card(&fields));
            out.push_str(&card(&[
                "PLOAD2".into(),
                "102".into(),
                format!("{:.3}", 200.0 * share(true, k)),
                element.to_string(),
            ]));
        }
        for k in (0..AROUND).step_by(4) {
            element += 1;
            out.push_str(&card(&[
                "CBAR".into(),
                element.to_string(),
                "2".into(),
                id(ring, k).to_string(),
                id(ring + 1, k).to_string(),
                ".0".into(),
                ".0".into(),
                "1.".into(),
                "1".into(),
            ]));
        }
    }
    out.push_str("ENDDATA\n");
    out
}

/// (ring, angle station, our value of the demonstration deck's T3, the two
/// values NASA's listing gives for the same physical point). The rings are the
/// deck's points 20 and 40 (30 and 50 on the other side are the same).
const COMPARED: [(u32, u32, f64, [f64; 2]); 8] = [
    (1, 0, 0.809870, [0.809870, 0.809870]),
    (1, 2, 0.841843, [0.841843, 0.841843]),
    (1, 4, 0.859171, [0.809870, 0.865441]),
    (1, 6, 0.921157, [0.921157, 0.921157]),
    (3, 0, 1.742529, [1.742529, 1.742529]),
    (3, 2, 1.778308, [1.778308, 1.778308]),
    (3, 4, 1.807006, [1.742529, 1.819767]),
    (3, 6, 1.828517, [1.828517, 1.828517]),
];

/// The whole plate solved as plain statics (no cyclic symmetry) reproduces our
/// listing of the demonstration deck, joins included.
#[test]
fn whole_plate_in_the_decks_own_cards() {
    let Some(config) = config("nastran95") else {
        return;
    };
    let solver = Registry::builtin().get("nastran95").unwrap();
    let Ok(program) = find_executable(solver.def(), &config) else {
        say(format_args!("d14011a: skipped, no program path\n"));
        return;
    };
    let folder = scratch("d14011a-deck");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plate.nas"), deck()).unwrap();
    let rigid_formats = program.parent().unwrap().join("rf");
    let copies = folder.join("rf");
    std::fs::create_dir_all(&copies).unwrap();
    for entry in std::fs::read_dir(rigid_formats).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), copies.join(entry.file_name())).unwrap();
    }
    let mut command = std::process::Command::new(&program);
    command
        .arg("plate.nas")
        .current_dir(&folder)
        .env("RFDIR", "rf")
        .env("DIRCTY", ".")
        .env("LOGNM", "nastran.f03")
        .env("DBMEM", "12000000")
        .env("OCMEM", "2000000");
    let unused = [
        "NPTPNM", "PLTNM", "DICTNM", "PUNCHNM", "OPTPNM", "FTN11", "FTN12",
    ];
    for name in unused.into_iter().map(str::to_string) {
        command.env(name, "none");
    }
    for name in (13..=21)
        .map(|n| format!("FTN{n}"))
        .chain((1..=10).map(|n| format!("SOF{n}")))
    {
        command.env(name, "none");
    }
    let output = command.output().unwrap();
    let listing = String::from_utf8_lossy(&output.stdout).into_owned();
    let mut values = std::collections::BTreeMap::new();
    let mut inside = false;
    for line in listing.lines() {
        if line.contains("D I S P L A C E M E N T   V E C T O R") {
            inside = true;
        } else if line.starts_with('1') {
            inside = false;
        } else if inside {
            let words: Vec<&str> = line.split_whitespace().collect();
            if let [point, "G", _, _, t3, ..] = words[..] {
                if let (Ok(point), Ok(t3)) = (point.parse::<Id>(), t3.parse::<f64>()) {
                    values.insert(point, t3);
                }
            }
        }
    }
    for (ring, k, ours, nasa) in COMPARED {
        let value = values.get(&id(ring, k)).copied().unwrap_or(f64::NAN);
        say(format_args!(
            "d14011a whole deck r={} theta={}: T3 {value:.6}, cyclic {ours:.6}, NASA {:.6} and {:.6}\n",
            RADII[ring as usize],
            15 * k,
            nasa[0],
            nasa[1],
        ));
        assert!(
            percent(value, ours).abs() < 0.001,
            "ring {ring} station {k}: {value} against {ours} (folder {})",
            folder.display()
        );
    }
    let _ = std::fs::remove_dir_all(folder);
}

/// The same plate as a FEMOS model, for solvers with their own plate elements:
/// compared as the rise from the point at theta = 0, which the mesh and the
/// element scale together. CalculiX's shell (a brick through the thickness)
/// locks on this thin plate, so it is printed and not judged.
#[test]
fn whole_plate_from_the_model() {
    let analysis = Analysis {
        id: 1,
        title: "d14011a".into(),
        kind: AnalysisKind::Static,
        subcases: vec![Subcase {
            id: 1,
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    };
    let model = plate(true);
    for key in ["nastran95", "mystran", "calculix"] {
        let Some(config) = config(key) else {
            continue;
        };
        let outcome = solve(&config, &model, &analysis, cross_settings());
        let set = outcome.results.sets.first().unwrap();
        let t3 = |node: Id| set.vector(names::T3).and_then(|v| v.get(node)).unwrap();
        for (ring, k, ours, nasa) in COMPARED {
            let value = t3(id(ring, k));
            let rise = value / t3(id(ring, 0));
            let base = COMPARED[if ring == 1 { 0 } else { 4 }].2;
            say(format_args!(
                "d14011a {key} r={} theta={}: T3 {value:.6}, {rise:.4} of theta 0 (deck {:.4}; NASA {:.4} and {:.4})\n",
                RADII[ring as usize],
                15 * k,
                ours / base,
                nasa[0] / base,
                nasa[1] / base,
            ));
            if key != "calculix" {
                assert!(
                    percent(rise, ours / base).abs() < 3.0,
                    "{key} at ring {ring} station {k}: {rise} against {}",
                    ours / base
                );
            }
        }
    }
}
