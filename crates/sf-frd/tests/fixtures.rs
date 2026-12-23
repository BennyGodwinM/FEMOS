//! Tests against the real CalculiX 2.24 outputs in `fixtures/`.

use sf_frd::{job_status, read_dat, read_frd, read_job, Context};
use sf_model::results::names;
use sf_model::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn case(job: &str) -> &'static str {
    [
        "beam_cantilever",
        "mixed",
        "plate_cantilever",
        "plate_pressure",
        "solid_block_tet",
        "solid_block",
    ]
    .into_iter()
    .find(|c| job.starts_with(c))
    .unwrap()
}

fn read(job: &str, ext: &str) -> String {
    let path = fixtures()
        .join(case(job))
        .join("calculix")
        .join(format!("{job}.{ext}"));
    String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_else(|e| panic!("{path:?}: {e}")))
        .into_owned()
}

/// Just enough of a deck reader to build the model the results belong to.
fn model(job: &str) -> Model {
    let deck =
        std::fs::read_to_string(fixtures().join(case(job)).join(format!("{job}.inp"))).unwrap();
    let mut m = Model::default();
    let mut nsets: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let (mut card, mut kind, mut nset) = (String::new(), None, String::new());
    let mut spcs = Vec::new();
    for line in deck
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("**"))
    {
        let fields: Vec<&str> = line
            .split(',')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .collect();
        if line.starts_with('*') {
            card = fields[0].to_ascii_uppercase();
            let option = |key: &str| {
                fields
                    .iter()
                    .find_map(|f| f.strip_prefix(key))
                    .unwrap_or("")
                    .to_string()
            };
            nset = option("NSET=");
            kind = match option("TYPE=").as_str() {
                "S4" => Some(ElementKind::Quad4),
                "S3" => Some(ElementKind::Tria3),
                "S8R" => Some(ElementKind::Quad8),
                "S6" => Some(ElementKind::Tria6),
                "B31" => Some(ElementKind::Bar),
                "T3D2" => Some(ElementKind::Rod),
                "C3D8" | "C3D8I" => Some(ElementKind::Hexa8),
                "C3D10" => Some(ElementKind::Tetra10),
                _ => None,
            };
            continue;
        }
        match card.as_str() {
            "*NODE" => {
                let id = fields[0].parse().unwrap();
                let xyz = std::array::from_fn(|k| fields[k + 1].parse().unwrap());
                m.nodes.insert(
                    id,
                    Node {
                        id,
                        cs: 0,
                        xyz,
                        out_cs: 0,
                        permanent_spc: Dofs::NONE,
                    },
                );
                if !nset.is_empty() {
                    nsets.entry(nset.clone()).or_default().push(id);
                }
            }
            "*ELEMENT" => {
                if let Some(kind) = kind {
                    let ids: Vec<u32> = fields.iter().map(|f| f.parse().unwrap()).collect();
                    let element = Element {
                        id: ids[0],
                        kind,
                        pid: 0,
                        nodes: ids[1..].to_vec(),
                        extra: ElementExtra::None,
                    };
                    m.elements.insert(ids[0], element);
                }
            }
            "*NSET" => nsets
                .entry(nset.clone())
                .or_default()
                .extend(fields.iter().map(|f| f.parse::<u32>().unwrap())),
            "*BOUNDARY" => {
                let first: u8 = fields[1].parse().unwrap();
                let last: u8 = fields.get(2).map_or(first, |f| f.parse().unwrap());
                let dofs = (first..=last).fold(Dofs::NONE, Dofs::with);
                let nodes = fields[0]
                    .parse()
                    .map(|n| vec![n])
                    .unwrap_or_else(|_| nsets[fields[0]].clone());
                spcs.extend(nodes.into_iter().map(|node| Spc {
                    node,
                    dofs,
                    value: 0.0,
                }));
            }
            _ => {}
        }
    }
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: String::new(),
            spcs,
            equations: Vec::new(),
        },
    );
    m
}

/// `.frd` with the expansion log only.
fn from_log(job: &str) -> Results {
    let log = read(job, "12d");
    read_frd(
        &read(job, "frd"),
        &Context {
            model: None,
            expansion_log: Some(&log),
        },
    )
    .unwrap()
    .0
}

fn job(name: &str, model: Option<&Model>) -> (Results, Vec<String>) {
    read_job(fixtures().join(case(name)).join("calculix"), name, model).unwrap()
}

fn at(set: &ResultSet, name: &str, node: u32) -> f64 {
    let vector = set
        .vector(name)
        .unwrap_or_else(|| panic!("no vector {name}"));
    vector
        .get(node)
        .unwrap_or_else(|| panic!("{name}: no node {node}"))
}

fn near(got: f64, want: f64, relative: f64) {
    assert!(
        (got - want).abs() <= relative * want.abs(),
        "got {got}, want {want} within {relative}"
    );
}

fn mode(set: &ResultSet) -> (u32, f64, f64) {
    match set.kind {
        ResultKind::Mode {
            index,
            frequency_hz,
            eigenvalue,
        } => (index, frequency_hz, eigenvalue),
        _ => panic!("not a mode: {:?}", set.kind),
    }
}

// The .frd holds 6 significant digits, so a few 1e-6 is the rounding floor for
// values read from it; 1e-5 leaves no room for any averaging error.

#[test]
fn beam_tip_from_expanded_frd() {
    let r = from_log("beam_cantilever");
    near(at(&r.sets[0], names::T3, 11), -1.485469, 1e-5);
    assert_eq!(
        r.sets[0].vector(names::T3).unwrap().ids,
        (1..=11).collect::<Vec<_>>()
    );
}

#[test]
fn readme_numbers() {
    // The README quotes 6 decimals, hence 5e-5 on the smallest value.
    for (name, node, uz) in [
        ("plate_cantilever_static", 22, -4.535163),
        ("plate_pressure_s8r", 41, -0.422428),
        ("solid_block", 55, -0.010511),
        ("solid_block_c3d8i", 55, -0.011916),
        ("solid_block_tet", 55, -0.012004),
    ] {
        near(at(&from_log(name).sets[0], names::T3, node), uz, 5e-5);
        near(
            at(&job(name, Some(&model(name))).0.sets[0], names::T3, node),
            uz,
            5e-5,
        );
    }
    for (name, f1) in [
        ("plate_cantilever_modes", 43.030),
        ("plate_pressure_s8r_modes", 246.01),
        ("beam_cantilever_modes", 16.746),
    ] {
        let (r, w) = job(name, Some(&model(name)));
        assert_eq!(w, Vec::<String>::new());
        let (index, hz, eigenvalue) = mode(&r.sets[0]);
        assert_eq!(index, 1);
        near(hz, f1, 5e-5);
        near(eigenvalue, (std::f64::consts::TAU * hz).powi(2), 1e-5);
        assert_eq!(
            r.sets.iter().map(|s| mode(s).0).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6]
        );
    }
    let (r, _) = job(
        "plate_cantilever_buckling",
        Some(&model("plate_cantilever_buckling")),
    );
    assert_eq!(r.sets.len(), 4);
    assert_eq!(r.sets[0].kind, ResultKind::Static);
    match r.sets[1].kind {
        ResultKind::Buckling { index, factor } => {
            assert_eq!(index, 1);
            near(factor, 360.21, 2e-5);
        }
        ref k => panic!("{k:?}"),
    }
    // The buckled shape bends in Z; the preload only compresses.
    assert!(at(&r.sets[1], names::T3, 22).abs() > 100.0 * at(&r.sets[0], names::T3, 22).abs());
}

#[test]
fn values_read_by_eye_from_the_frd() {
    // plate_cantilever_static.frd: original node 12 is expanded nodes 67 (-Z) and 69 (+Z).
    // STRESS SXX is -7.44868E+01 at 67 and 7.44868E+01 at 69; FORC F3 is 2.74830E+01 at each.
    let m = model("plate_cantilever_static");
    let log = read("plate_cantilever_static", "12d");
    let ctx = Context {
        model: Some(&m),
        expansion_log: Some(&log),
    };
    let r = read_frd(&read("plate_cantilever_static", "frd"), &ctx)
        .unwrap()
        .0;
    assert_eq!(at(&r.sets[0], "Plate Bot Global XX Stress", 12), -74.4868);
    assert_eq!(at(&r.sets[0], "Plate Top Global XX Stress", 12), 74.4868);
    near(at(&r.sets[0], names::CF3, 12), 2.0 * 27.4830, 1e-12);
}

/// The vectors whose names contain `part` agree to `tolerance` times the peak
/// among them (so a component that is pure round-off is judged by its group).
fn assert_same(a: &ResultSet, b: &ResultSet, part: &str, tolerance: f64) {
    let group: Vec<&OutputVector> = a.vectors.iter().filter(|v| v.name.contains(part)).collect();
    assert!(!group.is_empty());
    let scale = group
        .iter()
        .flat_map(|v| &v.values)
        .fold(0.0f64, |m, x| m.max(x.abs()));
    for v in group {
        let other = b
            .vector(&v.name)
            .unwrap_or_else(|| panic!("missing {}", v.name));
        assert_eq!(v.ids, other.ids, "{}", v.name);
        for (x, y) in v.values.iter().zip(&other.values) {
            assert!((x - y).abs() <= tolerance * scale, "{}: {x} vs {y}", v.name);
        }
    }
}

#[test]
fn expanded_and_2d_output_agree() {
    let full = from_log("plate_cantilever_static");
    let flat = read_frd(
        &read("plate_cantilever_static_2d", "frd"),
        &Context::default(),
    )
    .unwrap()
    .0;
    // 2e-5 of the peak: the 6-digit rounding of the .frd, summed for forces.
    assert_same(&full.sets[0], &flat.sets[0], "Translation", 2e-5);
    // Expanded nodes carry equal and opposite pairs of about 800 N that cancel
    // to reactions of tens of newtons, so forces get a looser bound.
    assert_same(&full.sets[0], &flat.sets[0], "Nodal Force", 1e-4);
    assert_eq!(flat.sets[0].vector(names::T1).unwrap().ids.len(), 33);
    // 2D output has no surface stresses, only the through-thickness average.
    assert!(flat.sets[0].vector("Plate Top VonMises Stress").is_none());
    let mid = at(&flat.sets[0], "Plate Mid Global ZX Stress", 12);
    let top = at(&full.sets[0], "Plate Top Global ZX Stress", 12);
    near(mid, top, 1e-5);
}

#[test]
fn model_route_matches_log_route() {
    for name in [
        "beam_cantilever",
        "mixed_static",
        "plate_cantilever_static",
        "plate_cantilever_s8r_static",
        "plate_pressure",
        "plate_pressure_s8r",
    ] {
        let m = model(name);
        let frd = read(name, "frd");
        let log = read(name, "12d");
        let exact = read_frd(
            &frd,
            &Context {
                model: Some(&m),
                expansion_log: Some(&log),
            },
        )
        .unwrap()
        .0;
        let guessed = read_frd(
            &frd,
            &Context {
                model: Some(&m),
                expansion_log: None,
            },
        )
        .unwrap()
        .0;
        assert_eq!(
            exact.sets[0].vectors.len(),
            guessed.sets[0].vectors.len(),
            "{name}"
        );
        for v in &exact.sets[0].vectors {
            assert_same(&exact.sets[0], &guessed.sets[0], &v.name, 1e-12);
        }
    }
}

#[test]
fn shell_stress_at_clamp_matches_beam_theory() {
    let m = model("plate_cantilever_static");
    let (r, _) = job("plate_cantilever_static", Some(&m));
    let s = &r.sets[0];
    let theory = 6.0 * 10.0 * 200.0 / (40.0 * 2.0 * 2.0); // 75 MPa
                                                          // The full clamp also stops lateral contraction, so there sigma_y is about
                                                          // nu * sigma_x (not 0 as in a beam) and von Mises drops to
                                                          // sqrt(1 - nu + nu^2) = 0.89 of the bending stress. The centre node is within
                                                          // 15 % of the beam value (66 MPa); the two corners (63 MPa, -16 %) are
                                                          // checked against the clamped-edge value, and their axial stress against
                                                          // the beam value.
    let clamped_von_mises = theory * (1.0f64 - 0.3 + 0.09).sqrt();
    for face in ["Top", "Bot"] {
        near(
            at(s, &names::plate(face, names::VON_MISES_STRESS), 12),
            theory,
            0.15,
        );
        for node in [1, 12, 23] {
            near(
                at(s, &names::plate(face, names::VON_MISES_STRESS), node),
                clamped_von_mises,
                0.10,
            );
        }
    }
    for node in [1, 12, 23] {
        // Load toward -Z: the +Z face is in tension.
        near(at(s, "Plate Top Global XX Stress", node), theory, 0.15);
        near(at(s, "Plate Bot Global XX Stress", node), -theory, 0.15);
        near(
            at(s, &names::plate("Top", names::MAJOR_PRINCIPAL_STRESS), node),
            theory,
            0.15,
        );
    }
    // Mid span, x = 100: 6 F (L - x) / (b t^2), a plain uniaxial state.
    near(at(s, "Plate Top Global XX Stress", 17), theory / 2.0, 0.05);
    near(
        at(s, &names::plate("Top", names::VON_MISES_STRESS), 17),
        theory / 2.0,
        0.05,
    );
    assert!(s.vector("Plate Top X Normal Stress").is_none());
}

#[test]
fn constraint_forces_are_summed_over_expanded_nodes() {
    let name = "mixed_static";
    let m = model(name);
    let log = read(name, "12d");
    let frd_only = read_frd(
        &read(name, "frd"),
        &Context {
            model: Some(&m),
            expansion_log: Some(&log),
        },
    )
    .unwrap()
    .0;
    let dat = read_dat(&read(name, "dat")).unwrap();
    // Node 1 joins a beam and a truss through a knot.
    for &(node, f) in &dat.forces[0].rows {
        for (k, label) in [names::CF1, names::CF2, names::CF3].into_iter().enumerate() {
            assert!(
                (at(&frd_only.sets[0], label, node) - f[k]).abs() < 1e-4,
                "node {node}"
            );
        }
    }
    assert_eq!(at(&frd_only.sets[0], names::CF3, 11), 0.0);
    near(dat.total_forces[0].force[2], 104.597, 1e-5);
    // Without constraint information the vectors do not claim to be reactions.
    assert!(from_log(name).sets[0].vector(names::CF1).is_none());
}

#[test]
fn dat_supplies_nodes_the_frd_lacks() {
    let m = model("mixed_static");
    let (r, warnings) = job("mixed_static", Some(&m));
    assert_eq!(warnings, Vec::<String>::new());
    let s = &r.sets[0];
    // README values; 20 is a rigid body and 30 a coupling reference node.
    for (node, uz) in [
        (15, -6.69e-4),
        (16, -6.91e-4),
        (20, -8.34e-5),
        (30, -4.62e-5),
    ] {
        near(at(s, names::T3, node), uz, 2e-3);
    }
    // The .frd average and the printed value agree where both exist.
    let log = read("mixed_static", "12d");
    let ctx = Context {
        model: Some(&m),
        expansion_log: Some(&log),
    };
    let averaged = read_frd(&read("mixed_static", "frd"), &ctx).unwrap().0;
    let t3 = averaged.sets[0].vector(names::T3).unwrap();
    assert!(t3.get(20).is_none());
    for (&node, &v) in t3.ids.iter().zip(&t3.values) {
        assert!(
            (v - at(s, names::T3, node)).abs() < 2e-6,
            "node {node}: {v}"
        );
    }
}

fn tensors(prefix: &str, what: &str, shear: &str) -> Vec<String> {
    ["X Normal", "Y Normal", "Z Normal"]
        .map(String::from)
        .into_iter()
        .chain(["XY", "YZ", "ZX"].map(|p| format!("{p} {shear}")))
        .chain(["VonMises", "MajorPrn", "MinorPrn"].map(String::from))
        .map(|c| format!("{prefix} {c} {what}"))
        .collect()
}

fn plate(face: &str, what: &str) -> Vec<String> {
    ["XX", "YY", "ZZ", "XY", "YZ", "ZX"]
        .map(|c| format!("Global {c}"))
        .into_iter()
        .chain(["VonMises", "MajorPrn", "MinorPrn"].map(String::from))
        .map(|c| format!("Plate {face} {c} {what}"))
        .collect()
}

#[test]
fn every_fixture_has_its_sets_and_vectors() {
    let solid: Vec<String> = [
        tensors("Solid", "Stress", "Shear"),
        tensors("Solid", "Strain", "Tensor Shear"),
    ]
    .concat();
    let shell: Vec<String> = ["Stress", "Strain"]
        .iter()
        .flat_map(|w| [plate("Top", w), plate("Bot", w)].concat())
        .collect();
    let beam: Vec<String> = ["Stress", "Strain"]
        .iter()
        .flat_map(|w| {
            ["VonMises", "MajorPrn", "MinorPrn"].map(|c| format!("Beam Section Extreme {c} {w}"))
        })
        .collect();
    let common: Vec<String> = [
        names::T1,
        names::T2,
        names::T3,
        names::T_TOTAL,
        names::CF1,
        names::CF2,
        names::CF3,
        names::CF_TOTAL,
    ]
    .into_iter()
    .chain(["Stress Error Estimate (%)"])
    .map(String::from)
    .collect();
    let mut seen = 0;
    for dir in std::fs::read_dir(fixtures())
        .unwrap()
        .flatten()
        // Trimmed output of the laminate plate has its own test, in
        // `crates/sf-solve/tests/laminate_plate.rs`.
        .filter(|e| e.path().join("calculix").is_dir() && e.file_name() != "laminate_plate")
    {
        for file in std::fs::read_dir(dir.path().join("calculix"))
            .unwrap()
            .flatten()
        {
            let path = file.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            if ext == "dat" {
                read_dat(&read(&name, "dat")).unwrap();
            }
            if let Some(stem) = name.strip_suffix(".stdout") {
                let status = job_status(&read(stem, "stdout.txt"), Some(0));
                assert!(status.ok && status.errors.is_empty(), "{stem}: {status:?}");
                assert_eq!(
                    status.warnings.len(),
                    usize::from(stem.starts_with("mixed")),
                    "{stem}"
                );
            }
            if ext != "frd" {
                continue;
            }
            seen += 1;
            read_frd(&read(&name, "frd"), &Context::default()).unwrap();
            let sets = if name.ends_with("buckling") {
                4
            } else if name.ends_with("modes") {
                6
            } else {
                1
            };
            if name == "beam_cantilever_secforc" {
                assert_eq!(job(&name, None).0.sets.len(), sets);
                continue;
            }
            let m = model(&name);
            let (r, warnings) = job(&name, Some(&m));
            assert_eq!(r.sets.len(), sets, "{name}");
            let mut want = common.clone();
            if name.starts_with("solid") {
                want.extend(solid.clone());
            } else if name.starts_with("beam") {
                want.extend(beam.clone());
            } else if name.ends_with("_2d") {
                want.extend(["Stress", "Strain"].iter().flat_map(|w| plate("Mid", w)));
            } else {
                want.extend(shell.clone());
                // Rotations of shell nodes, from the expanded solids.
                want.extend([names::R1, names::R2, names::R3, names::R_TOTAL].map(String::from));
                if name.starts_with("mixed") {
                    want.extend(beam.clone());
                }
            }
            want.sort();
            for set in &r.sets {
                let mut got: Vec<String> = set.vectors.iter().map(|v| v.name.clone()).collect();
                got.sort();
                assert_eq!(got, want, "{name} {}", set.title);
                for v in &set.vectors {
                    assert!(v.ids.windows(2).all(|w| w[0] < w[1]) && v.ids.len() == v.values.len());
                    assert!(
                        v.ids.iter().all(|i| m.nodes.contains_key(i)),
                        "{name} {}",
                        v.name
                    );
                    assert!(v.values.iter().all(|x| x.is_finite()), "{name} {}", v.name);
                }
            }
            assert_eq!(
                warnings.len(),
                usize::from(name.ends_with("_2d")),
                "{name}: {warnings:?}"
            );
        }
    }
    assert_eq!(seen, 23);
}

#[test]
fn dat_tables() {
    let dat = read_dat(&read("plate_cantilever_static", "dat")).unwrap();
    assert_eq!(dat.displacements[0].stamp.set, "NALL");
    assert_eq!(
        (
            dat.displacements[0].stamp.step,
            dat.displacements[0].stamp.time
        ),
        (1, 1.0)
    );
    assert_eq!(dat.displacements[0].rows.len(), 33);
    assert_eq!(dat.forces[0].stamp.set, "NFIX");
    near(dat.total_forces[0].force[2], 10.0, 1e-6);
    assert_eq!(dat.stresses[0].rows.len(), 160);
    assert_eq!(dat.stresses[0].rows[0].values[0], -40.94087);
    let dat = read_dat(&read("plate_cantilever_modes", "dat")).unwrap();
    assert_eq!(dat.eigenfrequencies.len(), 6);
    near(dat.eigenfrequencies[0].frequency_hz, 43.02996, 1e-7);
    near(dat.eigenfrequencies[0].eigenvalue, 73097.36, 1e-7);
    assert_eq!(dat.displacements.len(), 6);
    assert_eq!(dat.displacements[5].stamp.mode, Some(6));
    let dat = read_dat(&read("plate_cantilever_buckling", "dat")).unwrap();
    near(dat.buckling_factors[0].factor, 360.2063, 1e-7);
    assert_eq!(dat.buckling_factors.len(), 3);
    assert_eq!(dat.displacements.len(), 4);
    assert_eq!(dat.displacements[0].stamp.mode, None);
}

#[test]
fn section_forces_are_named_as_forces() {
    let dir = std::env::temp_dir().join(format!("sf-frd-secforc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for ext in ["frd", "dat", "12d"] {
        std::fs::write(
            dir.join(format!("b.{ext}")),
            read("beam_cantilever_secforc", ext),
        )
        .unwrap();
    }
    let deck = fixtures()
        .join("beam_cantilever")
        .join("beam_cantilever_secforc.inp");
    std::fs::copy(deck, dir.join("b.inp")).unwrap();
    let result = read_job(&dir, "b", None);
    std::fs::remove_dir_all(&dir).unwrap();
    let s = &result.unwrap().0.sets[0];
    near(at(s, "Beam Section Shear Force 1", 1), -99.996, 1e-6);
    near(
        at(s, "Beam Section Bending Moment Plane1", 1),
        -9.44895e4,
        1e-6,
    );
    assert!(s.vector("Beam Section Average VonMises Stress").is_none());
    assert!(s.vector("Beam Section Average Global XX Stress").is_none());
}

#[test]
fn fatal_console_text() {
    let text = " *WARNING in calinput. Card image cannot be interpreted:\n        *FOO\n\n \
                *ERROR in calinput: at least one fatal\n        error message while reading the input deck:\n        CalculiX stops.\n\n";
    let status = job_status(&format!("{text}{text}"), Some(201));
    assert!(!status.ok);
    assert_eq!(
        status.errors,
        ["*ERROR in calinput: at least one fatal error message while reading the input deck:"]
    );
    assert_eq!(
        status.warnings,
        ["*WARNING in calinput. Card image cannot be interpreted: *FOO"]
    );
    let missing = job_status(" *ERROR in readinput: cannot open file x.inp\n", Some(201));
    assert_eq!(
        missing.errors,
        ["*ERROR in readinput: cannot open file x.inp"]
    );
    assert!(!job_status("", None).ok);
    assert!(!job_status(" Job finished\n", Some(1)).ok);
    assert!(job_status(" Job finished\n", None).ok);
}

#[test]
fn damaged_input_does_not_panic() {
    assert!(read_frd("not a result file", &Context::default()).is_err());
    let frd = read("mixed_static", "frd");
    let dat = read("mixed_static", "dat");
    let log = read("mixed_static", "12d");
    let m = model("mixed_static");
    let ctx = Context {
        model: Some(&m),
        expansion_log: Some(&log),
    };
    for cut in (0..frd.len()).step_by(197) {
        let _ = read_frd(&frd[..cut], &ctx);
        let mut garbled = frd.clone();
        garbled.replace_range(cut..(cut + 3).min(frd.len()), "\u{e9}x");
        let _ = read_frd(&garbled, &ctx);
    }
    for cut in (0..dat.len()).step_by(23) {
        let _ = read_dat(&dat[..cut]);
    }
    for cut in (0..log.len()).step_by(29) {
        let _ = read_frd(
            &frd,
            &Context {
                model: None,
                expansion_log: Some(&log[..cut]),
            },
        );
    }
}

/// The blocks of the analysis types become named vectors.
#[test]
fn analysis_type_blocks_are_read() {
    let data = |name: &str| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(name);
        std::fs::read_to_string(path).unwrap()
    };
    let context = sf_frd::Context {
        model: None,
        expansion_log: None,
    };
    let read = |name: &str| sf_frd::read_frd(&data(name), &context).unwrap().0;
    let has = |r: &sf_model::Results, name: &str| r.sets.iter().any(|s| s.vector(name).is_some());
    let ssd = read("ssd.frd");
    assert!(ssd
        .sets
        .iter()
        .all(|s| matches!(s.kind, sf_model::ResultKind::Frequency { .. })));
    for suffix in ["", " (Imaginary)", " (Magnitude)", " (Phase)"] {
        assert!(has(&ssd, &format!("T1 Translation{suffix}")), "{suffix}");
    }
    let turned = ssd.sets[0].at_phase(90.0);
    assert!(turned.vector("T1 Translation").is_some());
    let heat = read("heattr.frd");
    assert!(heat.sets.len() > 1 && has(&heat, "Temperature"));
    assert!(has(&read("heat.frd"), "Total Heat Flux"));
    assert!(has(&read("plastic.frd"), "Equivalent Plastic Strain"));
}
