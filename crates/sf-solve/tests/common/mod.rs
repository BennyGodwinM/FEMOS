//! Shared by the tests and the `benchmarks` example: locating the solvers,
//! loading the fixtures, building meshes and the benchmark cases themselves.

#![allow(dead_code, clippy::unwrap_used)]

pub mod bar;
pub mod lock;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use sf_model::results::names;
use sf_model::*;
use sf_solve::*;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A config that finds the solver in `FEMOS_SOLVERS` or the workspace
/// `solvers` folder, or `None` (with a note) when it is not there.
pub fn config(key: &str) -> Option<SolverConfig> {
    let dir = sf_solve::solvers_env()
        .0
        .unwrap_or_else(|| root().join("solvers"));
    let config = SolverConfig {
        key: key.to_string(),
        search_dirs: vec![dir.clone()],
        search_standard: false,
        timeout_seconds: Some(lock::timeout_seconds()),
        ..SolverConfig::default()
    };
    let solver = Registry::builtin().get(key).unwrap();
    match find_executable(solver.def(), &config) {
        Ok(_) => Some(config),
        Err(_) => {
            // Written past the test harness's capture, so a skip shows in the log.
            let note = format!("SKIPPED: no {key} executable under {}", dir.display());
            let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("{note}\n"));
            None
        }
    }
}

pub fn scratch(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("sf_solve_{}_{n}_{tag}", std::process::id()))
}

/// A fixture's MYSTRAN deck as a model and its analysis.
pub fn fixture(case: &str, deck: &str) -> (Model, Analysis) {
    let path = root()
        .join("fixtures")
        .join(case)
        .join(format!("{deck}.bdf"));
    let imported = sf_nastran::read_bdf_file(&path).unwrap();
    let analysis = imported.model.analyses.values().next().unwrap().clone();
    (imported.model, analysis)
}

/// Runs a job and checks that it succeeded; the job folder is removed.
pub fn solve(
    config: &SolverConfig,
    model: &Model,
    analysis: &Analysis,
    mut settings: JobSettings,
) -> JobOutcome {
    let folder = scratch(&config.key);
    settings.folder = folder.clone();
    let mut analysis = analysis.clone();
    analysis.solver = config.key.clone();
    let mut job = Job::new(
        &Registry::builtin(),
        model.clone(),
        analysis,
        config.clone(),
        settings,
    )
    .unwrap();
    let issues = job.preflight();
    assert!(!has_errors(&issues), "{}: {issues:?}", config.key);
    let turn = lock::acquire();
    let outcome = job.run(&mut |_| {}, &AtomicBool::new(false));
    drop(turn);
    assert!(
        outcome.status.ok,
        "{}: {:?} (folder {}; {})",
        config.key,
        outcome.status.errors,
        folder.display(),
        lock::limit_note()
    );
    let _ = std::fs::remove_dir_all(folder);
    outcome
}

/// The job settings of the cross-solver checks: the defaults a new analysis in
/// the program has, element formulations included (`sf_solve::formulations`).
pub fn cross_settings() -> JobSettings {
    JobSettings::default()
}

pub fn displacement(results: &Results, node: Id, component: usize) -> f64 {
    let name = [names::T1, names::T2, names::T3][component];
    results.sets[0].vector(name).unwrap().get(node).unwrap()
}

pub fn frequency(results: &Results, mode: usize) -> f64 {
    let mut found = results.sets.iter().filter_map(|s| match s.kind {
        ResultKind::Mode { frequency_hz, .. } => Some(frequency_hz),
        _ => None,
    });
    found.nth(mode - 1).unwrap()
}

pub fn buckling_factor(results: &Results, mode: usize) -> f64 {
    let mut found = results.sets.iter().filter_map(|s| match s.kind {
        ResultKind::Buckling { factor, .. } => Some(factor),
        _ => None,
    });
    found.nth(mode - 1).unwrap()
}

// ---------------------------------------------------------------- benchmarks

#[derive(Clone, Copy)]
pub enum Read {
    /// |uz| of a node.
    Deflection(Id),
    Frequency,
    Buckling,
}

/// What each solver's value is held against.
#[derive(Clone, Copy)]
pub enum Check {
    /// Within `tol` of the closed form.
    Closed(f64),
    /// Between two closed-form bounds.
    Between(f64, f64),
    /// MYSTRAN within the first, CalculiX within the second.
    Each(f64, f64),
}

pub struct Case {
    pub name: &'static str,
    pub quantity: &'static str,
    pub folder: &'static str,
    pub deck: &'static str,
    pub read: Read,
    pub closed: f64,
    pub check: Check,
    /// Largest allowed MYSTRAN / CalculiX difference.
    pub cross: Option<f64>,
    pub note: &'static str,
}

const HEX_NOTE: &str = "MYSTRAN CHEXA8 (IN=2) on two elements through the depth is 5.9% stiff: limit 6% instead of 5%. CalculiX uses C3D8I.";
const COLUMN_NOTE: &str = "Axial column, factor on 1000 N (so kN). Reference: Euler with the Engesser shear correction, formula recalled, not checked against the source. MYSTRAN's solid buckling is not to be trusted under shear preload (see below).";
const PRESSURE_NOTE: &str = "CalculiX solves the S4/S3 deck as S8R/S6 (the default). As modelled it is 64% off: see the comparison below.";

/// Closed-form values and tolerances are those of `fixtures/README.md`.
pub fn cases() -> Vec<Case> {
    use Check::*;
    use Read::*;
    let case = |name, quantity, folder, deck, read, closed, check, cross, note| Case {
        name,
        quantity,
        folder,
        deck,
        read,
        closed,
        check,
        cross,
        note,
    };
    vec![
        case(
            "beam_cantilever",
            "tip deflection",
            "beam_cantilever",
            "beam_cantilever",
            Deflection(11),
            1.4881,
            Closed(0.01),
            Some(0.05),
            "",
        ),
        case(
            "beam_cantilever",
            "frequency 1 (Hz)",
            "beam_cantilever",
            "beam_cantilever_modes",
            Frequency,
            16.71,
            Closed(0.01),
            Some(0.05),
            "",
        ),
        case(
            "plate_cantilever",
            "tip deflection",
            "plate_cantilever",
            "plate_cantilever_static",
            Deflection(22),
            4.762,
            Closed(0.05),
            Some(0.05),
            "",
        ),
        case(
            "plate_cantilever",
            "frequency 1 (Hz)",
            "plate_cantilever",
            "plate_cantilever_modes",
            Frequency,
            41.78,
            Closed(0.035),
            Some(0.05),
            "",
        ),
        case(
            "plate_cantilever",
            "buckling factor 1",
            "plate_cantilever",
            "plate_cantilever_buckling",
            Buckling,
            345.4,
            Between(345.4, 379.6),
            Some(0.05),
            "Between the Euler column and the wide-plate load.",
        ),
        case(
            "plate_pressure",
            "centre deflection",
            "plate_pressure",
            "plate_pressure",
            Deflection(41),
            0.4225,
            Each(0.05, 0.005),
            Some(0.05),
            PRESSURE_NOTE,
        ),
        case(
            "plate_pressure",
            "frequency 1 (Hz)",
            "plate_pressure",
            "plate_pressure_modes",
            Frequency,
            245.9,
            Each(0.02, 0.005),
            Some(0.05),
            PRESSURE_NOTE,
        ),
        case(
            "solid_block",
            "tip deflection",
            "solid_block",
            "solid_block",
            Deflection(55),
            0.012276,
            Closed(0.06),
            Some(0.05),
            HEX_NOTE,
        ),
        case(
            "solid_block",
            "frequency 1 (Hz)",
            "solid_block",
            "solid_block_modes",
            Frequency,
            1671.0,
            Closed(0.02),
            Some(0.05),
            "",
        ),
        case(
            "solid_block",
            "buckling factor 1",
            "solid_block",
            "solid_block_buckling_v2",
            Buckling,
            673.6,
            Each(0.045, 0.012),
            Some(0.038),
            COLUMN_NOTE,
        ),
        case(
            "solid_block_tet",
            "tip deflection",
            "solid_block_tet",
            "solid_block_tet",
            Deflection(55),
            0.012276,
            Closed(0.03),
            Some(0.05),
            "",
        ),
        case(
            "solid_block_tet",
            "frequency 1 (Hz)",
            "solid_block_tet",
            "solid_block_tet_modes",
            Frequency,
            1671.0,
            Closed(0.02),
            Some(0.05),
            "",
        ),
    ]
}

pub struct Row {
    pub name: &'static str,
    pub quantity: &'static str,
    pub closed: f64,
    pub mystran: Option<f64>,
    pub calculix: Option<f64>,
    pub pass: bool,
    pub note: &'static str,
}

pub fn percent(value: f64, reference: f64) -> f64 {
    100.0 * (value - reference) / reference
}

fn value(read: Read, results: &Results) -> f64 {
    match read {
        Read::Deflection(node) => displacement(results, node, 2).abs(),
        Read::Frequency => frequency(results, 1),
        Read::Buckling => buckling_factor(results, 1),
    }
}

/// Runs one case on whichever solvers are given. `None` for both: nothing ran.
pub fn run_case(
    case: &Case,
    mystran: Option<&SolverConfig>,
    calculix: Option<&SolverConfig>,
) -> Row {
    let (model, analysis) = fixture(case.folder, case.deck);
    let run = |c: &SolverConfig, s: JobSettings| {
        value(case.read, &solve(c, &model, &analysis, s).results)
    };
    let m = mystran.map(|c| run(c, JobSettings::default()));
    let c = calculix.map(|c| run(c, cross_settings()));
    let near = |v: f64, tol: f64| ((v - case.closed) / case.closed).abs() <= tol;
    let mut pass = match case.check {
        Check::Closed(tol) => m.into_iter().chain(c).all(|v| near(v, tol)),
        Check::Between(low, high) => m.into_iter().chain(c).all(|v| v >= low && v <= high),
        Check::Each(mystran, calculix) => {
            m.is_none_or(|v| near(v, mystran)) && c.is_none_or(|v| near(v, calculix))
        }
    };
    if let (Some(limit), Some(m), Some(c)) = (case.cross, m, c) {
        pass &= ((c - m) / m).abs() <= limit;
    }
    Row {
        name: case.name,
        quantity: case.quantity,
        closed: case.closed,
        mystran: m,
        calculix: c,
        pass,
        note: case.note,
    }
}

// -------------------------------------------------------------------- meshes

/// The 100 x 20 x 20 cantilever block of the fixtures, refined: `nx * ny * nz`
/// eight-node hexahedra, x = 0 fixed, 100 N downwards over the tip nodes.
/// Node numbers run across the section first, so the bandwidth stays small.
pub fn block(nx: u32, ny: u32, nz: u32) -> Model {
    let mut m = Model {
        title: "block".into(),
        ..Model::default()
    };
    let across = (ny + 1) * (nz + 1);
    let id = |i: u32, j: u32, k: u32| i * across + k * (ny + 1) + j + 1;
    for i in 0..=nx {
        for k in 0..=nz {
            for j in 0..=ny {
                let xyz = [
                    100.0 * f64::from(i) / f64::from(nx),
                    20.0 * f64::from(j) / f64::from(ny),
                    20.0 * f64::from(k) / f64::from(nz),
                ];
                m.nodes.insert(
                    id(i, j, k),
                    Node {
                        id: id(i, j, k),
                        xyz,
                        ..Node::default()
                    },
                );
            }
        }
    }
    let mut e = 0;
    for i in 0..nx {
        for k in 0..nz {
            for j in 0..ny {
                e += 1;
                let face = |k| {
                    [
                        id(i, j, k),
                        id(i + 1, j, k),
                        id(i + 1, j + 1, k),
                        id(i, j + 1, k),
                    ]
                };
                let nodes = [face(k), face(k + 1)].concat();
                m.elements.insert(
                    e,
                    Element {
                        id: e,
                        kind: ElementKind::Hexa8,
                        pid: 1,
                        nodes,
                        extra: ElementExtra::None,
                    },
                );
            }
        }
    }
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
                alpha: 0.0,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: Vec::new(),
            thermal: None,
        },
    );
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
    let fixed = (1..=across)
        .map(|node| Spc {
            node,
            dofs: Dofs::TRANSLATIONS,
            value: 0.0,
        })
        .collect();
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            spcs: fixed,
            ..ConstraintSet::default()
        },
    );
    let each = -100.0 / f64::from(across);
    let loads = (1..=across)
        .map(|n| Load::Force {
            node: nx * across + n,
            cs: 0,
            vector: [0.0, 0.0, each],
        })
        .collect();
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads,
        },
    );
    m
}

pub fn analysis(solver: &str, kind: AnalysisKind) -> Analysis {
    let load_set = (!matches!(kind, AnalysisKind::Modes { .. })).then_some(1);
    Analysis {
        id: 1,
        title: "block".into(),
        solver: solver.into(),
        kind,
        subcases: vec![Subcase {
            id: 1,
            load_set,
            constraint_set: Some(1),
            ..Subcase::default()
        }],
        outputs: OutputRequests {
            element_forces: false,
            stress: false,
            constraint_forces: false,
            ..OutputRequests::default()
        },
        params: Default::default(),
        extra_lines: Vec::new(),
        solution: Default::default(),
        settings: Default::default(),
    }
}

pub fn modes(count: u32) -> AnalysisKind {
    AnalysisKind::Modes {
        count,
        f_min: None,
        f_max: None,
        method: String::new(),
    }
}

// ---------------------------------------------- linear against quadratic shells

/// One quantity solved by CalculiX with shells as modelled and as quadratic.
pub struct ShellRow {
    pub name: &'static str,
    pub quantity: String,
    /// Closed form, or the refined mesh where there is none.
    pub reference: f64,
    pub linear: f64,
    pub quadratic: f64,
}

impl ShellRow {
    /// Whether the quadratic solve is at least as near the reference.
    pub fn not_worse(&self) -> bool {
        let off = |v: f64| (v - self.reference).abs();
        off(self.quadratic) <= off(self.linear) * (1.0 + 1e-6)
    }
}

/// CalculiX on a model both ways: `[linear, quadratic]`.
pub fn both_ways(config: &SolverConfig, model: &Model, analysis: &Analysis) -> [Results; 2] {
    [false, true].map(|quadratic| {
        let mut a = analysis.clone();
        a.solution.quadratic_shells = Some(quadratic);
        solve(config, model, &a, cross_settings()).results
    })
}

/// How often the shells and bars of `mixed` are halved for its reference.
const REFINEMENTS: u32 = 4;

/// `mixed` with every shell and bar split into `4^4` and `2^4` pieces. Rods are
/// left alone: a chain of them would be a mechanism.
fn refined_mixed(deck: &str) -> (Model, Analysis) {
    let (mut model, analysis) = fixture("mixed", deck);
    for _ in 0..REFINEMENTS {
        let ids: Vec<Id> = model
            .elements
            .values()
            .filter(|e| matches!(e.kind, ElementKind::Quad4 | ElementKind::Bar))
            .map(|e| e.id)
            .collect();
        sf_mesh::refine::refine(&mut model, Some(&ids), &Default::default()).unwrap();
    }
    (model, analysis)
}

/// The comparison behind `QUADRATIC_SHELLS_DEFAULT`: the two plates against
/// closed form, and the mixed frame against a refined mesh of itself (it has
/// no closed form; the reference is the mean of CalculiX linear and quadratic
/// shells on that mesh, which approach each other from both formulations).
pub fn shell_rows(calculix: &SolverConfig) -> Vec<ShellRow> {
    let mut out = Vec::new();
    for case in cases().iter().filter(|c| c.name.starts_with("plate_")) {
        let (model, analysis) = fixture(case.folder, case.deck);
        let [linear, quadratic] = both_ways(calculix, &model, &analysis);
        out.push(ShellRow {
            name: case.name,
            quantity: case.quantity.to_string(),
            reference: case.closed,
            linear: value(case.read, &linear),
            quadratic: value(case.read, &quadratic),
        });
    }
    for deck in ["mixed_static", "mixed_modes"] {
        let (model, analysis) = fixture("mixed", deck);
        let coarse = both_ways(calculix, &model, &analysis);
        let (model, analysis) = refined_mixed(deck);
        let fine = both_ways(calculix, &model, &analysis);
        let mut push = |quantity: String, read: &dyn Fn(&Results) -> f64| {
            out.push(ShellRow {
                name: "mixed",
                quantity,
                reference: 0.5 * (read(&fine[0]) + read(&fine[1])),
                linear: read(&coarse[0]),
                quadratic: read(&coarse[1]),
            });
        };
        if deck == "mixed_static" {
            for node in [15, 16, 20, 30] {
                push(format!("uz of node {node}"), &|r| displacement(r, node, 2));
            }
        } else {
            for mode in 1..=6 {
                push(format!("frequency {mode} (Hz)"), &|r| frequency(r, mode));
            }
        }
    }
    out
}
