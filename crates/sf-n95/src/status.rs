//! The verdict of a run, from the printed listing. The exit code is not used.

use sf_model::JobStatus;

const END: &str = "* * * END OF JOB * * *";
// The last is how a crash of its file system shows: the job still "ends".
const FATAL: [&str; 3] = [
    "USER FATAL MESSAGE",
    "SYSTEM FATAL MESSAGE",
    "I/O SUBSYSTEM ERROR",
];
const WARNING: [&str; 3] = [
    "USER WARNING MESSAGE",
    "SYSTEM WARNING MESSAGE",
    "POTENTIALLY FATAL MESSAGE",
];
/// Most messages of one severity that are passed on.
const LIMIT: usize = 100;

/// Success needs the end-of-job banner and no fatal message.
pub fn job_status(listing: &str) -> JobStatus {
    let mut status = JobStatus::default();
    let mut lines = listing.lines().peekable();
    while let Some(line) = lines.next() {
        let into = if FATAL.iter().any(|k| line.contains(k)) {
            &mut status.errors
        } else if WARNING.iter().any(|k| line.contains(k)) {
            &mut status.warnings
        } else {
            continue;
        };
        if into.len() >= LIMIT {
            continue;
        }
        let mut message = line
            .trim_start_matches(['0', '1', ' ', '*'])
            .trim()
            .to_string();
        // The explanation follows on the next lines, up to a blank one.
        for _ in 0..3 {
            let Some(next) = lines.peek().map(|l| l.trim()) else {
                break;
            };
            if next.is_empty() || next.contains("***") || next.starts_with(['0', '1', '*']) {
                break;
            }
            message.push(' ');
            message.push_str(next);
            lines.next();
        }
        into.push(message);
    }
    // The nonlinear heat solution ends normally even when it did not converge
    // (message 3086 gives the reason it stopped), and a divergence prints NaN.
    if let Some(line) = listing
        .lines()
        .find(|l| l.contains("MESSAGE 3086") && !l.contains("NORMAL CONVERGENCE"))
    {
        status.errors.push(format!(
            "the nonlinear solution did not converge: {}",
            line.trim_start_matches(['0', '1', ' ', '*']).trim()
        ));
    }
    if listing
        .lines()
        .any(|l| l.split_whitespace().any(|w| w == "NaN"))
    {
        status
            .errors
            .push("the listing holds NaN: the solution diverged".to_string());
    }
    status.ok = listing.contains(END) && status.errors.is_empty();
    if !status.ok && status.errors.is_empty() {
        status
            .errors
            .push("NASTRAN-95 did not reach the end of the job: see the listing".to_string());
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_of_job_without_a_fatal_message_is_success() {
        let good = "0*** SYSTEM WARNING MESSAGE 3022\n DATA TRANSFER\n\n * * * END OF JOB * * *\n";
        let status = job_status(good);
        assert!(status.ok);
        assert_eq!(
            status.warnings,
            ["SYSTEM WARNING MESSAGE 3022 DATA TRANSFER"]
        );

        let fatal =
            "0*** USER FATAL MESSAGE 204, COLD START NO BULK DATA.\n\n * * * END OF JOB * * *\n";
        let status = job_status(fatal);
        assert!(!status.ok);
        assert_eq!(
            status.errors,
            ["USER FATAL MESSAGE 204, COLD START NO BULK DATA."]
        );

        let cut = job_status("some text");
        assert!(!cut.ok && cut.errors.len() == 1);

        let possible = "0*** USER POTENTIALLY FATAL MESSAGE 5\n\n* * * END OF JOB * * *";
        assert!(job_status(possible).ok);
    }
}
