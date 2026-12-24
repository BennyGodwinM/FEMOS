//! Closed-form benchmarks of frequency response, transient response and heat
//! transfer, each case solved by NASTRAN-95 and, where it offers it, CalculiX.
//! References are recorded in `docs/BENCHMARKS.md`. Units: N, mm, t, s, degrees
//! Celsius, mW. Run with `-- --nocapture` to see every value.

mod common;

use std::f64::consts::PI;

use common::*;
use sf_model::results::names;
use sf_model::*;
use sf_solve::*;

const UNITS: &str = "N, mm, t, s";
const ZERO: f64 = -273.15;
const CONDUCTIVITY: f64 = 45.0;
const RHO: f64 = 7.85e-9;
const HEAT_CAPACITY: f64 = 4.6e8;
const K: f64 = 1000.0;
const M: f64 = 0.001;
const ZETA: f64 = 0.05;
const F: f64 = 10.0;

fn node(m: &mut Model, id: Id, xyz: V3) {
    m.nodes.insert(
        id,
        Node {
            id,
            xyz,
            ..Node::default()
        },
    );
}

fn element(m: &mut Model, id: Id, kind: ElementKind, pid: Id, nodes: Vec<Id>, extra: ElementExtra) {
    m.elements.insert(
        id,
        Element {
            id,
            kind,
            pid,
            nodes,
            extra,
        },
    );
}

fn material(m: &mut Model) {
    m.units = UNITS.into();
    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "STEEL".into(),
            data: MaterialData::Isotropic {
                e: Some(210000.0),
                g: None,
                nu: Some(0.3),
                rho: RHO,
                alpha: 1.2e-5,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: Some(Thermal {
                conductivity: CONDUCTIVITY,
                specific_heat: HEAT_CAPACITY,
            }),
        },
    );
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            ..ConstraintSet::default()
        },
    );
}

fn property(m: &mut Model, data: PropertyData) {
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: String::new(),
            data,
        },
    );
}

/// Grounded springs and point masses on four nodes; node 1 is the oscillator,
/// loaded by F, the others are far above it (CalculiX wants spare freedoms).
fn oscillator() -> Model {
    let mut m = Model::default();
    let mut held = Vec::new();
    for n in 1..=4u32 {
        node(&mut m, n, [f64::from(n), 0.0, 0.0]);
        let k = if n == 1 { K } else { K * 100.0 * f64::from(n) };
        let spring = ElementExtra::Spring {
            dof_a: 1,
            dof_b: 0,
            k: Some(k),
            ge: 0.0,
            s: 0.0,
        };
        element(&mut m, n, ElementKind::Spring, 0, vec![n], spring);
        let mass = ElementExtra::Mass {
            cs: 0,
            mass: M,
            offset: [0.0; 3],
            inertia: [0.0; 6],
        };
        element(&mut m, 10 + n, ElementKind::Mass, 0, vec![n], mass);
        held.push(Spc {
            node: n,
            dofs: Dofs(0b110),
            value: 0.0,
        });
    }
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            spcs: held,
            ..ConstraintSet::default()
        },
    );
    loads(
        &mut m,
        vec![Load::Force {
            node: 1,
            cs: 0,
            vector: [F, 0.0, 0.0],
        }],
    );
    m
}

/// A strip of `n` shells along x. Nodes of station `i` are `2 i + 1`, `2 i + 2`.
fn strip(n: u32, length: f64, width: f64, t: f64) -> Model {
    let mut m = Model::default();
    material(&mut m);
    for i in 0..=n {
        let x = length * f64::from(i) / f64::from(n);
        node(&mut m, 2 * i + 1, [x, 0.0, 0.0]);
        node(&mut m, 2 * i + 2, [x, width, 0.0]);
    }
    for i in 0..n {
        let a = 2 * i;
        let shell = ElementExtra::Shell {
            material_angle: MaterialAngle::Theta(0.0),
            z_offset: 0.0,
            corner_thickness: None,
        };
        let corners = vec![a + 1, a + 3, a + 4, a + 2];
        element(&mut m, i + 1, ElementKind::Quad4, 1, corners, shell);
    }
    property(
        &mut m,
        PropertyData::Shell {
            mid: 1,
            thickness: t,
            mid_bend: Some(1),
            bend_ratio: 1.0,
            mid_shear: Some(1),
            shear_ratio: 5.0 / 6.0,
            nsm: 0.0,
            z1: None,
            z2: None,
            mid_coupling: None,
        },
    );
    m
}

/// A bar of `n` hexahedra along x; station `i` holds `4 i + 1 ..= 4 i + 4`.
fn bar(n: u32, length: f64, b: f64, h: f64) -> Model {
    let mut m = Model::default();
    material(&mut m);
    for i in 0..=n {
        let x = length * f64::from(i) / f64::from(n);
        for (k, (y, z)) in [(0.0, 0.0), (b, 0.0), (b, h), (0.0, h)]
            .into_iter()
            .enumerate()
        {
            node(&mut m, 4 * i + k as u32 + 1, [x, y, z]);
        }
    }
    for i in 0..n {
        let a = 4 * i;
        let corners = (a + 1..=a + 8).collect();
        element(
            &mut m,
            i + 1,
            ElementKind::Hexa8,
            1,
            corners,
            ElementExtra::None,
        );
    }
    property(
        &mut m,
        PropertyData::Solid {
            mid: 1,
            material_cs: None,
        },
    );
    m
}

fn loads(m: &mut Model, loads: Vec<Load>) {
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads,
        },
    );
}

fn hold(m: &mut Model, nodes: impl IntoIterator<Item = Id>, value: f64) {
    let set = m.constraint_sets.entry(1).or_default();
    set.id = 1;
    set.spcs.extend(nodes.into_iter().map(|node| Spc {
        node,
        dofs: Dofs(1),
        value,
    }));
}

fn job(kind: AnalysisKind) -> Analysis {
    Analysis {
        id: 1,
        title: "bench".into(),
        kind,
        subcases: vec![Subcase {
            id: 1,
            load_set: Some(1),
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        ..Analysis::default()
    }
}

fn run(config: &SolverConfig, model: &Model, analysis: &Analysis) -> Results {
    let outcome = solve(config, model, analysis, cross_settings());
    assert!(
        outcome.status.ok,
        "{}: {:?} {:?} {:?}",
        config.key, outcome.status.errors, outcome.status.warnings, outcome.deck_warnings
    );
    outcome.results
}

/// Prints the line for `docs/BENCHMARKS.md` and checks the limit (percent).
fn check(solver: &str, name: &str, value: f64, reference: f64, limit: f64) {
    let error = percent(value, reference);
    let line = format!("BENCH {solver} {name}: {value:.6} against {reference:.6}, {error:+.3}%");
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{line}\n"));
    assert!(error.abs() <= limit, "{line} (limit {limit}%)");
}

/// The solvers that are installed.
fn solvers() -> Vec<SolverConfig> {
    ["nastran95", "calculix"]
        .into_iter()
        .filter_map(config)
        .collect()
}

fn at(set: &ResultSet, name: &str, node: Id) -> f64 {
    set.vector(name)
        .and_then(|v| v.get(node))
        .unwrap_or_else(|| panic!("no {name} at {node} in {}", set.title))
}

/// (frequency, magnitude, phase in degrees) of T1 at node 1.
fn response(results: &Results) -> Vec<(f64, f64, f64)> {
    let imaginary = format!("{}{}", names::T1, names::IMAGINARY);
    results
        .sets
        .iter()
        .filter_map(|s| match s.kind {
            ResultKind::Frequency { frequency_hz } => {
                let (re, im) = (at(s, names::T1, 1), at(s, &imaginary, 1));
                Some((frequency_hz, re.hypot(im), im.atan2(re).to_degrees()))
            }
            _ => None,
        })
        .collect()
}

fn history(results: &Results) -> Vec<(f64, f64)> {
    results
        .sets
        .iter()
        .filter_map(|s| match s.kind {
            ResultKind::Step { time } => Some((time, at(s, names::T1, 1))),
            _ => None,
        })
        .collect()
}

/// Resonance F / (k 2 zeta) of one degree of freedom: modal with a damping
/// ratio, modal with structural damping G, direct with G.
#[test]
fn oscillator_resonance() {
    let natural = (K / M).sqrt() / (2.0 * PI);
    for config in solvers() {
        let cases = [
            ("modal, ratio 0.05", DynamicMethod::Modal, ZETA, None),
            ("modal, G 0.1", DynamicMethod::Modal, 0.0, Some(2.0 * ZETA)),
            (
                "direct, G 0.1",
                DynamicMethod::Direct,
                0.0,
                Some(2.0 * ZETA),
            ),
        ];
        for (name, method, damping, g) in cases {
            if method == DynamicMethod::Direct && config.key == "calculix" {
                continue;
            }
            let mut a = job(AnalysisKind::FrequencyResponse {
                f_start: 0.5 * natural,
                f_end: 1.5 * natural,
                steps: 5,
                damping,
            });
            a.settings.method = method;
            a.settings.modes = Some(1);
            a.settings.structural_damping = g;
            if config.key == "calculix" {
                a.settings.frequency_bias = Some(1.0);
            }
            let points = response(&run(&config, &oscillator(), &a));
            assert!(points.len() >= 5, "{points:?}");
            let peak = points
                .iter()
                .copied()
                .fold((0.0, 0.0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
            check(
                &config.key,
                &format!("oscillator, {name}: peak"),
                peak.1,
                F / (K * 2.0 * ZETA),
                0.5,
            );
            check(
                &config.key,
                &format!("oscillator, {name}: peak phase (deg)"),
                peak.2,
                -90.0,
                0.5,
            );
            // Away from resonance: structural damping differs from viscous.
            let &(f, magnitude, _) = points.first().unwrap();
            let r = f / natural;
            let imaginary = if g.is_some() && method == DynamicMethod::Direct {
                2.0 * ZETA
            } else {
                2.0 * ZETA * r
            };
            check(
                &config.key,
                &format!("oscillator, {name}: at half the natural frequency"),
                magnitude,
                F / K / ((1.0 - r * r).powi(2) + imaginary.powi(2)).sqrt(),
                0.5,
            );
        }
    }
}

/// A half-sine pulse one period long, undamped, against Duhamel's integral.
#[test]
fn oscillator_half_sine_pulse() {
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
    for config in solvers() {
        for method in [DynamicMethod::Modal, DynamicMethod::Direct] {
            let mut a = job(AnalysisKind::Transient {
                time_step: pulse / 200.0,
                steps: 500,
                damping: 0.0,
            });
            a.settings.method = method;
            a.settings.modes = Some(1);
            a.settings.load_functions.insert(1, 3);
            let found = history(&run(&config, &m, &a));
            assert!(found.len() >= 500, "{}", found.len());
            let largest = found.iter().map(|p| p.1.abs()).fold(0.0, f64::max);
            let reference = found.iter().map(|p| exact(p.0).abs()).fold(0.0, f64::max);
            let apart = found
                .iter()
                .map(|p| (p.1 - exact(p.0)).abs() / s)
                .fold(0.0, f64::max);
            let name = format!("half-sine pulse, {method:?}");
            check(
                &config.key,
                &format!("{name}: largest displacement"),
                largest,
                reference,
                1.0,
            );
            assert!(apart < 0.03, "{} {name}: {apart} F/k", config.key);
            let _ = std::io::Write::write_fmt(
                &mut std::io::stderr(),
                format_args!(
                    "BENCH {} {name}: furthest from the closed form {:.3}% of F/k\n",
                    config.key,
                    100.0 * apart
                ),
            );
        }
    }
}

/// A step load on the damped oscillator: modal overshoot, and the direct
/// solution undamped (twice the static displacement).
#[test]
fn oscillator_step_load() {
    for config in solvers() {
        for (method, damping) in [(DynamicMethod::Modal, ZETA), (DynamicMethod::Direct, 0.0)] {
            let mut a = job(AnalysisKind::Transient {
                time_step: 1e-4,
                steps: 200,
                damping,
            });
            a.settings.method = method;
            a.settings.modes = Some(1);
            let found = history(&run(&config, &oscillator(), &a));
            let peak = found.iter().map(|p| p.1).fold(0.0, f64::max);
            let overshoot = (-PI * damping / (1.0 - damping * damping).sqrt()).exp();
            check(
                &config.key,
                &format!("step load, {method:?}, damping {damping}: peak"),
                peak,
                F / K * (1.0 + overshoot),
                0.5,
            );
        }
    }
}

fn temperature(results: &Results, nodes: &[Id]) -> f64 {
    let set = results.sets.last().unwrap();
    nodes
        .iter()
        .map(|&n| at(set, names::TEMPERATURE, n))
        .sum::<f64>()
        / nodes.len() as f64
}

/// A shell fin losing heat from both surfaces, its tip insulated:
/// theta(x) = theta0 cosh(m (L - x)) / cosh(m L), m^2 = 2 h / (k t).
#[test]
fn fin_with_convection() {
    let (n, length, width, t) = (20, 100.0, 10.0, 2.0);
    let (h, base, ambient) = (0.05, 100.0, 20.0);
    let mut m = strip(n, length, width, t);
    let mut all = Vec::new();
    for element in 1..=n {
        for bottom in [false, true] {
            all.push(Load::Convection {
                element,
                face: None,
                coefficient: h,
                ambient,
                bottom,
                function: None,
            });
        }
    }
    loads(&mut m, all);
    hold(&mut m, [1, 2], base);
    let slope = (2.0 * h / (CONDUCTIVITY * t)).sqrt();
    for config in solvers() {
        let results = run(&config, &m, &job(AnalysisKind::SteadyHeat));
        for (station, name) in [(n / 2, "mid length"), (n, "tip")] {
            let x = length * f64::from(station) / f64::from(n);
            let expected = ambient
                + (base - ambient) * (slope * (length - x)).cosh() / (slope * length).cosh();
            check(
                &config.key,
                &format!("fin with convection, {name} temperature (C)"),
                temperature(&results, &[2 * station + 1, 2 * station + 2]),
                expected,
                0.5,
            );
        }
    }
}

/// A brick bar held at one end with a film, a flux or point sources at the
/// other; heat generated along it.
#[test]
fn solid_conduction() {
    let (length, side, h, t0, q) = (100.0, 10.0, 1.0, 100.0, 9.0);
    let end = Some((41, 43));
    let k = CONDUCTIVITY;
    let film = Load::Convection {
        element: 10,
        face: end,
        coefficient: h,
        ambient: 0.0,
        bottom: false,
        function: None,
    };
    let flux = Load::HeatFlux {
        element: 10,
        face: end,
        flux: q,
        bottom: false,
    };
    let sources: Vec<Load> = (41..=44)
        .map(|node| Load::HeatSource {
            node,
            power: q * side * side / 4.0,
        })
        .collect();
    let generation: Vec<Load> = (1..=10)
        .map(|element| Load::HeatGeneration {
            element,
            power: 0.25,
        })
        .collect();
    let cases = [
        ("film", vec![film], t0 * (k / length) / (k / length + h)),
        ("heat flux", vec![flux], t0 + q * length / k),
        ("point sources", sources, t0 + q * length / k),
        (
            "heat generation",
            generation,
            t0 + 0.25 * length * length / (2.0 * k),
        ),
    ];
    for config in solvers() {
        for (name, all, reference) in &cases {
            let mut m = bar(10, length, side, side);
            loads(&mut m, all.clone());
            hold(&mut m, 1..=4, t0);
            let results = run(&config, &m, &job(AnalysisKind::SteadyHeat));
            check(
                &config.key,
                &format!("brick conduction, {name}: end temperature (C)"),
                temperature(&results, &[41, 42, 43, 44]),
                *reference,
                0.05,
            );
            if *name == "heat flux" {
                let set = results.sets.last().unwrap();
                check(
                    &config.key,
                    "brick conduction, heat flux: flux along x",
                    at(set, names::HEAT_FLUX_X, 5),
                    -q,
                    0.5,
                );
            }
        }
    }
}

/// A plate heated on one surface and radiating from the other settles at
/// T = (q / (eps sigma) + T_a^4)^(1/4) on the absolute scale.
#[test]
fn radiating_plate_equilibrium() {
    let (q, emissivity, ambient) = (10.0, 0.8, 20.0);
    let sigma = stefan_boltzmann_for(UNITS, ZERO).unwrap();
    let expected = (q / (emissivity * sigma) + (ambient - ZERO).powi(4)).powf(0.25) + ZERO;
    let mut a = job(AnalysisKind::SteadyHeat);
    a.settings.stefan_boltzmann = Some(sigma);
    a.settings.absolute_zero = Some(ZERO);

    let mut shell = strip(4, 40.0, 10.0, 1.0);
    let mut all = Vec::new();
    for element in 1..=4 {
        all.push(Load::HeatFlux {
            element,
            face: None,
            flux: q,
            bottom: false,
        });
        all.push(Load::Radiation {
            element,
            face: None,
            emissivity,
            ambient,
            bottom: true,
        });
    }
    loads(&mut shell, all);
    // Flux into z = 0 of a brick, radiation from z = 1.
    let mut solid = bar(4, 40.0, 10.0, 1.0);
    let mut all = Vec::new();
    for element in 1..=4 {
        let c = 4 * (element - 1);
        all.push(Load::HeatFlux {
            element,
            face: Some((c + 1, c + 6)),
            flux: q,
            bottom: false,
        });
        all.push(Load::Radiation {
            element,
            face: Some((c + 4, c + 7)),
            emissivity,
            ambient,
            bottom: false,
        });
    }
    loads(&mut solid, all);
    for config in solvers() {
        let results = run(&config, &shell, &a);
        check(
            &config.key,
            "radiating shell plate, equilibrium temperature (C)",
            temperature(&results, &[1, 5, 10]),
            expected,
            0.1,
        );
        let results = run(&config, &solid, &a);
        check(
            &config.key,
            "radiating brick plate, radiating face temperature (C)",
            temperature(&results, &[3, 4, 7, 8]),
            expected,
            0.1,
        );
    }
}

/// A small cube cooling through one face: at a Biot number of 0.001 it cools
/// as one mass, T = Ta + (T0 - Ta) exp(-h A t / (rho c V)).
#[test]
fn lumped_mass_cooling() {
    let (side, h, start, ambient) = (1.0, 0.05, 100.0, 20.0);
    let mut m = bar(1, side, side, side);
    loads(
        &mut m,
        vec![Load::Convection {
            element: 1,
            face: Some((5, 7)),
            coefficient: h,
            ambient,
            bottom: false,
            function: None,
        }],
    );
    let tau = RHO * HEAT_CAPACITY * side / h;
    // The mean temperature of a slab of small Biot number decays with
    // tau (1 + Bi / 3).
    let biot = h * side / CONDUCTIVITY;
    for config in solvers() {
        let mut a = job(AnalysisKind::TransientHeat {
            time_step: 1.0,
            steps: 150,
        });
        a.settings.initial_temperature = Some(start);
        let results = run(&config, &m, &a);
        for t in [50.0, 150.0] {
            let set = results
                .sets
                .iter()
                .find(|s| matches!(s.kind, ResultKind::Step { time } if (time - t).abs() < 1e-6))
                .unwrap_or_else(|| panic!("no set at {t}"));
            let mean = (1..=8).map(|n| at(set, names::TEMPERATURE, n)).sum::<f64>() / 8.0;
            let expected = ambient + (start - ambient) * (-t / (tau * (1.0 + biot / 3.0))).exp();
            check(
                &config.key,
                &format!("lumped mass cooling at {t} s (C)"),
                mean,
                expected,
                0.5,
            );
        }
    }
}

/// A wall at 0 whose face is suddenly held at T1, the other face insulated:
/// the series solution.
#[test]
fn wall_transient() {
    let (length, t1) = (100.0, 100.0);
    let mut m = bar(20, length, 10.0, 10.0);
    hold(&mut m, 1..=4, t1);
    loads(&mut m, Vec::new());
    let alpha = CONDUCTIVITY / (RHO * HEAT_CAPACITY);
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
    for config in solvers() {
        let mut a = job(AnalysisKind::TransientHeat {
            time_step: 2.0,
            steps: 100,
        });
        a.settings.initial_temperature = Some(0.0);
        let results = run(&config, &m, &a);
        for t in [100.0, 200.0] {
            let set = results
                .sets
                .iter()
                .find(|s| matches!(s.kind, ResultKind::Step { time } if (time - t).abs() < 1e-6))
                .unwrap_or_else(|| panic!("no set at {t}"));
            check(
                &config.key,
                &format!("wall transient, insulated face at {t} s (C)"),
                at(set, names::TEMPERATURE, 81),
                exact(length, t),
                1.5,
            );
        }
    }
}
