//! The solver's verdict. MYSTRAN exits with 0 even after a fatal error, so only
//! its text is used.

use sf_model::JobStatus;

const SUCCESS: &str = "MYSTRAN terminated normally.";
const FAILURE: &str = "Processing terminated. Check for error messages in output file:";

/// `stdout` is the console text of the run, `f06` the result file if there is one.
pub fn job_status(stdout: &str, f06: Option<&str>) -> JobStatus {
    let mut status = JobStatus {
        ok: stdout.contains(SUCCESS) && !stdout.contains(FAILURE),
        ..JobStatus::default()
    };
    for text in std::iter::once(stdout).chain(f06) {
        collect(text, &mut status);
    }
    if !status.ok && status.errors.is_empty() {
        status.errors.push(if stdout.contains(FAILURE) {
            "MYSTRAN stopped with a fatal error; see the F06 file".to_string()
        } else {
            "MYSTRAN did not report normal termination".to_string()
        });
    }
    status
}

fn collect(text: &str, status: &mut JobStatus) {
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        // The progress output can leave other text in front of a message on the same line.
        let found = ["*ERROR", "*WARNING"].iter().find_map(|tag| {
            let rest = line.trim_start().strip_prefix(tag)?;
            Some((*tag, rest))
        });
        let Some((tag, rest)) = found else { continue };
        let Some((number, first)) = rest.split_once(':') else {
            continue;
        };
        let number = number.trim();
        if !number.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let mut message = squeeze(first);
        while let Some(next) = lines.peek() {
            let indent = next.len() - next.trim_start().len();
            let body = next.trim();
            if indent < 10 || body.is_empty() || body.starts_with('*') || body.starts_with(">>") {
                break;
            }
            message.push(' ');
            message.push_str(&squeeze(body));
            lines.next();
        }
        let kind = &tag[1..];
        let entry = if number.is_empty() {
            format!("{kind}: {message}")
        } else {
            format!("{kind} {number}: {message}")
        };
        let list = if kind == "ERROR" {
            &mut status.errors
        } else {
            &mut status.warnings
        };
        if !list.contains(&entry) {
            list.push(entry);
        }
    }
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
