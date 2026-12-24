//! A table of value pairs typed as text, one pair to a line: functions of time
//! or frequency and plasticity curves.

use crate::entity::num;
use eframe::egui;

/// The pairs of a text, or what is wrong with the first bad line. Commas,
/// semicolons, tabs and spaces separate the two numbers.
pub fn parse(text: &str) -> Result<Vec<[f64; 2]>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let parts: Vec<&str> = line
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        let value = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
        match parts.as_slice() {
            [a, b] => match (value(a), value(b)) {
                (Some(a), Some(b)) => out.push([a, b]),
                _ => return Err(format!("line {}: not two numbers", n + 1)),
            },
            _ => return Err(format!("line {}: give two numbers", n + 1)),
        }
    }
    Ok(out)
}

/// The pairs of a file: as [`parse`], after any heading lines at the top (lines
/// holding no number at all).
pub fn parse_file(text: &str) -> Result<Vec<[f64; 2]>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let heading = |line: &&str| {
        !line
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .any(|p| p.parse::<f64>().is_ok())
    };
    let skipped = text.lines().take_while(heading).count();
    let body: Vec<&str> = text.lines().skip(skipped).collect();
    let points = parse(&body.join("\n"))?;
    if points.is_empty() {
        return Err("the file holds no value pairs".to_string());
    }
    Ok(points)
}

pub fn text_of(points: &[[f64; 2]]) -> String {
    points
        .iter()
        .map(|p| format!("{}, {}\n", num(p[0]), num(p[1])))
        .collect()
}

/// What is being typed, and the pairs it stood for when it was last read.
#[derive(Clone)]
struct Typed {
    text: String,
    points: Vec<[f64; 2]>,
}

/// Edits `points` as text. They change only while every line reads.
pub fn editor(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    points: &mut Vec<[f64; 2]>,
) {
    let id = ui.make_persistent_id(salt);
    // Undo or another editor may have changed the pairs under the text.
    let mut typed = ui
        .data(|d| d.get_temp::<Typed>(id))
        .filter(|t| &t.points == points)
        .unwrap_or_else(|| Typed {
            text: text_of(points),
            points: points.clone(),
        });
    let changed = ui
        .add(
            egui::TextEdit::multiline(&mut typed.text)
                .code_editor()
                .desired_width(220.0)
                .desired_rows(6),
        )
        .changed();
    match parse(&typed.text) {
        Ok(found) => {
            if changed {
                *points = found;
                typed.points = points.clone();
            }
        }
        Err(why) => {
            ui.colored_label(ui.visuals().warn_fg_color, why);
        }
    }
    ui.data_mut(|d| d.insert_temp(id, typed));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_read_and_bad_lines_are_named() {
        assert_eq!(
            parse("0, 1\n\n2;3\n4 5e-1"),
            Ok(vec![[0.0, 1.0], [2.0, 3.0], [4.0, 0.5]])
        );
        assert!(parse("0, 1\nx, 2").is_err_and(|e| e.starts_with("line 2")));
        assert!(parse("1").is_err() && parse("1, inf").is_err());
    }

    #[test]
    fn a_file_may_start_with_headings() {
        assert_eq!(
            parse_file("\u{feff}time,factor\n0,1\n2,3\n"),
            Ok(vec![[0.0, 1.0], [2.0, 3.0]])
        );
        assert!(parse_file("time,factor\n").is_err());
        assert!(parse_file("0,1\nend\n").is_err_and(|e| e.starts_with("line 2")));
    }
}
