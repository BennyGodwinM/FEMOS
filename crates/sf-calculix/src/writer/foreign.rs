//! Text kept from another solver's deck. It would make this one unreadable, so
//! it is left out and reported by name.

use sf_model::{Analysis, Passthrough};
use std::collections::BTreeMap;

/// What was left out, by name.
#[derive(Default)]
pub(super) struct LeftOut(BTreeMap<String, usize>);

impl LeftOut {
    fn add(&mut self, name: String) {
        *self.0.entry(name).or_default() += 1;
    }

    /// Names a kept Nastran block by its card.
    pub(super) fn block(&mut self, p: &Passthrough) {
        let first = p
            .text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('$'));
        self.add(first.map_or_else(|| "comment".into(), card));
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

/// "AELIST" of "aelist,1,2".
fn card(line: &str) -> String {
    let word = line
        .split([' ', '\t', ',', '=', '(', '*'])
        .find(|w| !w.is_empty());
    word.unwrap_or("text").to_ascii_uppercase()
}

/// The user's lines that belong in a CalculiX deck: those for the model
/// definition and those for the last step.
pub(super) fn extra_lines<'a>(
    a: &'a Analysis,
    left_out: &mut LeftOut,
) -> (Vec<&'a str>, Vec<&'a str>) {
    let calculix = a.solver.eq_ignore_ascii_case("calculix");
    let (mut model, mut step) = (Vec::new(), Vec::new());
    // A keyword has been seen: what follows is its data.
    let mut keyword = false;
    for line in &a.extra_lines {
        if let Some(rest) = line.strip_prefix("MODEL:") {
            model.push(rest);
        } else if let Some(rest) = line.strip_prefix("EXEC:") {
            left_out.add(format!("EXEC {}", card(rest)));
        } else if let Some(rest) = line.strip_prefix("CASE:") {
            left_out.add(format!("CASE {}", card(rest)));
        } else {
            keyword |= line.trim_start().starts_with('*');
            if keyword || calculix {
                step.push(line.as_str());
            } else if !line.trim().is_empty() {
                left_out.add(card(line.trim()));
            }
        }
    }
    (model, step)
}
