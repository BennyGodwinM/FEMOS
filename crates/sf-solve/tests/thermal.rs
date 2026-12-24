//! Closed-form benchmarks of radiation, shell heat loads, a film coefficient
//! that depends on temperature and modal damping tabled against frequency.
//! References and limits are recorded in `docs/BENCHMARKS.md`, "Radiation,
//! shell heat loads and damping tables". Units: N, mm, t, s, degrees Celsius,
//! mW. Run with `-- --nocapture` to see every value.

mod common;

use std::f64::consts::PI;
use std::sync::atomic::AtomicBool;

use common::*;
use sf_model::results::names;
use sf_model::*;
use sf_solve::*;

const K: f64 = 45.0;
const UNITS: &str = "N, mm, t, s";
const ZERO: f64 = -273.15;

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
                rho: 7.85e-9,
                alpha: 1.2e-5,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: Some(Thermal {
                conductivity: K,
                specific_heat: 4.6e8,
            }),
        },
    );
}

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

/// A strip of `n` shells along x, `length` by `width`, `t` thick. Nodes of
/// station `i` are `2 i + 1` and `2 i + 2`.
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
        m.elements.insert(
            i + 1,
            Element {
                id: i + 1,
                kind: ElementKind::Quad4,
                pid: 1,
                nodes: vec![a + 1, a + 3, a + 4, a + 2],
                extra: ElementExtra::Shell {
                    material_angle: MaterialAngle::Theta(0.0),
                    z_offset: 0.0,
                    corner_thickness: None,
                },
            },
        );
    }
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: String::new(),
            data: PropertyData::Shell {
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
        },
    );
    m.constraint_sets.insert(1, ConstraintSet::default());
    m
}

/// A bar of `n` hexahedra along x, section `b` x `h`; station `i` holds the
/// nodes `4 i + 1 ..= 4 i + 4`.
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
    m.constraint_sets.insert(1, ConstraintSet::default());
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

fn hold_temperature(m: &mut Model, nodes: impl IntoIterator<Item = Id>, value: f64) {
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
        solver: "calculix".into(),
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

fn run(config: &SolverConfig, model: &Model, analysis: &Analysis) -> JobOutcome {
    let folder = scratch("thermal");
    let settings = JobSettings {
        folder,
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
    let errors: Vec<_> = job
        .preflight()
        .into_iter()
        .filter(|i| i.severity == sf_model::validate::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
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
    outcome
}

fn check(name: &str, value: f64, reference: f64, limit: f64) {
    let error = percent(value, reference);
    let line = format!("BENCH {name}: {value:.6} against {reference:.6}, {error:+.3}%");
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{line}\n"));
    assert!(error.abs() <= limit, "{line} (limit {limit}%)");
}

fn temperature(outcome: &JobOutcome, nodes: &[Id]) -> f64 {
    let set = outcome.results.sets.last().unwrap();
    let v = set
        .vector(names::TEMPERATURE)
        .unwrap_or_else(|| panic!("no temperatures in {}", set.title));
    nodes.iter().map(|&n| v.get(n).unwrap()).sum::<f64>() / nodes.len() as f64
}

/// A plate heated on one surface and radiating from the other settles at
/// T = (q / (eps sigma) + T_a^4)^(1/4) on the absolute scale.
#[test]
fn radiating_plate_equilibrium() {
    let Some(config) = config("calculix") else {
        return;
    };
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
    let outcome = run(&config, &shell, &a);
    check(
        "radiating shell plate, equilibrium temperature (C)",
        temperature(&outcome, &[1, 5, 10]),
        expected,
        0.1,
    );

    // The same on a brick: flux into z = 0, radiation from z = 1.
    let mut solid = bar(4, 40.0, 10.0, 1.0);
    let mut all = Vec::new();
    for element in 1..=4 {
        let a = 4 * (element - 1);
        all.push(Load::HeatFlux {
            element,
            face: Some((a + 1, a + 6)),
            flux: q,
            bottom: false,
        });
        all.push(Load::Radiation {
            element,
            face: Some((a + 4, a + 7)),
            emissivity,
            ambient,
            bottom: false,
        });
    }
    loads(&mut solid, all);
    let outcome = run(&config, &solid, &a);
    // The brick conducts across its thickness: the radiating face is the closed
    // form, the heated face q t / k above it.
    check(
        "radiating brick plate, radiating face temperature (C)",
        temperature(&outcome, &[3, 4, 7, 8]),
        expected,
        0.1,
    );
}

/// A shell fin held at one end, losing heat from both surfaces, its tip
/// insulated: theta(x) = theta0 cosh(m (L - x)) / cosh(m L), m^2 = 2 h / (k t).
#[test]
fn fin_with_convection_on_both_surfaces() {
    let Some(config) = config("calculix") else {
        return;
    };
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
    hold_temperature(&mut m, [1, 2], base);
    let outcome = run(&config, &m, &job(AnalysisKind::SteadyHeat));
    let slope = (2.0 * h / (K * t)).sqrt();
    for (station, name) in [(n / 2, "mid length"), (n, "tip")] {
        let x = length * f64::from(station) / f64::from(n);
        let expected =
            ambient + (base - ambient) * (slope * (length - x)).cosh() / (slope * length).cosh();
        check(
            &format!("shell fin with convection, {name} temperature (C)"),
            temperature(&outcome, &[2 * station + 1, 2 * station + 2]),
            expected,
            0.5,
        );
    }
}

/// A strip held at one end with a flux, or heat generated inside: the free end
/// is q L^2 / (2 k t), or g L^2 / (2 k), above the held one.
#[test]
fn shell_flux_and_heat_generation() {
    let Some(config) = config("calculix") else {
        return;
    };
    let (n, length, width, t, base) = (20, 100.0, 10.0, 2.0, 20.0);
    for (name, flux, generation) in [("flux", 0.5, 0.0), ("heat generation", 0.0, 0.25)] {
        let mut m = strip(n, length, width, t);
        let all = (1..=n)
            .map(|element| {
                if generation == 0.0 {
                    Load::HeatFlux {
                        element,
                        face: None,
                        flux,
                        bottom: false,
                    }
                } else {
                    Load::HeatGeneration {
                        element,
                        power: generation,
                    }
                }
            })
            .collect();
        loads(&mut m, all);
        hold_temperature(&mut m, [1, 2], base);
        let outcome = run(&config, &m, &job(AnalysisKind::SteadyHeat));
        let per_volume = flux / t + generation;
        check(
            &format!("shell strip with {name}, free end temperature (C)"),
            temperature(&outcome, &[2 * n + 1, 2 * n + 2]),
            base + per_volume * length * length / (2.0 * K),
            0.5,
        );
    }
    let mut m = bar(n, length, width, t);
    let all = (1..=n)
        .map(|element| Load::HeatGeneration {
            element,
            power: 0.25,
        })
        .collect();
    loads(&mut m, all);
    hold_temperature(&mut m, 1..=4, base);
    let outcome = run(&config, &m, &job(AnalysisKind::SteadyHeat));
    check(
        "brick bar with heat generation, free end temperature (C)",
        temperature(&outcome, &[4 * n + 1, 4 * n + 2, 4 * n + 3, 4 * n + 4]),
        base + 0.25 * length * length / (2.0 * K),
        0.5,
    );
}

/// A bar held at one end with a film at the other whose coefficient rises with
/// the surface temperature, h = h0 (1 + u / 100), u the rise above ambient:
/// k (theta0 - u) / L = h0 (1 + u / 100) u.
#[test]
fn film_coefficient_that_depends_on_temperature() {
    let Some(config) = config("calculix") else {
        return;
    };
    let (n, length, side) = (10, 100.0, 10.0);
    let (h0, base, ambient) = (0.5, 120.0, 20.0);
    let theta = base - ambient;
    let (a2, a1, a0) = (h0 / 100.0, h0 + K / length, -K * theta / length);
    let u = (-a1 + (a1 * a1 - 4.0 * a2 * a0).sqrt()) / (2.0 * a2);
    let mut m = bar(n, length, side, side);
    m.functions.insert(
        1,
        Function {
            id: 1,
            title: "h against T".into(),
            domain: FunctionDomain::Temperature,
            points: vec![[ambient, 1.0], [ambient + 200.0, 3.0]],
            ..Function::default()
        },
    );
    let last = 4 * (n - 1);
    loads(
        &mut m,
        vec![Load::Convection {
            element: n,
            face: Some((last + 5, last + 7)),
            coefficient: h0,
            ambient,
            bottom: false,
            function: Some(1),
        }],
    );
    hold_temperature(&mut m, 1..=4, base);
    let outcome = run(&config, &m, &job(AnalysisKind::SteadyHeat));
    check(
        "film coefficient against temperature, rise of the film face (K)",
        temperature(&outcome, &[4 * n + 1, 4 * n + 2, 4 * n + 3, 4 * n + 4]) - ambient,
        u,
        0.1,
    );
    assert!(
        outcome
            .deck_warnings
            .iter()
            .any(|w| w.contains("agrees with the surface temperature")),
        "{:?}",
        outcome.deck_warnings
    );
}

const F: f64 = 10.0;
/// (stiffness, mass, damping ratio) of two oscillators that do not couple.
const OSCILLATORS: [(f64, f64, f64); 2] = [(1000.0, 0.001, 0.05), (4000.0, 0.00025, 0.02)];

/// Each oscillator is a grounded spring and a point mass at its own node, free
/// in x and loaded by F.
fn two_oscillators() -> Model {
    let mut m = Model::default();
    let mut held = Vec::new();
    for (i, &(k, mass, _)) in OSCILLATORS.iter().enumerate() {
        let id = i as u32 + 1;
        node(&mut m, id, [10.0 * f64::from(id), 0.0, 0.0]);
        m.properties.insert(
            id,
            Property {
                id,
                title: String::new(),
                data: PropertyData::Spring { k, ge: 0.0, s: 0.0 },
            },
        );
        m.elements.insert(
            id,
            Element {
                id,
                kind: ElementKind::Spring,
                pid: id,
                nodes: vec![id],
                extra: ElementExtra::Spring {
                    dof_a: 1,
                    dof_b: 0,
                    k: None,
                    ge: 0.0,
                    s: 0.0,
                },
            },
        );
        m.elements.insert(
            id + 10,
            Element {
                id: id + 10,
                kind: ElementKind::Mass,
                pid: 0,
                nodes: vec![id],
                extra: ElementExtra::Mass {
                    cs: 0,
                    mass,
                    offset: [0.0; 3],
                    inertia: [0.0; 6],
                },
            },
        );
        held.push(Spc {
            node: id,
            dofs: Dofs(0b110),
            value: 0.0,
        });
    }
    // CalculiX's eigenvalue library needs more free degrees of freedom than
    // modes asked for: unloaded oscillators far above the two.
    for i in 0..4u32 {
        let id = 21 + i;
        node(&mut m, id, [10.0 * f64::from(id), 0.0, 0.0]);
        m.elements.insert(
            id,
            Element {
                id,
                kind: ElementKind::Spring,
                pid: 1,
                nodes: vec![id],
                extra: ElementExtra::Spring {
                    dof_a: 1,
                    dof_b: 0,
                    k: Some(1e6 * f64::from(i + 1)),
                    ge: 0.0,
                    s: 0.0,
                },
            },
        );
        m.elements.insert(
            id + 10,
            Element {
                id: id + 10,
                kind: ElementKind::Mass,
                pid: 0,
                nodes: vec![id],
                extra: ElementExtra::Mass {
                    cs: 0,
                    mass: 0.001,
                    offset: [0.0; 3],
                    inertia: [0.0; 6],
                },
            },
        );
        held.push(Spc {
            node: id,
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
        vec![
            Load::Force {
                node: 1,
                cs: 0,
                vector: [F, 0.0, 0.0],
            },
            Load::Force {
                node: 2,
                cs: 0,
                vector: [F, 0.0, 0.0],
            },
        ],
    );
    m
}

fn natural(i: usize) -> f64 {
    let (k, mass, _) = OSCILLATORS[i];
    (k / mass).sqrt() / (2.0 * PI)
}

/// The table holding each mode's ratio at its own frequency, in the given form.
fn damping_table(m: &mut Model, a: &mut Analysis, form: DampingForm) {
    let value = |zeta: f64| match form {
        DampingForm::Critical => zeta,
        DampingForm::Q => 0.5 / zeta,
        DampingForm::Structural => 2.0 * zeta,
    };
    m.functions.insert(
        5,
        Function {
            id: 5,
            title: "damping".into(),
            domain: FunctionDomain::Frequency,
            points: vec![
                [natural(0), value(OSCILLATORS[0].2)],
                [natural(1), value(OSCILLATORS[1].2)],
            ],
            x_log: form == DampingForm::Q,
            y_log: form == DampingForm::Q,
        },
    );
    a.settings.modes = Some(2);
    a.settings.frequency_damping = Some(FrequencyDamping { function: 5, form });
}

/// Every resonance peak is F / (k 2 zeta) with its own mode's ratio.
#[test]
fn damping_against_frequency_in_a_frequency_response() {
    let Some(config) = config("calculix") else {
        return;
    };
    for form in [
        DampingForm::Critical,
        DampingForm::Q,
        DampingForm::Structural,
    ] {
        let mut m = two_oscillators();
        let mut a = job(AnalysisKind::FrequencyResponse {
            f_start: 0.5 * natural(0),
            f_end: 1.5 * natural(1),
            steps: 5,
            damping: 0.3,
        });
        a.settings.frequency_bias = Some(1.0);
        damping_table(&mut m, &mut a, form);
        let outcome = run(&config, &m, &a);
        for (i, &(k, _, zeta)) in OSCILLATORS.iter().enumerate() {
            let id = i as u32 + 1;
            let peak = outcome
                .results
                .sets
                .iter()
                .map(|s| {
                    let re = s.vector(names::T1).unwrap().get(id).unwrap();
                    let im = s
                        .vector(&format!("{}{}", names::T1, names::IMAGINARY))
                        .unwrap()
                        .get(id)
                        .unwrap();
                    re.hypot(im)
                })
                .fold(0.0f64, f64::max);
            check(
                &format!("two modes, damping table as {form:?}: peak of mode {id}"),
                peak,
                F / (k * 2.0 * zeta),
                0.5,
            );
        }
    }
}

/// A step load: each oscillator overshoots by its own mode's ratio.
#[test]
fn damping_against_frequency_in_a_modal_transient() {
    let Some(config) = config("calculix") else {
        return;
    };
    let mut m = two_oscillators();
    let mut a = job(AnalysisKind::Transient {
        time_step: 5e-5,
        steps: 400,
        damping: 0.0,
    });
    damping_table(&mut m, &mut a, DampingForm::Critical);
    let outcome = run(&config, &m, &a);
    for (i, &(k, _, zeta)) in OSCILLATORS.iter().enumerate() {
        let id = i as u32 + 1;
        let peak = outcome
            .results
            .sets
            .iter()
            .map(|s| s.vector(names::T1).unwrap().get(id).unwrap())
            .fold(0.0f64, f64::max);
        check(
            &format!("two modes, damping table, step load: peak of mode {id}"),
            peak,
            F / k * (1.0 + (-PI * zeta / (1.0 - zeta * zeta).sqrt()).exp()),
            0.3,
        );
    }
}
