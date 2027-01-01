//! OpenRadioss / OpenCourant against closed forms: the explicit solution of
//! the direct transient analysis, for each kind of load, element and setting
//! the translator writes. Recorded in `docs/BENCHMARKS.md`, "OpenRadioss".
//! Skipped, visibly, without a Starter under `solvers/openradioss`. Units: N,
//! mm, t, s. Run with `-- --nocapture` to see every value.
//!
//! The cases that settle to a static state (load ramped, mass damping at the
//! critical value of the first mode) are exact for the mesh; the wave cases
//! are limited by the mesh and say so in their limits.

#![allow(clippy::unwrap_used)]

mod common;

use std::f64::consts::PI;
use std::sync::atomic::AtomicBool;

use common::bar::*;
use common::*;
use sf_model::results::names;
use sf_model::*;
use sf_solve::*;

/// Speed of the axial wave and the period of the first axial mode of the bar
/// held at one end.
fn wave_speed() -> f64 {
    (E / RHO).sqrt()
}

fn period() -> f64 {
    4.0 * LENGTH / wave_speed()
}

fn job(time_step: f64, steps: u32) -> Analysis {
    Analysis {
        id: 1,
        title: "bench".into(),
        solver: "openradioss".into(),
        kind: AnalysisKind::Transient {
            time_step,
            steps,
            damping: 0.0,
        },
        subcases: vec![Subcase {
            id: 1,
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    }
}

/// A load that rises over one period and stays, with the mass damping that is
/// critical for the first mode: at the end of `periods` the bar is at rest in
/// its static state.
fn settling(m: &mut Model, periods: u32) -> Analysis {
    settling_over(m, periods, period())
}

/// [`settling`] for a first mode of another period.
fn settling_over(m: &mut Model, periods: u32, period: f64) -> Analysis {
    m.functions.insert(
        7,
        Function {
            id: 7,
            title: "ramp".into(),
            domain: FunctionDomain::Time,
            points: vec![[0.0, 0.0], [period, 1.0]],
            ..Function::default()
        },
    );
    let mut a = job(period / 4.0, 4 * periods);
    a.settings.load_functions.insert(1, 7);
    a.settings.rayleigh = Some([2.0 * (2.0 * PI / period), 0.0]);
    a
}

fn run(config: &SolverConfig, model: &Model, analysis: &Analysis) -> JobOutcome {
    let folder = scratch("radioss_bench");
    let settings = JobSettings {
        folder: folder.clone(),
        solution: analysis.solution.clone(),
        ..JobSettings::default()
    };
    let mut job = Job::new(
        &Registry::builtin(),
        model.clone(),
        analysis.clone(),
        config.clone(),
        settings,
    )
    .unwrap();
    let issues = job.preflight();
    assert!(!has_errors(&issues), "{issues:?}");
    let turn = lock::acquire();
    let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
    drop(turn);
    assert!(
        outcome.status.ok,
        "{:?} (folder {}; {})",
        outcome.status.errors,
        folder.display(),
        lock::limit_note()
    );
    let AnalysisKind::Transient {
        time_step, steps, ..
    } = analysis.kind
    else {
        panic!("not a transient analysis");
    };
    assert_eq!(
        outcome.results.sets.len() as u32,
        steps + 1,
        "states (folder {}; {:?})",
        folder.display(),
        outcome.reader_warnings
    );
    // A state is written at the first cycle at or past its time.
    for (k, set) in outcome.results.sets.iter().enumerate() {
        let ResultKind::Step { time } = set.kind else {
            panic!("{:?}", set.kind);
        };
        let asked = k as f64 * time_step;
        assert!(
            time >= asked * (1.0 - 1e-5) && time - asked < 0.05 * period(),
            "state {k} at {time}, asked at {asked}"
        );
    }
    // SF_KEEP_RUNS keeps the folder of a run, to look at what the solver wrote.
    if std::env::var_os("SF_KEEP_RUNS").is_some() {
        println!("KEPT {}", folder.display());
    } else {
        let _ = std::fs::remove_dir_all(folder);
    }
    outcome
}

fn check(name: &str, value: f64, reference: f64, limit: f64) {
    let error = percent(value, reference);
    let line =
        format!("BENCH openradioss {name}: {value:.9e} against {reference:.9e}, {error:+.5}%");
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{line}\n"));
    assert!(error.abs() <= limit, "{line} (limit {limit}%)");
}

fn time_of(set: &ResultSet) -> f64 {
    match set.kind {
        ResultKind::Step { time } => time,
        _ => f64::NAN,
    }
}

/// (time, mean of `name` over `nodes`) of every state.
fn history(outcome: &JobOutcome, name: &str, nodes: &[Id]) -> Vec<(f64, f64)> {
    outcome
        .results
        .sets
        .iter()
        .map(|s| (time_of(s), mean(s, name, nodes)))
        .collect()
}

/// The mean of a history over time, by the trapezoid rule.
fn time_mean(h: &[(f64, f64)]) -> f64 {
    let area: f64 = h
        .windows(2)
        .map(|w| 0.5 * (w[0].1 + w[1].1) * (w[1].0 - w[0].0))
        .sum();
    area / (h[h.len() - 1].0 - h[0].0)
}

fn nodes_at_x(m: &Model, x: f64) -> Vec<Id> {
    m.nodes
        .values()
        .filter(|n| (n.xyz[0] - x).abs() < 1e-6)
        .map(|n| n.id)
        .collect()
}

fn hold_root(m: &mut Model) {
    for node in nodes_at_x(m, 0.0) {
        hold(m, node, &[1, 2, 3], 0.0);
    }
}
/// The root held along x and the planes y = 0 and z = 0 held as planes of
/// symmetry: the section is free to contract and nothing moves sideways as a
/// whole (a corner-pinned root would, slowly, under the mass damping).
fn hold_planes(m: &mut Model) {
    let nodes: Vec<(Id, [f64; 3])> = m.nodes.values().map(|n| (n.id, n.xyz)).collect();
    for (id, xyz) in nodes {
        let dofs: Vec<u8> = (0..3)
            .filter(|&k| xyz[k].abs() < 1e-6)
            .map(|k| k as u8 + 1)
            .collect();
        if !dofs.is_empty() {
            hold(m, id, &dofs, 0.0);
        }
    }
}

/// A bar moving at v0 whose end is stopped: the tip goes on to v0 L / c at
/// t = L / c and is back at zero at 2 L / c (a triangle wave of period 4 L / c).
#[test]
fn stopped_bar_sends_the_wave_of_the_closed_form() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, v0) = (100, 1000.0);
    let mut m = bar(n, 0.0);
    hold_root(&mut m);
    let mut a = job(period() / 80.0, 80);
    a.settings.initial_velocity = Some([v0, 0.0, 0.0]);
    let outcome = run(&config, &m, &a);
    let h = history(&outcome, names::T1, &tip(n));
    let peak = v0 * LENGTH / wave_speed();
    let exact = |t: f64| {
        let phase = (t / period()).fract();
        peak * if phase < 0.25 {
            4.0 * phase
        } else if phase < 0.75 {
            2.0 - 4.0 * phase
        } else {
            4.0 * phase - 4.0
        }
    };
    let highest = h.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    let lowest = h.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    check("stopped bar, largest tip displacement", highest, peak, 1.5);
    check("stopped bar, largest return", lowest, -peak, 2.0);
    let worst = h
        .iter()
        .map(|&(t, u)| (u - exact(t)).abs())
        .fold(0.0, f64::max);
    check(
        "stopped bar, tip history (largest distance from the triangle wave, on the peak)",
        peak + worst,
        peak,
        1.0,
    );
    // The first return through zero, between the states on each side of it.
    let crossing = h
        .windows(2)
        .find(|w| w[0].1 > 0.0 && w[1].1 <= 0.0 && w[0].0 > 0.25 * period())
        .map(|w| w[0].0 + (w[1].0 - w[0].0) * w[0].1 / (w[0].1 - w[1].1))
        .unwrap();
    check(
        "stopped bar, time of the first return",
        crossing,
        0.5 * period(),
        0.1,
    );
    // Until the wave reaches it the tip still moves at v0; after that, and
    // until the wave is back, at -v0.
    let speed = history(&outcome, names::VELOCITY[0], &tip(n));
    check(
        "stopped bar, tip velocity at an eighth of the period",
        speed[10].1,
        v0,
        2.0,
    );
    check(
        "stopped bar, tip velocity at half the period",
        speed[40].1,
        -v0,
        5.0,
    );
}

/// A force put on the tip at once: the tip swings between zero and twice the
/// static displacement, about the static displacement F L / (E A).
#[test]
fn sudden_force_swings_about_the_static_displacement() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, force) = (40, 1000.0);
    let mut m = bar(n, 0.0);
    hold_root(&mut m);
    for node in tip(n) {
        load(
            &mut m,
            Load::Force {
                node,
                cs: 0,
                vector: [force / 4.0, 0.0, 0.0],
            },
        );
    }
    let outcome = run(&config, &m, &job(period() / 80.0, 160));
    let h = history(&outcome, names::T1, &tip(n));
    let fixed = force * LENGTH / (E * SIDE * SIDE);
    check(
        "sudden force, mean tip displacement over two periods",
        time_mean(&h),
        fixed,
        0.5,
    );
    let highest = h.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    check(
        "sudden force, largest tip displacement",
        highest,
        2.0 * fixed,
        1.5,
    );
}

/// Uniform tension reached slowly: u = sigma L / E, contraction nu sigma s / E,
/// von Mises stress sigma, by forces on nodes and by a (negative) pressure. The
/// pressure follows the face, whose area has contracted: its values are lower
/// by 2 nu sigma / E, 0.0029 %.
#[test]
fn bar_settles_in_tension_by_nodal_forces_and_by_pressure() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, nu, force) = (10, 0.3, 1000.0);
    let sigma = force / (SIDE * SIDE);
    for way in ["nodal forces", "pressure"] {
        let mut m = bar(n, nu);
        hold_planes(&mut m);
        if way == "pressure" {
            load(
                &mut m,
                Load::Pressure {
                    element: n,
                    pressure: -sigma,
                    face: tip_face(n),
                    direction: None,
                },
            );
        } else {
            for node in tip(n) {
                load(
                    &mut m,
                    Load::Force {
                        node,
                        cs: 0,
                        vector: [force / 4.0, 0.0, 0.0],
                    },
                );
            }
        }
        let mut a = settling(&mut m, 8);
        a.outputs.stress = true;
        a.outputs.strain = true;
        a.outputs.constraint_forces = true;
        let outcome = run(&config, &m, &a);
        let set = outcome.results.sets.last().unwrap();
        check(
            &format!("settled tension by {way}, tip displacement"),
            mean(set, names::T1, &tip(n)),
            sigma * LENGTH / E,
            0.01,
        );
        for (name, component) in [("y", names::T2), ("z", names::T3)] {
            check(
                &format!("settled tension by {way}, contraction along {name}"),
                mean(set, component, &[4 * n + 3]),
                -nu * sigma * SIDE / E,
                0.01,
            );
        }
        check(
            &format!("settled tension by {way}, von Mises stress at mid length"),
            mean(set, &names::solid(names::VON_MISES_STRESS), &[n / 2]),
            sigma,
            0.01,
        );
        // The support pulls back with the whole load; nothing else is held along x.
        let root = nodes_at_x(&m, 0.0);
        let reaction = mean(set, names::CF1, &root) * root.len() as f64;
        check(
            &format!("settled tension by {way}, reaction along x"),
            reaction,
            -force,
            0.01,
        );
        check(
            &format!("settled tension by {way}, axial stress at mid length"),
            mean(set, &names::solid(names::X_NORMAL_STRESS), &[n / 2]),
            sigma,
            0.01,
        );
        // Half way up the ramp the load is half.
        let half = &outcome.results.sets[2];
        assert!((time_of(half) / period() - 0.5).abs() < 0.05);
    }
}

/// The same tension in tetrahedra, by pressure on the faces of the end. The
/// displacement is read at mid length, away from the end: the pressure on
/// 10-node tetrahedra is given by the corner nodes of each face (and is warned of).
#[test]
fn tetrahedra_settle_in_the_same_tension() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, nu, sigma) = (10, 0.3, 10.0);
    for (kind, limit) in [(ElementKind::Tetra4, 0.01), (ElementKind::Tetra10, 0.01)] {
        let (mut m, end) = bar_of(kind, n, nu);
        hold_planes(&mut m);
        for (element, face) in end {
            load(
                &mut m,
                Load::Pressure {
                    element,
                    pressure: -sigma,
                    face: Some(face),
                    direction: None,
                },
            );
        }
        let a = settling(&mut m, 8);
        let outcome = run(&config, &m, &a);
        let warned = outcome
            .deck_warnings
            .iter()
            .any(|w| w.contains("10-node tetrahedra"));
        assert_eq!(
            warned,
            kind == ElementKind::Tetra10,
            "{:?}",
            outcome.deck_warnings
        );
        let set = outcome.results.sets.last().unwrap();
        let middle = tip(n / 2);
        check(
            &format!("settled tension, {kind:?}, displacement at mid length"),
            mean(set, names::T1, &middle),
            sigma * 0.5 * LENGTH / E,
            limit,
        );
        check(
            &format!("settled tension, {kind:?}, contraction at mid length"),
            mean(set, names::T2, &[middle[2]]),
            -nu * sigma * SIDE / E,
            limit,
        );
    }
}

/// Own weight along the bar, settled: the tip moves rho g L^2 / (2 E), which
/// the lumped loads of equal elements give exactly.
#[test]
fn bar_settles_under_its_own_weight() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, g) = (10, 1.0e7);
    let mut m = bar(n, 0.0);
    hold_root(&mut m);
    load(
        &mut m,
        Load::Gravity {
            cs: 0,
            accel: [g, 0.0, 0.0],
        },
    );
    let a = settling(&mut m, 8);
    let outcome = run(&config, &m, &a);
    let set = outcome.results.sets.last().unwrap();
    check(
        "settled own weight, tip displacement",
        mean(set, names::T1, &tip(n)),
        RHO * g * LENGTH * LENGTH / (2.0 * E),
        0.01,
    );
    check(
        "settled own weight, displacement at mid length",
        mean(set, names::T1, &tip(n / 2)),
        RHO * g * LENGTH * LENGTH * 0.375 / E,
        0.01,
    );
}

/// The bar turned by 30 degrees about z and pulled along its axis: the stress
/// components are those of the basic system, sigma c^2, sigma s^2 and
/// sigma s c, for bricks and for tetrahedra.
#[test]
fn stress_components_are_in_the_basic_system() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, sigma, angle) = (10, 10.0, PI / 6.0);
    let (s, c) = angle.sin_cos();
    for kind in [
        ElementKind::Hexa8,
        ElementKind::Tetra4,
        ElementKind::Tetra10,
    ] {
        let (mut m, end) = bar_of(kind, n, 0.0);
        hold_root(&mut m);
        for node in m.nodes.values_mut() {
            let [x, y, z] = node.xyz;
            node.xyz = [c * x - s * y, s * x + c * y, z];
        }
        for (element, face) in end {
            load(
                &mut m,
                Load::Pressure {
                    element,
                    pressure: -sigma,
                    face: Some(face),
                    direction: None,
                },
            );
        }
        let mut a = settling(&mut m, 8);
        a.outputs.stress = true;
        a.outputs.strain = true;
        let outcome = run(&config, &m, &a);
        let set = outcome.results.sets.last().unwrap();
        // The elements of the two middle bricks.
        let per_brick = m.elements.len() as Id / n;
        let middle: Vec<Id> = ((n / 2 - 1) * per_brick + 1..=(n / 2 + 1) * per_brick).collect();
        for (name, reference) in [
            (names::X_NORMAL_STRESS, sigma * c * c),
            (names::Y_NORMAL_STRESS, sigma * s * s),
            (names::XY_SHEAR_STRESS, sigma * s * c),
            (names::VON_MISES_STRESS, sigma),
        ] {
            check(
                &format!("turned bar, {kind:?}, {name} at mid length"),
                mean(set, &names::solid(name), &middle),
                reference,
                0.03,
            );
        }
        let strain = sigma / E;
        for (name, reference) in [
            ("X Normal Strain", strain * c * c),
            ("Y Normal Strain", strain * s * s),
            ("XY Tensor Shear Strain", strain * s * c),
        ] {
            check(
                &format!("turned bar, {kind:?}, {name} at mid length"),
                mean(set, &names::solid(name), &middle),
                reference,
                0.03,
            );
        }
        for name in [
            names::Z_NORMAL_STRESS,
            names::YZ_SHEAR_STRESS,
            names::ZX_SHEAR_STRESS,
        ] {
            let value = mean(set, &names::solid(name), &middle);
            assert!(value.abs() < 1e-4 * sigma, "{kind:?} {name}: {value}");
        }
        let u = mean(set, names::T1, &tip(n / 2));
        let v = mean(set, names::T2, &tip(n / 2));
        check(
            &format!("turned bar, {kind:?}, displacement along the axis at mid length"),
            c * u + s * v,
            sigma * 0.5 * LENGTH / E,
            0.01,
        );
    }
}

const THICK: f64 = 5.0;

/// The bar as a plate strip in the plane z = 0: `n` elements along x, two
/// across, `SIDE` wide, `THICK` thick, in quadrilaterals or in triangles.
/// Row `i` holds the nodes `3 i + 1 ..= 3 i + 3` at y = 0, SIDE / 2, SIDE.
fn strip(kind: ElementKind, n: u32, nu: f64) -> Model {
    let mut m = bar(1, nu);
    m.nodes.clear();
    m.elements.clear();
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: String::new(),
            data: PropertyData::Shell {
                mid: 1,
                thickness: THICK,
                mid_bend: Some(1),
                bend_ratio: 1.0,
                mid_shear: Some(1),
                shear_ratio: 5.0 / 6.0,
                nsm: 0.0,
                z1: None,
                z2: None,
                mid_coupling: None,
            },
        },
    );
    for i in 0..=n {
        for j in 0..3 {
            let id = 3 * i + j + 1;
            let xyz = [
                LENGTH * f64::from(i) / f64::from(n),
                0.5 * SIDE * f64::from(j),
                0.0,
            ];
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz,
                    ..Node::default()
                },
            );
        }
    }
    for i in 0..n {
        for j in 0..2 {
            let a = 3 * i + j + 1;
            let quad = [a, a + 3, a + 4, a + 1];
            let pieces: Vec<Vec<Id>> = if kind == ElementKind::Quad4 {
                vec![quad.to_vec()]
            } else {
                vec![
                    vec![quad[0], quad[1], quad[2]],
                    vec![quad[0], quad[2], quad[3]],
                ]
            };
            for nodes in pieces {
                let id = m.elements.len() as Id + 1;
                m.elements.insert(
                    id,
                    Element {
                        id,
                        kind,
                        pid: 1,
                        nodes,
                        extra: ElementExtra::None,
                    },
                );
            }
        }
    }
    m
}

/// The three nodes of row `i`, and the share of an even edge load each takes.
fn row(i: u32) -> [(Id, f64); 3] {
    [(3 * i + 1, 0.25), (3 * i + 2, 0.5), (3 * i + 3, 0.25)]
}

fn row_ids(i: u32) -> [Id; 3] {
    [3 * i + 1, 3 * i + 2, 3 * i + 3]
}

/// Period of the first bending mode of the clamped strip.
fn bending_period() -> f64 {
    let radius = THICK / 12f64.sqrt();
    2.0 * PI * LENGTH * LENGTH / (3.516015 * wave_speed() * radius)
}

/// Shells in their plane: the strip pulled along x settles at sigma L / E with
/// the contraction nu sigma b / E, in quadrilaterals and in triangles.
#[test]
fn shells_settle_in_tension() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, nu, force) = (10, 0.3, 500.0);
    let sigma = force / (SIDE * THICK);
    for kind in [ElementKind::Quad4, ElementKind::Tria3] {
        let mut m = strip(kind, n, nu);
        // The plane stays a plane; the root and the edge y = 0 are lines of symmetry.
        let nodes: Vec<(Id, [f64; 3])> = m.nodes.values().map(|n| (n.id, n.xyz)).collect();
        for (id, xyz) in nodes {
            let mut dofs = vec![3, 4, 5, 6];
            if xyz[0].abs() < 1e-6 {
                dofs.push(1);
            }
            if xyz[1].abs() < 1e-6 {
                dofs.push(2);
            }
            hold(&mut m, id, &dofs, 0.0);
        }
        for (node, share) in row(n) {
            load(
                &mut m,
                Load::Force {
                    node,
                    cs: 0,
                    vector: [share * force, 0.0, 0.0],
                },
            );
        }
        let mut a = settling(&mut m, 8);
        a.outputs.constraint_forces = true;
        let outcome = run(&config, &m, &a);
        let set = outcome.results.sets.last().unwrap();
        check(
            &format!("shells in tension, {kind:?}, end displacement"),
            mean(set, names::T1, &row_ids(n)),
            sigma * LENGTH / E,
            0.01,
        );
        check(
            &format!("shells in tension, {kind:?}, contraction"),
            mean(set, names::T2, &[3 * n + 3]),
            -nu * sigma * SIDE / E,
            0.01,
        );
        let reaction = mean(set, names::CF1, &row_ids(0)) * 3.0;
        check(
            &format!("shells in tension, {kind:?}, reaction along x"),
            reaction,
            -force,
            0.01,
        );
    }
}

/// Shells in bending: the clamped strip under a force on its end, a moment on
/// its end and a pressure over it, settled. References: beam theory with the
/// shear deflection, nu = 0.
#[test]
fn clamped_plate_strip_bends_as_the_beam() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let n = 20;
    let inertia = SIDE * THICK.powi(3) / 12.0;
    let shear = (5.0 / 6.0) * (0.5 * E) * SIDE * THICK;
    let (force, moment, pressure) = (10.0, 100.0, 0.01);
    let line = pressure * SIDE;
    let cases = [
        (
            "force on the end",
            force * LENGTH.powi(3) / (3.0 * E * inertia) + force * LENGTH / shear,
        ),
        (
            "moment on the end",
            -moment * LENGTH * LENGTH / (2.0 * E * inertia),
        ),
        (
            "pressure",
            line * LENGTH.powi(4) / (8.0 * E * inertia) + line * LENGTH * LENGTH / (2.0 * shear),
        ),
    ];
    for kind in [ElementKind::Quad4, ElementKind::Tria3] {
        for (what, reference) in cases {
            let mut m = strip(kind, n, 0.0);
            for node in row_ids(0) {
                hold(&mut m, node, &[1, 2, 3, 4, 5, 6], 0.0);
            }
            match what {
                "force on the end" => {
                    for (node, share) in row(n) {
                        load(
                            &mut m,
                            Load::Force {
                                node,
                                cs: 0,
                                vector: [0.0, 0.0, share * force],
                            },
                        );
                    }
                }
                "moment on the end" => {
                    for (node, share) in row(n) {
                        load(
                            &mut m,
                            Load::Moment {
                                node,
                                cs: 0,
                                vector: [0.0, share * moment, 0.0],
                            },
                        );
                    }
                }
                _ => {
                    let ids: Vec<Id> = m.elements.keys().copied().collect();
                    for element in ids {
                        load(
                            &mut m,
                            Load::Pressure {
                                element,
                                pressure,
                                face: None,
                                direction: None,
                            },
                        );
                    }
                }
            }
            let a = settling_over(&mut m, 8, bending_period());
            let outcome = run(&config, &m, &a);
            let set = outcome.results.sets.last().unwrap();
            check(
                &format!("plate strip, {kind:?}, {what}: end deflection"),
                mean(set, names::T3, &row_ids(n)),
                reference,
                0.3,
            );
        }
    }
}

/// The largest difference between the stress of a surface of the shells and
/// a stress `sigma` along x, in the axes of each element, as a value to set
/// against `sigma`.
fn worst_plate_stress(m: &Model, set: &ResultSet, face: &str, sigma: f64) -> f64 {
    let positions = m.node_positions();
    let mut worst = 0f64;
    for e in m.elements.values() {
        let [x, y, _] = sf_model::topology::shell_frame(e, &positions).unwrap();
        let (c, s) = (x[0], y[0]);
        for (what, reference) in [
            (names::X_NORMAL_STRESS, sigma * c * c),
            (names::Y_NORMAL_STRESS, sigma * s * s),
            (names::XY_SHEAR_STRESS, sigma * c * s),
            (names::MAJOR_PRINCIPAL_STRESS, sigma.max(0.0)),
            (names::MINOR_PRINCIPAL_STRESS, sigma.min(0.0)),
            (names::VON_MISES_STRESS, sigma.abs()),
        ] {
            let value = mean(set, &names::plate(face, what), &[e.id]);
            worst = worst.max((value - reference).abs());
        }
    }
    sigma + worst * sigma.signum()
}

/// The same for strains: the principal strains `p1` along x and `p2` along
/// y, in the axes of each element, with the tensor shear. A value to set
/// against `p1`.
fn worst_plate_strain(m: &Model, set: &ResultSet, face: &str, p1: f64, p2: f64) -> f64 {
    let positions = m.node_positions();
    let mut worst = 0f64;
    for e in m.elements.values() {
        let [x, y, _] = sf_model::topology::shell_frame(e, &positions).unwrap();
        for (what, reference) in [
            ("X Normal Strain", p1 * x[0] * x[0] + p2 * x[1] * x[1]),
            ("Y Normal Strain", p1 * y[0] * y[0] + p2 * y[1] * y[1]),
            (
                "XY Tensor Shear Strain",
                p1 * x[0] * y[0] + p2 * x[1] * y[1],
            ),
            ("MajorPrn Strain", p1.max(p2)),
            ("MinorPrn Strain", p1.min(p2)),
        ] {
            let value = mean(set, &names::plate(face, what), &[e.id]);
            worst = worst.max((value - reference).abs());
        }
    }
    p1 + worst * p1.signum()
}

/// Stresses of shells are given in the axes of each element: a skewed mesh in
/// even tension has one stress, whose components differ from element to
/// element with the direction of its axes.
#[test]
fn shell_stresses_are_in_the_axes_of_each_element() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, nu, force) = (10, 0.3, 500.0);
    let sigma = force / (SIDE * THICK);
    for kind in [ElementKind::Quad4, ElementKind::Tria3] {
        let mut m = strip(kind, n, nu);
        for node in m.nodes.values_mut() {
            let mut dofs = vec![3, 4, 5, 6];
            if node.xyz[0].abs() < 1e-6 {
                dofs.push(1);
            }
            if node.xyz[1].abs() < 1e-6 {
                dofs.push(2);
            }
            for d in dofs {
                node.permanent_spc = node.permanent_spc.with(d);
            }
        }
        // The nodes inside the strip are moved, each row its own way.
        for i in 1..n {
            let node = m.nodes.get_mut(&(3 * i + 2)).unwrap();
            let way = if i % 2 == 0 { 1.0 } else { -1.0 };
            node.xyz[0] += 2.5 * way;
            node.xyz[1] += 0.3 * f64::from(i) - 1.5;
        }
        for (node, share) in row(n) {
            load(
                &mut m,
                Load::Force {
                    node,
                    cs: 0,
                    vector: [share * force, 0.0, 0.0],
                },
            );
        }
        let mut a = settling(&mut m, 8);
        a.outputs.stress = true;
        a.outputs.strain = true;
        let outcome = run(&config, &m, &a);
        let set = outcome.results.sets.last().unwrap();
        for face in ["Top", "Bot"] {
            check(
                &format!("skewed shells in tension, {kind:?}, {face}: worst stress component"),
                worst_plate_stress(&m, set, face, sigma),
                sigma,
                0.01,
            );
            check(
                &format!("skewed shells in tension, {kind:?}, {face}: worst strain component"),
                worst_plate_strain(&m, set, face, sigma / E, -nu * sigma / E),
                sigma / E,
                0.01,
            );
        }
    }
}

/// Bending of shells: the strip under a moment on its end has the stress
/// 6 M / (b t^2) on its surfaces, pulled on the side of its normal, the
/// rotation M L / (E I) at its end, and the moment back at its root.
#[test]
fn bent_strip_has_the_stresses_and_rotation_of_the_beam() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, moment) = (20, 100.0);
    let inertia = SIDE * THICK.powi(3) / 12.0;
    let sigma = 6.0 * moment / (SIDE * THICK * THICK);
    for kind in [ElementKind::Quad4, ElementKind::Tria3] {
        let mut m = strip(kind, n, 0.0);
        for node in row_ids(0) {
            hold(&mut m, node, &[1, 2, 3, 4, 5, 6], 0.0);
        }
        for (node, share) in row(n) {
            load(
                &mut m,
                Load::Moment {
                    node,
                    cs: 0,
                    vector: [0.0, share * moment, 0.0],
                },
            );
        }
        let mut a = settling_over(&mut m, 8, bending_period());
        a.outputs.stress = true;
        a.outputs.strain = true;
        a.outputs.constraint_forces = true;
        let outcome = run(&config, &m, &a);
        let set = outcome.results.sets.last().unwrap();
        check(
            &format!("bent strip, {kind:?}: top surface, worst stress component"),
            worst_plate_stress(&m, set, "Top", sigma),
            sigma,
            0.01,
        );
        check(
            &format!("bent strip, {kind:?}: bottom surface, worst stress component"),
            worst_plate_stress(&m, set, "Bot", -sigma),
            -sigma,
            0.01,
        );
        for (face, sign) in [("Top", 1.0), ("Bot", -1.0)] {
            check(
                &format!("bent strip, {kind:?}: {face} surface, worst strain component"),
                worst_plate_strain(&m, set, face, sign * sigma / E, 0.0),
                sign * sigma / E,
                0.01,
            );
        }
        check(
            &format!("bent strip, {kind:?}: rotation of the end about y"),
            mean(set, names::R2, &row_ids(n)),
            moment * LENGTH / (E * inertia),
            0.1,
        );
        check(
            &format!("bent strip, {kind:?}: moment at the root about y"),
            mean(set, names::CM2, &row_ids(0)) * 3.0,
            -moment,
            0.1,
        );
    }
}

/// The solver follows the deformed shape even in this analysis, which the
/// implicit solvers run as linear: a pull along the strip stiffens it against
/// a moment on its end. The moment at the root is M / cosh(k L) with
/// k^2 = P / (E I), not M.
#[test]
fn a_pulled_strip_is_stiffer_in_bending() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, force, moment) = (20, 500.0, 100.0);
    let inertia = SIDE * THICK.powi(3) / 12.0;
    let k = (force / (E * inertia)).sqrt();
    let mut m = strip(ElementKind::Quad4, n, 0.0);
    for node in row_ids(0) {
        hold(&mut m, node, &[1, 2, 3, 4, 5, 6], 0.0);
    }
    for (node, share) in row(n) {
        load(
            &mut m,
            Load::Force {
                node,
                cs: 0,
                vector: [share * force, 0.0, 0.0],
            },
        );
        load(
            &mut m,
            Load::Moment {
                node,
                cs: 0,
                vector: [0.0, share * moment, 0.0],
            },
        );
    }
    let mut a = settling_over(&mut m, 8, bending_period());
    a.outputs.constraint_forces = true;
    let outcome = run(&config, &m, &a);
    let set = outcome.results.sets.last().unwrap();
    check(
        "pulled strip: moment at the root about y",
        mean(set, names::CM2, &row_ids(0)) * 3.0,
        -moment / (k * LENGTH).cosh(),
        0.05,
    );
}

/// Plasticity, asked for in the analysis: the bar pulled past its yield
/// stress along a straight hardening line, held, then let go. Under the load
/// the strain is sigma / E + (sigma - yield) / H and the bar thins at half
/// the plastic strain; let go, the plastic strain stays.
#[test]
fn bar_yields_along_its_curve_and_keeps_the_plastic_strain() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, nu, yield_stress, hardening, sigma) = (10, 0.3, 200.0, E / 10.0, 305.0);
    let plastic = (sigma - yield_stress) / hardening;
    let force = sigma * SIDE * SIDE;
    for kind in [
        ElementKind::Hexa8,
        ElementKind::Tetra4,
        ElementKind::Tetra10,
    ] {
        // Constant-strain tetrahedra are stiff and uneven in plastic flow,
        // which keeps the volume: the known weakness of the element.
        let limit = match kind {
            ElementKind::Hexa8 => 0.05,
            ElementKind::Tetra10 => 0.3,
            _ => 2.0,
        };
        let (mut m, _) = bar_of(kind, n, nu);
        m.materials.get_mut(&1).unwrap().plastic =
            vec![[yield_stress, 0.0], [yield_stress + 0.1 * hardening, 0.1]];
        hold_planes(&mut m);
        for node in tip(n) {
            load(
                &mut m,
                Load::Force {
                    node,
                    cs: 0,
                    vector: [force / 4.0, 0.0, 0.0],
                },
            );
        }
        // Up in one period, held to 40 (the yielding bar is soft and heavily
        // damped: it creeps to its place), down by 41, left until 50.
        let t = period();
        m.functions.insert(
            7,
            Function {
                id: 7,
                title: "up, hold, down".into(),
                domain: FunctionDomain::Time,
                points: vec![[0.0, 0.0], [t, 1.0], [40.0 * t, 1.0], [41.0 * t, 0.0]],
                ..Function::default()
            },
        );
        let mut a = job(t, 50);
        a.settings.load_functions.insert(1, 7);
        a.settings.rayleigh = Some([2.0 * (2.0 * PI / t), 0.0]);
        a.settings.plasticity = true;
        a.outputs.stress = true;
        a.outputs.strain = true;
        let outcome = run(&config, &m, &a);
        // Away from the loaded end, where the forces on the nodes leave a
        // local plastic strain of their own: the row and the elements at
        // mid length.
        let per_brick = m.elements.len() as Id / n;
        let all: Vec<Id> = ((n / 2 - 1) * per_brick + 1..=(n / 2 + 1) * per_brick).collect();
        let half: [Id; 4] = tip(n / 2);
        let loaded = &outcome.results.sets[40];
        check(
            &format!("yielding bar, {kind:?}, under the load: displacement at mid length"),
            mean(loaded, names::T1, &half),
            0.5 * LENGTH * (sigma / E + plastic),
            limit,
        );
        check(
            &format!("yielding bar, {kind:?}, under the load: contraction at mid length"),
            mean(loaded, names::T2, &[4 * (n / 2) + 3]),
            -SIDE * (nu * sigma / E + 0.5 * plastic),
            limit,
        );
        check(
            &format!("yielding bar, {kind:?}, under the load: plastic strain"),
            mean(loaded, &names::solid(names::PLASTIC_STRAIN), &all),
            plastic,
            limit,
        );
        check(
            &format!("yielding bar, {kind:?}, under the load: von Mises stress"),
            mean(loaded, &names::solid(names::VON_MISES_STRESS), &all),
            sigma,
            limit,
        );
        let free = outcome.results.sets.last().unwrap();
        check(
            &format!("yielding bar, {kind:?}, let go: displacement at mid length"),
            mean(free, names::T1, &half),
            0.5 * LENGTH * plastic,
            limit,
        );
        check(
            &format!("yielding bar, {kind:?}, let go: plastic strain"),
            mean(free, &names::solid(names::PLASTIC_STRAIN), &all),
            plastic,
            limit,
        );
    }
}

/// The same for shells, which yield at points through their thickness: the
/// strip pulled past its yield stress in its plane, held, then let go.
#[test]
fn shells_yield_along_the_curve() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let (n, nu, yield_stress, hardening, sigma) = (10, 0.3, 200.0, E / 10.0, 305.0);
    let plastic = (sigma - yield_stress) / hardening;
    let force = sigma * SIDE * THICK;
    for kind in [ElementKind::Quad4, ElementKind::Tria3] {
        let mut m = strip(kind, n, nu);
        m.materials.get_mut(&1).unwrap().plastic =
            vec![[yield_stress, 0.0], [yield_stress + 0.1 * hardening, 0.1]];
        for node in m.nodes.values_mut() {
            let mut dofs = vec![3, 4, 5, 6];
            if node.xyz[0].abs() < 1e-6 {
                dofs.push(1);
            }
            if node.xyz[1].abs() < 1e-6 {
                dofs.push(2);
            }
            for d in dofs {
                node.permanent_spc = node.permanent_spc.with(d);
            }
        }
        for (node, share) in row(n) {
            load(
                &mut m,
                Load::Force {
                    node,
                    cs: 0,
                    vector: [share * force, 0.0, 0.0],
                },
            );
        }
        let t = period();
        m.functions.insert(
            7,
            Function {
                id: 7,
                title: "up, hold, down".into(),
                domain: FunctionDomain::Time,
                points: vec![[0.0, 0.0], [t, 1.0], [40.0 * t, 1.0], [41.0 * t, 0.0]],
                ..Function::default()
            },
        );
        let mut a = job(t, 50);
        a.settings.load_functions.insert(1, 7);
        a.settings.rayleigh = Some([2.0 * (2.0 * PI / t), 0.0]);
        a.settings.plasticity = true;
        a.outputs.stress = true;
        a.outputs.strain = true;
        let outcome = run(&config, &m, &a);
        let limit = if kind == ElementKind::Quad4 { 0.3 } else { 2.0 };
        let loaded = &outcome.results.sets[40];
        check(
            &format!("yielding strip, {kind:?}, under the load: displacement at mid length"),
            mean(loaded, names::T1, &row_ids(n / 2)),
            0.5 * LENGTH * (sigma / E + plastic),
            limit,
        );
        check(
            &format!("yielding strip, {kind:?}, under the load: contraction at mid length"),
            mean(loaded, names::T2, &[3 * (n / 2) + 3]),
            -SIDE * (nu * sigma / E + 0.5 * plastic),
            limit,
        );
        let free = outcome.results.sets.last().unwrap();
        check(
            &format!("yielding strip, {kind:?}, let go: displacement at mid length"),
            mean(free, names::T1, &row_ids(n / 2)),
            0.5 * LENGTH * plastic,
            limit,
        );
        let middle: Vec<Id> = {
            let per = m.elements.len() as Id / n;
            ((n / 2 - 1) * per + 1..=(n / 2 + 1) * per).collect()
        };
        for face in ["Top", "Bot"] {
            check(
                &format!("yielding strip, {kind:?}, let go: plastic strain, {face}"),
                mean(free, &names::plate(face, names::PLASTIC_STRAIN), &middle),
                plastic,
                limit,
            );
        }
    }
}

/// Which surface yields: a strip pulled to three quarters of its yield stress
/// and bent so that the side of its normal is pulled further yields on that
/// side (Top) and not on the other.
#[test]
fn a_pulled_and_bent_strip_yields_on_the_stretched_side() {
    let Some(config) = config("openradioss") else {
        return;
    };
    let n = 20;
    let (pull, bend) = (150.0, 100.0);
    for kind in [ElementKind::Quad4, ElementKind::Tria3] {
        let mut m = strip(kind, n, 0.0);
        m.materials.get_mut(&1).unwrap().plastic = vec![[200.0, 0.0], [2300.0, 0.1]];
        for node in row_ids(0) {
            hold(&mut m, node, &[1, 2, 3, 4, 5, 6], 0.0);
        }
        let force = pull * SIDE * THICK;
        let moment = bend * SIDE * THICK * THICK / 6.0;
        for (node, share) in row(n) {
            load(
                &mut m,
                Load::Force {
                    node,
                    cs: 0,
                    vector: [share * force, 0.0, 0.0],
                },
            );
            load(
                &mut m,
                Load::Moment {
                    node,
                    cs: 0,
                    vector: [0.0, share * moment, 0.0],
                },
            );
        }
        let mut a = settling_over(&mut m, 8, bending_period());
        a.settings.plasticity = true;
        a.outputs.stress = true;
        a.outputs.strain = true;
        let outcome = run(&config, &m, &a);
        let set = outcome.results.sets.last().unwrap();
        let largest = |face: &str| {
            let v = set
                .vector(&names::plate(face, names::PLASTIC_STRAIN))
                .unwrap();
            v.values.iter().copied().fold(0.0, f64::max)
        };
        println!(
            "BENCH openradioss pulled and bent strip, {kind:?}: largest plastic strain, top {:e}, bottom {:e}",
            largest("Top"),
            largest("Bot")
        );
        assert!(largest("Top") > 1e-5, "{kind:?}");
        assert_eq!(largest("Bot"), 0.0, "{kind:?}");
    }
}

/// What the translator cannot run is refused before anything is written.
#[test]
fn what_is_not_translated_is_refused() {
    let mut m = bar(2, 0.3);
    hold_root(&mut m);
    let mut a = job(1e-6, 10);
    assert!(sf_radioss::refusals(&m, &a).is_empty());
    a.kind = AnalysisKind::Static;
    assert!(!sf_radioss::refusals(&m, &a).is_empty());
    let mut a = job(1e-6, 10);
    hold(&mut m, 9, &[1], 0.5);
    let refused = sf_radioss::refusals(&m, &a);
    assert!(refused[0].message.contains("prescribed"), "{refused:?}");
    m.constraint_sets.get_mut(&1).unwrap().spcs.pop();
    a.settings.load_functions.insert(1, 99);
    load(
        &mut m,
        Load::Gravity {
            cs: 0,
            accel: [1.0, 0.0, 0.0],
        },
    );
    let refused = sf_radioss::refusals(&m, &a);
    assert!(refused[0].message.contains("function 99"), "{refused:?}");
    m.materials.get_mut(&1).unwrap().data = MaterialData::Isotropic {
        e: Some(E),
        g: None,
        nu: Some(0.3),
        rho: 0.0,
        alpha: 0.0,
        tref: 0.0,
        ge: 0.0,
        allowables: [0.0; 3],
    };
    let refused = sf_radioss::refusals(&m, &job(1e-6, 10));
    assert!(refused[0].message.contains("density"), "{refused:?}");
}
