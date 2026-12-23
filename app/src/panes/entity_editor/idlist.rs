//! Lists of ids as text: "1, 3-6 9".

use sf_model::Id;

/// Longest list typed text may expand to.
const MOST: usize = 1_000_000;

pub fn parse(text: &str) -> Result<Vec<Id>, String> {
    let mut out = Vec::new();
    let number = |s: &str| {
        s.parse::<Id>()
            .ok()
            .filter(|i| *i > 0)
            .ok_or_else(|| format!("\"{s}\" is not an id"))
    };
    for word in text
        .split([',', ' ', ';', '\t', '\r', '\n'])
        .filter(|w| !w.is_empty())
    {
        let (a, b) = match word.split_once('-') {
            Some((a, b)) => (number(a)?, number(b)?),
            None => (number(word)?, number(word)?),
        };
        if b < a {
            return Err(format!("\"{word}\" runs backwards"));
        }
        if out.len().saturating_add((b - a) as usize) >= MOST {
            return Err("that list is too long".into());
        }
        out.extend(a..=b);
    }
    Ok(out)
}

/// Runs of three or more consecutive ids are written "a-b"; order is kept.
pub fn format(ids: &[Id]) -> String {
    let mut parts = Vec::new();
    let mut i = 0;
    while i < ids.len() {
        let mut j = i;
        while j + 1 < ids.len() && ids[j].checked_add(1) == Some(ids[j + 1]) {
            j += 1;
        }
        if j - i >= 2 {
            parts.push(format!("{}-{}", ids[i], ids[j]));
            i = j + 1;
        } else {
            parts.push(ids[i].to_string());
            i += 1;
        }
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_read_and_write_ranges() {
        assert_eq!(parse("5, 1-3 9;9"), Ok(vec![5, 1, 2, 3, 9, 9]));
        assert_eq!(format(&[5, 1, 2, 3, 9, 10]), "5, 1-3, 9, 10");
        assert!(parse("3-1").is_err() && parse("x").is_err() && parse("0").is_err());
        assert!(parse("1-4000000000").is_err());
        assert_eq!(parse("  "), Ok(vec![]));
    }
}
