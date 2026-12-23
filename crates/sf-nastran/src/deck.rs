//! Physical lines: file loading, `INCLUDE`, section split and card assembly.
//!
//! Lines borrow from the file text and a card only records which lines it
//! spans: its fields are split again, into a reused buffer, when it is read.
//! That keeps a million-node deck in little more than its own size.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::control::Budget;
use crate::include::{Guard, ReadOptions};
use crate::num;
use crate::Error;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Line<'a> {
    pub file: Option<&'a Path>,
    pub number: u32,
    /// Without trailing blanks.
    pub text: &'a str,
}

impl<'a> Line<'a> {
    pub(crate) fn error(&self, card: &str, message: impl Into<String>) -> Error {
        Error::Parse {
            file: self.file.map(Path::to_path_buf),
            line: self.number as usize,
            card: card.to_string(),
            message: message.into(),
        }
    }

    /// The line without its `$` comment.
    pub(crate) fn code(&self) -> &'a str {
        self.text.split('$').next().unwrap_or("").trim_end()
    }

    pub(crate) fn is_comment(&self) -> bool {
        self.text.trim_start().starts_with('$')
    }
}

/// Lines ended by LF, CR LF or a lone CR.
pub(crate) fn split_lines(text: &str) -> impl Iterator<Item = &str> + Clone {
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

fn without_mark(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub(crate) fn from_text(text: &str) -> Vec<Line<'_>> {
    split_lines(without_mark(text))
        .zip(1..)
        .map(|(t, number)| Line {
            file: None,
            number,
            text: t.trim_end(),
        })
        .collect()
}

/// A run of lines of one file, between includes.
struct Segment {
    file: usize,
    /// Byte range in the file's text.
    start: usize,
    end: usize,
    first_line: u32,
}

/// The text of a deck and its includes.
#[derive(Default)]
pub(crate) struct Sources {
    files: Vec<(PathBuf, String)>,
    segments: Vec<Segment>,
    bytes: u64,
    includes: usize,
}

impl Sources {
    pub(crate) fn load(path: &Path, opts: &ReadOptions) -> Result<Sources, Error> {
        let guard = Guard::new(path, &opts.includes);
        let mut out = Sources::default();
        let io = |message: String| Error::Io {
            path: path.to_path_buf(),
            message,
        };
        let text = read_text(path, opts.max_deck_bytes).map_err(io)?;
        let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        out.add(path.to_path_buf(), text, &mut vec![key], &guard, opts)?;
        Ok(out)
    }

    pub(crate) fn lines(&self) -> Vec<Line<'_>> {
        let mut out = Vec::new();
        for s in &self.segments {
            let Some((path, text)) = self.files.get(s.file) else {
                continue;
            };
            let part = split_lines(&text[s.start..s.end]).zip(s.first_line..);
            out.extend(part.map(|(t, number)| Line {
                file: Some(path.as_path()),
                number,
                text: t.trim_end(),
            }));
        }
        out
    }

    /// Records the lines of one file, following its includes.
    fn add(
        &mut self,
        path: PathBuf,
        text: String,
        stack: &mut Vec<PathBuf>,
        guard: &Guard,
        opts: &ReadOptions,
    ) -> Result<(), Error> {
        self.bytes += text.len() as u64;
        let file = self.files.len();
        // The text is moved into `files` only once its own lines are scanned,
        // so that nothing borrows it while includes are added.
        self.files.push((path.clone(), String::new()));
        let body = without_mark(&text);
        let skipped = text.len() - body.len();
        let at = |line: &str| skipped + (line.as_ptr() as usize - body.as_ptr() as usize);
        let mut lines = split_lines(body).zip(1u32..);
        let (mut start, mut first_line) = (skipped, 1);
        let mut end = text.len();
        while let Some((raw, number)) = lines.next() {
            let line = Line {
                file: Some(&path),
                number,
                text: raw.trim_end(),
            };
            if include_rest(line.text).is_some() {
                self.segments.push(Segment {
                    file,
                    start,
                    end: at(raw),
                    first_line,
                });
                let mut after = number;
                let target = include_target(line.text, || {
                    let (t, n) = lines.next()?;
                    after = n;
                    Some(t)
                });
                let Some((target, _)) = target else {
                    return Err(line.error("INCLUDE", "unterminated or empty file name"));
                };
                self.include(&target, &line, stack, guard, opts)?;
                let mut rest = lines.clone();
                (start, first_line) = match rest.next() {
                    Some((next, n)) => (at(next), n),
                    None => (text.len(), after.saturating_add(1)),
                };
                continue;
            }
            // ENDDATA inside an included file only ends that file.
            if stack.len() > 1 && line.code().trim().eq_ignore_ascii_case("ENDDATA") {
                end = at(raw);
                break;
            }
        }
        if start < end {
            self.segments.push(Segment {
                file,
                start,
                end,
                first_line,
            });
        }
        drop(lines);
        if let Some(slot) = self.files.get_mut(file) {
            slot.1 = text;
        }
        Ok(())
    }

    fn include(
        &mut self,
        target: &str,
        line: &Line,
        stack: &mut Vec<PathBuf>,
        guard: &Guard,
        opts: &ReadOptions,
    ) -> Result<(), Error> {
        let fail = |message: String| line.error("INCLUDE", message);
        let here = line
            .file
            .and_then(Path::parent)
            .unwrap_or_else(|| Path::new(""));
        let child = guard.resolve(here, target).map_err(fail)?;
        if stack.len() > opts.max_include_depth {
            return Err(fail(format!(
                "includes nested more than {} deep",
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
        let key = std::fs::canonicalize(&child)
            .map_err(|e| fail(format!("cannot open {}: {e}", child.display())))?;
        if stack.contains(&key) {
            return Err(fail(format!("recursive include of {}", child.display())));
        }
        let text = read_text(&child, opts.max_deck_bytes.saturating_sub(self.bytes))
            .map_err(|e| fail(format!("cannot open {}: {e}", child.display())))?;
        stack.push(key);
        self.add(child, text, stack, guard, opts)?;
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

/// The text following `INCLUDE`, when the line is an include statement.
pub(crate) fn include_rest(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let head = t.get(..7)?;
    let rest = &t[7..];
    (head.eq_ignore_ascii_case("INCLUDE") && rest.starts_with([' ', '\t', '\'', '"']))
        .then(|| rest.trim())
}

/// Lines a quoted include name may continue over.
const NAME_LINES: usize = 16;

/// Reads the include path starting on `first`, taking further lines from `next`.
/// Returns the path and the number of lines used.
pub(crate) fn include_target<'a>(
    first: &str,
    mut next: impl FnMut() -> Option<&'a str>,
) -> Option<(String, usize)> {
    let mut rest = include_rest(first)?.to_string();
    let mut used = 1;
    if rest.is_empty() {
        rest = next()?.trim().to_string();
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
                if used >= NAME_LINES {
                    return None;
                }
                body.truncate(body.trim_end().len());
                body.push_str(next()?.trim());
                used += 1;
            }
        }
        _ => Some((
            rest.split('$').next().unwrap_or("").trim().to_string(),
            used,
        )),
    }
}

/// Index of the `BEGIN BULK` line.
pub(crate) fn begin_bulk(lines: &[Line]) -> Option<usize> {
    lines.iter().position(|l| {
        let mut words = l.code().split_whitespace();
        words
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("BEGIN"))
            && words
                .next()
                .and_then(|w| w.get(..4))
                .is_some_and(|w| w.eq_ignore_ascii_case("BULK"))
    })
}

/// The fields of one card: upper case and trimmed, in one reused buffer.
#[derive(Default)]
pub(crate) struct Fields {
    text: String,
    spans: Vec<(u32, u32)>,
}

type Span = (u32, u32);

impl Fields {
    fn clear(&mut self) {
        self.text.clear();
        self.spans.clear();
    }

    fn store(&mut self, s: &str) -> Span {
        let from = self.text.len();
        self.text.push_str(s.trim());
        self.text[from..].make_ascii_uppercase();
        (from as u32, self.text.len() as u32)
    }

    fn push(&mut self, s: &str) {
        let span = self.store(s);
        self.spans.push(span);
    }

    fn of(&self, span: Span) -> &str {
        self.text
            .get(span.0 as usize..span.1 as usize)
            .unwrap_or("")
    }

    pub(crate) fn get(&self, i: usize) -> &str {
        self.spans.get(i).map_or("", |&s| self.of(s))
    }

    pub(crate) fn len(&self) -> usize {
        self.spans.len()
    }
}

/// What one physical line says besides its data fields.
struct Head {
    first: Span,
    marker: Span,
    large: bool,
}

const SMALL_PER_LINE: usize = 8;
const LARGE_PER_LINE: usize = 4;

/// Appends the data fields of one line to `out`.
fn parse_line(code: &str, out: &mut Fields) -> Head {
    if code.contains(',') {
        parse_free(code, out)
    } else {
        parse_fixed(code, out)
    }
}

fn parse_free(code: &str, out: &mut Fields) -> Head {
    let base = out.spans.len();
    for part in code.split(',') {
        let mut any = false;
        for word in part.split_whitespace() {
            out.push(word);
            any = true;
        }
        if !any {
            out.push("");
        }
    }
    // A leading tab or blank before the first comma means an empty first field.
    let first = if out.spans.len() > base {
        out.spans.remove(base)
    } else {
        (0, 0)
    };
    let large = out.of(first).starts_with('*') || out.of(first).ends_with('*');
    let per = if large {
        LARGE_PER_LINE
    } else {
        SMALL_PER_LINE
    };
    let mut marker = (0, 0);
    if out.spans.len() - base > per {
        let t = out.get(base + per);
        if t.is_empty() || t.starts_with('+') || t.starts_with('*') {
            marker = out.spans.remove(base + per);
        }
    }
    while out.spans.len() - base > per && out.get(out.spans.len() - 1).is_empty() {
        out.spans.pop();
    }
    while !(out.spans.len() - base).is_multiple_of(per) || out.spans.len() == base {
        out.push("");
    }
    Head {
        first,
        marker,
        large,
    }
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

/// The first column: a name longer than it (only possible with tabs) keeps the
/// first word.
fn head_of(column: &str, out: &mut Fields) -> (Span, bool) {
    let first = out.store(column.split_whitespace().next().unwrap_or(""));
    let text = out.of(first);
    // `+NAME*` is a continuation marker that happens to end in an asterisk.
    let large = text.starts_with('*') || (text.ends_with('*') && !text.starts_with('+'));
    (first, large)
}

fn parse_fixed(code: &str, out: &mut Fields) -> Head {
    // The usual line: byte columns are character columns.
    if code.is_ascii() && !code.contains('\t') {
        let column = |a: usize, b: usize| &code[a.min(code.len())..b.min(code.len())];
        let (first, large) = head_of(column(0, 8), out);
        let (count, width) = if large {
            (LARGE_PER_LINE, 16)
        } else {
            (SMALL_PER_LINE, 8)
        };
        for k in 0..count {
            out.push(column(8 + width * k, 8 + width * (k + 1)));
        }
        let marker = out.store(column(72, 80));
        return Head {
            first,
            marker,
            large,
        };
    }
    let chars: Vec<char> = code.chars().collect();
    let mut at = 0;
    let (first, large) = head_of(&take_field(&chars, &mut at, 8), out);
    let marker = if large {
        for _ in 0..LARGE_PER_LINE {
            out.push(&take_field(&chars, &mut at, 16));
        }
        out.store(&take_field(&chars, &mut at, 8))
    } else {
        let chars = expand_tabs(code);
        let slice = |a: usize, b: usize| -> String {
            chars
                .get(a.min(chars.len())..b.min(chars.len()))
                .unwrap_or(&[])
                .iter()
                .collect()
        };
        for k in 1..=SMALL_PER_LINE {
            out.push(&slice(8 * k, 8 * k + 8));
        }
        out.store(&slice(72, 80))
    };
    Head {
        first,
        marker,
        large,
    }
}

fn marker_key(s: &str) -> &str {
    s.strip_prefix(['+', '*']).unwrap_or(s).trim()
}

const NONE: u32 = u32::MAX;

/// One logical bulk data entry: which lines it is made of.
struct Card {
    name: u32,
    first: u32,
    /// Lines that follow on directly.
    count: u32,
    /// Index into `Cards::scattered` when they do not.
    scattered: u32,
}

/// The entries of the bulk data.
pub(crate) struct Cards<'l, 'a> {
    lines: &'l [Line<'a>],
    cards: Vec<Card>,
    /// Upper case, without the large-field `*`.
    names: Vec<String>,
    name_ids: HashMap<String, u32>,
    scattered: Vec<Vec<u32>>,
}

impl<'a> Cards<'_, 'a> {
    pub(crate) fn len(&self) -> usize {
        self.cards.len()
    }

    pub(crate) fn name(&self, k: usize) -> &str {
        self.cards
            .get(k)
            .and_then(|c| self.names.get(c.name as usize))
            .map_or("", String::as_str)
    }

    /// The line the entry starts on.
    pub(crate) fn line(&self, k: usize) -> Line<'a> {
        let first = self.cards.get(k).map_or(0, |c| c.first as usize);
        self.lines.get(first).copied().unwrap_or(Line {
            file: None,
            number: 1,
            text: "",
        })
    }

    /// Indices of the lines of an entry.
    fn lines_of(&self, k: usize) -> impl Iterator<Item = usize> + '_ {
        let card = self.cards.get(k);
        let listed = card.and_then(|c| self.scattered.get(c.scattered as usize));
        let run = card
            .filter(|_| listed.is_none())
            .map_or(0..0, |c| c.first as usize..(c.first + c.count) as usize);
        run.chain(listed.into_iter().flatten().map(|&i| i as usize))
    }

    /// The entry as written.
    pub(crate) fn text(&self, k: usize) -> String {
        let text: Vec<&str> = self
            .lines_of(k)
            .filter_map(|i| self.lines.get(i))
            .map(|l| l.text)
            .collect();
        text.join("\n")
    }

    /// Splits the data fields (field 2 onwards, 8 per small line) into `out`.
    pub(crate) fn fields(&self, k: usize, out: &mut Fields) {
        out.clear();
        if self.name(k) == "INCLUDE" {
            return;
        }
        for (n, i) in self.lines_of(k).enumerate() {
            let Some(line) = self.lines.get(i) else {
                continue;
            };
            let before = out.spans.len();
            let head = parse_line(line.code(), out);
            // A small-field continuation starts on a fresh line of eight.
            if n > 0 && !head.large {
                let gap = before.next_multiple_of(SMALL_PER_LINE) - before;
                out.spans
                    .splice(before..before, std::iter::repeat_n((0, 0), gap));
            }
        }
    }

    fn intern(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.name_ids.get(name) {
            return id;
        }
        let id = self.names.len() as u32;
        self.names.push(name.to_string());
        self.name_ids.insert(name.to_string(), id);
        id
    }

    fn push(&mut self, name: &str, first: usize, count: usize) {
        let name = self.intern(name);
        self.cards.push(Card {
            name,
            first: first as u32,
            count: count as u32,
            scattered: NONE,
        });
    }

    fn extend(&mut self, k: usize, index: usize) {
        let Some(card) = self.cards.get_mut(k) else {
            return;
        };
        let index = index as u32;
        if let Some(list) = self.scattered.get_mut(card.scattered as usize) {
            list.push(index);
        } else if card.first + card.count == index {
            card.count += 1;
        } else {
            let mut list: Vec<u32> = (card.first..card.first + card.count).collect();
            list.push(index);
            card.scattered = self.scattered.len() as u32;
            self.scattered.push(list);
        }
    }
}

/// Groups bulk lines into cards, following explicit and implicit continuations.
pub(crate) fn cards<'l, 'a>(lines: &'l [Line<'a>]) -> Result<Cards<'l, 'a>, Error> {
    let mut out = Cards {
        lines,
        cards: Vec::new(),
        names: Vec::new(),
        name_ids: HashMap::new(),
        scattered: Vec::new(),
    };
    // Continuation name -> card waiting for it, and each card's open name.
    let mut pending: HashMap<String, usize> = HashMap::new();
    let mut previous: Option<usize> = None;
    let mut fields = Fields::default();
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        let index = i;
        i += 1;
        if include_rest(line.text).is_some() {
            let mut rest = lines[i..].iter().map(|l| l.text);
            let used = include_target(line.text, || rest.next()).map_or(1, |(_, n)| n);
            i = index + used;
            out.push("INCLUDE", index, used);
            previous = None;
            continue;
        }
        let code = line.code();
        if code.trim().is_empty() {
            continue;
        }
        fields.clear();
        let head = parse_line(code, &mut fields);
        let first = fields.of(head.first);
        let key = marker_key(first);
        let named = if key.is_empty() {
            None
        } else {
            pending.get(key).copied()
        };
        let continuation_shape = first.is_empty() || first.starts_with(['+', '*']);
        let target = match named {
            Some(c) => {
                pending.remove(key);
                Some(c)
            }
            None if continuation_shape => match previous {
                Some(c) => Some(c),
                None => {
                    return Err(
                        line.error("continuation", "continuation line without a parent entry")
                    )
                }
            },
            None => None,
        };
        let at = match target {
            Some(c) => {
                out.extend(c, index);
                c
            }
            None => {
                let name = first.trim_end_matches('*');
                if name == "ENDDATA" {
                    break;
                }
                out.push(name, index, 1);
                out.cards.len() - 1
            }
        };
        let open = marker_key(fields.of(head.marker));
        if !open.is_empty() {
            pending.insert(open.to_string(), at);
        }
        previous = Some(at);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Name and every field of each card.
    fn parse(text: &str) -> Vec<(String, Vec<String>)> {
        let lines = from_text(text);
        let Ok(cards) = cards(&lines) else {
            return Vec::new();
        };
        let mut fields = Fields::default();
        (0..cards.len())
            .map(|k| {
                cards.fields(k, &mut fields);
                (
                    cards.name(k).to_string(),
                    (0..fields.len())
                        .map(|i| fields.get(i).to_string())
                        .collect(),
                )
            })
            .collect()
    }

    fn filled(c: &(String, Vec<String>)) -> Vec<&str> {
        c.1.iter()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .collect()
    }

    #[test]
    fn small_large_free_and_continuations() {
        let small = "CHEXA   1       2       1       2       3       4       5       6       +A\n+A      7       8\n";
        let implicit = "CHEXA   1       2       1       2       3       4       5       6\n        7       8\n";
        let large = "CHEXA*  1               2               1               2               *A\n*A      3               4               5               6\n*       7               8\n";
        let free = "chexa,1,2,1,2,3,4,5,6,+a\n+a,7,8\n";
        let free_implicit = "CHEXA,1,2,1,2,3,4,5,6\n,7,8\n";
        let tabbed = "CHEXA\t1\t2\t1\t2\t3\t4\t5\t6\n\t7\t8\n";
        let commented = "CHEXA,1,2,1,2,3,4,5,6\r$ between\r,7,8\r";
        for text in [
            small,
            implicit,
            large,
            free,
            free_implicit,
            tabbed,
            commented,
        ] {
            let c = parse(text);
            assert_eq!(c.len(), 1, "{text}");
            assert_eq!(c[0].0, "CHEXA");
            assert_eq!(
                filled(&c[0]),
                ["1", "2", "1", "2", "3", "4", "5", "6", "7", "8"],
                "{text}"
            );
        }
    }

    #[test]
    fn out_of_order_continuations_match_by_name() {
        let text = "RBE2,1,10,123,1,2,3,4,5,+X\nRBE2,2,20,123,6,7,8,9,11,+Y\n+Y,12\n+X,13\n";
        let c = parse(text);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].1[8], "13");
        assert_eq!(c[1].1[8], "12");
    }

    #[test]
    fn column_80_and_comments() {
        let mut line = format!(
            "{:<72}{:<8}",
            "GRID    1               1.0     2.0     3.0", "+Q"
        );
        line.push_str("IGNORED");
        let c = parse(&format!("$ note\n\n{line}\nGRID    2  $ trailing\n"));
        assert_eq!(c.len(), 2);
        assert_eq!(filled(&c[0]), ["1", "1.0", "2.0", "3.0"]);
        assert_eq!(filled(&c[1]), ["2"]);
    }

    #[test]
    fn orphan_continuation_is_an_error() {
        assert!(matches!(
            cards(&from_text("\n+A,1\n")),
            Err(Error::Parse { line: 2, .. })
        ));
    }
}

/// One line of the bulk data after replication.
pub(crate) struct Replicated<'a> {
    pub file: Option<&'a Path>,
    pub number: u32,
    pub text: Cow<'a, str>,
}

/// What a replicator line does to one field of the entry before it.
#[derive(Clone)]
enum Step {
    Copy,
    Add(String),
    Literal(String),
}

/// Writes out replicator lines: `=` in the first field repeats the entry before
/// it, field by field (`=` the same, `==` the rest the same, `*x` or `*(x)`
/// increased by x, anything else as written), and `=(n)` or `=n` does the last
/// of those steps n more times. Only one-line entries are replicated; a
/// replicator that cannot be applied stays as it is, to be reported.
pub(crate) fn replicate<'a>(
    lines: &[Line<'a>],
    budget: &mut Budget,
) -> Result<Vec<Replicated<'a>>, Error> {
    let mut out = Vec::with_capacity(lines.len());
    let mut fields = Fields::default();
    // Name and data fields of the last one-line entry, and the last steps.
    let mut previous: Option<(String, Vec<String>)> = None;
    let mut steps: Vec<Step> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let as_written = Replicated {
            file: line.file,
            number: line.number,
            text: Cow::Borrowed(line.text),
        };
        let code = line.code();
        if code.trim().is_empty() {
            out.push(as_written);
            continue;
        }
        fields.clear();
        let head = parse_line(code, &mut fields);
        let first = fields.of(head.first).to_string();
        let data: Vec<String> = fields
            .spans
            .iter()
            .map(|&s| fields.of(s).to_string())
            .collect();
        let Some(count) = first.strip_prefix('=') else {
            let continued = lines
                .get(i + 1..)
                .unwrap_or_default()
                .iter()
                .find(|l| !l.code().trim().is_empty())
                .is_some_and(|l| l.code().starts_with([' ', '+', '*', ',', '\t']));
            let continuation = first.is_empty() || first.starts_with(['+', '*']);
            previous =
                (!continued && !continuation && !first.ends_with('*')).then_some((first, data));
            steps.clear();
            out.push(as_written);
            continue;
        };
        let Some((name, last)) = previous.clone() else {
            out.push(as_written);
            continue;
        };
        let count = count.trim_start_matches('(').trim_end_matches(')');
        let times = if count.is_empty() {
            steps = data
                .iter()
                .map(|f| match f.as_str() {
                    "=" | "==" => Step::Copy,
                    f => match f.strip_prefix('*') {
                        Some(x) => {
                            Step::Add(x.trim_start_matches('(').trim_end_matches(')').to_string())
                        }
                        None => Step::Literal(f.to_string()),
                    },
                })
                .collect();
            if let Some(rest) = data.iter().position(|f| f == "==") {
                steps.truncate(rest);
                steps.resize(last.len().max(rest), Step::Copy);
            }
            1
        } else {
            match count.parse::<usize>() {
                Ok(n) if !steps.is_empty() => n,
                _ => {
                    out.push(as_written);
                    continue;
                }
            }
        };
        budget.charge(times).map_err(|m| line.error("=", m))?;
        let mut current = last;
        for _ in 0..times {
            let next = steps
                .iter()
                .enumerate()
                .map(|(j, step)| {
                    let before = current.get(j).map_or("", String::as_str);
                    match step {
                        Step::Copy => Ok(before.to_string()),
                        Step::Literal(s) => Ok(s.clone()),
                        Step::Add(x) => increased(before, x).ok_or_else(|| {
                            line.error("=", format!("cannot add '{x}' to '{before}'"))
                        }),
                    }
                })
                .collect::<Result<Vec<String>, Error>>()?;
            out.push(Replicated {
                file: line.file,
                number: line.number,
                text: Cow::Owned(format!("{name},{}", next.join(","))),
            });
            current = next;
        }
        previous = Some((name, current));
    }
    Ok(out)
}

fn increased(value: &str, by: &str) -> Option<String> {
    if let (Some(a), Some(b)) = (num::parse_int(value), num::parse_int(by)) {
        return a.checked_add(b).map(|v| v.to_string());
    }
    let sum = num::parse_real(value)? + num::parse_real(by)?;
    num::format_real(sum, 16)
}
