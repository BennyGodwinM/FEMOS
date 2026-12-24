//! Closed-form benchmarks of the analysis types beyond statics, modes and
//! buckling. References and limits are recorded in `docs/BENCHMARKS.md`,
//! "Further analysis types". Units: N, mm, t, s, K, mW. Run with
//! `-- --nocapture` to see every value.

mod common;

use std::f64::consts::PI;
use std::sync::atomic::AtomicBool;

use common::*;
use sf_model::results::names;
use sf_model::*;
use sf_solve::*;

const E: f64 = 210000.0;
const RHO: f64 = 7.85e-9;

fn steel(m: &mut Model, nu: f64) {
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "STEEL".into(),
            data: MaterialData::Isotropic {
                e: Some(E),
                g: None,
                nu: Some(nu),
                rho: RHO,
                alpha: 1.2e-5,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: Some(Thermal {
                conductivity: 45.0,
                specific_heat: 4.6e8,
            }),
        },
    );
}

fn add_node(m: &mut Model, id: Id, xyz: V3) {
    m.nodes.insert(
        id,
        Node {
            id,
            xyz,
            ..Node::default()
        },
    );
}

/// A prismatic bar of `n` hexahedra along x, section `b` x `h`. The nodes of
/// station `i` are `4 i + 1 ..= 4 i + 4`.
fn bar(n: u32, length: f64, b: f64, h: f64, nu: f64) -> Model {
    let mut m = Model::default();
    for i in 0..=n {
        let x = length * f64::from(i) / f64::from(n);
        for (k, (y, z)) in [(0.0, 0.0), (b, 0.0), (b, h), (0.0, h)]
            .into_iter()
            .enumerate()
        {
            add_node(&mut m, 4 * i + k as u32 + 1, [x, y, z]);
        }
    }
    for i in 0..n {
        let a = 4 * i;
        m.elements.insert(
            i + 1,
            Element {
                id: i + 1,
                kind: ElementKind::Hexa8,
                pid: 1,
                nodes: (a + 1..=a + 8).collect(),
                extra: ElementExtra::None,
            },
        );
    }
    steel(&mut m, nu);
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: String::new(),
            data: PropertyData::Solid {
                mid: 1,
                material_cs: None,
            },
        },
    );
    m
}

fn station(i: u32) -> std::ops::RangeInclusive<Id> {
    4 * i + 1..=4 * i + 4
}

fn hold(m: &mut Model, spcs: Vec<(Id, u8)>) {
    let spcs = spcs
        .into_iter()
        .map(|(node, dofs)| Spc {
            node,
            dofs: Dofs(dofs),
            value: 0.0,
        })
        .collect();
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            spcs,
            ..ConstraintSet::default()
        },
    );
}

fn loads(m: &mut Model, id: Id, loads: Vec<Load>) {
    m.load_sets.insert(
        id,
        LoadSet {
            id,
            title: String::new(),
            loads,
        },
    );
}

fn force(node: Id, vector: V3) -> Load {
    Load::Force {
        node,
        cs: 0,
        vector,
    }
}

fn job(solver: &str, kind: AnalysisKind, load: Option<Id>) -> Analysis {
    Analysis {
        id: 1,
        title: "bench".into(),
        solver: solver.into(),
        kind,
        subcases: vec![Subcase {
            id: 1,
            load_set: load,
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    }
}

fn run(config: &SolverConfig, model: &Model, analysis: &Analysis) -> Results {
    let folder = scratch("analyses");
    // Deck options as the benchmarks use them (hexahedra as C3D8I).
    let settings = JobSettings {
        folder: folder.clone(),
        solution: analysis.solution.clone(),
        ..cross_settings()
    };
    let mut job = Job::new(
        &Registry::builtin(),
        model.clone(),
        analysis.clone(),
        config.clone(),
        settings,
    )
    .unwrap();
    let turn = lock::acquire();
    let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
    drop(turn);
    assert!(
        outcome.status.ok,
        "{:?} {:?} ({})",
        outcome.status.errors,
        outcome.status.warnings,
        lock::limit_note()
    );
    outcome.results
}

/// Prints the line for `docs/BENCHMARKS.md` and checks the limit (percent).
fn check(name: &str, value: f64, reference: f64, limit: f64) {
    let error = percent(value, reference);
    let line = format!("BENCH {name}: {value:.6} against {reference:.6}, {error:+.3}%");
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{line}\n"));
    assert!(error.abs() <= limit, "{line} (limit {limit}%)");
}

fn at(set: &ResultSet, name: &str, node: Id) -> f64 {
    set.vector(name)
        .and_then(|v| v.get(node))
        .unwrap_or_else(|| panic!("no {name} at node {node} in {}", set.title))
}

/// Cantilever with an end load against the elastica of Bisshopp and Drucker
/// (values recalled): P L^2 / (E I) = 1 gives 0.30172 L across and 0.05643 L
/// along; 3 gives 0.60325 L and 0.25442 L.
#[test]
fn large_deflection_cantilever() {
    let Some(config) = config("calculix") else {
        return;
    };
    let (length, side) = (100.0_f64, 1.0_f64);
    let ei = E * side.powi(4) / 12.0;
    for (k, across, along, limit) in [(1.0, 0.30172, 0.05643, 1.0), (3.0, 0.60325, 0.25442, 1.0)] {
        let mut m = bar(40, length, side, side, 0.0);
        hold(&mut m, station(0).map(|n| (n, 0b111)).collect());
        let each = -k * ei / length.powi(2) / 4.0;
        loads(
            &mut m,
            1,
            station(40).map(|n| force(n, [0.0, 0.0, each])).collect(),
        );
        let kind = AnalysisKind::NonlinearStatic {
            large_displacement: true,
            initial_increment: 0.1,
            max_increments: 100,
        };
        let results = run(&config, &m, &job("calculix", kind, Some(1)));
        assert!(
            results.sets.len() > 1,
            "increments are separate output sets"
        );
        let last = results.sets.last().unwrap();
        assert!(matches!(last.kind, ResultKind::Step { time } if (time - 1.0).abs() < 1e-9));
        let tip: f64 = station(40).map(|n| at(last, names::T3, n)).sum::<f64>() / 4.0;
        let pull: f64 = station(40).map(|n| at(last, names::T1, n)).sum::<f64>() / 4.0;
        check(
            &format!("elastica k={k} across"),
            -tip / length,
            across,
            limit,
        );
        check(&format!("elastica k={k} along"), -pull / length, along, 2.0);
    }
}

/// A bar in tension past yield, linear hardening: strain s/E + (s - sy)/H.
#[test]
fn plastic_bar_past_yield() {
    let Some(config) = config("calculix") else {
        return;
    };
    let (length, side) = (100.0, 10.0);
    let mut m = bar(5, length, side, side, 0.3);
    let (yield_stress, hardening, stress) = (250.0, 1000.0, 280.0);
    if let Some(material) = m.materials.get_mut(&1) {
        material.plastic = vec![[yield_stress, 0.0], [yield_stress + hardening * 0.1, 0.1]];
    }
    // Held against rigid motion only, so the section contracts freely.
    hold(&mut m, vec![(1, 0b111), (2, 0b101), (3, 0b001), (4, 0b011)]);
    let each = stress * side * side / 4.0;
    loads(
        &mut m,
        1,
        station(5).map(|n| force(n, [each, 0.0, 0.0])).collect(),
    );
    let kind = AnalysisKind::NonlinearStatic {
        large_displacement: false,
        initial_increment: 0.1,
        max_increments: 100,
    };
    let results = run(&config, &m, &job("calculix", kind, Some(1)));
    let last = results.sets.last().unwrap();
    let plastic = (stress - yield_stress) / hardening;
    check(
        "plastic bar elongation",
        at(last, names::T1, 21),
        length * (stress / E + plastic),
        0.1,
    );
    check(
        "plastic bar equivalent plastic strain",
        at(last, names::PLASTIC_STRAIN, 9),
        plastic,
        0.1,
    );
}

/// 1D conduction: one end held, the other cooled by a film, fed by a surface
/// flux or by point sources.
#[test]
fn steady_conduction_with_convection_flux_and_sources() {
    let Some(config) = config("calculix") else {
        return;
    };
    let (length, side, k, h, t0, q) = (100.0, 10.0, 45.0, 1.0, 100.0, 9.0);
    // The face of the last hexahedron at x = L.
    let end = Some((41, 43));
    let held: Vec<Load> = station(0)
        .map(|node| Load::NodalTemperature {
            node,
            temperature: t0,
        })
        .collect();
    let cases: [(&str, Load, f64); 2] = [
        (
            "film",
            Load::Convection {
                element: 10,
                face: end,
                coefficient: h,
                ambient: 0.0,
                bottom: false,
                function: None,
            },
            t0 * (k / length) / (k / length + h),
        ),
        (
            "heat flux",
            Load::HeatFlux {
                element: 10,
                face: end,
                flux: q,
                bottom: false,
            },
            t0 + q * length / k,
        ),
    ];
    for (name, load, reference) in cases {
        let mut m = bar(10, length, side, side, 0.3);
        hold(&mut m, Vec::new());
        let mut all = held.clone();
        all.push(load);
        loads(&mut m, 1, all);
        let results = run(
            &config,
            &m,
            &job("calculix", AnalysisKind::SteadyHeat, Some(1)),
        );
        let set = results.sets.last().unwrap();
        check(
            &format!("steady conduction, {name}: end temperature"),
            at(set, names::TEMPERATURE, 41),
            reference,
            0.01,
        );
        let flux = at(set, names::HEAT_FLUX_X, 21);
        check(
            &format!("steady conduction, {name}: heat flux"),
            flux,
            k * (t0 - reference) / length,
            0.01,
        );
    }
    // The same heat as point sources.
    let mut m = bar(10, length, side, side, 0.3);
    hold(&mut m, Vec::new());
    let mut all = held;
    all.extend(station(10).map(|node| Load::HeatSource {
        node,
        power: q * side * side / 4.0,
    }));
    loads(&mut m, 1, all);
    let results = run(
        &config,
        &m,
        &job("calculix", AnalysisKind::SteadyHeat, Some(1)),
    );
    check(
        "steady conduction, point sources: end temperature",
        at(results.sets.last().unwrap(), names::TEMPERATURE, 41),
        t0 + q * length / k,
        0.01,
    );
}

/// A wall at 0 whose face is suddenly held at T1, the other face insulated:
/// the series solution (Carslaw and Jaeger, formula recalled).
#[test]
fn transient_conduction() {
    let Some(config) = config("calculix") else {
        return;
    };
    let (length, k, c, t1) = (100.0, 45.0, 4.6e8, 100.0);
    let mut m = bar(20, length, 10.0, 10.0, 0.3);
    hold(&mut m, Vec::new());
    loads(
        &mut m,
        1,
        station(0)
            .map(|node| Load::NodalTemperature {
                node,
                temperature: t1,
            })
            .collect(),
    );
    let kind = AnalysisKind::TransientHeat {
        time_step: 2.0,
        steps: 100,
    };
    let results = run(&config, &m, &job("calculix", kind, Some(1)));
    assert_eq!(results.sets.len(), 100);
    let alpha = k / (RHO * c);
    let exact = |x: f64, t: f64| {
        let mut sum = 0.0;
        for n in 0..50 {
            let lambda = f64::from(2 * n + 1) * PI / (2.0 * length);
            sum += 4.0 / (f64::from(2 * n + 1) * PI)
                * (lambda * x).sin()
                * (-alpha * lambda * lambda * t).exp();
        }
        t1 * (1.0 - sum)
    };
    for (index, t) in [(49, 100.0), (99, 200.0)] {
        let set = &results.sets[index];
        assert!(matches!(set.kind, ResultKind::Step { time } if (time - t).abs() < 1e-6));
        check(
            &format!("transient conduction, insulated face at {t} s"),
            at(set, names::TEMPERATURE, 81),
            exact(length, t),
            1.5,
        );
    }
}

/// Thermal expansion of a bar, free and held at both ends, on both solvers.
#[test]
fn thermal_expansion_free_and_held() {
    for solver in ["mystran", "calculix"] {
        let Some(config) = config(solver) else {
            continue;
        };
        let (length, side, rise) = (100.0, 10.0, 100.0);
        for held in [false, true] {
            let mut m = bar(5, length, side, side, 0.3);
            let mut spcs = vec![(1, 0b111), (2, 0b101), (3, 0b001), (4, 0b011)];
            if held {
                spcs.extend(station(5).map(|n| (n, 0b001)));
            }
            hold(&mut m, spcs);
            loads(
                &mut m,
                1,
                vec![Load::DefaultTemperature { temperature: rise }],
            );
            let mut a = job(solver, AnalysisKind::Static, None);
            a.subcases[0].temperature_set = Some(1);
            let results = run(&config, &m, &a);
            let set = &results.sets[0];
            if held {
                // Von Mises: MYSTRAN prints solid components in the element
                // axes, which here do not have x along the bar.
                check(
                    &format!("held bar thermal stress (von Mises), {solver}"),
                    at(
                        set,
                        "Solid VonMises Stress",
                        if solver == "mystran" { 1 } else { 9 },
                    ),
                    E * 1.2e-5 * rise,
                    0.1,
                );
            } else {
                check(
                    &format!("free bar thermal expansion, {solver}"),
                    at(set, names::T1, 21),
                    1.2e-5 * rise * length,
                    0.1,
                );
            }
        }
    }
}

const K: f64 = 1000.0;
const M: f64 = 0.001;
const F: f64 = 10.0;
const ZETA: f64 = 0.05;

/// A mass on a grounded spring along x (node 1), with stiffer spare
/// oscillators: CalculiX cannot extract the modes of a single freedom.
fn oscillator() -> Model {
    let mut m = Model::default();
    for n in 1..=4u32 {
        add_node(&mut m, n, [f64::from(n), 0.0, 0.0]);
        let stiffness = if n == 1 { K } else { K * 100.0 * f64::from(n) };
        m.elements.insert(
            n,
            Element {
                id: n,
                kind: ElementKind::Spring,
                pid: 0,
                nodes: vec![n],
                extra: ElementExtra::Spring {
                    dof_a: 1,
                    dof_b: 0,
                    k: Some(stiffness),
                    ge: 0.0,
                    s: 0.0,
                },
            },
        );
        m.elements.insert(
            10 + n,
            Element {
                id: 10 + n,
                kind: ElementKind::Mass,
                pid: 0,
                nodes: vec![n],
                extra: ElementExtra::Mass {
                    cs: 0,
                    mass: M,
                    offset: [0.0; 3],
                    inertia: [0.0; 6],
                },
            },
        );
    }
    hold(&mut m, (1..=4).map(|n| (n, 0b110)).collect());
    loads(&mut m, 1, vec![force(1, [F, 0.0, 0.0])]);
    m
}

#[test]
fn oscillator_frequency_response() {
    let Some(config) = config("calculix") else {
        return;
    };
    let kind = AnalysisKind::FrequencyResponse {
        f_start: 50.0,
        f_end: 300.0,
        steps: 5,
        damping: ZETA,
    };
    let mut a = job("calculix", kind, Some(1));
    a.settings.modes = Some(1);
    a.settings.frequency_bias = Some(1.0);
    let natural = (K / M).sqrt() / (2.0 * PI);
    // The same load scaled by a function of frequency: doubled from fn on.
    for scaled in [false, true] {
        let mut m = oscillator();
        let mut a = a.clone();
        if scaled {
            m.functions.insert(
                1,
                Function {
                    id: 1,
                    title: String::new(),
                    domain: FunctionDomain::Frequency,
                    points: vec![[0.0, 1.0], [100.0, 1.0], [natural, 2.0], [1000.0, 2.0]],
                    ..Function::default()
                },
            );
            a.settings.load_functions.insert(1, 1);
        }
        let results = run(&config, &m, &a);
        let points: Vec<(f64, f64, f64)> = results
            .sets
            .iter()
            .filter_map(|s| match s.kind {
                ResultKind::Frequency { frequency_hz } => Some((
                    frequency_hz,
                    at(s, names::T1, 1),
                    at(s, &format!("{}{}", names::T1, names::IMAGINARY), 1),
                )),
                _ => None,
            })
            .collect();
        assert!(points.len() >= 5, "{points:?}");
        let mut worst: (f64, f64) = (0.0, 0.0);
        let mut peak = (0.0, 0.0, 0.0);
        for &(f, re, im) in &points {
            let r = f / natural;
            let factor = m.functions.get(&1).and_then(|g| g.value(f)).unwrap_or(1.0);
            let magnitude =
                factor * F / K / ((1.0 - r * r).powi(2) + (2.0 * ZETA * r).powi(2)).sqrt();
            let phase = -(2.0 * ZETA * r).atan2(1.0 - r * r);
            let found = re.hypot(im);
            worst.0 = worst.0.max((found / magnitude - 1.0).abs() * 100.0);
            worst.1 = worst.1.max((im.atan2(re) - phase).abs().to_degrees());
            if found > peak.1 {
                peak = (f, found, im.atan2(re).to_degrees());
            }
        }
        let gain = if scaled { 2.0 } else { 1.0 };
        let label = if scaled {
            "scaled by a function"
        } else {
            "constant load"
        };
        check(
            &format!("oscillator response, {label}: peak"),
            peak.1,
            gain * F / K / (2.0 * ZETA),
            0.5,
        );
        check(
            &format!("oscillator response, {label}: peak phase (deg)"),
            peak.2,
            -90.0,
            0.5,
        );
        check(
            &format!("oscillator response, {label}: peak frequency (Hz)"),
            peak.0,
            natural,
            0.01,
        );
        assert!(worst.0 < 0.5 && worst.1 < 0.5, "{label}: {worst:?}");
        let line = format!(
            "BENCH oscillator response, {label}: worst of {} points {:.4}% magnitude, {:.4} deg phase",
            points.len(),
            worst.0,
            worst.1
        );
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{line}\n"));
    }
}

#[test]
fn oscillator_step_response() {
    let Some(config) = config("calculix") else {
        return;
    };
    let statics = F / K;
    for (method, name) in [
        (DynamicMethod::Modal, "modal"),
        (DynamicMethod::Direct, "direct"),
    ] {
        for damped in [false, true] {
            let kind = AnalysisKind::Transient {
                time_step: 1e-4,
                steps: 200,
                damping: if damped && method == DynamicMethod::Modal {
                    ZETA
                } else {
                    0.0
                },
            };
            let mut a = job("calculix", kind, Some(1));
            a.settings.method = method;
            a.settings.modes = Some(1);
            if damped && method == DynamicMethod::Direct {
                // Springs and point masses take no material damping in CalculiX.
                continue;
            }
            let results = run(&config, &oscillator(), &a);
            assert_eq!(results.sets.len(), 200, "{name}");
            let peak = results
                .sets
                .iter()
                .map(|s| at(s, names::T1, 1))
                .fold(0.0f64, f64::max);
            let overshoot = if damped {
                (-PI * ZETA / (1.0 - ZETA * ZETA).sqrt()).exp()
            } else {
                1.0
            };
            check(
                &format!(
                    "oscillator step load, {name}, damping {}: peak",
                    if damped { ZETA } else { 0.0 }
                ),
                peak,
                statics * (1.0 + overshoot),
                0.3,
            );
        }
    }
    // Rayleigh damping alpha = 2 zeta omega gives the same overshoot.
    let kind = AnalysisKind::Transient {
        time_step: 1e-4,
        steps: 200,
        damping: 0.0,
    };
    let mut a = job("calculix", kind, Some(1));
    a.settings.modes = Some(1);
    a.settings.rayleigh = Some([2.0 * ZETA * (K / M).sqrt(), 0.0]);
    let results = run(&config, &oscillator(), &a);
    let peak = results
        .sets
        .iter()
        .map(|s| at(s, names::T1, 1))
        .fold(0.0f64, f64::max);
    let overshoot = (-PI * ZETA / (1.0 - ZETA * ZETA).sqrt()).exp();
    check(
        "oscillator step load, Rayleigh damping: peak",
        peak,
        statics * (1.0 + overshoot),
        0.3,
    );
}

/// A load that follows a time function: a ramp far slower than the period
/// gives the static answer without overshoot.
#[test]
fn oscillator_ramp_load() {
    let Some(config) = config("calculix") else {
        return;
    };
    let mut m = oscillator();
    m.functions.insert(
        7,
        Function {
            id: 7,
            title: "ramp".into(),
            domain: FunctionDomain::Time,
            points: vec![[0.0, 0.0], [0.2, 1.0], [1.0, 1.0]],
            ..Function::default()
        },
    );
    for method in [DynamicMethod::Modal, DynamicMethod::Direct] {
        let kind = AnalysisKind::Transient {
            time_step: 5e-4,
            steps: 800,
            damping: 0.0,
        };
        let mut a = job("calculix", kind, Some(1));
        a.settings.method = method;
        a.settings.modes = Some(1);
        a.settings.load_functions.insert(1, 7);
        a.settings.output_every = Some(4);
        let results = run(&config, &m, &a);
        let at_time = |t: f64| {
            results
                .sets
                .iter()
                .find(|s| matches!(s.kind, ResultKind::Step { time } if (time - t).abs() < 1e-6))
                .map(|s| at(s, names::T1, 1))
                .unwrap_or_else(|| panic!("no set at {t}"))
        };
        check(
            &format!("oscillator ramp, {method:?}: half way"),
            at_time(0.1),
            0.5 * F / K,
            1.0,
        );
        check(
            &format!("oscillator ramp, {method:?}: at the end"),
            at_time(0.4),
            F / K,
            1.0,
        );
    }
}

/// A pinned beam in tension: f1 rises by sqrt(1 + P / P_E).
#[test]
fn prestressed_modes_of_a_pinned_beam() {
    let Some(config) = config("calculix") else {
        return;
    };
    let (length, side, n) = (1000.0_f64, 10.0_f64, 20u32);
    let inertia = side.powi(4) / 12.0;
    let mut m = Model::default();
    steel(&mut m, 0.3);
    for i in 0..=n {
        add_node(
            &mut m,
            i + 1,
            [length * f64::from(i) / f64::from(n), 0.0, 0.0],
        );
    }
    for i in 1..=n {
        m.elements.insert(
            i,
            Element {
                id: i,
                kind: ElementKind::Bar,
                pid: 1,
                nodes: vec![i, i + 1],
                extra: ElementExtra::Line {
                    orient: Orient::Vector([0.0, 1.0, 0.0]),
                    offset_a: [0.0; 3],
                    offset_b: [0.0; 3],
                    pins_a: Dofs::NONE,
                    pins_b: Dofs::NONE,
                },
            },
        );
    }
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: String::new(),
            data: PropertyData::Bar {
                mid: 1,
                section: BarSection {
                    area: side * side,
                    i1: inertia,
                    i2: inertia,
                    j: 0.1406 * side.powi(4),
                    ..BarSection::default()
                },
                k1: None,
                k2: None,
                shape: Some(SectionShape {
                    kind: "BAR".into(),
                    dims: vec![side, side],
                }),
            },
        },
    );
    hold(&mut m, vec![(1, 0b1111), (n + 1, 0b1110)]);
    let euler = PI * PI * E * inertia / (length * length);
    loads(&mut m, 1, vec![force(n + 1, [euler, 0.0, 0.0])]);
    let first = PI / (2.0 * length * length) * (E * inertia / (RHO * side * side)).sqrt();
    for (prestressed, reference) in [(false, first), (true, first * 2.0f64.sqrt())] {
        let mut a = job("calculix", modes(4), prestressed.then_some(1));
        a.settings.prestressed = prestressed;
        let results = run(&config, &m, &a);
        check(
            &format!("pinned beam first frequency, prestressed {prestressed} (Hz)"),
            frequency(&results, 1),
            reference,
            0.5,
        );
    }
}

/// Structural damping G = 2 zeta gives the resonance amplitude F / (k G).
#[test]
fn oscillator_structural_damping() {
    let Some(config) = config("calculix") else {
        return;
    };
    let natural = (K / M).sqrt() / (2.0 * PI);
    let kind = AnalysisKind::FrequencyResponse {
        f_start: 0.5 * natural,
        f_end: 1.5 * natural,
        steps: 5,
        damping: 0.0,
    };
    let mut a = job("calculix", kind, Some(1));
    a.settings.modes = Some(1);
    a.settings.frequency_bias = Some(1.0);
    a.settings.structural_damping = Some(2.0 * ZETA);
    let results = run(&config, &oscillator(), &a);
    let peak = results
        .sets
        .iter()
        .map(|s| at(s, names::T1, 1).hypot(at(s, &format!("{}{}", names::T1, names::IMAGINARY), 1)))
        .fold(0.0f64, f64::max);
    check(
        "oscillator resonance, structural damping G = 0.1: peak",
        peak,
        F / (K * 2.0 * ZETA),
        0.5,
    );
}

/// A half-sine pulse lasting one natural period, undamped, against the closed
/// form (Duhamel's integral): with b = pi / (t_d w) and s = F / k,
/// u = s / (1 - b^2) (sin(pi t / t_d) - b sin(w t)) during the pulse and
/// u = -s b / (1 - b^2) (sin(w t) + sin(w (t - t_d))) after it.
#[test]
fn oscillator_half_sine_pulse() {
    let Some(config) = config("calculix") else {
        return;
    };
    let w = (K / M).sqrt();
    let pulse = 2.0 * PI / w;
    let b = PI / (pulse * w);
    let s = F / K;
    let exact = |t: f64| {
        if t <= pulse {
            s / (1.0 - b * b) * ((PI * t / pulse).sin() - b * (w * t).sin())
        } else {
            -s * b / (1.0 - b * b) * ((w * t).sin() + (w * (t - pulse)).sin())
        }
    };
    let mut points: Vec<[f64; 2]> = (0..=100)
        .map(|i| {
            let x = f64::from(i) / 100.0;
            [x * pulse, if i == 100 { 0.0 } else { (PI * x).sin() }]
        })
        .collect();
    points.push([4.0 * pulse, 0.0]);
    let mut m = oscillator();
    m.functions.insert(
        3,
        Function {
            id: 3,
            title: "half sine".into(),
            domain: FunctionDomain::Time,
            points,
            ..Function::default()
        },
    );
    let step = pulse / 200.0;
    for method in [DynamicMethod::Modal, DynamicMethod::Direct] {
        let kind = AnalysisKind::Transient {
            time_step: step,
            steps: 500,
            damping: 0.0,
        };
        let mut a = job("calculix", kind, Some(1));
        a.settings.method = method;
        a.settings.modes = Some(1);
        a.settings.load_functions.insert(1, 3);
        let results = run(&config, &m, &a);
        let mut found = (0.0f64, 0.0f64);
        let mut reference = 0.0f64;
        for set in &results.sets {
            let ResultKind::Step { time } = set.kind else {
                continue;
            };
            let u = at(set, names::T1, 1);
            found.0 = found.0.max(u.abs());
            found.1 = found.1.max((u - exact(time)).abs() / s);
            reference = reference.max(exact(time).abs());
        }
        check(
            &format!("oscillator half-sine pulse, {method:?}: largest displacement"),
            found.0,
            reference,
            1.0,
        );
        assert!(
            found.1 < 0.03,
            "{method:?}: furthest from the closed form {} F/k",
            found.1
        );
    }
}
