//! Splits deck text into keyword blocks and resolves `*INCLUDE`.
//!
//! Lines and fields borrow from the file text, and a block keeps only the range
//! of its lines: data lines are split again each time they are read.

use crate::include::{Guard, ReadOptions};
use crate::Error;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub(crate) struct DataLine<'a> {
    pub line: usize,
    pub file: Option<&'a str>,
    /// Trimmed comma separated fields. A trailing comma adds no empty field.
    pub fields: Vec<&'a str>,
    /// The line ended with a comma.
    pub continued: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Block<'s, 'a> {
    pub line: usize,
    pub file: Option<&'a str>,
    /// Upper case, single spaced, without the `*`: "NODE", "EL FILE".
    pub keyword: String,
    /// Upper-cased parameter names with their values as written.
    pub params: Vec<(String, Option<String>)>,
    /// The keyword line and any lines it continues over.
    head: Vec<&'a str>,
    /// Everything up to the next keyword, comments included, without trailing
    /// blank lines.
    body: &'s [SourceLine<'a>],
}

impl<'s, 'a> Block<'s, 'a> {
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|p| p.0 == name)
            .and_then(|p| p.1.as_deref())
    }

    pub fn has(&self, name: &str) -> bool {
        self.params.iter().any(|p| p.0 == name)
    }

    fn body_lines(&self) -> impl Iterator<Item = &'s SourceLine<'a>> {
        self.body.iter().filter(|l| !is_comment(l.text))
    }

    /// Keyword and data lines as written (no comments), for passthrough.
    pub fn raw(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.head
            .iter()
            .copied()
            .chain(self.body_lines().map(|l| l.text))
    }

    pub fn text(&self) -> String {
        self.raw().collect::<Vec<_>>().join("\n")
    }

    pub fn error(&self, message: impl Into<String>) -> Error {
        Error::Parse {
            file: self.file.map(str::to_string),
            line: self.line,
            keyword: self.keyword.clone(),
            message: message.into(),
        }
    }

    pub fn error_at(&self, d: &DataLine, message: impl Into<String>) -> Error {
        Error::Parse {
            file: d.file.map(str::to_string),
            line: d.line,
            keyword: self.keyword.clone(),
            message: message.into(),
        }
    }

    /// Every data line, blank ones included.
    pub fn all_lines(&self) -> impl Iterator<Item = DataLine<'a>> + 's {
        self.body_lines().map(|l| {
            let (fields, continued) = split_fields(l.text.trim());
            DataLine {
                line: l.line,
                file: l.file,
                fields,
                continued,
            }
        })
    }

    /// Data lines that hold something.
    pub fn lines(&self) -> impl Iterator<Item = DataLine<'a>> + 's {
        self.all_lines()
            .filter(|d| d.fields.iter().any(|f| !f.is_empty()))
    }

    pub fn req_param(&self, name: &str) -> Result<&str, Error> {
        match self.param(name) {
            Some(v) if !v.is_empty() => Ok(v),
            _ => Err(self.error(format!("parameter {name} is required"))),
        }
    }

    pub fn int(&self, d: &DataLine, i: usize) -> Result<u32, Error> {
        let f = d.fields.get(i).copied().unwrap_or("");
        f.parse().map_err(|_| {
            self.error_at(
                d,
                format!("field {} should be a whole number, found \"{f}\"", i + 1),
            )
        })
    }

    /// A real field; blank or missing gives `None`.
    pub fn opt_real(&self, d: &DataLine, i: usize) -> Result<Option<f64>, Error> {
        match d.fields.get(i).copied() {
            None | Some("") => Ok(None),
            Some(f) => match parse_real(f) {
                Some(v) => Ok(Some(v)),
                None => Err(self.error_at(
                    d,
                    format!("field {} should be a number, found \"{f}\"", i + 1),
                )),
            },
        }
    }

    pub fn real(&self, d: &DataLine, i: usize) -> Result<f64, Error> {
        Ok(self.opt_real(d, i)?.unwrap_or(0.0))
    }
}

/// A finite number; Fortran `D` exponents are accepted.
pub(crate) fn parse_real(s: &str) -> Option<f64> {
    let v = if s.contains(['d', 'D']) {
        s.replace(['d', 'D'], "e").parse::<f64>()
    } else {
        s.parse::<f64>()
    };
    v.ok().filter(|v| v.is_finite())
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceLine<'a> {
    pub line: usize,
    /// The include that holds the line, as named by the deck.
    pub file: Option<&'a str>,
    /// Without trailing blanks.
    pub text: &'a str,
}

/// Lines ended by LF, CR LF or a lone CR.
fn split_lines(text: &str) -> impl Iterator<Item = &str> + Clone {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let b = rest.as_bytes();
        let Some(i) = b.iter().position(|&c| c == b'\n' || c == b'\r') else {
            return Some(std::mem::take(&mut rest));
        };
        let line = &rest[..i];
        let skip = if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
            2
        } else {
            1
        };
        rest = &rest[i + skip..];
        Some(line)
    })
}

pub(crate) fn source_lines(text: &str) -> Vec<SourceLine<'_>> {
    split_lines(text.trim_start_matches('\u{feff}'))
        .zip(1..)
        .map(|(t, line)| SourceLine {
            line,
            file: None,
            text: t.trim_end(),
        })
        .collect()
}

fn split_fields(s: &str) -> (Vec<&str>, bool) {
    let mut fields: Vec<&str> = s.split(',').map(str::trim).collect();
    let continued = s.ends_with(',');
    if continued {
        fields.pop();
    }
    (fields, continued)
}

/// Keyword name and parameters of a line starting with `*`.
fn parse_keyword(s: &str) -> (String, Vec<(String, Option<String>)>) {
    let mut parts = s.trim_start_matches('*').split(',');
    let keyword = normalize(parts.next().unwrap_or(""));
    let params = parts
        .filter(|p| !p.trim().is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (normalize(k), Some(v.trim().trim_matches('"').to_string())),
            None => (normalize(p), None),
        })
        .collect();
    (keyword, params)
}

pub(crate) fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_uppercase()
}

fn is_comment(s: &str) -> bool {
    s.trim_start().starts_with("**")
}

fn is_keyword(s: &str) -> bool {
    let t = s.trim_start();
    t.starts_with('*') && !t.starts_with("**")
}

pub(crate) fn blocks<'s, 'a>(
    lines: &'s [SourceLine<'a>],
    warnings: &mut Vec<String>,
) -> Vec<Block<'s, 'a>> {
    let mut out: Vec<Block<'s, 'a>> = Vec::new();
    let mut i = 0;
    let mut stray = 0usize;
    while i < lines.len() {
        let src = &lines[i];
        i += 1;
        let text = src.text.trim();
        if is_comment(text) {
            continue;
        }
        if !text.starts_with('*') {
            stray += usize::from(!text.is_empty() && out.is_empty());
            continue;
        }
        let mut joined = text.to_string();
        let mut head = vec![src.text];
        while joined.ends_with(',')
            && i < lines.len()
            && !lines[i].text.trim_start().starts_with('*')
        {
            joined.push_str(lines[i].text.trim());
            head.push(lines[i].text);
            i += 1;
        }
        let (keyword, params) = parse_keyword(&joined);
        let mut end = i;
        while end < lines.len() && !is_keyword(lines[end].text) {
            end += 1;
        }
        // Blank lines matter inside a block (*SPRING), not at its end.
        let mut body = &lines[i..end];
        while body
            .last()
            .is_some_and(|l| l.text.is_empty() || is_comment(l.text))
        {
            body = &body[..body.len() - 1];
        }
        out.push(Block {
            line: src.line,
            file: src.file,
            keyword,
            params,
            head,
            body,
        });
        i = end;
    }
    if stray > 0 {
        warnings.push(format!(
            "{stray} data line(s) before the first keyword were ignored"
        ));
    }
    out
}

/// A run of lines of one file, between includes.
struct Segment {
    file: usize,
    /// Byte range in the file's text.
    start: usize,
    end: usize,
    first_line: usize,
}

struct SourceFile {
    path: PathBuf,
    /// The name the deck includes it by.
    label: Option<String>,
    text: String,
}

/// The text of a deck and its includes.
#[derive(Default)]
pub(crate) struct Sources {
    files: Vec<SourceFile>,
    segments: Vec<Segment>,
    bytes: u64,
    includes: usize,
}

impl Sources {
    /// Reads `path` and every file it includes.
    pub(crate) fn load(path: &Path, opts: &ReadOptions) -> Result<Sources, Error> {
        let guard = Guard::new(path, &opts.includes);
        let mut out = Sources::default();
        let io = |message: String| Error::Io {
            path: path.display().to_string(),
            message,
        };
        let text = read_text(path, opts.max_deck_bytes).map_err(io)?;
        let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let file = SourceFile {
            path: path.to_path_buf(),
            label: None,
            text,
        };
        out.add(file, &mut vec![key], &guard, opts)?;
        Ok(out)
    }

    pub(crate) fn lines(&self) -> Vec<SourceLine<'_>> {
        let mut out = Vec::new();
        for s in &self.segments {
            let Some(f) = self.files.get(s.file) else {
                continue;
            };
            let file = f.label.as_deref();
            let part = split_lines(&f.text[s.start..s.end]).zip(s.first_line..);
            out.extend(part.map(|(t, line)| SourceLine {
                line,
                file,
                text: t.trim_end(),
            }));
        }
        out
    }

    /// Records the lines of one file, following its includes.
    fn add(
        &mut self,
        mut f: SourceFile,
        stack: &mut Vec<PathBuf>,
        guard: &Guard,
        opts: &ReadOptions,
    ) -> Result<(), Error> {
        let text = std::mem::take(&mut f.text);
        self.bytes += text.len() as u64;
        let file = self.files.len();
        let (path, label) = (f.path.clone(), f.label.clone());
        self.files.push(f);
        let body = text.trim_start_matches('\u{feff}');
        let skipped = text.len() - body.len();
        let at = |line: &str| skipped + (line.as_ptr() as usize - body.as_ptr() as usize);
        let mut lines = split_lines(body).zip(1usize..);
        let (mut start, mut first_line) = (skipped, 1);
        while let Some((raw, number)) = lines.next() {
            let t = raw.trim();
            if !is_keyword(t) {
                continue;
            }
            let (keyword, params) = parse_keyword(t);
            if keyword != "INCLUDE" {
                continue;
            }
            self.segments.push(Segment {
                file,
                start,
                end: at(raw),
                first_line,
            });
            let input = params
                .iter()
                .find(|p| p.0 == "INPUT")
                .and_then(|p| p.1.as_deref())
                .unwrap_or("");
            if input.is_empty() {
                return Err(Error::Parse {
                    file: label.clone(),
                    line: number,
                    keyword,
                    message: "parameter INPUT is required".into(),
                });
            }
            self.include(input, &path, label.as_deref(), number, stack, guard, opts)?;
            (start, first_line) = match lines.clone().next() {
                Some((next, n)) => (at(next), n),
                None => (text.len(), number + 1),
            };
        }
        if start < text.len() {
            self.segments.push(Segment {
                file,
                start,
                end: text.len(),
                first_line,
            });
        }
        drop(lines);
        if let Some(slot) = self.files.get_mut(file) {
            slot.text = text;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn include(
        &mut self,
        input: &str,
        parent: &Path,
        label: Option<&str>,
        line: usize,
        stack: &mut Vec<PathBuf>,
        guard: &Guard,
        opts: &ReadOptions,
    ) -> Result<(), Error> {
        let fail = |message: String| Error::Io {
            path: parent.display().to_string(),
            message: format!("line {line}, *INCLUDE: {message}"),
        };
        let refused = |message: String| Error::Parse {
            file: label.map(str::to_string),
            line,
            keyword: "INCLUDE".into(),
            message,
        };
        if stack.len() > opts.max_include_depth {
            return Err(fail(format!(
                "includes nested more than {} deep (recursive include?)",
                opts.max_include_depth
            )));
        }
        self.includes += 1;
        if self.includes > opts.max_include_files {
            return Err(fail(format!(
                "more than {} includes",
                opts.max_include_files
            )));
        }
        // Relative to the including file, else to the top-level deck.
        let here = parent.parent().unwrap_or_else(|| Path::new(""));
        let mut target = guard.resolve(here, input).map_err(refused)?;
        if !target.exists() {
            if let Ok(other) = guard.resolve(guard.root(), input) {
                if other.exists() {
                    target = other;
                }
            }
        }
        let cannot = |e: String| fail(format!("cannot open {}: {e}", target.display()));
        let key = std::fs::canonicalize(&target).map_err(|e| cannot(e.to_string()))?;
        if stack.contains(&key) {
            return Err(fail(format!("recursive include of {}", target.display())));
        }
        let text =
            read_text(&target, opts.max_deck_bytes.saturating_sub(self.bytes)).map_err(cannot)?;
        stack.push(key);
        self.add(
            SourceFile {
                path: target,
                label: Some(input.to_string()),
                text,
            },
            stack,
            guard,
            opts,
        )?;
        stack.pop();
        Ok(())
    }
}

/// Reads a regular file of at most `limit` bytes; bytes that are not UTF-8 are
/// replaced.
fn read_text(path: &Path, limit: u64) -> Result<String, String> {
    let about = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !about.is_file() {
        return Err("not a file".into());
    }
    if about.len() > limit {
        return Err(format!(
            "the deck and its includes exceed the size limit ({} bytes left, file has {})",
            limit,
            about.len()
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}
