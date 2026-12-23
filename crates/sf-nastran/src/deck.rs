//! Physical lines: file loading, `INCLUDE`, section split and card assembly.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::Error;

#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub file: Option<Rc<PathBuf>>,
    pub number: usize,
    pub text: String,
}

impl Line {
    pub(crate) fn error(&self, card: &str, message: impl Into<String>) -> Error {
        Error::Parse {
            file: self.file.as_deref().cloned(),
            line: self.number,
            card: card.to_string(),
            message: message.into(),
        }
    }

    /// The line without its `$` comment.
    pub(crate) fn code(&self) -> &str {
        self.text.split('$').next().unwrap_or("").trim_end()
    }

    pub(crate) fn is_comment(&self) -> bool {
        self.text.trim_start().starts_with('$')
    }
}

fn split_lines(text: &str, file: Option<Rc<PathBuf>>) -> Vec<Line> {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .enumerate()
        .map(|(i, t)| Line { file: file.clone(), number: i + 1, text: t.trim_end().to_string() })
        .collect()
}

pub(crate) fn from_text(text: &str) -> Vec<Line> {
    split_lines(text, None)
}

pub(crate) fn from_file(path: &Path) -> Result<Vec<Line>, Error> {
    let mut out = Vec::new();
    load(path, &mut Vec::new(), &mut out)?;
    Ok(out)
}

/// The text following `INCLUDE`, when the line is an include statement.
pub(crate) fn include_rest(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let head = t.get(..7)?;
    let rest = &t[7..];
    (head.eq_ignore_ascii_case("INCLUDE") && rest.starts_with([' ', '\t', '\'', '"'])).then(|| rest.trim())
}

/// Reads an include path starting at `lines[start]`. Returns the path and the
/// number of lines used.
pub(crate) fn include_target(lines: &[Line], start: usize) -> Option<(String, usize)> {
    let mut rest = include_rest(&lines.get(start)?.text)?.to_string();
    let mut used = 1;
    if rest.is_empty() {
        rest = lines.get(start + used)?.text.trim().to_string();
        used += 1;
    }
    match rest.chars().next() {
        Some(quote @ ('\'' | '"')) => {
            let mut body = rest[1..].to_string();
            loop {
                if let Some(end) = body.find(quote) {
                    body.truncate(end);
                    return Some((body, used));
                }
                body = body.trim_end().to_string();
                body.push_str(lines.get(start + used)?.text.trim());
                used += 1;
            }
        }
        _ => Some((rest.split('$').next().unwrap_or("").trim().to_string(), used)),
    }
}

fn load(path: &Path, stack: &mut Vec<PathBuf>, out: &mut Vec<Line>) -> Result<(), Error> {
    let bytes = std::fs::read(path).map_err(|e| Error::Io { path: path.to_path_buf(), message: e.to_string() })?;
    let text = String::from_utf8_lossy(&bytes);
    let lines = split_lines(&text, Some(Rc::new(path.to_path_buf())));
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    stack.push(key);
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        if include_rest(&line.text).is_some() {
            let Some((target, used)) = include_target(&lines, i) else {
                return Err(line.error("INCLUDE", "unterminated or empty file name"));
            };
            let child = path.parent().unwrap_or_else(|| Path::new("")).join(&target);
            let child_key = std::fs::canonicalize(&child)
                .map_err(|e| line.error("INCLUDE", format!("cannot open {}: {e}", child.display())))?;
            if stack.contains(&child_key) || stack.len() > 32 {
                return Err(line.error("INCLUDE", format!("recursive include of {}", child.display())));
            }
            load(&child, stack, out)?;
            i += used;
            continue;
        }
        // ENDDATA inside an included file only ends that file.
        if stack.len() > 1 && line.code().trim().eq_ignore_ascii_case("ENDDATA") {
            break;
        }
        out.push(line.clone());
        i += 1;
    }
    stack.pop();
    Ok(())
}

/// Index of the `BEGIN BULK` line.
pub(crate) fn begin_bulk(lines: &[Line]) -> Option<usize> {
    lines.iter().position(|l| {
        let code = l.code().to_ascii_uppercase();
        let mut words = code.split_whitespace();
        words.next() == Some("BEGIN") && words.next().is_some_and(|w| w.starts_with("BULK"))
    })
}

/// One logical bulk data entry.
#[derive(Debug)]
pub(crate) struct Card {
    /// Upper case, without the large-field `*`.
    pub name: String,
    /// Data fields (field 2 onwards), upper case and trimmed, 8 per small line.
    pub fields: Vec<String>,
    /// Indices into the bulk line list, in order.
    pub lines: Vec<usize>,
}

struct Parsed {
    first: String,
    data: Vec<String>,
    marker: String,
    large: bool,
}

const SMALL_PER_LINE: usize = 8;
const LARGE_PER_LINE: usize = 4;

fn upper(s: &str) -> String {
    s.trim().to_ascii_uppercase()
}

fn parse_line(code: &str) -> Parsed {
    if code.contains(',') {
        parse_free(code)
    } else {
        parse_fixed(code)
    }
}

fn parse_free(code: &str) -> Parsed {
    let mut tokens: Vec<String> = Vec::new();
    for part in code.split(',') {
        let mut any = false;
        for word in part.split_whitespace() {
            tokens.push(word.to_ascii_uppercase());
            any = true;
        }
        if !any {
            tokens.push(String::new());
        }
    }
    // A leading tab or blank before the first comma means an empty first field.
    let first = if tokens.is_empty() { String::new() } else { tokens.remove(0) };
    let large = first.starts_with('*') || first.ends_with('*');
    let per = if large { LARGE_PER_LINE } else { SMALL_PER_LINE };
    let mut marker = String::new();
    if tokens.len() > per {
        let t = &tokens[per];
        if t.is_empty() || t.starts_with('+') || t.starts_with('*') {
            marker = tokens.remove(per);
        }
    }
    while tokens.len() > per && tokens.last().is_some_and(String::is_empty) {
        tokens.pop();
    }
    while tokens.len() % per != 0 || tokens.is_empty() {
        tokens.push(String::new());
    }
    Parsed { first, data: tokens, marker, large }
}

fn expand_tabs(code: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(code.len());
    for c in code.chars() {
        if c == '\t' {
            let next = (out.len() / 8 + 1) * 8;
            out.resize(next, ' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// Takes up to `width` characters of one field; a tab also ends it.
fn take_field(chars: &[char], at: &mut usize, width: usize) -> String {
    let mut s = String::new();
    let mut n = 0;
    while n < width && *at < chars.len() {
        let c = chars[*at];
        *at += 1;
        if c == '\t' {
            return s;
        }
        s.push(c);
        n += 1;
    }
    if chars.get(*at) == Some(&'\t') {
        *at += 1;
    }
    s
}

fn parse_fixed(code: &str) -> Parsed {
    let chars: Vec<char> = code.chars().collect();
    let mut at = 0;
    let head = take_field(&chars, &mut at, 8);
    let head = upper(&head);
    // A name longer than its column (only possible with tabs) keeps the first word.
    let first = head.split_whitespace().next().unwrap_or("").to_string();
    let large = first.starts_with('*') || first.ends_with('*');
    let mut data = Vec::new();
    let marker;
    if large {
        for _ in 0..LARGE_PER_LINE {
            data.push(upper(&take_field(&chars, &mut at, 16)));
        }
        marker = upper(&take_field(&chars, &mut at, 8));
    } else {
        let chars = expand_tabs(code);
        let slice = |a: usize, b: usize| -> String {
            upper(&chars.get(a.min(chars.len())..b.min(chars.len())).unwrap_or(&[]).iter().collect::<String>())
        };
        for k in 1..=SMALL_PER_LINE {
            data.push(slice(8 * k, 8 * k + 8));
        }
        marker = slice(72, 80);
    }
    Parsed { first, data, marker, large }
}

fn marker_key(s: &str) -> &str {
    s.strip_prefix(['+', '*']).unwrap_or(s).trim()
}

/// Groups bulk lines into cards, following explicit and implicit continuations.
pub(crate) fn cards(lines: &[Line]) -> Result<Vec<Card>, Error> {
    let mut cards: Vec<Card> = Vec::new();
    // Continuation name -> card waiting for it, and each card's open name.
    let mut pending: HashMap<String, usize> = HashMap::new();
    let mut previous: Option<usize> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        let index = i;
        i += 1;
        if include_rest(&line.text).is_some() {
            let used = include_target(lines, index).map_or(1, |(_, n)| n);
            i = index + used;
            cards.push(Card { name: "INCLUDE".to_string(), fields: Vec::new(), lines: (index..i).collect() });
            previous = None;
            continue;
        }
        let code = line.code();
        if code.trim().is_empty() {
            continue;
        }
        let parsed = parse_line(code);
        let key = marker_key(&parsed.first);
        let named = if key.is_empty() { None } else { pending.get(key).copied() };
        let continuation_shape = parsed.first.is_empty() || parsed.first.starts_with(['+', '*']);
        let target = match named {
            Some(c) => {
                pending.remove(key);
                Some(c)
            }
            None if continuation_shape => match previous {
                Some(c) => Some(c),
                None => return Err(line.error("continuation", "continuation line without a parent entry")),
            },
            None => None,
        };
        let at = match target {
            Some(c) => {
                let card = &mut cards[c];
                if !parsed.large {
                    while card.fields.len() % SMALL_PER_LINE != 0 {
                        card.fields.push(String::new());
                    }
                }
                card.fields.extend(parsed.data);
                card.lines.push(index);
                c
            }
            None => {
                let name = parsed.first.trim_end_matches('*').to_string();
                if name == "ENDDATA" {
                    break;
                }
                cards.push(Card { name, fields: parsed.data, lines: vec![index] });
                cards.len() - 1
            }
        };
        let open = marker_key(&parsed.marker);
        if !open.is_empty() {
            pending.insert(open.to_string(), at);
        }
        previous = Some(at);
    }
    Ok(cards)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Vec<Card> {
        cards(&from_text(text)).unwrap_or_default()
    }

    fn filled(c: &Card) -> Vec<&str> {
        c.fields.iter().map(String::as_str).filter(|s| !s.is_empty()).collect()
    }

    #[test]
    fn small_large_free_and_continuations() {
        let small = "CHEXA   1       2       1       2       3       4       5       6       +A\n+A      7       8\n";
        let implicit = "CHEXA   1       2       1       2       3       4       5       6\n        7       8\n";
        let large = "CHEXA*  1               2               1               2               *A\n*A      3               4               5               6\n*       7               8\n";
        let free = "chexa,1,2,1,2,3,4,5,6,+a\n+a,7,8\n";
        let free_implicit = "CHEXA,1,2,1,2,3,4,5,6\n,7,8\n";
        let tabbed = "CHEXA\t1\t2\t1\t2\t3\t4\t5\t6\n\t7\t8\n";
        for text in [small, implicit, large, free, free_implicit, tabbed] {
            let c = parse(text);
            assert_eq!(c.len(), 1, "{text}");
            assert_eq!(c[0].name, "CHEXA");
            assert_eq!(filled(&c[0]), ["1", "2", "1", "2", "3", "4", "5", "6", "7", "8"], "{text}");
        }
    }

    #[test]
    fn out_of_order_continuations_match_by_name() {
        let text = "RBE2,1,10,123,1,2,3,4,5,+X\nRBE2,2,20,123,6,7,8,9,11,+Y\n+Y,12\n+X,13\n";
        let c = parse(text);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].fields[8], "13");
        assert_eq!(c[1].fields[8], "12");
    }

    #[test]
    fn column_80_and_comments() {
        let mut line = format!("{:<72}{:<8}", "GRID    1               1.0     2.0     3.0", "+Q");
        line.push_str("IGNORED");
        let c = parse(&format!("$ note\n\n{line}\nGRID    2  $ trailing\n"));
        assert_eq!(c.len(), 2);
        assert_eq!(filled(&c[0]), ["1", "1.0", "2.0", "3.0"]);
        assert_eq!(filled(&c[1]), ["2"]);
    }

    #[test]
    fn orphan_continuation_is_an_error() {
        assert!(matches!(cards(&from_text("\n+A,1\n")), Err(Error::Parse { line: 2, .. })));
    }
}
