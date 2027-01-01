//! What the console log of ElmerSolver says.
//!
//! The closing banner `*** Elmer Solver: ALL DONE ***`, the `Version: ` line and
//! the eigenvalue lines were read in `fem/src/ElmerSolver.F90` and
//! `EigenSolve.F90`; error lines start with `ERROR::` (seen from 26.1). The 26.1
//! build calls itself `Version: 9.0`.

use sf_model::JobStatus;

/// Most messages kept of each kind.
const MAX: usize = 50;

/// The run succeeded only if the closing banner was printed and no error was.
pub fn job_status(stdout: &str) -> JobStatus {
    let mut status = JobStatus::default();
    let mut done = false;
    for line in stdout.lines().map(str::trim) {
        done |= line.contains("Elmer Solver: ALL DONE");
        let list = if line.starts_with("ERROR::") {
            &mut status.errors
        } else if line.starts_with("WARNING::") {
            &mut status.warnings
        } else {
            continue;
        };
        if list.len() < MAX {
            list.push(line.to_string());
        }
    }
    if !done && status.errors.is_empty() {
        status
            .errors
            .push("ElmerSolver did not print \"ALL DONE\": see the log".to_string());
    }
    status.ok = done && status.errors.is_empty();
    status
}

/// The version in the banner or in the output of `ElmerSolver --version`.
pub fn version(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.split_once("Version:")?.1;
        let word = rest.split_whitespace().next()?.trim_end_matches([',', '.']);
        word.starts_with(|c: char| c.is_ascii_digit())
            .then(|| word.to_string())
    })
}

/// Eigenvalues (real parts) by mode number, from the lines
/// `EigenSolve: 1:  <real> <imaginary>` of the log at output level 5.
pub fn eigenvalues(stdout: &str) -> Vec<(u32, f64)> {
    let mut out: Vec<(u32, f64)> = Vec::new();
    for line in stdout.lines() {
        let Some((_, rest)) = line.split_once("EigenSolve:") else {
            continue;
        };
        let Some((number, values)) = rest.split_once(':') else {
            continue;
        };
        let (Ok(number), Some(value)) = (
            number.trim().parse::<u32>(),
            values
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok()),
        ) else {
            continue;
        };
        out.retain(|e| e.0 != number);
        out.push((number, value));
    }
    out.sort_by_key(|e| e.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_needs_the_closing_banner() {
        assert!(job_status("MAIN: x\nElmerSolver: *** Elmer Solver: ALL DONE ***\n").ok);
        let bad = job_status("ERROR:: LoadMesh: no file\n");
        assert!(!bad.ok);
        assert_eq!(bad.errors.len(), 1);
        assert!(!job_status("").ok);
    }

    #[test]
    fn version_and_eigenvalues() {
        assert_eq!(
            version("MAIN: Version: 26.1 (Rev: ab, Compiled: x)").as_deref(),
            Some("26.1")
        );
        assert_eq!(version("no banner"), None);
        let log = "EigenSolve: 2:    4.0E+02   0.0E+00\nEigenSolve: 1:    1.0E+02   0.0E+00\n\
                   EigenSolve: Computing: done\n";
        assert_eq!(eigenvalues(log), vec![(1, 100.0), (2, 400.0)]);
    }
}
