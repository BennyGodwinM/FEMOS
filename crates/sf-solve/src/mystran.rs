//! MYSTRAN 19: `SOL 101`, `103` and `105`.

use sf_model::validate::EntityKind;
use sf_model::{
    Analysis, AnalysisKind, Dialect, ElementKind, JobStatus, Model, PropertyData, Results,
};

use crate::Maturity;
use crate::{
    AnalysisFamily, Availability, DeckText, Error, Issue, JobSettings, MassFormulation,
    MethodField, MethodOption, RunFiles, Solver, SolverDef, MYSTRAN_SOLID_BUCKLING,
};

/// The MYSTRAN solver.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mystran;

use AnalysisFamily::{Buckling, Modes, Static};

const ALL: &[AnalysisFamily] = &[Static, Modes, Buckling];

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

static DEF: SolverDef = SolverDef {
    key: "mystran",
    name: "MYSTRAN",
    maturity: Maturity::Established,
    dialect: Dialect::Nastran,
    analyses: ALL,
    unsupported_elements: &[
        (ElementKind::Beam, "MYSTRAN 19 cannot run CBEAM"),
        (ElementKind::Tria6, "MYSTRAN 19 cannot run CTRIA6"),
    ],
    executable_names: &["mystran-19.0.0-windows-x86_64.exe", "mystran.exe", "mystran"],
    deck_extension: "bdf",
    arguments: &["{job}.bdf"],
    scratch_extensions: &[
        "BUG", "SEQ", "F21", "F25", "OU1", "OU2", "OU3", "OU4", "OU5", "OU6", "OU7", "OU8", "OU9", "OT1", "OT2", "OT3",
        "OT4", "OT5", "OT6", "OT7", "OT8", "OT9", "L1A", "L1B", "L1C", "L1D", "L1E", "L1F", "L1G", "L1H", "L1I", "L1J",
        "L1K", "L1L", "L1M", "L1N", "L1O", "L1P", "L1Q", "L1R", "L1S", "L1T", "L1U", "L1V", "L1W", "L1X", "L1Y", "L1Z",
    ],
    scratch_files: &[],
    output_extensions: &["F06", "ERR", "OP2", "NEU", "PCH"],
    methods: &[
        option(MethodField::EquationSolver, "sparse", "Sparse direct (SuperLU)", ALL, YES, "PARAM,SOLLIB,SPARSE. The default."),
        option(MethodField::EquationSolver, "banded", "Banded direct (LAPACK)", ALL, YES, "PARAM,SOLLIB,BANDED. Cost grows with the bandwidth; can suit small or long, thin meshes."),
        option(MethodField::Extra, "SPARSTOR=SYM", "Symmetric matrix storage", ALL, Availability::NotOffered("in 19.0.0 it stops the default sparse solver, fails for modes and buckling, and is slower with the banded one"), "PARAM,SPARSTOR,SYM stores one triangle of each matrix."),
        option(MethodField::EigenMethod, "LANCZOS", "Lanczos (ARPACK)", &[Modes, Buckling], YES, "EIGRL. The default."),
        option(MethodField::EigenMethod, "GIV", "Givens", &[Modes], YES, "EIGR GIV, dense. Fails unless every free degree of freedom has mass (shells and bars leave rotations massless)."),
        option(MethodField::EigenMethod, "MGIV", "Modified Givens", &[Modes, Buckling], YES, "EIGR MGIV, dense. Small models only."),
        option(MethodField::EigenMethod, "INV", "Inverse power", &[Modes, Buckling], YES, "EIGR INV. Finds only the lowest root."),
        option(MethodField::Threads, "", "Parallel threads", ALL, Availability::NeedsOtherBuild("PARAM,SLU_NTHR exists only in a build with SuperLU_MT; the released 19.0.0 executable is single-threaded"), "Multithreaded factorisation."),
        option(MethodField::Mass, "coupled", "Coupled mass", &[Modes], Availability::NotOffered("MYSTRAN 19.0.0 has no coupled-mass parameter"), "Consistent element mass."),
    ],
};

const EIGEN: [&str; 4] = ["LANCZOS", "GIV", "MGIV", "INV"];

/// The method asked for: the job's choice, else the analysis's own.
fn eigen_method(analysis: &Analysis, settings: &JobSettings) -> Option<String> {
    let own = match &analysis.kind {
        AnalysisKind::Modes { method, .. } if !method.is_empty() => Some(method.as_str()),
        _ => None,
    };
    settings
        .solution
        .eigen_method
        .as_deref()
        .filter(|m| !m.is_empty())
        .or(own)
        .map(str::to_ascii_uppercase)
}

fn has_param(analysis: &Analysis, name: &str) -> bool {
    analysis.params.keys().any(|k| k.eq_ignore_ascii_case(name))
}

impl Solver for Mystran {
    fn def(&self) -> &'static SolverDef {
        &DEF
    }

    fn check(&self, model: &Model, analysis: &Analysis, settings: &JobSettings) -> Vec<Issue> {
        let mut out = Vec::new();
        for e in model.elements.values() {
            if e.kind == ElementKind::Spring && e.nodes.len() == 1 {
                out.push(
                    Issue::error(
                        "MYSTRAN rejects a grounded spring: connect it to a fully constrained node",
                    )
                    .on(EntityKind::Element, e.id),
                );
            }
        }
        // MYSTRAN wants PSOLID IN for linear hexa / penta and refuses it for TET10.
        for p in model
            .properties
            .values()
            .filter(|p| matches!(p.data, PropertyData::Solid { .. }))
        {
            let used = |kinds: &[ElementKind]| {
                model
                    .elements
                    .values()
                    .any(|e| e.pid == p.id && kinds.contains(&e.kind))
            };
            if used(&[ElementKind::Tetra10]) && used(&[ElementKind::Hexa8, ElementKind::Penta6]) {
                out.push(Issue::error("MYSTRAN needs separate solid properties for 10-node tetrahedra and 8-node hexahedra / 6-node wedges").on(EntityKind::Property, p.id));
            }
        }
        let loads: std::collections::BTreeSet<u32> = analysis
            .subcases
            .iter()
            .filter_map(|s| s.load_set)
            .flat_map(|id| match model.load_combinations.get(&id) {
                Some(c) => c.terms.iter().map(|t| t.1).collect(),
                None => vec![id],
            })
            .collect();
        let on_solid = loads
            .iter()
            .filter_map(|id| model.load_sets.get(id))
            .flat_map(|s| &s.loads)
            .find_map(|l| match l {
                sf_model::Load::Pressure { element, .. } => model
                    .elements
                    .get(element)
                    .filter(|e| e.kind.shape() == sf_model::topology::Shape::Solid),
                _ => None,
            });
        if let Some(e) = on_solid {
            out.push(
                Issue::error(
                    "MYSTRAN 19.0.0 does not read a pressure on a solid element face (PLOAD4 G1 G3/G4): use CalculiX, or apply nodal forces",
                )
                .on(EntityKind::Element, e.id),
            );
        }
        if settings.checks.mystran_solid_buckling
            && matches!(analysis.kind, AnalysisKind::Buckling { .. })
        {
            if let Some(e) = model
                .elements
                .values()
                .find(|e| e.kind.shape() == sf_model::topology::Shape::Solid)
            {
                out.push(Issue::warning(format!(
                    "MYSTRAN 19.0.0 is known to under-predict linear buckling of solid elements when the preload carries shear: about 17% below CalculiX on a tip-loaded block of 8-node hexahedra (10-node tetrahedra 18%), but 3% above it on an axial column. Compare with CalculiX [rule {MYSTRAN_SOLID_BUCKLING}]"
                )).on(EntityKind::Element, e.id));
            }
        }
        let solution = &settings.solution;
        if let Some(solver) = &solution.equation_solver {
            if !["sparse", "banded"].contains(&solver.as_str()) {
                out.push(Issue::error(format!(
                    "MYSTRAN has no equation solver \"{solver}\" (sparse, banded)"
                )));
            }
        }
        let param = |name: &str| {
            analysis
                .params
                .iter()
                .chain(&solution.extra)
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.trim().to_ascii_uppercase())
        };
        let banded = param("SOLLIB").map_or_else(
            || solution.equation_solver.as_deref() == Some("banded"),
            |v| v == "BANDED",
        );
        if param("SPARSTOR").as_deref() == Some("SYM")
            && !(banded && analysis.kind == AnalysisKind::Static)
        {
            out.push(Issue::error(
                "MYSTRAN 19 runs PARAM SPARSTOR SYM only for statics with the banded solver",
            ));
        }
        if let Some(method) = eigen_method(analysis, settings) {
            let family = AnalysisFamily::of(&analysis.kind);
            if matches!(family, Modes | Buckling) && !EIGEN.contains(&method.as_str()) {
                out.push(Issue::error(format!(
                    "MYSTRAN has no eigenvalue method \"{method}\" ({})",
                    EIGEN.join(", ")
                )));
            }
        }
        if solution.threads.is_some_and(|n| n > 1) {
            out.push(Issue::warning(
                "the thread count is ignored: this MYSTRAN build is single-threaded",
            ));
        }
        if solution.mass == Some(MassFormulation::Coupled) {
            out.push(Issue::warning(
                "MYSTRAN has no coupled mass: lumped mass is used",
            ));
        }
        out.extend(
            crate::formulation::unknown_choices("mystran", solution)
                .into_iter()
                .map(Issue::warning),
        );
        out
    }

    fn write_deck(
        &self,
        model: &Model,
        analysis: &Analysis,
        settings: &JobSettings,
    ) -> Result<DeckText, Error> {
        let mut a = analysis.clone();
        let mut warnings = Vec::new();
        let solution = &settings.solution;
        let mut params = Vec::new();
        if let Some(solver) = &solution.equation_solver {
            params.push(("SOLLIB".to_string(), solver.to_ascii_uppercase()));
        }
        params.extend(
            solution
                .extra
                .iter()
                .map(|(k, v)| (k.to_ascii_uppercase(), v.clone())),
        );
        for (name, value) in params {
            if has_param(analysis, &name) {
                warnings.push(format!(
                    "PARAM {name} is set on the analysis; that value is used"
                ));
            } else {
                a.params.insert(name, value);
            }
        }
        let method = eigen_method(analysis, settings);
        if let (AnalysisKind::Modes { method: own, .. }, Some(method)) = (&mut a.kind, &method) {
            own.clone_from(method);
        }
        // Model keywords of another dialect have no place in bulk data.
        let lines = a.extra_lines.len();
        a.extra_lines.retain(|l| !l.starts_with("MODEL:"));
        if a.extra_lines.len() < lines {
            warnings.push(format!(
                "{} CalculiX model line(s) are not written to a MYSTRAN deck",
                lines - a.extra_lines.len()
            ));
        }
        let mut options = settings.nastran.clone();
        options.flavor = sf_nastran::Flavor::Mystran;
        let mut model = std::borrow::Cow::Borrowed(model);
        if crate::formulation::apply_mystran(&mut options, solution)
            && !model.solid_options.is_empty()
        {
            // The analysis chose: what the properties hold does not apply.
            for own in model.to_mut().solid_options.values_mut() {
                own.integration.clear();
                own.isop.clear();
            }
        }
        let buckling = matches!(a.kind, AnalysisKind::Buckling { .. })
            .then_some(method.as_deref())
            .flatten();
        let written = sf_nastran::write_bdf_solution(&model, Some(&a), &options, buckling)
            .map_err(|e| Error::Deck(e.to_string()))?;
        warnings.extend(written.warnings);
        let text = crate::formulation::mystran_corner_requests(&written.text, solution)
            .unwrap_or(written.text);
        Ok(DeckText {
            text,
            warnings,
            files: Vec::new(),
        })
    }

    fn environment(&self, _settings: &JobSettings) -> Vec<(String, String)> {
        Vec::new()
    }

    fn status(&self, files: &RunFiles, stdout: &str, _exit_code: Option<i32>) -> JobStatus {
        sf_f06::job_status(stdout, files.read("F06").as_deref())
    }

    fn read_results(
        &self,
        files: &RunFiles,
        model: &Model,
    ) -> Result<(Results, Vec<String>), String> {
        sf_f06::read_f06_file(files.file("F06"), Some(model)).map_err(|e| e.to_string())
    }
}
