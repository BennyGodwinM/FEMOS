//! One bulk data entry and its small, large or free field layout.

use sf_model::{Dofs, Id, V3};

use crate::{num, Error, FieldFormat};

#[derive(Clone, Debug)]
pub(super) enum F {
    Blank,
    I(i64),
    R(f64),
    S(String),
}

pub(super) struct Entry {
    pub name: &'static str,
    pub fields: Vec<F>,
}

impl Entry {
    pub(super) fn new(name: &'static str) -> Entry {
        Entry {
            name,
            fields: Vec::new(),
        }
    }

    pub(super) fn push(&mut self, f: F) -> &mut Entry {
        self.fields.push(f);
        self
    }

    pub(super) fn id(&mut self, id: Id) -> &mut Entry {
        self.push(F::I(i64::from(id)))
    }

    /// An id where 0 is written as blank.
    pub(super) fn opt_id(&mut self, id: Id) -> &mut Entry {
        self.push(if id == 0 {
            F::Blank
        } else {
            F::I(i64::from(id))
        })
    }

    pub(super) fn maybe_id(&mut self, id: Option<Id>) -> &mut Entry {
        self.push(id.map_or(F::Blank, |i| F::I(i64::from(i))))
    }

    pub(super) fn text(&mut self, s: &str) -> &mut Entry {
        self.push(if s.is_empty() {
            F::Blank
        } else {
            F::S(s.to_string())
        })
    }

    pub(super) fn dofs(&mut self, d: Dofs) -> &mut Entry {
        let value = d.digits().parse::<i64>().ok();
        self.push(value.map_or(F::Blank, F::I))
    }

    pub(super) fn real(&mut self, v: f64) -> &mut Entry {
        self.push(F::R(v))
    }

    /// A real whose blank value is `default`.
    pub(super) fn real_unless(&mut self, v: f64, default: f64) -> &mut Entry {
        self.push(if v == default { F::Blank } else { F::R(v) })
    }

    pub(super) fn maybe_real(&mut self, v: Option<f64>) -> &mut Entry {
        self.push(v.map_or(F::Blank, F::R))
    }

    pub(super) fn reals(&mut self, v: &[f64]) -> &mut Entry {
        self.fields.extend(v.iter().map(|&x| F::R(x)));
        self
    }

    /// Reals, all blank when every one is zero.
    pub(super) fn reals_if_any(&mut self, v: &[f64]) -> &mut Entry {
        if v.iter().all(|&x| x == 0.0) {
            self.blanks(v.len())
        } else {
            self.reals(v)
        }
    }

    pub(super) fn vector(&mut self, v: V3) -> &mut Entry {
        self.reals(&v)
    }

    pub(super) fn blanks(&mut self, n: usize) -> &mut Entry {
        self.fields.extend(std::iter::repeat_n(F::Blank, n));
        self
    }

    /// Blank-fills to the start of the next continuation line.
    pub(super) fn new_line(&mut self) -> &mut Entry {
        while !self.fields.len().is_multiple_of(8) {
            self.fields.push(F::Blank);
        }
        self
    }
}

pub(super) struct Layout {
    pub format: FieldFormat,
    pub auto_large: bool,
    pub named: bool,
    pub counter: usize,
}

fn needs_large(f: &F) -> bool {
    match f {
        F::Blank => false,
        F::I(i) => i.to_string().len() > 8,
        F::R(v) => !num::format_real(*v, 8).is_some_and(|s| num::close_enough(*v, &s)),
        F::S(s) => s.len() > 8,
    }
}

fn field_text(f: &F, width: usize, card: &str) -> Result<Option<String>, Error> {
    Ok(match f {
        F::Blank => Some(String::new()),
        F::I(i) => Some(i.to_string()).filter(|s| s.len() <= width),
        F::R(v) => {
            if !v.is_finite() {
                return Err(Error::Write(format!("{card}: {v} is not a finite number")));
            }
            num::format_real(*v, width)
        }
        F::S(s) => Some(s.clone()).filter(|s| s.len() <= width),
    })
}

impl Layout {
    pub(super) fn render(&mut self, entry: &Entry, out: &mut String) -> Result<(), Error> {
        let mut fields = entry.fields.as_slice();
        while let Some((F::Blank, rest)) = fields.split_last() {
            fields = rest;
        }
        // PARAM values are text; large field is only for those that need it.
        let large = (self.format == FieldFormat::Large && entry.name != "PARAM")
            || (self.auto_large && fields.iter().any(needs_large));
        let width = if large { 16 } else { 8 };
        let free = self.format == FieldFormat::Free;

        let mut texts = Vec::with_capacity(fields.len() + 8);
        let mut oversize = false;
        for f in fields {
            match field_text(f, width, entry.name)? {
                Some(t) => texts.push(t),
                None => {
                    oversize = true;
                    break;
                }
            }
        }
        if oversize {
            // Only text can exceed a fixed field; free field carries it whole.
            if fields
                .iter()
                .any(|f| !matches!(f, F::S(_) | F::I(_) | F::Blank))
                || fields.len() > 8
            {
                return Err(Error::Write(format!(
                    "{}: a value does not fit a {width} character field",
                    entry.name
                )));
            }
            out.push_str(entry.name);
            for f in fields {
                out.push(',');
                match f {
                    F::S(s) => out.push_str(s),
                    F::I(i) => out.push_str(&i.to_string()),
                    _ => {}
                }
            }
            out.push('\n');
            return Ok(());
        }

        // Large field entries take lines in pairs.
        while texts.len() % 8 != 0 || texts.is_empty() {
            texts.push(String::new());
        }
        let per = if large { 4 } else { 8 };
        let lines = texts.len() / per;
        let mut incoming = String::new();
        for (i, chunk) in texts.chunks(per).enumerate() {
            let outgoing = if self.named && i + 1 < lines {
                self.counter += 1;
                format!("S{:06}", self.counter)
            } else {
                String::new()
            };
            let lead = if large { '*' } else { '+' };
            let head = if i == 0 {
                format!("{}{}", entry.name, if large { "*" } else { "" })
            } else if large || !incoming.is_empty() {
                format!("{lead}{incoming}")
            } else {
                String::new()
            };
            let mut line = if free {
                let mut used = chunk.len();
                while outgoing.is_empty() && used > 0 && chunk[used - 1].is_empty() {
                    used -= 1;
                }
                let mut line = head;
                for t in &chunk[..used] {
                    line.push(',');
                    line.push_str(t);
                }
                if !outgoing.is_empty() {
                    line.push(',');
                    line.push(lead);
                    line.push_str(&outgoing);
                }
                // A line holding nothing would be skipped as blank.
                if line.is_empty() || line.chars().all(|c| c == ',') {
                    line = "+,".to_string();
                }
                line
            } else {
                let mut line = format!("{head:<8}");
                for t in chunk {
                    line.push_str(&format!("{t:<width$}"));
                }
                if !outgoing.is_empty() {
                    line.push(lead);
                    line.push_str(&outgoing);
                }
                line.truncate(line.trim_end().len());
                if line.is_empty() {
                    line = "+".to_string();
                }
                line
            };
            line.push('\n');
            out.push_str(&line);
            incoming = outgoing;
        }
        Ok(())
    }
}
