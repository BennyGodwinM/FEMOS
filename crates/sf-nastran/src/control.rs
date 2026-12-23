//! Executive and case control.

use std::collections::BTreeMap;

use sf_model::{Id, OutputRequests, Subcase};

use crate::deck::{include_rest, Line};
use crate::{num, Error, Warnings};

/// Executive statements the writer adds for NASTRAN-95; not kept on read.
pub(crate) const N95_ID: &str = "ID STRESSFIELD,DECK";
pub(crate) const N95_APP: &str = "APP DISPLACEMENT";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Solution {
    Static,
    Modes,
    Buckling,
}

#[derive(Default)]
pub(crate) struct CaseEntry {
    pub subcase: Subcase,
    pub method: Option<Id>,
}

pub(crate) struct Control {
    pub solution: Solution,
    pub title: Option<String>,
    pub cases: Vec<CaseEntry>,
    pub outputs: OutputRequests,
    pub params: BTreeMap<String, String>,
    /// `EXEC:` and `CASE:` lines to write back.
    pub extra: Vec<String>,
    /// Sets named by output requests: id -> (used for nodes, used for elements).
    pub set_use: BTreeMap<Id, (bool, bool)>,
    pub sets: BTreeMap<Id, Vec<i64>>,
}

#[derive(Default, Clone)]
struct Scope {
    subtitle: Option<String>,
    label: Option<String>,
    load: Option<Id>,
    spc: Option<Id>,
    mpc: Option<Id>,
    temperature: Option<Id>,
    method: Option<Id>,
}

impl Scope {
    fn is_empty(&self) -> bool {
        self.subtitle.is_none()
            && self.label.is_none()
            && self.load.is_none()
            && self.spc.is_none()
            && self.mpc.is_none()
            && self.temperature.is_none()
    }

    fn entry(&self, id: Id, global: &Scope) -> CaseEntry {
        CaseEntry {
            subcase: Subcase {
                id,
                title: self
                    .subtitle
                    .clone()
                    .or_else(|| self.label.clone())
                    .or_else(|| global.subtitle.clone())
                    .or_else(|| global.label.clone())
                    .unwrap_or_default(),
                load_set: self.load.or(global.load),
                constraint_set: self.spc.or(global.spc),
                mpc_set: self.mpc.or(global.mpc),
                temperature_set: self.temperature.or(global.temperature),
            },
            method: self.method.or(global.method),
        }
    }
}

/// Parses `a b THRU c BY d, e` into ids, each flagged when it came from a range.
pub(crate) fn thru_list(tokens: &[&str]) -> Option<Vec<(i64, bool)>> {
    const LIMIT: i64 = 10_000_000;
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].is_empty() {
            i += 1;
            continue;
        }
        let a = num::parse_int(tokens[i])?;
        // Blank fields may sit between the parts of a range.
        let next = |from: usize| (from..tokens.len()).find(|&k| !tokens[k].is_empty());
        match next(i + 1) {
            Some(t) if tokens[t] == "THRU" => {
                let e = next(t + 1)?;
                let b = num::parse_int(tokens[e])?;
                let mut step = 1;
                let mut end = e;
                if let Some(by) = next(e + 1).filter(|&k| tokens[k] == "BY") {
                    let s = next(by + 1)?;
                    step = num::parse_int(tokens[s])?;
                    end = s;
                }
                if step <= 0 || b < a || b.checked_sub(a).is_none_or(|span| span / step >= LIMIT) {
                    return None;
                }
                out.extend((0..=(b - a) / step).map(|k| (a + k * step, true)));
                i = end + 1;
            }
            _ => {
                out.push((a, false));
                i += 1;
            }
        }
    }
    Some(out)
}

fn matches(word: &str, full: &str) -> bool {
    word == full || (word.len() >= 4 && full.starts_with(word))
}

/// Splits a case control statement into (keyword, parenthesised part, value).
fn statement(code: &str) -> (String, String, String) {
    let upper = code.trim().to_ascii_uppercase();
    let end = upper.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(upper.len());
    let word = upper[..end].to_string();
    let mut rest = code.trim()[end..].trim_start();
    let mut paren = String::new();
    if let Some(r) = rest.strip_prefix('(') {
        let close = r.find(')').unwrap_or(r.len());
        paren = r[..close].to_ascii_uppercase();
        rest = r.get(close + 1..).unwrap_or("").trim_start();
    }
    let value = rest.strip_prefix('=').unwrap_or(rest).trim().to_string();
    (word, paren, value)
}

pub(crate) fn parse(lines: &[Line], warnings: &mut Warnings) -> Result<Control, Error> {
    let mut control = Control {
        solution: Solution::Static,
        title: None,
        cases: Vec::new(),
        outputs: OutputRequests {
            displacement: false,
            constraint_forces: false,
            applied_loads: false,
            stress: false,
            strain: false,
            element_forces: false,
            strain_energy: false,
        },
        params: BTreeMap::new(),
        extra: Vec::new(),
        set_use: BTreeMap::new(),
        sets: BTreeMap::new(),
    };
    let cend = lines.iter().position(|l| l.code().trim().eq_ignore_ascii_case("CEND"));
    let is_exec = |l: &Line| {
        let code = l.code().to_ascii_uppercase();
        matches!(code.split_whitespace().next(), Some("SOL" | "ID" | "APP" | "TIME" | "DIAG" | "NASTRAN"))
    };

    let nastran95 = lines.iter().any(|l| l.code().trim().eq_ignore_ascii_case(N95_APP));
    let mut sol_seen = false;
    let mut case_lines: Vec<&Line> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let code = line.code().trim();
        if code.is_empty() || cend == Some(i) {
            continue;
        }
        let exec = match cend {
            Some(c) => i < c,
            None => is_exec(line),
        };
        if !exec {
            case_lines.push(line);
            continue;
        }
        let upper = code.to_ascii_uppercase();
        let mut words = upper.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty());
        if words.next() == Some("SOL") {
            sol_seen = true;
            control.solution = match words.next() {
                Some("101" | "1" | "SESTATIC" | "SESTATICS") => Solution::Static,
                Some("103" | "3" | "SEMODES") => Solution::Modes,
                Some("105" | "5" | "SEBUCKL") => Solution::Buckling,
                other => {
                    let other = other.unwrap_or("(none)");
                    warnings.add(format!("SOL {other} is not supported: read as a static analysis, statement kept"));
                    control.extra.push(format!("EXEC:{code}"));
                    Solution::Static
                }
            };
        } else {
            let n95_header = upper == N95_ID || upper == N95_APP;
            if nastran95 && (n95_header || upper.strip_prefix("TIME").is_some_and(|n| num::parse_int(n).is_some())) {
                continue;
            }
            warnings.add("executive control statements kept unchanged");
            control.extra.push(format!("EXEC:{code}"));
        }
    }
    if !sol_seen {
        warnings.add("no SOL statement: read as a static analysis");
    }

    let mut global = Scope::default();
    let mut subcases: Vec<(Id, Scope)> = Vec::new();
    let mut output_section = false;
    let mut i = 0;
    while i < case_lines.len() {
        let line = case_lines[i];
        i += 1;
        let (word, _, _) = statement(&line.text);
        let title_like = ["TITLE", "SUBTITLE", "LABEL"].iter().any(|f| matches(&word, f));
        // Titles may contain `$`; other statements may not.
        let mut code = if title_like { line.text.trim().to_string() } else { line.code().trim().to_string() };
        while !title_like && code.ends_with(',') && i < case_lines.len() {
            code.push_str(case_lines[i].code().trim());
            i += 1;
        }
        if include_rest(&line.text).is_some() || output_section || word == "OUTPUT" || word == "OUTPUT4" {
            output_section |= word == "OUTPUT" || word == "OUTPUT4";
            warnings.add("case control statements kept unchanged");
            control.extra.push(format!("CASE:{code}"));
            continue;
        }
        let (word, paren, value) = statement(&code);
        let value_upper = value.to_ascii_uppercase();
        let id_value = || -> Result<Id, Error> {
            value
                .parse::<Id>()
                .map_err(|_| line.error(&word, format!("expected a set id, found '{value}'")))
        };

        if matches(&word, "SUBCASE") {
            let id = id_value()?;
            subcases.push((id, Scope::default()));
            continue;
        }
        if matches(&word, "TITLE") {
            if subcases.is_empty() || control.title.is_none() {
                control.title = Some(value);
            } else {
                warnings.add("TITLE inside a subcase dropped");
            }
            continue;
        }
        let scope = match subcases.last_mut() {
            Some((_, s)) => s,
            None => &mut global,
        };
        if matches(&word, "SUBTITLE") {
            scope.subtitle = Some(value);
        } else if matches(&word, "LABEL") {
            scope.label = Some(value);
        } else if word == "LOAD" {
            scope.load = Some(id_value()?);
        } else if word == "SPC" {
            scope.spc = Some(id_value()?);
        } else if word == "MPC" {
            scope.mpc = Some(id_value()?);
        } else if matches(&word, "METHOD") && paren.is_empty() {
            scope.method = Some(id_value()?);
        } else if matches(&word, "TEMPERATURE") && !paren.starts_with("INIT") && !paren.starts_with("MAT") {
            scope.temperature = Some(id_value()?);
        } else if word == "PARAM" {
            let mut parts = value_upper.split(',').map(str::trim).filter(|p| !p.is_empty());
            if let Some(name) = parts.next() {
                control.params.insert(name.to_string(), parts.collect::<Vec<_>>().join(","));
            }
        } else if word == "SET" {
            if let Some((id, list)) = value_upper.split_once('=') {
                let tokens: Vec<&str> = list.split([',', ' ', '\t']).collect();
                if let (Ok(id), Some(ids)) = (id.trim().parse::<Id>(), thru_list(&tokens)) {
                    control.sets.insert(id, ids.into_iter().map(|(n, _)| n).collect());
                }
            }
            control.extra.push(format!("CASE:{code}"));
        } else {
            let o = &mut control.outputs;
            let (flag, nodal) = if matches(&word, "DISPLACEMENT") || word == "DISP" || matches(&word, "VECTOR") {
                (&mut o.displacement, true)
            } else if matches(&word, "SPCFORCES") {
                (&mut o.constraint_forces, true)
            } else if matches(&word, "OLOAD") {
                (&mut o.applied_loads, true)
            } else if matches(&word, "STRESS") || matches(&word, "ELSTRESS") {
                (&mut o.stress, false)
            } else if matches(&word, "STRAIN") {
                (&mut o.strain, false)
            } else if matches(&word, "FORCE") || matches(&word, "ELFORCE") {
                (&mut o.element_forces, false)
            } else if word == "ESE" {
                (&mut o.strain_energy, false)
            } else {
                warnings.add("case control statements kept unchanged");
                if !subcases.is_empty() {
                    warnings.add("a statement inside a subcase was moved above the first subcase");
                }
                let kept = format!("CASE:{code}");
                if !control.extra.contains(&kept) {
                    control.extra.push(kept);
                }
                continue;
            };
            if value_upper != "NONE" {
                *flag = true;
                if let Ok(set) = value_upper.parse::<Id>() {
                    let used = control.set_use.entry(set).or_default();
                    if nodal {
                        used.0 = true;
                    } else {
                        used.1 = true;
                    }
                    warnings.add(format!("output request limited to SET {set} is written as ALL"));
                }
            }
        }
    }

    if subcases.is_empty() {
        if !global.is_empty() {
            control.cases.push(global.entry(1, &Scope::default()));
        } else if global.method.is_some() {
            // Only METHOD: remember it without inventing a load case.
            control.cases.push(CaseEntry { subcase: Subcase::default(), method: global.method });
        }
    } else {
        control.cases = subcases.iter().map(|(id, s)| s.entry(*id, &global)).collect();
    }
    Ok(control)
}
