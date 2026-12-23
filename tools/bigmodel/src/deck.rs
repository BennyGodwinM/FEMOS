//! Nastran bulk data entries in small, large or free field, written one at a
//! time straight to the output.

use std::io::{self, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Small,
    Large,
    Free,
}

#[derive(Clone, Copy)]
pub enum Value<'a> {
    Int(usize),
    Real(f64),
    Text(&'a str),
    Blank,
}

/// The most precise text of `v` that fits `width` characters and reads as a real.
fn real(v: f64, width: usize) -> String {
    // Coordinates that should be zero come out of sin/cos as 1e-13.
    let v = if v.abs() < 1e-9 { 0.0 } else { v };
    for decimals in (0..=width.min(10)).rev() {
        let mut s = format!("{v:.decimals$}");
        if s.contains('.') {
            s.truncate(s.trim_end_matches('0').len());
        } else {
            s.push('.');
        }
        // A small value must not collapse to zero.
        if s.len() <= width && (v == 0.0 || s.parse::<f64>().is_ok_and(|r| (r - v).abs() <= 1e-4 * v.abs())) {
            return s;
        }
    }
    format!("{v:.*e}", width.saturating_sub(7))
}

pub struct Bulk<W: Write> {
    pub out: W,
    pub field: Field,
}

impl<W: Write> Bulk<W> {
    pub fn card(&mut self, name: &str, values: &[Value]) -> io::Result<()> {
        let (per_line, width) = match self.field {
            Field::Small => (8, 8),
            Field::Large => (4, 16),
            Field::Free => (8, 8),
        };
        let free = self.field == Field::Free;
        for (line, chunk) in values.chunks(per_line).enumerate() {
            if free {
                if line == 0 {
                    self.out.write_all(name.as_bytes())?;
                }
            } else {
                match (self.field, line) {
                    (Field::Large, 0) => write!(self.out, "{:<8}", format!("{name}*"))?,
                    (Field::Large, _) => write!(self.out, "{:<8}", "*")?,
                    (_, 0) => write!(self.out, "{name:<8}")?,
                    _ => write!(self.out, "{:<8}", "")?,
                }
            }
            for value in chunk {
                if free {
                    self.out.write_all(b",")?;
                }
                let w = if free { 0 } else { width };
                match *value {
                    Value::Int(i) => write!(self.out, "{i:<w$}")?,
                    Value::Real(r) => write!(self.out, "{:<w$}", real(r, if free { 16 } else { width }))?,
                    Value::Text(t) => write!(self.out, "{t:<w$}")?,
                    Value::Blank => write!(self.out, "{:<w$}", "")?,
                }
            }
            self.out.write_all(b"\n")?;
        }
        Ok(())
    }
}
