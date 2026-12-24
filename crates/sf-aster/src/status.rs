//! What the message file and the console output of a run say.
//!
//! The message classes `<A>` (alarm), `<S>` (exception) and `<F>` (fatal) are
//! those of documents U1.04.00 and U4.11.01; the version line `Version x.y.z
//! du ...` is that of the listing header shown in U1.05.00. The layout of the
//! message boxes, and whether every failure gives a non-zero exit code, are
//! unverified without the executable.

use sf_model::JobStatus;

/// Most messages kept of each kind.
const MAX: usize = 50;

/// The run succeeded only if the program ended with code 0 and printed neither
/// a fatal error nor an exception.
pub fn job_status(text: &str, exit_code: Option<i32>) -> JobStatus {
    let mut status = JobStatus::default();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    for (i, line) in lines.iter().enumerate() {
        let list = if line.contains("<F>") || line.contains("<S>") {
            &mut status.errors
        } else if line.contains("<A>") {
            &mut status.warnings
        } else {
            continue;
        };
        // A message is boxed in exclamation marks; take the text after its class.
        let mut message = line.trim_matches(['!', ' ']).to_string();
        if let Some(next) = lines.get(i + 1) {
            let next = next.trim_matches(['!', ' ', '-']);
            if !next.is_empty() {
                message.push(' ');
                message.push_str(next);
            }
        }
        if list.len() < MAX && !list.contains(&message) {
            list.push(message);
        }
    }
    if exit_code != Some(0) && status.errors.is_empty() {
        status.errors.push(match exit_code {
            Some(c) => format!("Code_Aster ended with code {c}: see the log"),
            None => "Code_Aster did not end normally: see the log".to_string(),
        });
    }
    status.ok = status.errors.is_empty();
    status
}

/// The version in the header of a listing or message file.
pub fn version(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("Version ")?;
        let (word, after) = rest.split_once(char::is_whitespace)?;
        let dated = after.trim_start().starts_with("du ");
        (dated && word.starts_with(|c: char| c.is_ascii_digit()) && word.contains('.'))
            .then(|| word.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_of_messages() {
        let good = job_status("!  <A> <CALCULEL_1>  !\n!  check the mesh  !\n", Some(0));
        assert!(good.ok);
        assert_eq!(good.warnings, ["<A> <CALCULEL_1> check the mesh"]);
        for bad in ["<F>", "<S>"] {
            let s = job_status(&format!("! {bad} <X_1> !\n! singular !\n"), Some(0));
            assert!(!s.ok, "{bad}");
            assert_eq!(s.errors.len(), 1);
        }
        assert!(!job_status("", Some(1)).ok);
        assert!(!job_status("", None).ok);
    }

    #[test]
    fn version_of_a_header() {
        let header = "-- CODE_ASTER -- VERSION : STABILISEE --\n\n  Version 11.1.0 du 07/12/2011\n";
        assert_eq!(version(header).as_deref(), Some("11.1.0"));
        assert_eq!(version("Version of the library : 1.8.4"), None);
    }
}
