//! Fixed 8-column bulk data entries (user's manual, um/BULK.TXT §2.4.1).

use sf_model::{Dofs, Id};

use crate::Error;

/// One field of an entry.
#[derive(Clone, Debug)]
pub(crate) enum F {
    Blank,
    I(i64),
    R(f64),
    S(String),
}

impl From<Id> for F {
    fn from(id: Id) -> F {
        F::I(i64::from(id))
    }
}

/// A real that is left blank when zero.
pub(crate) fn nonzero(v: f64) -> F {
    if v == 0.0 {
        F::Blank
    } else {
        F::R(v)
    }
}

/// Component numbers such as `123456`, blank for none.
pub(crate) fn dofs(d: Dofs) -> F {
    d.digits().parse().map_or(F::Blank, F::I)
}

/// `v` in at most 8 columns with a decimal point, as close as 8 columns allow.
/// Exponents are written `1.234-7`, a form the manual's own examples use.
/// `None` for a value that is not finite or has no 8-column form.
pub fn real_field(v: f64) -> Option<String> {
    if !v.is_finite() {
        return None;
    }
    if v == 0.0 {
        return Some("0.0".into());
    }
    let mut best: Option<(f64, String)> = None;
    let mut offer = |text: String, read: f64| {
        if text.len() > 8 || read == 0.0 || !read.is_finite() {
            return;
        }
        let error = ((read - v) / v).abs();
        // Plain forms are offered first, shortest first, and keep ties.
        let better = best.as_ref().is_none_or(|(e, _)| error < *e);
        if better {
            best = Some((error, text));
        }
    };
    for places in 0..=7 {
        let plain = format!("{v:.places$}");
        let Ok(read) = plain.parse::<f64>() else {
            continue;
        };
        offer(trim_plain(&plain), read);
    }
    for places in 0..=6 {
        let text = format!("{v:.places$e}");
        let Ok(read) = text.parse::<f64>() else {
            continue;
        };
        let Some((mantissa, exponent)) = text.split_once('e') else {
            continue;
        };
        let mut m = if mantissa.contains('.') {
            mantissa.trim_end_matches('0').to_string()
        } else {
            format!("{mantissa}.")
        };
        if !exponent.starts_with('-') {
            m.push('+');
        }
        m.push_str(exponent);
        offer(m, read);
    }
    best.map(|(_, text)| text)
}

/// `0.300` to `.3`, `100` to `100.`.
fn trim_plain(text: &str) -> String {
    let mut s = text.to_string();
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
    } else {
        s.push('.');
    }
    if let Some(rest) = s.strip_prefix("0.") {
        if !rest.is_empty() {
            s = format!(".{rest}");
        }
    } else if let Some(rest) = s.strip_prefix("-0.") {
        if !rest.is_empty() {
            s = format!("-.{rest}");
        }
    }
    s
}

/// Renders entries and numbers their continuation markers.
#[derive(Default)]
pub(crate) struct Cards {
    pub out: String,
    continuations: u32,
    /// Reals that lost more than one part in 100 000.
    pub rounded: usize,
}

impl Cards {
    pub fn line(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    /// Writes an entry. `fields[0]` is field 2 of the first line, `fields[8]`
    /// field 2 of the first continuation. Trailing blanks are dropped.
    pub fn entry(&mut self, name: &str, fields: &[F]) -> Result<(), Error> {
        let mut texts = Vec::with_capacity(fields.len());
        for f in fields {
            texts.push(match f {
                F::Blank => String::new(),
                F::I(i) => i.to_string(),
                F::S(s) => s.clone(),
                F::R(v) => {
                    let t = real_field(*v).ok_or_else(|| {
                        Error::Write(format!("{name}: {v} cannot be written in 8 columns"))
                    })?;
                    if *v != 0.0 {
                        let read = parse_field(&t);
                        if read.is_none_or(|r| ((r - v) / v).abs() > 1e-5) {
                            self.rounded += 1;
                        }
                    }
                    t
                }
            });
            let last = texts.last().map_or("", String::as_str);
            if last.len() > 8 || !last.is_ascii() {
                return Err(Error::Write(format!(
                    "{name}: \"{last}\" does not fit an 8-column field"
                )));
            }
        }
        while texts.last().is_some_and(String::is_empty) {
            texts.pop();
        }
        let mut chunks = texts.chunks(8).peekable();
        let mut lead = format!("{name:<8}");
        loop {
            let mut line = lead.clone();
            let chunk = chunks.next().unwrap_or(&[]);
            for k in 0..8 {
                let text = chunk.get(k).map_or("", String::as_str);
                line.push_str(&format!("{text:<8}"));
            }
            let more = chunks.peek().is_some();
            if more {
                self.continuations += 1;
                lead = format!("+C{:06}", self.continuations);
                line.push_str(&lead);
            }
            self.line(line.trim_end());
            if !more {
                return Ok(());
            }
        }
    }
}

/// Reads back what [`real_field`] writes.
fn parse_field(t: &str) -> Option<f64> {
    let sign = t
        .char_indices()
        .skip(1)
        .find(|(_, c)| matches!(c, '+' | '-'));
    match sign {
        Some((at, _)) => format!("{}e{}", &t[..at], &t[at..]).parse().ok(),
        None => t.parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reals_fill_eight_columns() {
        for (v, text) in [
            (0.0, "0.0"),
            (-0.0, "0.0"),
            (1.0, "1."),
            (0.3, ".3"),
            (-0.01, "-.01"),
            (210000.0, "210000."),
            (7.85e-9, "7.85-9"),
            (106666.7, "106666.7"),
            (-100.0, "-100."),
            (1.0e12, "1.+12"),
        ] {
            assert_eq!(real_field(v).as_deref(), Some(text), "{v}");
        }
        for v in [1.0 / 3.0, -123456.789012, 6.02214e23, -1.6e-19, 12345678.9] {
            let t = real_field(v).unwrap();
            assert!(t.len() <= 8, "{t}");
            let read = parse_field(&t).unwrap();
            assert!(((read - v) / v).abs() < 1e-3, "{v} -> {t}");
        }
        assert_eq!(real_field(f64::NAN), None);
        assert_eq!(real_field(f64::INFINITY), None);
    }

    #[test]
    fn continuation_markers_match() {
        let mut c = Cards::default();
        let fields: Vec<F> = (1..=10).map(F::I).collect();
        c.entry("SPC1", &fields).unwrap();
        assert_eq!(
            c.out,
            "SPC1    1       2       3       4       5       6       7       8       +C000001\n\
             +C0000019       10\n"
        );
    }
}
