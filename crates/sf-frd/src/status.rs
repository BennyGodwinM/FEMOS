//! The solver's verdict, from its console text.

use sf_model::JobStatus;

/// Judges a CalculiX run from its console output and exit code.
///
/// A run is good when the text holds `Job finished`, the exit code, if known,
/// is 0 and no `*ERROR` was printed. Every `*ERROR` and `*WARNING` block (the message and its
/// following lines up to a blank line) is collected once.
pub fn job_status(stdout: &str, exit_code: Option<i32>) -> JobStatus {
    let mut status = JobStatus::default();
    let mut finished = false;
    let mut block: Option<(bool, String)> = None;
    let flush = |block: &mut Option<(bool, String)>, status: &mut JobStatus| {
        if let Some((error, text)) = block.take() {
            let list = if error {
                &mut status.errors
            } else {
                &mut status.warnings
            };
            if !list.contains(&text) {
                list.push(text);
            }
        }
    };
    for line in stdout.lines() {
        let trimmed = line.trim();
        let start = trimmed.starts_with("*ERROR") || trimmed.starts_with("*WARNING");
        let closing = trimmed.starts_with("Job finished") || trimmed.starts_with("CalculiX stops");
        finished |= trimmed.starts_with("Job finished");
        if start {
            flush(&mut block, &mut status);
            block = Some((trimmed.starts_with("*ERROR"), trimmed.to_string()));
        } else if trimmed.is_empty() || closing {
            flush(&mut block, &mut status);
        } else if let Some((_, text)) = &mut block {
            text.push(' ');
            text.push_str(trimmed);
        }
    }
    flush(&mut block, &mut status);
    // CalculiX goes on after some errors and still says `Job finished`: the
    // results are then not to be trusted.
    status.ok = finished && matches!(exit_code, None | Some(0)) && status.errors.is_empty();
    if !status.ok && status.errors.is_empty() {
        status.errors.push(match exit_code {
            Some(code) if code != 0 => format!("CalculiX ended with exit code {code}"),
            _ => "CalculiX did not report 'Job finished'".to_string(),
        });
    }
    status
}
