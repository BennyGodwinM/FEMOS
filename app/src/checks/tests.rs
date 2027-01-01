//! Hand-checkable cases for the strength checks, on real solver output where
//! there is some.

use super::calc::{Calculator, Output};
use super::*;
use sf_model::{MaterialData, Ply, PropertyData};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/plate_cantilever")
        .join(name)
}

fn plate() -> (Model, Results) {
    let model = sf_nastran::read_bdf_file(fixture("plate_cantilever_static.bdf"))
        .expect("deck")
        .model;
    let results =
        sf_f06::read_f06_file(fixture("mystran/plate_cantilever_static.F06"), Some(&model))
            .expect("f06")
            .0;
    (model, results)
}

fn deck(text: &str) -> Model {
    sf_nastran::read_bdf(text).expect("test deck").model
}

fn set_of(vectors: &[(&str, &[(u32, f64)])]) -> Results {
    let vectors = vectors
        .iter()
        .map(|(name, values)| OutputVector {
            name: (*name).to_string(),
            quantity: Quantity::Other,
            location: Location::Element,
            ids: values.iter().map(|v| v.0).collect(),
            values: values.iter().map(|v| v.1).collect(),
        })
        .collect();
    Results {
        sets: vec![ResultSet {
            title: "Test".into(),
            subcase: 1,
            kind: ResultKind::Static,
            vectors,
            provenance: None,
            grid_forces: Vec::new(),
        }],
    }
}

fn def(kind: CheckType, values: &[(&str, &str)]) -> CheckDef {
    let mut d = CheckDef::new(1, kind);
    for (k, v) in values {
        d.set(k, *v);
    }
    d
}

fn go(d: &CheckDef, m: &Model, r: &Results) -> Result<CheckResult, String> {
    run(d, m, r, &Progress::default())
}

fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1e-30), "{a} against {b}");
}

const ISO: &[(&str, &str)] = &[
    ("yield", "250"),
    ("check_ultimate", "no"),
    ("fs_yield", "1"),
    ("fitting", "1"),
    ("casting", "1"),
];

/// F06 element 1, fibre Z1: sx = -71.25, sy = -13.4151, txy = -3.71201, so
/// von Mises = sqrt(sx^2 - sx sy + sy^2 + 3 txy^2) = 65.894 and, against a
/// yield of 250 with all factors 1, MS = 250/65.894 - 1 = 2.794.
#[test]
fn isotropic_margin_at_the_root_is_the_hand_value() {
    let (model, results) = plate();
    let mut d = def(CheckType::Isotropic, ISO);
    d.selection = Selection::Elements(vec![1]);
    let r = go(&d, &model, &results).unwrap();
    let hand = 250.0
        / (71.25f64 * 71.25 - 71.25 * 13.4151 + 13.4151f64.powi(2) + 3.0 * 3.71201f64.powi(2))
            .sqrt()
        - 1.0;
    close(hand, 2.794, 1e-3);
    close(r.critical().unwrap().eval.margin, hand, 1e-4);

    // Over the whole plate the root governs.
    let all = go(&def(CheckType::Isotropic, ISO), &model, &results).unwrap();
    assert!(
        [1, 11].contains(&all.critical().unwrap().id),
        "{:?}",
        all.critical()
    );
    assert_eq!(all.outcomes.len(), 20);
    close(all.critical().unwrap().eval.margin, hand, 1e-3);
}

#[test]
fn isotropic_and_laminate_checks_run_on_calculix_results() {
    let (model, _) = plate();
    let results = sf_frd::read_job(fixture("calculix"), "plate_cantilever_static", Some(&model))
        .expect("frd")
        .0;
    let r = go(&def(CheckType::Isotropic, ISO), &model, &results).unwrap();
    assert_eq!(r.location, Location::Node);
    assert!(r.critical().unwrap().eval.margin > 0.0);

    let (laminated, _) = laminated_plate(&[0.0, 90.0]);
    // No shell resultants in CalculiX output: the strains come from the
    // displacements and the rotations the reader works out.
    let r = go(&def(CheckType::Laminate, LAMINATE), &laminated, &results).expect("laminate");
    assert_eq!(r.location, Location::Element);
    assert!(
        r.warnings.iter().any(|w| w.contains("nodal displacements")),
        "{:?}",
        r.warnings
    );
}

const LAMINATE: &[(&str, &str)] = &[
    ("fs", "1"),
    ("fitting", "1"),
    ("knockdown", "1"),
    ("ils_allowable", "50"),
];

/// The plate with its 2 mm shell property replaced by a laminate of equal plies.
fn laminated_plate(angles: &[f64]) -> (Model, Results) {
    let (mut model, results) = plate();
    let mut material = model.materials.values().next().expect("material").clone();
    material.id = 100;
    material.data = MaterialData::Orthotropic2d {
        e1: 210000.0,
        e2: 210000.0,
        nu12: 0.3,
        g12: 210000.0 / 2.6,
        g1z: 210000.0 / 2.6,
        g2z: 210000.0 / 2.6,
        rho: 0.0,
        alpha: [0.0; 2],
        tref: 0.0,
        allowables: [500.0, 400.0, 300.0, 350.0, 100.0],
        ge: 0.0,
    };
    model.materials.insert(100, material);
    let t = 2.0 / angles.len() as f64;
    model.properties.get_mut(&1).expect("property").data = PropertyData::Laminate {
        plies: angles
            .iter()
            .map(|&angle| Ply {
                mid: 100,
                thickness: t,
                angle,
                output: true,
            })
            .collect(),
        z0: None,
        nsm: 0.0,
        allowable_shear: 0.0,
        failure_theory: String::new(),
        tref: 0.0,
        ge: 0.0,
        layup: String::new(),
    };
    (model, results)
}

fn list(trail: &Trail, label: &str) -> Vec<f64> {
    let step = trail
        .0
        .iter()
        .find(|s| s.label == label)
        .unwrap_or_else(|| panic!("no '{label}' in {trail:?}"));
    match &step.value {
        Value::Text(t) => t.split(", ").map(|x| x.parse().unwrap()).collect(),
        other => panic!("{other:?}"),
    }
}

/// Root element: MYSTRAN prints Mx = -47.5 where the +z face is in tension
/// (tip load is -Z), so +z stress is +6M/t^2 = +71.25.
#[test]
fn laminate_stresses_match_the_crate_and_the_top_face_is_in_tension() {
    let (model, results) = laminated_plate(&[0.0]);
    let mut d = def(CheckType::Laminate, LAMINATE);
    d.selection = Selection::Elements(vec![1]);
    let r = go(&d, &model, &results).unwrap();
    close(
        list(&r.trail, "M in laminate axes, +z tension convention")[0],
        47.5,
        1e-6,
    );
    let set = &results.sets[0];
    let read = |names: [&str; 3]| names.map(|n| set.vector(n).and_then(|v| v.get(1)).unwrap());
    let n = read([
        "Plate X Membrane Force",
        "Plate Y Membrane Force",
        "Plate XY Membrane Force",
    ]);
    let m = read(["Plate X Moment", "Plate Y Moment", "Plate XY Moment"]);
    let PropertyData::Laminate { .. } = &model.properties[&1].data else {
        panic!()
    };
    let materials = |mid: u32| model.materials.get(&mid).map(|x| &x.data);
    let lam = sf_laminate::laminate_from_property(
        &model.properties[&1].data,
        materials,
        &Default::default(),
    )
    .unwrap();
    let direct = sf_laminate::recover_from_resultants(&lam, n, m.map(|v| -v), 0.0).unwrap();
    let top = direct.plies[0]
        .points
        .iter()
        .find(|p| p.location == sf_laminate::PlyLocation::Top)
        .unwrap();
    close(top.stress_12[0], 71.25, 1e-4);
    // The critical point is a face; its stresses are the direct ones.
    let shown = list(&r.trail, "Ply 1 stress 1, 2, 12");
    let index = r.critical().unwrap().eval.index;
    assert!(
        direct.plies[0]
            .points
            .iter()
            .any(|p| (p.stress_12[0] - shown[0]).abs() < 1e-3),
        "{shown:?}"
    );
    assert!(index > 0.0);
    // Max stress: tension on top is 71.25/500, compression below 71.25/400.
    close(index, 71.25 / 400.0, 1e-4);
    assert_eq!(r.critical().unwrap().eval.place, "Ply bottom");
    assert!(shown[0] < 0.0);

    // With the other convention asked for, the faces change over.
    d.set("moment_sign", laminate::MOMENT_SIGNS[1]);
    let flipped = go(&d, &model, &results).unwrap();
    assert_eq!(flipped.critical().unwrap().eval.place, "Ply top");
    close(flipped.critical().unwrap().eval.index, 71.25 / 400.0, 1e-4);
    d.set("moment_sign", laminate::MOMENT_SIGNS[2]);
    assert_eq!(
        go(&d, &model, &results)
            .unwrap()
            .critical()
            .unwrap()
            .eval
            .place,
        "Ply bottom"
    );

    // A cross-ply: the first ply failure equals the crate's.
    let (model, results) = laminated_plate(&[0.0, 90.0, 90.0, 0.0]);
    let r = go(&d, &model, &results).unwrap();
    let materials = |mid: u32| model.materials.get(&mid).map(|x| &x.data);
    let lam = sf_laminate::laminate_from_property(
        &model.properties[&1].data,
        materials,
        &Default::default(),
    )
    .unwrap();
    let direct = sf_laminate::recover_from_resultants(&lam, n, m.map(|v| -v), 0.0).unwrap();
    let strength = sf_laminate::check_recovery(
        &lam,
        &direct,
        &sf_laminate::FailureSettings::new(sf_laminate::Criterion::MaxStress),
    )
    .unwrap();
    close(r.critical().unwrap().eval.margin, strength.margin, 1e-9);
    assert_eq!(
        r.critical().unwrap().eval.ply as usize,
        strength.critical_ply + 1
    );
}

#[test]
fn a_missing_allowable_stops_the_run_and_is_named() {
    let (model, results) = plate();
    let why = go(&def(CheckType::Isotropic, &ISO[1..]), &model, &results).unwrap_err();
    assert!(why.contains("Yield strength is required"), "{why}");
    let mut no_factor = def(CheckType::Isotropic, ISO);
    no_factor.values.remove("fitting");
    assert!(go(&no_factor, &model, &results)
        .unwrap_err()
        .contains("Fitting factor"));
    // The material has no tension allowable either.
    let mut ultimate = def(CheckType::Isotropic, ISO);
    ultimate
        .set("check_ultimate", "yes")
        .set("fs_ultimate", "1.5");
    assert!(go(&ultimate, &model, &results)
        .unwrap_err()
        .contains("Ultimate strength is missing"));

    let (mut laminated, results) = laminated_plate(&[0.0]);
    if let Some(MaterialData::Orthotropic2d { allowables, .. }) =
        laminated.materials.get_mut(&100).map(|m| &mut m.data)
    {
        allowables[0] = 0.0;
    }
    let why = go(&def(CheckType::Laminate, LAMINATE), &laminated, &results).unwrap_err();
    assert!(why.contains("Xt") && why.contains("missing"), "{why}");
}

fn square_panel() -> Model {
    deck("BEGIN BULK\nGRID,1,,0.,0.,0.\nGRID,2,,100.,0.,0.\nGRID,3,,100.,100.,0.\nGRID,4,,0.,100.,0.\nCQUAD4,1,1,1,2,3,4\nPSHELL,1,1,1.0\nMAT1,1,70000.,,0.3\nENDDATA\n")
}

fn forces(nx: f64, ny: f64, nxy: f64) -> Results {
    set_of(&[
        ("Plate X Membrane Force", &[(1, nx)]),
        ("Plate Y Membrane Force", &[(1, ny)]),
        ("Plate XY Membrane Force", &[(1, nxy)]),
    ])
}

/// Ncr = 4 pi^2 D / b^2 for a simply supported square plate in compression.
#[test]
fn simply_supported_panel_buckles_at_k_equal_four() {
    let model = square_panel();
    let d = def(CheckType::Buckling, &[("fs", "1"), ("fitting", "1")]);
    let r = go(&d, &model, &forces(-10.0, 0.0, 0.0)).unwrap();
    let stiffness = 70000.0 / (12.0 * (1.0 - 0.09));
    let ncr = 4.0 * std::f64::consts::PI.powi(2) * stiffness / 1e4;
    close(r.critical().unwrap().eval.margin, ncr / 10.0 - 1.0, 1e-9);
    assert_eq!(r.critical().unwrap().eval.mode, "Compression buckling");
    close(r.trail.get("a (along panel x)").unwrap(), 100.0, 1e-12);

    // Tension does not buckle.
    let tension = go(&d, &model, &forces(10.0, 0.0, 0.0)).unwrap();
    assert_eq!(tension.critical().unwrap().eval.margin, f64::INFINITY);
    // Simply supported in shear: ks = 9.34 for a square plate.
    let shear = go(&d, &model, &forces(0.0, 0.0, 5.0)).unwrap();
    close(
        shear.critical().unwrap().eval.margin,
        9.34 * ncr / 4.0 / 5.0 - 1.0,
        2e-3,
    );
    // Clamped edges go to Rayleigh-Ritz and are stronger.
    let mut clamped = d.clone();
    for key in ["edge_x0", "edge_x1", "edge_y0", "edge_y1"] {
        clamped.set(key, "Clamped");
    }
    let c = go(&clamped, &model, &forces(-10.0, 0.0, 0.0)).unwrap();
    // Known coefficient for a clamped square plate in uniaxial compression: 10.07.
    close(
        c.critical().unwrap().eval.margin + 1.0,
        10.07 / 4.0 * ncr / 10.0,
        5e-3,
    );
}

#[test]
fn unconservative_methods_carry_their_warnings() {
    let model = square_panel();
    let mut d = def(
        CheckType::Buckling,
        &[
            ("fs", "1"),
            ("fitting", "1"),
            ("reduction", "Long flange, clamped"),
        ],
    );
    d.set("yield", "300")
        .set("ro_n", "10")
        .set("bending_stress", "20")
        .set("bending_k", "23.9")
        .set("q", "2");
    let r = go(&d, &model, &forces(-10.0, 0.0, 5.0)).unwrap();
    assert!(
        r.warnings
            .iter()
            .any(|w| w == buckling::CLAMPED_FLANGE_WARNING),
        "{:?}",
        r.warnings
    );
    assert!(
        r.warnings
            .iter()
            .any(|w| w == buckling::BENDING_SHEAR_WARNING),
        "{:?}",
        r.warnings
    );
    let html = report::html(
        "t",
        "s",
        &model,
        &Default::default(),
        &[report::Entry {
            def: &d,
            result: Ok(&r),
        }],
    );
    assert!(html.contains("UNCONSERVATIVE"));
    assert!(html.contains("## 5."));

    // Where the results came from is in the header of the report.
    let results = sf_model::Results {
        sets: vec![sf_model::ResultSet {
            title: "run".into(),
            subcase: 1,
            kind: sf_model::ResultKind::Static,
            vectors: Vec::new(),
            provenance: Some(sf_model::Provenance {
                solver: "CalculiX".into(),
                deck: "C:/jobs/a.inp".into(),
                solved_as_quadratic: true,
                ..Default::default()
            }),
            grid_forces: Vec::new(),
        }],
    };
    let mut used = r.clone();
    used.sets = vec![(1, "run".into()), (2, "imported".into())];
    let entry = report::Entry {
        def: &d,
        result: Ok(&used),
    };
    let html = report::html("t", "s", &model, &results, &[entry]);
    for text in [
        "Results used",
        "CalculiX",
        "C:/jobs/a.inp",
        "solved as quadratic",
        "No record of the run",
    ] {
        assert!(html.contains(text), "{text}");
    }
}

fn bushes() -> Model {
    deck("BEGIN BULK\nGRID,1,,-10.,0.,0.\nGRID,2,,-10.,0.,0.\nGRID,3,,10.,0.,0.\nGRID,4,,10.,0.,0.\nCBUSH,1,1,1,2,0.,1.,0.\nCBUSH,2,1,3,4,0.,1.,0.\nPBUSH,1,K,1.+4,1.+4,1.+4\nENDDATA\n")
}

const FASTENER: &[(&str, &str)] = &[
    ("shear_allow", "1000"),
    ("tension_allow", "2000"),
    ("fs", "1.5"),
    ("fitting", "1"),
    ("pull_through", "1600"),
];

/// V = 500, T = 800, factor 1.5: Rs = 0.75, Rt = 0.6, Rs^2 + Rt^2 = 0.9225.
#[test]
fn fastener_interaction_is_the_hand_value() {
    let model = bushes();
    let results = set_of(&[
        ("Bush X Force", &[(1, 800.0), (2, 0.0)]),
        ("Bush Y Force", &[(1, 300.0), (2, 0.0)]),
        ("Bush Z Force", &[(1, 400.0), (2, 0.0)]),
    ]);
    let r = go(&def(CheckType::Fastener, FASTENER), &model, &results).unwrap();
    let c = r.critical().unwrap();
    assert_eq!(c.id, 1);
    close(c.eval.margin, 1.0 / 0.9225f64.sqrt() - 1.0, 1e-12);
    close(
        r.trail.get("Interaction Rs^m + Rt^n").unwrap(),
        0.9225,
        1e-12,
    );

    // Bearing: 500 / (4.8 * 2) = 52.083, factored 78.125.
    let mut b = def(CheckType::Fastener, FASTENER);
    b.set("bearing", "yes")
        .set("diameter", "4.8")
        .set("thickness", "2")
        .set("bearing_allow", "80");
    let r = go(&b, &model, &results).unwrap();
    close(
        r.critical().unwrap().eval.margin,
        80.0 / 78.125 - 1.0,
        1e-12,
    );
    assert_eq!(r.critical().unwrap().eval.mode, "Bearing");
}

/// Two fasteners share any in-plane load statically, so redistribution with the
/// axis along Z gives back the element forces.
#[test]
fn a_two_bolt_group_returns_its_own_forces() {
    let model = bushes();
    let results = set_of(&[
        ("Bush X Force", &[(1, 0.0), (2, 0.0)]),
        ("Bush Y Force", &[(1, 100.0), (2, 300.0)]),
        ("Bush Z Force", &[(1, 0.0), (2, 0.0)]),
    ]);
    let mut d = def(CheckType::Fastener, FASTENER);
    d.set("axis", "Z")
        .set("loads", "Group total redistributed (rigid plate)");
    let r = go(&d, &model, &results).unwrap();
    close(r.trail.get("Shear resultant").unwrap(), 300.0, 1e-9);
}

fn calculate(c: Calculator, changes: &[(&str, &str)]) -> Output {
    let mut values: BTreeMap<String, String> = c
        .example()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    values.extend(changes.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    c.run(&values).unwrap_or_else(|e| panic!("{c:?}: {e}"))
}

fn text(o: &Output, label_starts: &str) -> String {
    o.steps
        .0
        .iter()
        .find_map(|s| match &s.value {
            Value::Text(t) if s.label.starts_with(label_starts) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no '{label_starts}' in {:?}", o.steps))
}

/// The prefilled constants are the crate's, per joint type, and can be edited.
#[test]
fn huth_constants_follow_the_joint_type() {
    let c = Calculator::Flexibility;
    let mut values: BTreeMap<String, String> = c
        .example()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let shown = |values: &BTreeMap<String, String>, key: &str| {
        let f = c.fields(values).into_iter().find(|f| f.key == key).unwrap();
        values
            .get(key)
            .cloned()
            .unwrap_or_else(|| f.default.into_owned())
            .parse::<f64>()
            .unwrap()
    };
    assert_eq!(
        (shown(&values, "huth_a"), shown(&values, "huth_b")),
        (2.0 / 3.0, 3.0)
    );
    c.set(&mut values, "huth_a".into(), "0.5".into());
    assert_eq!(shown(&values, "huth_a"), 0.5);
    c.set(&mut values, "huth_joint".into(), "Riveted metallic".into());
    assert_eq!(
        (shown(&values, "huth_a"), shown(&values, "huth_b")),
        (0.4, 2.2)
    );
    close(
        c.run(&values)
            .unwrap()
            .steps
            .get("Shear compliance")
            .unwrap(),
        2.857e-5,
        2e-3,
    );
    c.set(
        &mut values,
        "huth_joint".into(),
        "Bolted graphite/epoxy".into(),
    );
    assert_eq!(
        (shown(&values, "huth_a"), shown(&values, "huth_b")),
        (2.0 / 3.0, 4.2)
    );
    close(
        c.run(&values)
            .unwrap()
            .steps
            .get("Shear compliance")
            .unwrap(),
        4.319e-5,
        2e-3,
    );
}

/// One value from each crate's own tests.
#[test]
fn every_calculator_reproduces_its_crate() {
    let o = calculate(Calculator::Flexibility, &[]);
    close(o.steps.get("Shear compliance").unwrap(), 3.085e-5, 2e-3);
    assert_eq!(o.warnings, [super::calc::FLEXIBILITY_NOTE]);
    for (method, value) in [
        ("Swift (Douglas)", 2.058e-5),
        ("Tate-Rosenfeld", 2.616e-5),
        ("Boeing", 2.404e-5),
        ("Grumman", 5.298e-5),
    ] {
        close(
            calculate(Calculator::Flexibility, &[("method", method)])
                .steps
                .get("Shear compliance")
                .unwrap(),
            value,
            2e-3,
        );
    }
    let o = calculate(Calculator::Bonded, &[]);
    close(
        o.steps.get("Peak shear stress").unwrap(),
        30.888210657126,
        1e-9,
    );
    close(
        calculate(Calculator::Crippling, &[("cutoff", "1")])
            .steps
            .get("Crippling stress")
            .unwrap(),
        196.77,
        1e-4,
    );
    close(
        calculate(
            Calculator::Crippling,
            &[("method", "Needham (angle)"), ("a", "25"), ("b", "25")],
        )
        .steps
        .get("Crippling stress")
        .unwrap(),
        215.79,
        1e-4,
    );
    close(
        calculate(Calculator::Column, &[])
            .steps
            .get("Allowable column stress")
            .unwrap(),
        329.638,
        1e-5,
    );
    let o = calculate(Calculator::RambergOsgood, &[]);
    close(
        o.steps.get("Total strain").unwrap(),
        450.0 / 72000.0 + 0.002,
        1e-9,
    );
    let o = calculate(Calculator::Sandwich, &[("ez", "300")]);
    let wrinkling = text(&o, "Wrinkling face 1");
    let allowable = 0.82 * (300.0f64 * 70000.0 * 0.5 / 12.0).sqrt();
    assert!(
        wrinkling.contains(&format_number(allowable)),
        "{wrinkling} should hold {}",
        format_number(allowable)
    );
    close(
        calculate(Calculator::Notched, &[])
            .steps
            .get("Notched strength")
            .unwrap(),
        341.7,
        2e-4,
    );
    // ASTM E1049 history: one full cycle and half cycles of ranges 3, 4, 6, 8, 9.
    let o = calculate(Calculator::Fatigue, &[]);
    assert!(
        o.steps.0.iter().any(|s| s.label == "9, 0.5, 0.5"),
        "{:?}",
        o.steps
    );
    let o = calculate(
        Calculator::Fatigue,
        &[("history", "200 -200"), ("counting", "Repeating history")],
    );
    close(
        o.steps.get("Histories to failure").unwrap(),
        0.5 * 4.5f64.powi(10),
        1e-9,
    );
    close(
        calculate(Calculator::CrackGrowth, &[])
            .steps
            .get("Cycles")
            .unwrap(),
        776_636.0,
        2e-3,
    );
    // Blank forms refuse by name.
    for c in Calculator::ALL {
        let why = c.run(&BTreeMap::new()).unwrap_err();
        assert!(why.contains("required"), "{c:?}: {why}");
    }
}

#[test]
fn stiffness_is_written_to_a_bush_property() {
    let mut model = bushes();
    super::calc::write_stiffness(&mut model, 1, 2, 2.5e4).unwrap();
    let PropertyData::Bush { k, .. } = &model.properties[&1].data else {
        panic!()
    };
    assert_eq!([k[0], k[1], k[2]], [2.5e4, 2.5e4, 1e4]);
    assert!(super::calc::write_stiffness(&mut model, 9, 0, 1.0).is_err());
}

#[test]
fn entities_without_results_are_reported_not_fatal() {
    let (model, mut results) = plate();
    for v in &mut results.sets[0].vectors {
        if let Some(i) = v
            .ids
            .iter()
            .position(|&i| i == 5)
            .filter(|_| v.location == Location::Element)
        {
            v.values[i] = f64::NAN;
        }
        if let Some(i) = v
            .ids
            .iter()
            .position(|&i| i == 6)
            .filter(|_| v.location == Location::Element)
        {
            v.ids.remove(i);
            v.values.remove(i);
        }
    }
    let r = go(&def(CheckType::Isotropic, ISO), &model, &results).unwrap();
    assert_eq!(r.outcomes.len(), 18);
    assert_eq!(r.skipped_count, 2);
    assert!(
        r.skipped.iter().any(|s| s.0 == 5 && s.1.contains("finite")),
        "{:?}",
        r.skipped
    );
}

#[test]
fn derived_sets_replace_themselves_and_are_not_inputs() {
    let (model, mut results) = plate();
    let d = def(CheckType::Isotropic, ISO);
    let r = go(&d, &model, &results).unwrap();
    assert_eq!(apply(&mut results, &r), 2);
    assert_eq!(apply(&mut results, &r), 2);
    assert_eq!(results.sets.len(), 2);
    assert!(is_derived(&results.sets[1]) && !is_derived(&results.sets[0]));
    assert!(results.sets[1].vector(MARGIN).is_some());
    assert_eq!(go(&d, &model, &results).unwrap().sets.len(), 1);
    assert_eq!(derived_set(&results, 1), Some(2));
    assert_eq!(derived_set(&results, 2), None);
}

#[test]
fn ids_and_csv_are_guarded() {
    assert_eq!(parse_ids("1, 4-6 9").unwrap(), vec![1, 4, 5, 6, 9]);
    assert!(
        parse_ids("6-4").is_err() && parse_ids("x").is_err() && parse_ids("0-4000000000").is_err()
    );
    let mut d = def(CheckType::Isotropic, ISO);
    d.name = "=cmd|' /c calc'!A1".into();
    let csv = report::csv(&[report::Entry {
        def: &d,
        result: Err("no"),
    }]);
    assert!(csv.contains("\"'=cmd"), "{csv}");
    assert_eq!(
        report::escape("<a b=\"1\">&'"),
        "&lt;a b=&quot;1&quot;&gt;&amp;&#39;"
    );
}

/// Definitions survive save and open with their model, and are undoable.
#[test]
fn checks_are_saved_with_the_model_and_undone() {
    use crate::commands::{dispatch, Command};
    let dir = std::env::temp_dir().join(format!("femos-strength-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("plate.sfm");
    let mut s = crate::state::AppState::new(Default::default(), None);
    let (model, results) = plate();
    s.doc.model = model;
    s.doc.results = results;
    let id = crate::panes::strength::add(&mut s, CheckType::Isotropic);
    s.doc.edit_checks("values", None, |c| {
        for (k, v) in ISO {
            c[0].set(k, *v);
        }
    });
    let wanted = s.doc.checks.clone();
    s.doc.undo();
    assert!(s.doc.checks[0].values.is_empty());
    s.doc.redo();
    assert_eq!(s.doc.checks, wanted);

    crate::panes::strength::run(&mut s, &[id]);
    assert!(s.strength.answer(id).is_some_and(|a| a.is_ok()));
    assert_eq!(s.doc.results.sets.len(), 2);
    let report = dir.join("report.html");
    crate::panes::strength::export_report(&s, &report).unwrap();
    let page = std::fs::read_to_string(&report).unwrap();
    assert!(
        page.contains("Working for the critical entity") && page.contains("von Mises"),
        "report"
    );
    crate::panes::strength::export_report(&s, &report).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("report.html.bak")).unwrap(),
        page,
        "the replaced report is kept"
    );
    assert!(
        std::fs::read_to_string(dir.join("report.csv"))
            .unwrap()
            .lines()
            .count()
            == 2
    );

    dispatch(&mut s, Command::SaveAsPath(file.clone()));
    assert!(!s.doc.dirty());
    dispatch(&mut s, Command::New);
    assert!(s.doc.checks.is_empty());
    dispatch(&mut s, Command::OpenPath(file.clone()));
    assert_eq!(s.doc.checks, wanted);
    assert!(
        store::parse("{\"format\":\"femos-checks\",\"version\":99,\"checks\":[]}")
            .unwrap_err()
            .contains("newer")
    );
    assert!(store::parse("junk").is_err());
    // Written before the product was renamed.
    let old = "{\"format\":\"stressfield-checks\",\"version\":1,\"checks\":[]}";
    assert_eq!(store::parse(old), Ok(Vec::new()));
    assert!(store::text(&[]).is_ok_and(|t| t.contains("femos-checks")));
    let _ = std::fs::remove_dir_all(dir);
}

/// 100 000 elements run in seconds, report progress and can be cancelled.
#[test]
fn a_large_model_runs_and_cancels() {
    let (small, results) = plate();
    let mut model = small.clone();
    let template = small.elements[&1].clone();
    let count = 100_000u32;
    for id in 1..=count {
        let mut e = template.clone();
        e.id = id;
        model.elements.insert(id, e);
    }
    let mut big = results.clone();
    for v in &mut big.sets[0].vectors {
        if v.location == Location::Element {
            let first = v.get(1).unwrap_or(0.0);
            v.ids = (1..=count).collect();
            v.values = vec![first; count as usize];
        }
    }
    let d = def(CheckType::Isotropic, ISO);
    let progress = Progress::default();
    let start = std::time::Instant::now();
    let r = run(&d, &model, &big, &progress).unwrap();
    println!("100 000 elements in {:?}", start.elapsed());
    assert_eq!(r.outcomes.len(), count as usize);
    assert!((progress.fraction() - 1.0).abs() < 1e-6);
    progress.cancel.store(true, Ordering::Relaxed);
    assert_eq!(run(&d, &model, &big, &progress).unwrap_err(), "cancelled");
}

/// The two rules that used to be fixed: the default is what was fixed, and the
/// alternatives are the crates'.
#[test]
fn wrinkling_and_compressive_mean_are_inputs_with_the_old_rule_as_default() {
    let wrinkling = |changes: &[(&str, &str)], allowable: f64| {
        let o = calculate(Calculator::Sandwich, changes);
        let line = text(&o, "Wrinkling face 1");
        assert!(line.contains(&format_number(allowable)), "{line}");
    };
    let honeycomb = (70000.0f64 * 310.0 * 0.5 / 12.0).sqrt();
    wrinkling(&[], 0.82 * honeycomb);
    wrinkling(
        &[("wrinkle_honeycomb", "Rounded (k = 0.82)")],
        0.82 * honeycomb,
    );
    wrinkling(
        &[("wrinkle_honeycomb", "Theoretical (k = 0.816)")],
        (2.0f64 / 3.0).sqrt() * honeycomb,
    );
    let solid = (70000.0f64 * 310.0 * 140.0).cbrt();
    wrinkling(&[("cell", ""), ("gy", "140")], 0.5 * solid);
    for (choice, k) in [
        ("Hoff-Mautner design (k = 0.5)", 0.5),
        ("Allen (k = 0.78)", 0.78),
        ("Williams (k = 0.825)", 0.825),
        ("Hoff-Mautner theory (k = 0.91)", 0.91),
    ] {
        wrinkling(
            &[("cell", ""), ("gy", "140"), ("wrinkle_solid", choice)],
            k * solid,
        );
    }

    // Mean -100, amplitude 100, Goodman with Su = 400.
    let amplitude = |compressive: Option<&str>| {
        let mut changes = vec![
            ("history", "0 -200"),
            ("counting", "Repeating history"),
            ("mean", "Goodman"),
            ("strength", "400"),
        ];
        changes.extend(compressive.map(|c| ("compressive", c)));
        text(&calculate(Calculator::Fatigue, &changes), "200, -100, 1")
    };
    assert!(amplitude(None).starts_with("80,"), "{}", amplitude(None));
    assert_eq!(amplitude(None), amplitude(Some("Use the equation")));
    let ignored = amplitude(Some("Ignore (take as zero)"));
    assert!(ignored.starts_with("100,"), "{ignored}");
}
