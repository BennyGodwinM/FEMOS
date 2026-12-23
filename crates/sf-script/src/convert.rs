//! Between script values and plain JSON data, and data written back as script.

use rhai::{Dynamic, Map};
use serde_json::{Number, Value};

const DEEPEST: usize = 64;

/// Fields holding a degree-of-freedom set: shown to scripts as digits ("123456").
const DOF_KEYS: [&str; 6] = [
    "permanent_spc",
    "pins_a",
    "pins_b",
    "dependent_dofs",
    "ref_dofs",
    "dofs",
];

pub fn to_json(d: &Dynamic) -> Result<Value, String> {
    json_at(d, 0)
}

fn json_at(d: &Dynamic, depth: usize) -> Result<Value, String> {
    if depth > DEEPEST {
        return Err("the value is nested too deeply".into());
    }
    if d.is_unit() {
        return Ok(Value::Null);
    }
    if let Ok(b) = d.as_bool() {
        return Ok(Value::Bool(b));
    }
    if let Ok(i) = d.as_int() {
        return Ok(Value::Number(i.into()));
    }
    if let Ok(f) = d.as_float() {
        return Number::from_f64(f)
            .map(Value::Number)
            .ok_or_else(|| format!("{f} is not a finite number"));
    }
    if let Ok(c) = d.as_char() {
        return Ok(Value::String(c.to_string()));
    }
    if d.is_string() {
        return Ok(Value::String(
            d.clone().into_string().map_err(str::to_string)?,
        ));
    }
    if let Some(a) = d.read_lock::<rhai::Array>() {
        return a
            .iter()
            .map(|x| json_at(x, depth + 1))
            .collect::<Result<_, _>>()
            .map(Value::Array);
    }
    if let Some(m) = d.read_lock::<Map>() {
        return m
            .iter()
            .map(|(k, v)| json_at(v, depth + 1).map(|v| (k.to_string(), v)))
            .collect::<Result<serde_json::Map<_, _>, _>>()
            .map(Value::Object);
    }
    Err(format!(
        "a value of type {} cannot be stored",
        d.type_name()
    ))
}

pub fn to_dynamic(v: &Value) -> Dynamic {
    match v {
        Value::Null => Dynamic::UNIT,
        Value::Bool(b) => Dynamic::from(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Dynamic::from(i),
            None => Dynamic::from(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Dynamic::from(s.clone()),
        Value::Array(a) => Dynamic::from_array(a.iter().map(to_dynamic).collect()),
        Value::Object(o) => Dynamic::from_map(
            o.iter()
                .map(|(k, v)| (k.as_str().into(), to_dynamic(v)))
                .collect(),
        ),
    }
}

/// Degree-of-freedom bit sets as digit strings.
pub fn readable(v: &mut Value) {
    walk(v, &|x| {
        if let Some(bits) = x.as_u64() {
            *x = Value::String(
                (1..=6u64)
                    .filter(|d| bits & (1 << (d - 1)) != 0)
                    .map(|d| d.to_string())
                    .collect(),
            );
        }
    });
}

/// The reverse of [`readable`]. Anything but digits 1 to 6 is an error.
pub fn stored(v: &mut Value) -> Result<(), String> {
    let bad = std::cell::RefCell::new(None);
    walk(v, &|x| {
        if let Some(s) = x.as_str() {
            match sf_model::Dofs::from_digits(s) {
                Some(d) => *x = Value::Number(d.0.into()),
                None => {
                    *bad.borrow_mut() = Some(format!(
                        "'{s}' is not a set of degrees of freedom (digits 1 to 6)"
                    ))
                }
            }
        }
    });
    bad.into_inner().map_or(Ok(()), Err)
}

fn walk(v: &mut Value, change: &dyn Fn(&mut Value)) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| walk(x, change)),
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                if DOF_KEYS.contains(&k.as_str()) && (x.is_number() || x.is_string()) {
                    change(x);
                } else {
                    walk(x, change);
                }
            }
        }
        _ => {}
    }
}

/// Words the script language keeps for itself; as map keys they are quoted.
const RESERVED: [&str; 53] = [
    "true",
    "false",
    "let",
    "const",
    "if",
    "else",
    "while",
    "loop",
    "for",
    "in",
    "do",
    "until",
    "break",
    "continue",
    "return",
    "throw",
    "try",
    "catch",
    "fn",
    "private",
    "import",
    "export",
    "as",
    "global",
    "this",
    "type",
    "var",
    "static",
    "new",
    "use",
    "with",
    "module",
    "default",
    "null",
    "nil",
    "void",
    "switch",
    "case",
    "spawn",
    "is",
    "yield",
    "goto",
    "exit",
    "match",
    "public",
    "protected",
    "package",
    "super",
    "thread",
    "sync",
    "async",
    "await",
    "shared",
];

fn key(k: &str) -> String {
    let plain = k.starts_with(|c: char| c.is_ascii_alphabetic())
        && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if plain && !RESERVED.contains(&k) {
        k.to_string()
    } else {
        quote(k)
    }
}

/// A string as a script literal.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A float that reads back bit for bit and stays a float.
pub fn float(f: f64) -> String {
    let s = format!("{f:?}");
    match s.find(['e', 'E']) {
        Some(i) if !s[..i].contains('.') => format!("{}.0{}", &s[..i], &s[i..]),
        _ => s,
    }
}

/// `v` written as a script expression.
pub fn literal(v: &Value) -> String {
    match v {
        Value::Null => "()".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => float(f),
            _ => n.to_string(),
        },
        Value::String(s) => quote(s),
        Value::Array(a) => format!("[{}]", a.iter().map(literal).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => {
            // `id` first: it is what a reader looks for.
            let mut entries: Vec<(&String, &Value)> = o.iter().collect();
            entries.sort_by_key(|(k, _)| (k.as_str() != "id", k.as_str() != "title"));
            format!(
                "#{{{}}}",
                entries
                    .iter()
                    .map(|(k, v)| format!("{}: {}", key(k), literal(v)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }
}
