//! Splits deck text into keyword blocks and resolves `*INCLUDE`.

use crate::Error;
use std::path::Path;

const MAX_INCLUDE_DEPTH: usize = 16;

#[derive(Clone, Debug)]
pub(crate) struct DataLine {
    pub line: usize,
    pub file: Option<String>,
    /// Trimmed comma separated fields. A trailing comma adds no empty field.
    pub fields: Vec<String>,
    /// The line ended with a comma.
    pub continued: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Block {
    pub line: usize,
    pub file: Option<String>,
    /// Upper case, single spaced, without the `*`: "NODE", "EL FILE".
    pub keyword: String,
    /// Upper-cased parameter names with their values as written.
    pub params: Vec<(String, Option<String>)>,
    pub data: Vec<DataLine>,
    /// Keyword and data lines as written (no comments), for passthrough.
    pub raw: Vec<String>,
}

impl Block {
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|p| p.0 == name).and_then(|p| p.1.as_deref())
    }

    pub fn has(&self, name: &str) -> bool {
        self.params.iter().any(|p| p.0 == name)
    }

    pub fn text(&self) -> String {
        self.raw.join("\n")
    }

    pub fn error(&self, message: impl Into<String>) -> Error {
        Error::Parse { file: self.file.clone(), line: self.line, keyword: self.keyword.clone(), message: message.into() }
    }

    pub fn error_at(&self, d: &DataLine, message: impl Into<String>) -> Error {
        Error::Parse { file: d.file.clone(), line: d.line, keyword: self.keyword.clone(), message: message.into() }
    }

    /// Data lines that hold something.
    pub fn lines(&self) -> impl Iterator<Item = &DataLine> {
        self.data.iter().filter(|d| d.fields.iter().any(|f| !f.is_empty()))
    }

    pub fn req_param(&self, name: &str) -> Result<&str, Error> {
        match self.param(name) {
            Some(v) if !v.is_empty() => Ok(v),
            _ => Err(self.error(format!("parameter {name} is required"))),
        }
    }

    pub fn int(&self, d: &DataLine, i: usize) -> Result<u32, Error> {
        let f = d.fields.get(i).map(String::as_str).unwrap_or("");
        f.parse().map_err(|_| self.error_at(d, format!("field {} should be a whole number, found \"{f}\"", i + 1)))
    }

    /// A real field; blank or missing gives `None`.
    pub fn opt_real(&self, d: &DataLine, i: usize) -> Result<Option<f64>, Error> {
        match d.fields.get(i).map(String::as_str) {
            None | Some("") => Ok(None),
            Some(f) => match parse_real(f) {
                Some(v) => Ok(Some(v)),
                None => Err(self.error_at(d, format!("field {} should be a number, found \"{f}\"", i + 1))),
            },
        }
    }

    pub fn real(&self, d: &DataLine, i: usize) -> Result<f64, Error> {
        Ok(self.opt_real(d, i)?.unwrap_or(0.0))
    }
}

pub(crate) fn parse_real(s: &str) -> Option<f64> {
    s.replace(['d', 'D'], "e").parse::<f64>().ok().filter(|v| v.is_finite())
}

#[derive(Clone, Debug)]
pub(crate) struct SourceLine {
    pub line: usize,
    pub file: Option<String>,
    pub text: String,
}

pub(crate) fn source_lines(text: &str, file: Option<String>) -> Vec<SourceLine> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .map(|(i, l)| SourceLine { line: i + 1, file: file.clone(), text: l.to_string() })
        .collect()
}

fn split_fields(s: &str) -> (Vec<String>, bool) {
    let mut fields: Vec<String> = s.split(',').map(|f| f.trim().to_string()).collect();
    let continued = s.trim_end().ends_with(',');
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
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_uppercase()
}

fn is_comment(s: &str) -> bool {
    s.trim_start().starts_with("**")
}

pub(crate) fn blocks(lines: &[SourceLine], warnings: &mut Vec<String>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut i = 0;
    let mut stray = 0usize;
    while i < lines.len() {
        let src = &lines[i];
        i += 1;
        let text = src.text.trim();
        if is_comment(text) {
            continue;
        }
        if text.starts_with('*') {
            let mut joined = text.to_string();
            let mut raw = vec![src.text.trim_end().to_string()];
            while joined.ends_with(',') && i < lines.len() && !lines[i].text.trim_start().starts_with('*') {
                joined.push_str(lines[i].text.trim());
                raw.push(lines[i].text.trim_end().to_string());
                i += 1;
            }
            let (keyword, params) = parse_keyword(&joined);
            out.push(Block { line: src.line, file: src.file.clone(), keyword, params, data: Vec::new(), raw });
            continue;
        }
        match out.last_mut() {
            Some(b) => {
                let (fields, continued) = split_fields(text);
                b.data.push(DataLine { line: src.line, file: src.file.clone(), fields, continued });
                b.raw.push(src.text.trim_end().to_string());
            }
            None if !text.is_empty() => stray += 1,
            None => {}
        }
    }
    if stray > 0 {
        warnings.push(format!("{stray} data line(s) before the first keyword were ignored"));
    }
    // Blank lines matter inside a block (*SPRING), not at its end.
    for b in &mut out {
        while b.raw.last().is_some_and(|l| l.trim().is_empty()) {
            b.raw.pop();
            b.data.pop();
        }
    }
    out
}

/// Reads `path`, replacing every `*INCLUDE` by the lines of the named file.
pub(crate) fn expand_file(path: &Path) -> Result<Vec<SourceLine>, Error> {
    let root = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut out = Vec::new();
    expand_into(path, None, &root, 0, &mut out)?;
    Ok(out)
}

fn expand_into(path: &Path, label: Option<String>, root: &Path, depth: usize, out: &mut Vec<SourceLine>) -> Result<(), Error> {
    let io = |message: String| Error::Io { path: path.display().to_string(), message };
    if depth > MAX_INCLUDE_DEPTH {
        return Err(io("*INCLUDE nested too deeply (recursive include?)".into()));
    }
    let bytes = std::fs::read(path).map_err(|e| io(e.to_string()))?;
    let text = String::from_utf8_lossy(&bytes);
    for src in source_lines(&text, label) {
        let t = src.text.trim();
        if t.starts_with('*') && !is_comment(t) {
            let (keyword, params) = parse_keyword(t);
            if keyword == "INCLUDE" {
                let input = params.iter().find(|p| p.0 == "INPUT").and_then(|p| p.1.clone()).ok_or_else(|| Error::Parse {
                    file: src.file.clone(),
                    line: src.line,
                    keyword: keyword.clone(),
                    message: "parameter INPUT is required".into(),
                })?;
                let here = path.parent().map(Path::to_path_buf).unwrap_or_default();
                let mut target = here.join(&input);
                if !target.exists() {
                    target = root.join(&input);
                }
                expand_into(&target, Some(input), root, depth + 1, out)?;
                continue;
            }
        }
        out.push(src);
    }
    Ok(())
}
