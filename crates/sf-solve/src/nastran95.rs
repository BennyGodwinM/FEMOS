//! NASA NASTRAN-95: statics, modes and buckling (rigid formats 1, 3, 5),
//! frequency and transient response (8, 9, 11, 12) and heat transfer (HEAT
//! approach 1, 3, 9). The dialect itself is in
//! `sf-n95`; this module says how the program is run.
//!
//! The program is the one `tools/build-nastran95.ps1` builds from NASA's source
//! (`docs/NASTRAN95-BUILD.md`). The deck is named on the command line (one of
//! that build's patches), the listing is the console output, the rigid formats
//! are read from `rf` beside the program and all other files are written to the
//! job folder.

use std::path::{Path, PathBuf};

use sf_model::{Analysis, Dialect, JobStatus, Model, Results};

use crate::Maturity;
use crate::{
    find_executable, AnalysisFamily, Availability, DeckText, Error, Issue, JobSettings,
    MassFormulation, MethodField, MethodOption, RunFiles, Solver, SolverConfig, SolverDef,
};

/// Why NASTRAN-95 cannot be chosen when no executable is found.
pub const NASTRAN95_NOT_INSTALLED: &str = "executable not installed: see docs/NASTRAN95-BUILD.md";

/// The NASTRAN-95 solver.
#[derive(Clone, Copy, Debug, Default)]
pub struct Nastran95;

use AnalysisFamily::{
    Buckling, FrequencyResponse, Modes, Static, SteadyHeat, Transient, TransientHeat,
};

const ALL: &[AnalysisFamily] = &[
    Static,
    Modes,
    Buckling,
    FrequencyResponse,
    Transient,
    SteadyHeat,
    TransientHeat,
];
/// Analyses that extract eigenmodes for a modal superposition, and modes itself.
const EIGEN: &[AnalysisFamily] = &[Modes, FrequencyResponse, Transient];
/// Longest `RFDIR` the patched program takes (NASA's source takes 44).
const RFDIR_WIDTH: usize = 72;
/// Most model problems listed at once.
const MAX_ISSUES: usize = 20;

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
    key: "nastran95",
    name: "NASA NASTRAN-95",
    // Marked experimental until 2026-12-23; docs/SOLVERS.md, "NASTRAN-95: the
    // evidence behind the build", has what lifted the mark.
    maturity: Maturity::Established,
    dialect: Dialect::Nastran,
    analyses: ALL,
    unsupported_elements: sf_n95::UNSUPPORTED_ELEMENTS,
    executable_names: &["nastran95.exe", "nastran95"],
    deck_extension: "nas",
    arguments: &["{job}.nas"],
    scratch_extensions: &[],
    scratch_files: &[
        "scr1", "scr2", "scr3", "scr4", "scr5", "scr6", "scr7", "scr8", "scr9", "scr10", "scr11",
        "scr12", "scr13", "scr14", "scr15", "scr16", "scr17", "scr18", "scr19", "scr20", "scr21",
        "scr22", "scr23", "scr24", "scr25", "scr26", "scr27", "scr28", "scr29", "scr30", "scr31",
        "scr32", "scr33", "scr34", "scr35", "scr36", "scr37", "scr38", "scr39", "scr40", "scr41",
        "scr42", "scr43", "scr44", "scr45", "scr46", "scr47", "scr48", "scr49", "scr50", "scr51",
        "scr52", "scr53", "scr54", "scr55", "scr56", "scr57", "scr58", "scr59", "scr60", "scr61",
        "scr62", "scr63", "scr64", "scr65", "scr66", "scr67", "scr68", "scr69", "scr70", "scr71",
        "scr72", "scr73", "scr74", "scr75", "scr76", "scr77", "scr78", "scr79", "scr80", "scr81",
        "scr82", "scr83", "scr84", "scr85", "scr86", "scr87", "scr88", "scr89", "scr90",
        // The program opens the file names given as `none` for units it does not use.
        "none",
    ],
    output_extensions: &["log", "f03", "pun", "nptp", "dic", "plt"],
    methods: &[
        option(
            MethodField::EigenMethod,
            "FEER",
            "FEER (tridiagonal reduction)",
            &[Modes, Buckling, FrequencyResponse, Transient],
            YES,
            "EIGR / EIGB FEER. The default.",
        ),
        option(
            MethodField::EigenMethod,
            "INV",
            "Inverse power",
            &[Modes],
            YES,
            "EIGR INV. Needs an upper frequency and a number of modes.",
        ),
        option(
            MethodField::EigenMethod,
            "DET",
            "Determinant",
            &[Modes],
            YES,
            "EIGR DET. Needs an upper frequency and a number of modes.",
        ),
        option(
            MethodField::EigenMethod,
            "GIV",
            "Givens",
            EIGEN,
            YES,
            "EIGR GIV, dense; every free component needs mass.",
        ),
        option(
            MethodField::EigenMethod,
            "MGIV",
            "Modified Givens",
            EIGEN,
            YES,
            "EIGR MGIV, dense. Small models only.",
        ),
        option(
            MethodField::EigenMethod,
            "LANCZOS",
            "Lanczos",
            &[Modes, Buckling, FrequencyResponse, Transient],
            Availability::NotOffered("NASTRAN-95 predates it: there is no EIGRL entry"),
            "Lanczos iteration.",
        ),
        option(
            MethodField::Mass,
            "coupled",
            "Coupled mass",
            EIGEN,
            YES,
            "PARAM,COUPMASS,1 (bars, rods and plates).",
        ),
        option(
            MethodField::Threads,
            "",
            "Parallel threads",
            ALL,
            Availability::NotOffered("NASTRAN-95 is single-threaded"),
            "Multithreaded factorisation.",
        ),
    ],
};

/// The analysis with the job's method choices applied to it.
fn chosen(analysis: &Analysis, settings: &JobSettings) -> Analysis {
    let mut a = analysis.clone();
    let solution = &settings.solution;
    a.solution.eigen_method.clone_from(&solution.eigen_method);
    for (name, value) in &solution.extra {
        a.params
            .entry(name.to_ascii_uppercase())
            .or_insert_with(|| value.clone());
    }
    a
}

/// The variable of the user's configuration, whatever its case.
fn configured<'a>(config: &'a SolverConfig, name: &str) -> Option<&'a str> {
    config
        .env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// The rigid format folder: `RFDIR` if configured, else `rf` beside the program.
fn rigid_formats(config: &SolverConfig, program: &Path) -> Option<PathBuf> {
    match configured(config, "RFDIR") {
        Some(dir) => Some(PathBuf::from(dir)),
        None => program.parent().map(|d| d.join("rf")),
    }
}

impl Solver for Nastran95 {
    fn def(&self) -> &'static SolverDef {
        &DEF
    }

    fn check(&self, model: &Model, analysis: &Analysis, settings: &JobSettings) -> Vec<Issue> {
        let mut out = Vec::new();
        let analysis = chosen(analysis, settings);
        let listed = |kind| DEF.unsupported_elements.iter().any(|u| u.0 == kind);
        // Elements of unsupported kinds are already counted by the caller.
        let refused = sf_n95::refusals(model, &analysis)
            .into_iter()
            .filter(|r| match r.entity {
                Some((sf_model::validate::EntityKind::Element, id)) => {
                    model.elements.get(&id).is_none_or(|e| !listed(e.kind))
                }
                _ => true,
            });
        for r in refused.take(MAX_ISSUES) {
            let issue = Issue::error(r.message);
            out.push(match r.entity {
                Some((kind, id)) => issue.on(kind, id),
                None => issue,
            });
        }
        let solution = &settings.solution;
        if solution.equation_solver.is_some() {
            out.push(Issue::warning(
                "NASTRAN-95 has no choice of equation solver: the choice is ignored",
            ));
        }
        if solution.threads.is_some_and(|n| n > 1) {
            out.push(Issue::warning(
                "the thread count is ignored: NASTRAN-95 is single-threaded",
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
        let options = sf_n95::Options {
            time_minutes: settings.nastran.nastran95_time,
            coupled_mass: settings.solution.mass == Some(MassFormulation::Coupled),
            ..sf_n95::Options::default()
        };
        let written = sf_n95::write_deck(model, &chosen(analysis, settings), &options)
            .map_err(|e| Error::Deck(e.to_string()))?;
        Ok(DeckText {
            files: Vec::new(),
            text: written.text,
            warnings: written.warnings,
        })
    }

    /// What NASA's run script sets: working folder, memory sizes in words, and
    /// `none` for each file not used (`mds/nastrn.f` reads them all).
    fn default_environment(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = [
            ("DIRCTY", "."),
            // Unit 3; must differ from the `<job>.log` the console goes to.
            ("LOGNM", "nastran.f03"),
            ("DBMEM", "12000000"),
            ("OCMEM", "2000000"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into();
        let unused = [
            "NPTPNM", "PLTNM", "DICTNM", "PUNCHNM", "OPTPNM", "FTN11", "FTN12",
        ]
        .map(str::to_string)
        .into_iter()
        .chain((13..=21).map(|n| format!("FTN{n}")))
        .chain((1..=10).map(|n| format!("SOF{n}")));
        out.extend(unused.map(|name| (name, "none".to_string())));
        out
    }

    fn environment(&self, _settings: &JobSettings) -> Vec<(String, String)> {
        Vec::new()
    }

    fn forced_environment(
        &self,
        config: &SolverConfig,
        _settings: &JobSettings,
    ) -> Vec<(String, String)> {
        if configured(config, "RFDIR").is_some() {
            return Vec::new();
        }
        find_executable(&DEF, config)
            .ok()
            .and_then(|program| rigid_formats(config, &program))
            .map(|dir| ("RFDIR".to_string(), dir.display().to_string()))
            .into_iter()
            .collect()
    }

    /// A rigid format folder too deep for the program's path field is copied into
    /// the job folder and named from there.
    fn localise(
        &self,
        files: &RunFiles,
        environment: &mut std::collections::BTreeMap<String, String>,
    ) -> Result<(), String> {
        let Some((_, value)) = environment
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case("RFDIR"))
        else {
            return Ok(());
        };
        if value.len() <= RFDIR_WIDTH {
            return Ok(());
        }
        let from = PathBuf::from(value.as_str());
        let to = files.folder.join("rf");
        let copy = || -> std::io::Result<()> {
            std::fs::create_dir_all(&to)?;
            for entry in std::fs::read_dir(&from)? {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    std::fs::copy(entry.path(), to.join(entry.file_name()))?;
                }
            }
            Ok(())
        };
        copy().map_err(|e| format!("the rigid format folder {value} could not be copied: {e}"))?;
        *value = "rf".to_string();
        Ok(())
    }

    fn check_environment(&self, config: &SolverConfig, _settings: &JobSettings) -> Vec<Issue> {
        let Ok(program) = find_executable(&DEF, config) else {
            return vec![Issue::error(format!(
                "{}: {NASTRAN95_NOT_INSTALLED}",
                DEF.name
            ))];
        };
        let Some(dir) = rigid_formats(config, &program) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if !dir.join("NASINFO").is_file() {
            out.push(Issue::error(format!(
                "no NASINFO in {}: NASTRAN-95 needs the rigid format folder (rf) of its source",
                dir.display()
            )));
        }
        out
    }

    fn status(&self, _files: &RunFiles, stdout: &str, _exit_code: Option<i32>) -> JobStatus {
        sf_n95::job_status(stdout)
    }

    fn read_results(
        &self,
        files: &RunFiles,
        model: &Model,
    ) -> Result<(Results, Vec<String>), String> {
        // The listing is the console output, which the runner keeps in the log.
        let listing = files.read("log").ok_or("the listing is missing")?;
        // A heat transfer deck records how its results map back to the model.
        let deck = files.read("nas");
        sf_n95::read_listing_of(&listing, Some(model), deck.as_deref()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_executable_is_said_so() {
        let config = SolverConfig {
            executable: Some(PathBuf::from("no-such-nastran95.exe")),
            ..SolverConfig::default()
        };
        let issues = Nastran95.check_environment(&config, &JobSettings::default());
        assert_eq!(issues.len(), 1);
        assert!(issues[0].message.ends_with(NASTRAN95_NOT_INSTALLED));
    }

    #[test]
    fn every_unit_name_of_the_main_program_is_given() {
        let env = Nastran95.default_environment();
        for name in ["DIRCTY", "LOGNM", "OCMEM", "FTN21", "SOF10", "PUNCHNM"] {
            assert!(env.iter().any(|(k, _)| k == name), "{name}");
        }
    }
}
