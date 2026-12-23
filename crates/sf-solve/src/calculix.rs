//! CalculiX CrunchiX 2.x.

use sf_model::validate::EntityKind;
use sf_model::{
    Analysis, Dialect, ElementKind, JobStatus, MaterialData, Model, PropertyData, Results,
};

use crate::{
    AnalysisFamily, Availability, DeckText, Error, Issue, JobSettings, MassFormulation,
    MethodField, MethodOption, RunFiles, Solver, SolverDef,
};

/// The CalculiX solver.
#[derive(Clone, Copy, Debug, Default)]
pub struct CalculiX;

use AnalysisFamily::{Buckling, Modes, NonlinearStatic, Static, SteadyHeat};

const ALL: &[AnalysisFamily] = &[Static, Modes, Buckling, NonlinearStatic, SteadyHeat];
/// Where the iterative solver can be used: the eigenvalue procedures need a
/// factorisation.
const ITERATIVE: &[AnalysisFamily] = &[Static, NonlinearStatic, SteadyHeat];

const fn option(
    field: MethodField,
    value: &'static str,
    label: &'static str,
    families: &'static [AnalysisFamily],
    availability: Availability,
    description: &'static str,
) -> MethodOption {
    MethodOption {
        field,
        value,
        label,
        description,
        families,
        availability,
    }
}

const YES: Availability = Availability::Available;

/// Option value and the text after `SOLVER=`.
const SOLVERS: [(&str, &str); 5] = [
    ("spooles", "SPOOLES"),
    ("iterative-scaling", "ITERATIVE SCALING"),
    ("iterative-cholesky", "ITERATIVE CHOLESKY"),
    ("pardiso", "PARDISO"),
    ("pastix", "PASTIX"),
];

static DEF: SolverDef = SolverDef {
    key: "calculix",
    name: "CalculiX",
    dialect: Dialect::CalculiX,
    analyses: ALL,
    unsupported_elements: &[
        (ElementKind::Bush, "CalculiX has no CBUSH element"),
        (ElementKind::Shear, "CalculiX has no shear panel element"),
    ],
    executable_names: &["ccx_i4_static.exe", "ccx.exe", "ccx"],
    deck_extension: "inp",
    arguments: &["-i", "{job}"],
    scratch_extensions: &["12d", "cvg", "sta"],
    scratch_files: &["spooles.out"],
    output_extensions: &["dat", "frd", "sta", "cvg", "12d"],
    methods: &[
        option(MethodField::EquationSolver, "spooles", "SPOOLES sparse direct", ALL, YES, "*STATIC, SOLVER=SPOOLES. The default of this build; multithreaded."),
        option(MethodField::EquationSolver, "iterative-scaling", "Iterative, diagonal scaling", ITERATIVE, YES, "SOLVER=ITERATIVE SCALING. Least memory; for bulky solid models. Not for plates and shells."),
        option(MethodField::EquationSolver, "iterative-cholesky", "Iterative, incomplete Cholesky", ITERATIVE, YES, "SOLVER=ITERATIVE CHOLESKY. Fewer iterations than scaling, more memory."),
        option(MethodField::EquationSolver, "pardiso", "PARDISO", ALL, Availability::NeedsOtherBuild("the bundled ccx stops with \"the PARDISO library is not linked\""), "Intel PARDISO direct solver."),
        option(MethodField::EquationSolver, "pastix", "PaStiX", ALL, Availability::NeedsOtherBuild("the bundled ccx stops with \"the PASTIX library is not linked\""), "PaStiX direct solver."),
        option(MethodField::Threads, "", "Parallel threads", ALL, YES, "OMP_NUM_THREADS, CCX_NPROC_STIFFNESS and _RESULTS: matrix assembly and stress recovery. The SPOOLES factorisation stays on one thread."),
        option(MethodField::Extra, "CCX_NPROC_EQUATION_SOLVER=4", "Multithreaded SPOOLES", ALL, Availability::NeedsOtherBuild("the bundled ccx sometimes returns wrong displacements, reporting success, with more than one SPOOLES thread"), "Parallel factorisation."),
        option(MethodField::EigenMethod, "LANCZOS", "Lanczos (ARPACK)", &[Modes, Buckling], YES, "The only method CalculiX has."),
        option(MethodField::Mass, "lumped", "Lumped mass", &[Modes], Availability::NotOffered("CalculiX forms consistent mass in frequency steps"), "Diagonal element mass."),
    ],
};

const THREAD_VARIABLES: [&str; 3] = [
    "OMP_NUM_THREADS",
    "CCX_NPROC_STIFFNESS",
    "CCX_NPROC_RESULTS",
];

/// Threads of the SPOOLES factorisation. The bundled build gives wrong
/// displacements now and then, with a successful status, when this is above 1
/// (docs/SOLVERS.md), so it is held at 1 unless the user sets it.
const EQUATION_THREADS: &str = "CCX_NPROC_EQUATION_SOLVER";

fn keyword(value: &str) -> Option<&'static str> {
    SOLVERS.iter().find(|(v, _)| *v == value).map(|(_, k)| *k)
}

impl Solver for CalculiX {
    fn def(&self) -> &'static SolverDef {
        &DEF
    }

    fn check(&self, model: &Model, analysis: &Analysis, settings: &JobSettings) -> Vec<Issue> {
        let mut out = Vec::new();
        for p in model.properties.values() {
            if matches!(p.data, PropertyData::Laminate { .. }) {
                let flat = model.elements.values().find(|e| {
                    e.pid == p.id && matches!(e.kind, ElementKind::Tria3 | ElementKind::Quad4)
                });
                if let Some(e) = flat {
                    out.push(Issue::error("CalculiX takes composite layups only on 8-node quadrilaterals and 6-node triangles").on(EntityKind::Element, e.id));
                }
            }
        }
        for m in model.materials.values() {
            if matches!(m.data, MaterialData::Anisotropic2d { .. }) {
                out.push(
                    Issue::error("2D anisotropic stiffness (MAT2) cannot be written for CalculiX")
                        .on(EntityKind::Material, m.id),
                );
            }
        }
        let family = AnalysisFamily::of(&analysis.kind);
        let solution = &settings.solution;
        if let Some(value) = &solution.equation_solver {
            match DEF
                .methods
                .iter()
                .find(|m| m.field == MethodField::EquationSolver && m.value == value)
            {
                None => out.push(Issue::error(format!(
                    "CalculiX has no equation solver \"{value}\" ({})",
                    SOLVERS.map(|s| s.0).join(", ")
                ))),
                Some(m) if !m.families.contains(&family) => out.push(Issue::warning(format!(
                    "{} does not apply to a {family:?} analysis: CalculiX uses its default solver",
                    m.label
                ))),
                Some(MethodOption {
                    availability: Availability::NeedsOtherBuild(why),
                    label,
                    ..
                }) => out.push(Issue::warning(format!(
                    "{label} needs another CalculiX build: {why}"
                ))),
                _ => {}
            }
        }
        if let Some(method) = &solution.eigen_method {
            if !method.is_empty() && !method.eq_ignore_ascii_case("LANCZOS") {
                out.push(Issue::warning(format!(
                    "CalculiX has no eigenvalue method {method}: Lanczos is used"
                )));
            }
        }
        if solution
            .extra
            .get(EQUATION_THREADS)
            .and_then(|v| v.trim().parse::<u32>().ok())
            .is_some_and(|n| n > 1)
        {
            out.push(Issue::warning("more than one SPOOLES thread: the bundled ccx can return wrong results without saying so"));
        }
        if solution.mass == Some(MassFormulation::Lumped) {
            out.push(Issue::warning(
                "CalculiX has no lumped-mass option: consistent mass is used",
            ));
        }
        out
    }

    fn write_deck(
        &self,
        model: &Model,
        analysis: &Analysis,
        settings: &JobSettings,
    ) -> Result<DeckText, Error> {
        let solver = settings
            .solution
            .equation_solver
            .as_deref()
            .and_then(keyword);
        // Executive and case control kept by a Nastran import would be read as data.
        let mut own = analysis.clone();
        own.extra_lines
            .retain(|l| !l.starts_with("EXEC:") && !l.starts_with("CASE:"));
        let left_out = analysis.extra_lines.len() - own.extra_lines.len();
        let written = sf_calculix::write_inp_solver(model, Some(&own), &settings.calculix, solver)
            .map_err(|e| Error::Deck(e.to_string()))?;
        let mut warnings = written.warnings;
        if left_out > 0 {
            warnings.push(format!("{left_out} Nastran executive / case control line(s) are not written to a CalculiX deck"));
        }
        Ok(DeckText {
            text: written.text,
            warnings,
        })
    }

    fn default_environment(&self) -> Vec<(String, String)> {
        vec![(EQUATION_THREADS.to_string(), "1".to_string())]
    }

    fn environment(&self, settings: &JobSettings) -> Vec<(String, String)> {
        let solution = &settings.solution;
        let mut out = Vec::new();
        if let Some(n) = solution.threads.filter(|&n| n > 0) {
            // Each of them: an inherited CCX_NPROC_* would win over OMP_NUM_THREADS.
            out.extend(THREAD_VARIABLES.map(|name| (name.to_string(), n.to_string())));
        }
        out.extend(solution.extra.iter().map(|(k, v)| (k.clone(), v.clone())));
        out
    }

    fn status(&self, _files: &RunFiles, stdout: &str, exit_code: Option<i32>) -> JobStatus {
        sf_frd::job_status(stdout, exit_code)
    }

    fn read_results(
        &self,
        files: &RunFiles,
        model: &Model,
    ) -> Result<(Results, Vec<String>), String> {
        sf_frd::read_job(&files.folder, &files.job, Some(model)).map_err(|e| e.to_string())
    }
}
