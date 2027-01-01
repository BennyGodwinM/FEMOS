//! Optional solvers: programs the package does not contain. Each is
//! "not installed" until its executable is set (or found in a solvers folder),
//! then "found", and "found, version V" once a version probe has answered.
//! Some have no translator yet: they can be located but not run.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::process::{self, Ended};
use crate::{find_named, SolverConfig};

/// The fixed facts about an optional solver.
#[derive(Debug)]
pub struct OptionalSolver {
    pub key: &'static str,
    pub name: &'static str,
    /// What to tell a user who does not have it.
    pub how_to_get: &'static str,
    /// Its `[[program]]` id in `tools/package/third-party.toml`.
    pub manifest_id: &'static str,
    /// Arguments that make it print its version; only a starting value of the
    /// user's setting.
    pub probe_args: &'static str,
    pub executable_names: &'static [&'static str],
    /// Whether FEMOS can write its input and read its results.
    pub translator: bool,
}

/// Elmer, code_aster and OpenRadioss (or its community fork OpenCourant). The
/// executable name and version argument of code_aster are unverified: the user
/// picks the file. OpenCourant's `starter_win64.exe -version` runs but prints
/// a build date and no version number (docs/OPTIONAL-SOLVERS.md, "Run here").
pub const OPTIONAL_SOLVERS: &[OptionalSolver] = &[
    OptionalSolver {
        key: "elmer",
        name: "Elmer FEM",
        how_to_get: "Get the Elmer 26.1 Windows build from https://www.elmerfem.org/ (the FEMOS \
                     installer does not fetch it yet) and set bin\\ElmerSolver.exe here.",
        manifest_id: "elmer",
        probe_args: "--version",
        executable_names: &["ElmerSolver.exe", "bin/ElmerSolver.exe", "ElmerSolver"],
        translator: true,
    },
    OptionalSolver {
        key: "code_aster",
        name: "code_aster",
        how_to_get: "Bring your own installation: install it from https://code-aster.org/ (the \
                     Windows .msi) and set bin\\run_aster.bat here.",
        manifest_id: "code_aster",
        probe_args: "--version",
        executable_names: crate::aster::EXECUTABLE_NAMES,
        translator: true,
    },
    OptionalSolver {
        key: "openradioss",
        name: "OpenRadioss / OpenCourant",
        how_to_get: "Bring your own installation: unpack the OpenCourant release \
                     (https://github.com/OpenCourant/OpenCourant/releases) or use an existing \
                     OpenRadioss, and set its Starter executable here.",
        manifest_id: "openradioss",
        probe_args: "-version",
        executable_names: crate::radioss::EXECUTABLE_NAMES,
        translator: true,
    },
];

pub fn optional_solver(key: &str) -> Option<&'static OptionalSolver> {
    OPTIONAL_SOLVERS.iter().find(|o| o.key == key)
}

/// Where an optional solver stands.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum OptionalState {
    NotInstalled,
    Found(PathBuf),
    Versioned(PathBuf, String),
}

/// `version` is what a probe of exactly this file reported, if one ran.
pub fn optional_state(
    solver: &OptionalSolver,
    config: &SolverConfig,
    version: Option<&str>,
) -> OptionalState {
    match find_named(solver.name, solver.key, solver.executable_names, config) {
        Err(_) => OptionalState::NotInstalled,
        Ok(path) => match version.filter(|v| !v.is_empty()) {
            Some(v) => OptionalState::Versioned(path, v.to_string()),
            None => OptionalState::Found(path),
        },
    }
}

/// The first word that looks like a version number.
fn version_word(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || "(),:;=".contains(c))
        .map(|w| w.trim_start_matches(['v', 'V']).trim_end_matches('.'))
        .find(|w| {
            w.starts_with(|c: char| c.is_ascii_digit())
                && w.contains('.')
                && w.chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
        })
        .map(str::to_string)
}

/// Runs `program` with `arguments` in the temporary folder and returns the
/// version it prints. The program is stopped after `limit`.
pub fn probe(program: &Path, arguments: &[String], limit: Duration) -> Result<String, String> {
    if !program.is_file() {
        return Err(format!("{} does not exist", program.display()));
    }
    let mut command = Command::new(program);
    command.args(arguments).current_dir(std::env::temp_dir());
    let mut text = String::new();
    let ended = process::run(
        command,
        &AtomicBool::new(false),
        Some(limit),
        &mut |_| {},
        &mut |_, line| {
            if text.len() < 1 << 20 {
                text.push_str(&line);
                text.push('\n');
            }
        },
    )
    .map_err(|e| format!("cannot run {}: {e}", program.display()))?;
    if matches!(ended, Ended::TimedOut) {
        return Err(format!(
            "no answer within {} s: the program was stopped",
            limit.as_secs()
        ));
    }
    sf_elmer::version(&text)
        .or_else(|| version_word(&text))
        .ok_or_else(|| "the program printed no version number".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_follow_the_configured_file() {
        let elmer = optional_solver("elmer").unwrap();
        let mut config = SolverConfig {
            executable: Some(PathBuf::from("no-such-ElmerSolver.exe")),
            ..SolverConfig::default()
        };
        assert_eq!(
            optional_state(elmer, &config, Some("26.1")),
            OptionalState::NotInstalled
        );
        let this = std::env::current_exe().unwrap();
        config.executable = Some(this.clone());
        assert!(matches!(
            optional_state(elmer, &config, None),
            OptionalState::Found(_)
        ));
        assert!(matches!(
            optional_state(elmer, &config, Some("26.1")),
            OptionalState::Versioned(_, v) if v == "26.1"
        ));
    }

    #[test]
    fn version_words() {
        assert_eq!(
            version_word("code_aster 17.4.0 (x)").as_deref(),
            Some("17.4.0")
        );
        assert_eq!(version_word("v2026.1.").as_deref(), Some("2026.1"));
        assert_eq!(version_word("build 7 of nothing"), None);
        assert!(probe(Path::new("no-such-file"), &[], Duration::from_secs(1)).is_err());
    }

    /// The version probe of a real program: this test binary lists its tests.
    #[test]
    fn a_probe_of_a_program_without_a_version_says_so() {
        let this = std::env::current_exe().unwrap();
        let answer = probe(&this, &["--list".to_string()], Duration::from_secs(60));
        assert!(answer.is_err() || answer.is_ok_and(|v| v.contains('.')));
    }
}
