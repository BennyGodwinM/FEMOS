//! The strength report: one self-contained HTML page and a CSV summary.

use super::{fields, format_number, CheckDef, CheckResult, CheckType, FieldKind, Step, Value};
use sf_model::{Model, Provenance, Results};
use std::fmt::Write as _;

/// One check as it goes into the report; `result` is `Err` when it did not run.
pub struct Entry<'a> {
    pub def: &'a CheckDef,
    pub result: Result<&'a CheckResult, &'a str>,
}

const LAMINATES: &str = include_str!("../../../docs/theory/laminates.md");
const METALLIC: &str = include_str!("../../../docs/theory/metallic.md");
const JOINTS: &str = include_str!("../../../docs/theory/joints.md");
const PANELS: &str = include_str!("../../../docs/theory/panels.md");

/// The sections of the theory notes that apply to a type of check.
fn theory(kind: CheckType) -> Vec<(&'static str, &'static str, &'static str)> {
    match kind {
        CheckType::Laminate => vec![
            ("docs/theory/laminates.md", LAMINATES, "## 5."),
            ("docs/theory/laminates.md", LAMINATES, "## 6."),
        ],
        CheckType::Isotropic => vec![("docs/theory/metallic.md", METALLIC, "## 2.")],
        CheckType::Buckling => vec![
            ("docs/theory/metallic.md", METALLIC, "## 5."),
            ("docs/theory/panels.md", PANELS, "## 1."),
        ],
        CheckType::Fastener => vec![
            ("docs/theory/joints.md", JOINTS, "## 2."),
            ("docs/theory/joints.md", JOINTS, "## 4."),
        ],
    }
}

/// From the heading that starts with `heading` to the next of the same level.
fn section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let start = text.find(&format!("\n{heading}"))? + 1;
    let rest = &text[start..];
    let end = rest.find("\n## ").unwrap_or(rest.len());
    Some(rest[..end].trim_end())
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn margin_text(m: f64) -> String {
    if m == f64::INFINITY {
        "no load".into()
    } else {
        format!("{m:+.3}")
    }
}

const STYLE: &str = "body{font:13px/1.4 'Segoe UI',Arial,sans-serif;color:#1d1d1d;background:#fff;max-width:980px;margin:24px auto;padding:0 16px}\
h1{font-size:20px;border-bottom:2px solid #2b5797}h2{font-size:16px;margin-top:28px;background:#dce6f4;padding:4px 8px}h3{font-size:13px;margin:14px 0 4px}\
table{border-collapse:collapse;margin:4px 0;width:100%}td,th{border:1px solid #c4c4c4;padding:2px 6px;text-align:left;vertical-align:top;overflow-wrap:anywhere}\
th{background:#f0f0f0}td.n{font-variant-numeric:tabular-nums}tr.sub th{background:#f7f7f7}.fail{color:#b00020;font-weight:600}\
.warn{border-left:4px solid #c77c00;background:#fff6e5;padding:4px 10px;margin:4px 0}pre{white-space:pre-wrap;background:#f7f7f7;border:1px solid #ddd;padding:8px;font-size:12px}";

fn steps(out: &mut String, steps: &[Step]) {
    out.push_str("<table>");
    for s in steps {
        let label = escape(&s.label);
        let _ = match &s.value {
            Value::Heading => write!(out, "<tr class=\"sub\"><th colspan=\"2\">{label}</th></tr>"),
            Value::Num(v) => write!(
                out,
                "<tr><td>{label}</td><td class=\"n\">{}</td></tr>",
                format_number(*v)
            ),
            Value::Text(t) => write!(
                out,
                "<tr><td>{label}</td><td class=\"n\">{}</td></tr>",
                escape(t)
            ),
        };
    }
    out.push_str("</table>");
}

/// How the output sets the checks used were computed, each way once.
fn computed_by(o: &mut String, results: &Results, entries: &[Entry]) {
    let used = entries
        .iter()
        .filter_map(|e| e.result.ok())
        .flat_map(|r| r.sets.iter().map(|(n, _)| *n));
    let mut seen: Vec<(&Provenance, Vec<u32>)> = Vec::new();
    let mut unknown = Vec::new();
    for n in used.collect::<std::collections::BTreeSet<u32>>() {
        let set = (n as usize)
            .checked_sub(1)
            .and_then(|i| results.sets.get(i));
        match set.and_then(|s| s.provenance.as_ref()) {
            Some(p) => match seen.iter_mut().find(|(have, _)| *have == p) {
                Some((_, sets)) => sets.push(n),
                None => seen.push((p, vec![n])),
            },
            None => unknown.push(n),
        }
    }
    if seen.is_empty() && unknown.is_empty() {
        return;
    }
    let list = |sets: &[u32]| {
        let text: Vec<String> = sets.iter().map(u32::to_string).collect();
        text.join(", ")
    };
    o.push_str("<h2>Results used</h2><table>");
    for (p, sets) in seen {
        let _ = write!(
            o,
            "<tr><th colspan=\"2\">Output set(s) {}</th></tr>",
            list(&sets)
        );
        for (label, value) in p.rows() {
            let _ = write!(
                o,
                "<tr><td>{}</td><td>{}</td></tr>",
                escape(label),
                escape(&value)
            );
        }
    }
    if !unknown.is_empty() {
        let _ = write!(
            o,
            "<tr><td>Output set(s) {}</td><td>No record of the run (imported or derived results)</td></tr>",
            list(&unknown)
        );
    }
    o.push_str("</table>");
}

/// The HTML report. `title` is the model's, `source` its file; `results` are
/// those the checks ran on.
pub fn html(
    title: &str,
    source: &str,
    model: &Model,
    results: &Results,
    entries: &[Entry],
) -> String {
    let mut o = String::new();
    let _ = write!(
        o,
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Strength report - {t}</title><style>{STYLE}</style></head><body>\
<h1>Strength report: {t}</h1><p>Made by Stressfield {ver}. Model file: {src}. Units are those of the model; nothing is converted.</p>",
        t = escape(title),
        ver = env!("CARGO_PKG_VERSION"),
        src = escape(source),
    );
    computed_by(&mut o, results, entries);
    o.push_str("<h2>Summary</h2><table><tr><th>Check</th><th>Type</th><th>Critical entity</th><th>Minimum margin</th><th>Governing mode</th><th>Output set</th><th>Not checked</th></tr>");
    for e in entries {
        let _ = write!(
            o,
            "<tr><td>{}. {}</td><td>{}</td>",
            e.def.id,
            escape(&e.def.name),
            e.def.kind().label()
        );
        match e.result {
            Ok(r) => match r.critical() {
                Some(c) => {
                    let class = if c.eval.margin < 0.0 {
                        " class=\"n fail\""
                    } else {
                        " class=\"n\""
                    };
                    let _ = write!(
                        o,
                        "<td>{} {}</td><td{class}>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                        r.entity_word(),
                        c.id,
                        margin_text(c.eval.margin),
                        escape(c.eval.mode),
                        c.set,
                        r.skipped_count
                    );
                }
                None => o.push_str("<td colspan=\"5\">no result</td></tr>"),
            },
            Err(why) => {
                let _ = write!(
                    o,
                    "<td colspan=\"5\" class=\"fail\">Not run: {}</td></tr>",
                    escape(why)
                );
            }
        }
    }
    o.push_str("</table>");

    for e in entries {
        let _ = write!(o, "<h2>Check {}: {}</h2>", e.def.id, escape(&e.def.name));
        if let Ok(r) = e.result {
            if !r.warnings.is_empty() {
                o.push_str("<h3>Warnings</h3>");
                for w in &r.warnings {
                    let _ = write!(o, "<div class=\"warn\">{}</div>", escape(w));
                }
            }
        }
        let _ = write!(
            o,
            "<h3>Definition</h3><table><tr><td>Type</td><td>{}</td></tr><tr><td>Selection</td><td>{}</td></tr>",
            e.def.kind().label(),
            escape(&e.def.selection.describe(model))
        );
        if let Ok(r) = e.result {
            let sets: Vec<String> = r.sets.iter().map(|(n, t)| format!("{n} {t}")).collect();
            let _ = write!(
                o,
                "<tr><td>Output sets (minimum margin over them)</td><td>{}</td></tr>",
                escape(&sets.join("; "))
            );
        }
        o.push_str(
            "</table><h3>Inputs</h3><table><tr><th>Input</th><th>Value</th><th>Source</th></tr>",
        );
        for f in fields(e.def, model) {
            let typed = e.def.text(&f);
            let (value, from) = match (typed.is_empty(), &f.from_model) {
                (false, _) if e.def.values.contains_key(&f.key) => (typed, "entered"),
                (false, _) if f.kind != FieldKind::Number => (typed, "default"),
                (false, _) => (typed, "method default"),
                (true, Some(m)) => (m.clone(), "model"),
                (true, None) => ("not given".into(), ""),
            };
            let _ = write!(
                o,
                "<tr><td>{}</td><td class=\"n\">{}</td><td>{from}</td></tr>",
                escape(&f.label),
                escape(&value)
            );
        }
        o.push_str("</table>");
        match e.result {
            Ok(r) => {
                if let Some(c) = r.critical() {
                    let _ = write!(
                        o,
                        "<h3>Working for the critical entity: {} {} (margin {})</h3>",
                        r.entity_word().to_lowercase(),
                        c.id,
                        margin_text(c.eval.margin)
                    );
                    steps(&mut o, &r.trail.0);
                }
                if r.skipped_count > 0 {
                    let _ = write!(o, "<h3>Not checked ({})</h3><table>", r.skipped_count);
                    for (id, why) in r.skipped.iter().take(50) {
                        let _ = write!(
                            o,
                            "<tr><td>{} {id}</td><td>{}</td></tr>",
                            r.entity_word(),
                            escape(why)
                        );
                    }
                    o.push_str("</table>");
                }
            }
            Err(why) => {
                let _ = write!(o, "<p class=\"fail\">Not run: {}</p>", escape(why));
            }
        }
        o.push_str("<h3>Method and source</h3>");
        for (file, text, heading) in theory(e.def.kind()) {
            if let Some(s) = section(text, heading) {
                let _ = write!(o, "<p>From {file}:</p><pre>{}</pre>", escape(s));
            }
        }
    }
    o.push_str("</body></html>\n");
    o
}

/// A CSV cell. Text that a spreadsheet would run as a formula is prefixed.
fn cell(s: &str) -> String {
    let guarded = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    format!("\"{}\"", guarded.replace('"', "\"\""))
}

pub fn csv(entries: &[Entry]) -> String {
    let mut o = String::from("check,name,type,entity,id,minimum margin,strength ratio,failure index,ply,mode,output set,not checked,status\r\n");
    for e in entries {
        let _ = write!(
            o,
            "{},{},{},",
            e.def.id,
            cell(&e.def.name),
            cell(e.def.kind().label())
        );
        match e.result {
            Ok(r) => {
                if let Some(c) = r.critical() {
                    let _ = write!(
                        o,
                        "{},{},{},{},{},{},{},{},{},ok\r\n",
                        r.entity_word(),
                        c.id,
                        c.eval.margin,
                        c.eval.ratio,
                        c.eval.index,
                        c.eval.ply,
                        cell(c.eval.mode),
                        c.set,
                        r.skipped_count
                    );
                } else {
                    o.push_str(",,,,,,,,,no result\r\n");
                }
            }
            Err(why) => {
                let _ = write!(o, ",,,,,,,,,{}\r\n", cell(why));
            }
        }
    }
    o
}
