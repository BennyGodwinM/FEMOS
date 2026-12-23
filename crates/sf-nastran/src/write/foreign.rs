//! Text kept from another solver's deck. It would make this one unreadable, so
//! it is left out and reported by name.

use sf_model::{Analysis, Dialect, Passthrough};
use std::collections::BTreeMap;

/// What was left out, by name.
#[derive(Default)]
pub(super) struct LeftOut(BTreeMap<String, usize>);

impl LeftOut {
    fn add(&mut self, name: String) {
        *self.0.entry(name).or_default() += 1;
    }

    /// Names a kept block by its first keyword.
    pub(super) fn block(&mut self, p: &Passthrough) {
        let lines = p.text.lines().map(str::trim);
        let first = lines
            .filter(|l| !l.is_empty() && !l.starts_with("**"))
            .map(keyword)
            .next();
        let name = first.unwrap_or_else(|| {
            if p.dialect == Dialect::CalculiX {
                "comment".into()
            } else {
                "text".into()
            }
        });
        self.add(name);
    }

    pub(super) fn message(&self) -> Option<String> {
        let names: Vec<String> = self
            .0
            .iter()
            .map(|(name, n)| format!("{name} ({n})"))
            .collect();
        (!names.is_empty()).then(|| {
            format!(
                "text kept from another solver's deck was not written: {}",
                names.join(", ")
            )
        })
    }
}

/// "*NODE PRINT" of "*node print, nset=a".
fn keyword(line: &str) -> String {
    line.split(',')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase()
}

/// The user's lines that belong in a Nastran deck. Executive and case control
/// lines are written in their own sections.
pub(super) fn bulk_lines<'a>(a: &'a Analysis, left_out: &mut LeftOut) -> Vec<&'a str> {
    let calculix = a.solver.eq_ignore_ascii_case("calculix");
    let mut out: Vec<&str> = Vec::new();
    // Inside the data of a CalculiX keyword.
    let mut keyword_data = false;
    for line in &a.extra_lines {
        if line.starts_with("EXEC:") || line.starts_with("CASE:") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("MODEL:") {
            if !rest.trim_start().starts_with("**") && rest.trim_start().starts_with('*') {
                left_out.add(keyword(rest.trim()));
            }
            keyword_data = false;
            continue;
        }
        let t = line.trim_start();
        // A large-field continuation also starts with `*`.
        let large = out
            .last()
            .and_then(|l| l.split([' ', '\t', ',']).find(|w| !w.is_empty()));
        let large = large.is_some_and(|w| w.starts_with('*') || w.ends_with('*'));
        let mut after = t.chars().skip(1);
        if t.starts_with("**") {
            continue;
        }
        if t.starts_with('*') && !large && after.next().is_some_and(|c| c.is_ascii_alphabetic()) {
            left_out.add(keyword(t));
            keyword_data = true;
            continue;
        }
        if keyword_data
            && (calculix || t.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.'))
        {
            continue;
        }
        keyword_data = false;
        out.push(line);
    }
    out
}
