//! The exchange structure of ISO 10303-21: a tokenizer and the entity graph
//! of a whole file. Input of any shape gives a graph or a line-numbered error,
//! never a panic, and every size is capped.

use std::collections::BTreeMap;
use std::fmt;

/// The largest sizes a file may have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    pub max_bytes: usize,
    pub max_entities: usize,
    /// Values over the whole file.
    pub max_values: usize,
    /// How deeply lists may nest.
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_bytes: 256 << 20,
            max_entities: 4_000_000,
            max_values: 40_000_000,
            max_depth: 32,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StepError {
    /// 0 when the error is not tied to a line.
    pub line: u32,
    pub message: String,
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            0 => write!(f, "{}", self.message),
            n => write!(f, "line {n}: {}", self.message),
        }
    }
}

impl std::error::Error for StepError {}

#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Int(i64),
    Real(f64),
    Str(String),
    /// `.NAME.`
    Enum(String),
    Ref(u64),
    List(Vec<Value>),
    /// `NAME(value)`
    Typed(String, Box<Value>),
    /// `$`
    Unset,
    /// `*`
    Derived,
}

impl Value {
    pub fn real(&self) -> Option<f64> {
        match self {
            Value::Real(v) => Some(*v),
            Value::Int(v) => Some(*v as f64),
            Value::Typed(_, v) => v.real(),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }
    pub fn reference(&self) -> Option<u64> {
        match self {
            Value::Ref(v) => Some(*v),
            _ => None,
        }
    }
    pub fn list(&self) -> Option<&[Value]> {
        match self {
            Value::List(v) => Some(v),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Str(v) => Some(v),
            _ => None,
        }
    }
    pub fn name(&self) -> Option<&str> {
        match self {
            Value::Enum(v) => Some(v),
            _ => None,
        }
    }
}

/// One record: a simple entity has one part, a complex one several.
#[derive(Clone, PartialEq, Debug)]
pub struct Entity {
    pub line: u32,
    pub parts: Vec<(String, Vec<Value>)>,
}

impl Entity {
    /// The arguments of the part called `name`.
    pub fn part(&self, name: &str) -> Option<&[Value]> {
        self.parts
            .iter()
            .find(|p| p.0 == name)
            .map(|p| p.1.as_slice())
    }

    pub fn type_name(&self) -> String {
        self.parts
            .iter()
            .map(|p| p.0.as_str())
            .collect::<Vec<_>>()
            .join("+")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Exchange {
    /// The header records by name.
    pub header: Vec<(String, Vec<Value>)>,
    pub entities: BTreeMap<u64, Entity>,
}

impl Exchange {
    /// The first schema name of the header.
    pub fn schema(&self) -> String {
        self.header
            .iter()
            .find(|h| h.0 == "FILE_SCHEMA")
            .and_then(|h| h.1.first()?.list()?.first()?.text())
            .unwrap_or_default()
            .to_string()
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
    line: u32,
    values: usize,
    limits: Limits,
}

impl Reader<'_> {
    fn fail<T>(&self, message: impl Into<String>) -> Result<T, StepError> {
        Err(StepError {
            line: self.line,
            message: message.into(),
        })
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.at).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.at += 1;
        if c == b'\n' {
            self.line = self.line.saturating_add(1);
        }
        Some(c)
    }

    /// Skips space and comments.
    fn space(&mut self) -> Result<(), StepError> {
        loop {
            match self.peek() {
                Some(c) if c.is_ascii_whitespace() || c == 0 => {
                    self.bump();
                }
                Some(b'/') if self.b.get(self.at + 1) == Some(&b'*') => {
                    let start = self.line;
                    self.at += 2;
                    loop {
                        match self.bump() {
                            Some(b'*') if self.peek() == Some(b'/') => {
                                self.at += 1;
                                break;
                            }
                            Some(_) => {}
                            None => {
                                return Err(StepError {
                                    line: start,
                                    message: "a comment is not closed".into(),
                                })
                            }
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn eat(&mut self, c: u8) -> Result<bool, StepError> {
        self.space()?;
        if self.peek() == Some(c) {
            self.bump();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), StepError> {
        if self.eat(c)? {
            return Ok(());
        }
        match self.peek() {
            Some(found) => self.fail(format!(
                "expected '{}', found '{}'",
                c as char,
                found.escape_ascii()
            )),
            None => self.fail(format!(
                "expected '{}', found the end of the file",
                c as char
            )),
        }
    }

    fn word(&mut self) -> Result<String, StepError> {
        self.space()?;
        let from = self.at;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'!')
        {
            self.at += 1;
        }
        if from == self.at {
            return self.fail("expected a name");
        }
        if self.at - from > 256 {
            return self.fail("a name is too long");
        }
        Ok(String::from_utf8_lossy(&self.b[from..self.at]).to_ascii_uppercase())
    }

    fn id(&mut self) -> Result<u64, StepError> {
        self.space()?;
        let mut n = 0u64;
        let from = self.at;
        while let Some(c @ b'0'..=b'9') = self.peek() {
            n = match n
                .checked_mul(10)
                .and_then(|n| n.checked_add(u64::from(c - b'0')))
            {
                Some(n) => n,
                None => return self.fail("an entity number is too large"),
            };
            self.at += 1;
        }
        if from == self.at {
            return self.fail("expected an entity number after '#'");
        }
        Ok(n)
    }

    fn number(&mut self) -> Result<Value, StepError> {
        let from = self.at;
        let mut real = false;
        while let Some(c) = self.peek() {
            match c {
                b'0'..=b'9' | b'+' | b'-' => {}
                b'.' | b'e' | b'E' => real = true,
                _ => break,
            }
            self.at += 1;
        }
        let s = std::str::from_utf8(&self.b[from..self.at]).unwrap_or("");
        if !real {
            if let Ok(v) = s.parse::<i64>() {
                return Ok(Value::Int(v));
            }
        }
        match s.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(Value::Real(v)),
            _ => self.fail(format!(
                "'{}' is not a usable number",
                s.chars().take(40).collect::<String>()
            )),
        }
    }

    fn string(&mut self) -> Result<String, StepError> {
        let start = self.line;
        let mut raw = Vec::new();
        loop {
            match self.bump() {
                Some(b'\'') => {
                    if self.peek() == Some(b'\'') {
                        self.at += 1;
                        raw.push(b'\'');
                    } else {
                        break;
                    }
                }
                Some(c) => raw.push(c),
                None => {
                    return Err(StepError {
                        line: start,
                        message: "a string is not closed".into(),
                    })
                }
            }
            if raw.len() > 1 << 20 {
                return self.fail("a string is longer than a megabyte");
            }
        }
        Ok(decode(&String::from_utf8_lossy(&raw)))
    }

    fn value(&mut self, depth: usize) -> Result<Value, StepError> {
        self.space()?;
        self.values += 1;
        if self.values > self.limits.max_values {
            return self.fail("the file holds too many values");
        }
        if depth > self.limits.max_depth {
            return self.fail("lists are nested too deeply");
        }
        match self.peek() {
            Some(b'#') => {
                self.bump();
                Ok(Value::Ref(self.id()?))
            }
            Some(b'$') => {
                self.bump();
                Ok(Value::Unset)
            }
            Some(b'*') => {
                self.bump();
                Ok(Value::Derived)
            }
            Some(b'\'') => {
                self.bump();
                Ok(Value::Str(self.string()?))
            }
            Some(b'"') => {
                // A binary value; its content is not used.
                self.bump();
                while let Some(c) = self.bump() {
                    if c == b'"' {
                        return Ok(Value::Unset);
                    }
                }
                self.fail("a binary value is not closed")
            }
            Some(b'.') => {
                self.bump();
                let name = self.word()?;
                self.expect(b'.')?;
                Ok(Value::Enum(name))
            }
            Some(b'(') => {
                self.bump();
                Ok(Value::List(self.arguments(depth + 1)?))
            }
            Some(b'0'..=b'9' | b'+' | b'-') => self.number(),
            Some(c) if c.is_ascii_alphabetic() || c == b'!' => {
                let name = self.word()?;
                self.expect(b'(')?;
                let v = self.value(depth + 1)?;
                self.expect(b')')?;
                Ok(Value::Typed(name, Box::new(v)))
            }
            Some(c) => self.fail(format!("unexpected character '{}'", c.escape_ascii())),
            None => self.fail("the file ends inside a record"),
        }
    }

    /// The values up to the closing bracket, which is consumed.
    fn arguments(&mut self, depth: usize) -> Result<Vec<Value>, StepError> {
        let mut out = Vec::new();
        if self.eat(b')')? {
            return Ok(out);
        }
        loop {
            out.push(self.value(depth)?);
            if self.eat(b')')? {
                return Ok(out);
            }
            self.expect(b',')?;
        }
    }

    fn record(&mut self) -> Result<(String, Vec<Value>), StepError> {
        let name = self.word()?;
        self.expect(b'(')?;
        Ok((name, self.arguments(1)?))
    }
}

/// Resolves the `''`-free control directives of a string (`\X2\...\X0\`,
/// `\X\hh`, `\S\c`); unknown ones are kept as they are.
fn decode(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let hex = |from: usize, n: usize| -> Option<u32> {
        let part = chars.get(from..from + n)?;
        part.iter()
            .try_fold(0u32, |a, c| Some(a * 16 + c.to_digit(16)?))
    };
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let rest: String = chars[i..chars.len().min(i + 4)].iter().collect();
        if rest.starts_with("\\X2\\") || rest.starts_with("\\X4\\") {
            let width = if rest.starts_with("\\X2\\") { 4 } else { 8 };
            let mut j = i + 4;
            while let Some(v) = hex(j, width) {
                out.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
                j += width;
            }
            let end: String = chars[j..chars.len().min(j + 4)].iter().collect();
            i = if end == "\\X0\\" { j + 4 } else { j };
        } else if rest.starts_with("\\X\\") {
            match hex(i + 3, 2) {
                Some(v) => out.push(char::from_u32(v).unwrap_or('\u{FFFD}')),
                None => out.push_str("\\X\\"),
            }
            i += if hex(i + 3, 2).is_some() { 5 } else { 3 };
        } else if rest.starts_with("\\S\\") && i + 3 < chars.len() {
            out.push(char::from_u32(u32::from(chars[i + 3]) + 128).unwrap_or('\u{FFFD}'));
            i += 4;
        } else if rest.starts_with("\\\\") {
            out.push('\\');
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Reads a whole file. `progress` gets the fraction read and may cancel.
pub fn parse(
    bytes: &[u8],
    limits: Limits,
    progress: &dyn Fn(f32) -> bool,
) -> Result<Exchange, StepError> {
    if bytes.len() > limits.max_bytes {
        return Err(StepError {
            line: 0,
            message: format!(
                "the file is {} MB; the limit is {} MB",
                bytes.len() >> 20,
                limits.max_bytes >> 20
            ),
        });
    }
    let mut r = Reader {
        b: bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes),
        at: 0,
        line: 1,
        values: 0,
        limits,
    };
    let mut out = Exchange::default();
    if r.word().ok().as_deref() != Some("ISO-10303-21") {
        return r.fail("this is not a STEP file (it does not start with ISO-10303-21)");
    }
    r.expect(b';')?;
    loop {
        let section = r.word()?;
        match section.as_str() {
            "HEADER" => {
                r.expect(b';')?;
                loop {
                    let start = r.word()?;
                    if start == "ENDSEC" {
                        r.expect(b';')?;
                        break;
                    }
                    r.expect(b'(')?;
                    let args = r.arguments(1)?;
                    r.expect(b';')?;
                    out.header.push((start, args));
                }
            }
            "DATA" => {
                // Data section parameters of edition 3.
                if r.eat(b'(')? {
                    r.arguments(1)?;
                }
                r.expect(b';')?;
                loop {
                    if !r.eat(b'#')? {
                        let w = r.word()?;
                        if w != "ENDSEC" {
                            return r.fail(format!("expected '#' or ENDSEC, found '{w}'"));
                        }
                        r.expect(b';')?;
                        break;
                    }
                    let line = r.line;
                    let id = r.id()?;
                    r.expect(b'=')?;
                    let mut parts = Vec::new();
                    if r.eat(b'(')? {
                        while !r.eat(b')')? {
                            parts.push(r.record()?);
                        }
                        if parts.is_empty() {
                            return r.fail("an empty complex entity");
                        }
                    } else {
                        parts.push(r.record()?);
                    }
                    r.expect(b';')?;
                    if out.entities.len() >= limits.max_entities {
                        return r.fail("the file holds too many entities");
                    }
                    if out.entities.insert(id, Entity { line, parts }).is_some() {
                        return Err(StepError {
                            line,
                            message: format!("entity #{id} is defined twice"),
                        });
                    }
                    if out.entities.len() % 4096 == 0
                        && !progress(r.at as f32 / r.b.len().max(1) as f32)
                    {
                        return r.fail("cancelled");
                    }
                }
            }
            "END-ISO-10303-21" => return Ok(out),
            // Sections of edition 3 that carry no geometry.
            "ANCHOR" | "REFERENCE" | "SIGNATURE" => loop {
                match r.bump() {
                    Some(b'\'') => {
                        r.string()?;
                    }
                    Some(b'E') if r.b[r.at..].starts_with(b"NDSEC") => {
                        r.at += 5;
                        r.expect(b';')?;
                        break;
                    }
                    Some(_) => {}
                    None => return r.fail("a section is not closed"),
                }
            },
            other => return r.fail(format!("unknown section '{other}'")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(s: &str) -> Result<Exchange, StepError> {
        parse(s.as_bytes(), Limits::default(), &|_| true)
    }

    #[test]
    fn records_strings_and_complex_entities() {
        let e = read(
            "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));\nENDSEC;\nDATA;\n\
             /* a comment */ #1=CARTESIAN_POINT('it''s \\X2\\00E9\\X0\\',(1.,-2.5E1,0.));\n\
             #2=(A(1,$,*) B(.T.,#1));\n#3=C(PARAMETER_VALUE(2.));\nENDSEC;\nEND-ISO-10303-21;\n",
        )
        .unwrap();
        assert_eq!(e.schema(), "CONFIG_CONTROL_DESIGN");
        let p = &e.entities[&1];
        assert_eq!(p.line, 6);
        let a = p.part("CARTESIAN_POINT").unwrap();
        assert_eq!(a[0].text(), Some("it's é"));
        assert_eq!(a[1].list().unwrap()[1].real(), Some(-25.0));
        assert_eq!(e.entities[&2].type_name(), "A+B");
        assert_eq!(e.entities[&3].parts[0].1[0].real(), Some(2.0));
    }

    #[test]
    fn errors_name_the_line() {
        let head = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n";
        let e = read(&format!("{head}#1=A(1);\n#2=B(1,,2);\n")).unwrap_err();
        assert_eq!(e.line, 6, "{e}");
        let e = read(&format!("{head}#1=A('never closed);\n\n")).unwrap_err();
        assert_eq!(e.line, 5);
        let e = read(&format!("{head}#1=A(1);\n#1=A(2);\n")).unwrap_err();
        assert_eq!(e.line, 6);
        assert!(read("solid cube").unwrap_err().message.contains("STEP"));
        let deep = format!("{head}#1=A({}", "(".repeat(5000));
        assert!(read(&deep).unwrap_err().message.contains("deeply"));
    }
}
