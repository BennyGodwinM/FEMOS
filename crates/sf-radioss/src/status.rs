//! What the console text of the Starter and the Engine says.

use sf_model::JobStatus;

/// Whether a line (in capitals) reports an error. The cycle table of the
/// Engine has a column headed "ERROR" (the energy error), which is none.
fn is_error(upper: &str) -> bool {
    upper.starts_with("ERROR ID")
        || upper.contains("** ERROR")
        || upper.contains(".. ERROR")
        || upper.contains("ERROR TERMINATION")
}

/// Most messages kept of each kind.
const MAX: usize = 50;

/// Both programs close with `NORMAL TERMINATION`; the run succeeded only if
/// each did (`programs` of them) and none reported an error.
pub fn job_status(stdout: &str, exit_code: Option<i32>, programs: usize) -> JobStatus {
    let mut status = JobStatus::default();
    let mut normal = 0;
    for line in stdout.lines().map(str::trim) {
        // The Starter says "TERMINATION WITH WARNING" when it has any.
        if line.contains("NORMAL TERMINATION") || line.contains("TERMINATION WITH WARNING") {
            normal += 1;
            continue;
        }
        let upper = line.to_ascii_uppercase();
        // The summary "0 ERROR(S)" is not an error; "3 ERROR(S)" is.
        let count = |word: &str| {
            upper
                .strip_suffix(word)
                .and_then(|n| n.trim().parse::<u64>().ok())
        };
        let list = if let Some(n) = count("ERROR(S)") {
            if n == 0 {
                continue;
            }
            &mut status.errors
        } else if let Some(n) = count("WARNING(S)") {
            if n == 0 {
                continue;
            }
            &mut status.warnings
        } else if is_error(&upper) {
            &mut status.errors
        } else if upper.contains("WARNING ID") {
            &mut status.warnings
        } else {
            continue;
        };
        if list.len() < MAX {
            list.push(line.to_string());
        }
    }
    if exit_code.is_some_and(|c| c != 0) && status.errors.is_empty() {
        status.errors.push(format!(
            "the program ended with exit code {}: see the log and the .out listings",
            exit_code.unwrap_or_default()
        ));
    }
    if normal < programs && status.errors.is_empty() {
        status.errors.push(format!(
            "only {normal} of {programs} programs printed \"NORMAL TERMINATION\": see the log"
        ));
    }
    status.ok = status.errors.is_empty();
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_needs_both_programs_to_end_normally() {
        let one = "     NORMAL TERMINATION\n              0 ERROR(S)\n              0 WARNING(S)\n";
        assert!(!job_status(one, Some(0), 2).ok);
        let both = format!("{one}\n NORMAL TERMINATION\n");
        let s = job_status(&both, Some(0), 2);
        assert!(
            s.ok && s.errors.is_empty() && s.warnings.is_empty(),
            "{s:?}"
        );
        assert!(!job_status(&both, Some(3), 2).ok);
    }

    #[test]
    fn errors_and_warnings_are_kept() {
        let text = "*** ERROR : WRONG RADIOSS INPUT FILE NAME: job.rad\n     2 ERROR(S)\n     1 WARNING(S)\n";
        let s = job_status(text, Some(0), 1);
        assert!(!s.ok);
        assert_eq!(s.errors.len(), 2);
        assert_eq!(s.warnings.len(), 1);
        assert!(!job_status("", None, 2).ok);
        // The heading of the cycle table is not an error.
        let table = "   CYCLE    TIME      TIME-STEP  ELEMENT          ERROR  I-ENERGY\n NORMAL TERMINATION\n";
        assert!(job_status(table, Some(0), 1).ok);
    }
}
