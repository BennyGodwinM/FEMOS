//! Executive and case control.

use std::collections::{BTreeMap, HashSet};

use sf_model::{Id, OutputRequests, Subcase};

use crate::deck::{include_rest, Line};
use crate::{num, Error, Warnings};

/// Executive statements the writer adds for NASTRAN-95; not kept on read.
pub(crate) const N95_ID: &str = "ID FEMOS,DECK";
/// Written before the product was renamed; still recognised on import.
const OLD_N95_ID: &str = "ID STRESSFIELD,DECK";
pub(crate) const N95_APP: &str = "APP DISPLACEMENT";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Solution {
    Static,
    Modes,
    Buckling,
    Frequency { direct: bool },
    Transient { direct: bool },
    Heat,
    TransientHeat,
}

impl Solution {
    pub(crate) fn dynamic_or_heat(self) -> bool {
        !matches!(
            self,
            Solution::Static | Solution::Modes | Solution::Buckling
        )
    }
}

#[derive(Default)]
pub(crate) struct CaseEntry {
    pub subcase: Subcase,
    pub method: Option<Id>,
    /// Dynamic and transient selections.
    pub dload: Option<Id>,
    pub frequency: Option<Id>,
    pub tstep: Option<Id>,
    pub sdamping: Option<Id>,
    /// Initial temperature set.
    pub initial: Option<Id>,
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
    dload: Option<Id>,
    frequency: Option<Id>,
    tstep: Option<Id>,
    sdamping: Option<Id>,
    initial: Option<Id>,
}

impl Scope {
    fn is_empty(&self) -> bool {
        self.subtitle.is_none()
            && self.label.is_none()
            && self.load.is_none()
            && self.spc.is_none()
            && self.mpc.is_none()
            && self.temperature.is_none()
            && self.dload.is_none()
            && self.frequency.is_none()
            && self.tstep.is_none()
            && self.sdamping.is_none()
            && self.initial.is_none()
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
            dload: self.dload.or(global.dload),
            frequency: self.frequency.or(global.frequency),
            tstep: self.tstep.or(global.tstep),
            sdamping: self.sdamping.or(global.sdamping),
            initial: self.initial.or(global.initial),
        }
    }
}

/// One entry of an id list: a single id, or a `THRU` range.
#[derive(Clone, Copy, Debug)]
pub(crate) struct IdRange {
    pub first: i64,
    pub last: i64,
    pub step: i64,
    /// Came from a `THRU`, so ids that do not exist may be skipped.
    pub ranged: bool,
}

impl IdRange {
    pub(crate) fn count(&self) -> usize {
        usize::try_from((self.last.saturating_sub(self.first)) / self.step)
            .map_or(usize::MAX, |n| n.saturating_add(1))
    }
}

/// Entries that may still be generated; the message once they run out.
pub(crate) struct Budget {
    limit: usize,
    left: usize,
}

impl Budget {
    pub(crate) fn new(limit: usize) -> Budget {
        Budget { limit, left: limit }
    }

    pub(crate) fn charge(&mut self, n: usize) -> Result<(), String> {
        match self.left.checked_sub(n) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => {
                self.left = 0;
                Err(format!(
                    "the deck generates more than {} entries (ReadOptions::max_generated)",
                    self.limit
                ))
            }
        }
    }
}

/// Parses `a b THRU c BY d, e`.
pub(crate) fn id_ranges(tokens: &[&str]) -> Option<Vec<IdRange>> {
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
                if step <= 0 || b < a || b.checked_sub(a).is_none() {
                    return None;
                }
                out.push(IdRange {
                    first: a,
                    last: b,
                    step,
                    ranged: true,
                });
                i = end + 1;
            }
            _ => {
                out.push(IdRange {
                    first: a,
                    last: a,
                    step: 1,
                    ranged: false,
                });
                i += 1;
            }
        }
    }
    Some(out)
}

/// Every id of a list, each flagged when it came from a range. Ranged ids are
/// charged to `budget`.
pub(crate) fn expand(ranges: &[IdRange], budget: &mut Budget) -> Result<Vec<(i64, bool)>, String> {
    let mut out = Vec::new();
    for r in ranges {
        if r.ranged {
            budget.charge(r.count())?;
        }
        out.extend((0..r.count() as i64).map(|k| (r.first + k * r.step, r.ranged)));
    }
    Ok(out)
}

fn matches(word: &str, full: &str) -> bool {
    word == full || (word.len() >= 4 && full.starts_with(word))
}

/// Splits a case control statement into (keyword, parenthesised part, value).
fn statement(code: &str) -> (String, String, String) {
    let upper = code.trim().to_ascii_uppercase();
    let end = upper
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(upper.len());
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

pub(crate) fn parse(
    lines: &[Line],
    warnings: &mut Warnings,
    budget: &mut Budget,
) -> Result<Control, Error> {
    let mut seen: HashSet<String> = HashSet::new();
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
            grid_point_forces: false,
        },
        params: BTreeMap::new(),
        extra: Vec::new(),
        set_use: BTreeMap::new(),
        sets: BTreeMap::new(),
    };
    let cend = lines
        .iter()
        .position(|l| l.code().trim().eq_ignore_ascii_case("CEND"));
    let is_exec = |l: &Line| {
        let code = l.code().to_ascii_uppercase();
        matches!(
            code.split_whitespace().next(),
            Some("SOL" | "ID" | "APP" | "TIME" | "DIAG" | "NASTRAN")
        )
    };

    let nastran95 = lines
        .iter()
        .any(|l| l.code().trim().eq_ignore_ascii_case(N95_APP));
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
        let mut words = upper
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|w| !w.is_empty());
        if words.next() == Some("SOL") {
            sol_seen = true;
            control.solution = match words.next() {
                Some("101" | "1" | "SESTATIC" | "SESTATICS") => Solution::Static,
                Some("103" | "3" | "SEMODES") => Solution::Modes,
                Some("105" | "5" | "SEBUCKL") => Solution::Buckling,
                Some("108" | "8" | "SEDFREQ") => Solution::Frequency { direct: true },
                Some("109" | "9" | "SEDTRAN") => Solution::Transient { direct: true },
                Some("111" | "11" | "SEMFREQ") => Solution::Frequency { direct: false },
                Some("112" | "12" | "SEMTRAN") => Solution::Transient { direct: false },
                Some("153") => Solution::Heat,
                Some("159") => Solution::TransientHeat,
                other => {
                    let other = other.unwrap_or("(none)");
                    warnings.add(format!(
                        "SOL {other} is not supported: read as a static analysis, statement kept"
                    ));
                    control.extra.push(format!("EXEC:{code}"));
                    Solution::Static
                }
            };
        } else {
            let n95_header = upper == N95_ID || upper == OLD_N95_ID || upper == N95_APP;
            if nastran95
                && (n95_header
                    || upper
                        .strip_prefix("TIME")
                        .is_some_and(|n| num::parse_int(n).is_some()))
            {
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
        let (word, _, _) = statement(line.text);
        let title_like = ["TITLE", "SUBTITLE", "LABEL"]
            .iter()
            .any(|f| matches(&word, f));
        // Titles may contain `$`; other statements may not.
        let mut code = if title_like {
            line.text.trim().to_string()
        } else {
            line.code().trim().to_string()
        };
        while !title_like && code.ends_with(',') && i < case_lines.len() {
            code.push_str(case_lines[i].code().trim());
            i += 1;
        }
        if include_rest(line.text).is_some()
            || output_section
            || word == "OUTPUT"
            || word == "OUTPUT4"
        {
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
        } else if control.solution.dynamic_or_heat() && matches(&word, "DLOAD") {
            scope.dload = Some(id_value()?);
        } else if control.solution.dynamic_or_heat() && matches(&word, "FREQUENCY") {
            scope.frequency = Some(id_value()?);
        } else if control.solution.dynamic_or_heat() && word == "TSTEP" {
            scope.tstep = Some(id_value()?);
        } else if control.solution.dynamic_or_heat() && matches(&word, "SDAMPING") {
            scope.sdamping = Some(id_value()?);
        } else if control.solution == Solution::TransientHeat
            && (word == "IC" || (matches(&word, "TEMPERATURE") && paren.starts_with("INIT")))
        {
            scope.initial = Some(id_value()?);
        } else if matches(&word, "TEMPERATURE")
            && !paren.starts_with("INIT")
            && !paren.starts_with("MAT")
        {
            scope.temperature = Some(id_value()?);
        } else if word == "PARAM" {
            let mut parts = value_upper
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty());
            if let Some(name) = parts.next() {
                control
                    .params
                    .insert(name.to_string(), parts.collect::<Vec<_>>().join(","));
            }
        } else if word == "SET" {
            if let Some((id, list)) = value_upper.split_once('=') {
                let tokens: Vec<&str> = list.split([',', ' ', '\t']).collect();
                if let (Ok(id), Some(ranges)) = (id.trim().parse::<Id>(), id_ranges(&tokens)) {
                    let ids = expand(&ranges, budget).map_err(|e| line.error(&word, e))?;
                    control
                        .sets
                        .insert(id, ids.into_iter().map(|(n, _)| n).collect());
                }
            }
            control.extra.push(format!("CASE:{code}"));
        } else {
            let o = &mut control.outputs;
            let (flag, nodal) =
                if matches(&word, "DISPLACEMENT") || word == "DISP" || matches(&word, "VECTOR") {
                    (&mut o.displacement, true)
                } else if matches(&word, "SPCFORCES") {
                    (&mut o.constraint_forces, true)
                } else if matches(&word, "OLOAD") {
                    (&mut o.applied_loads, true)
                } else if matches(&word, "GPFORCE") {
                    (&mut o.grid_point_forces, true)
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
                        warnings
                            .add("a statement inside a subcase was moved above the first subcase");
                    }
                    let kept = format!("CASE:{code}");
                    if seen.insert(kept.clone()) {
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
                    warnings.add(format!(
                        "output request limited to SET {set} is written as ALL"
                    ));
                }
            }
        }
    }

    if subcases.is_empty() {
        if !global.is_empty() {
            control.cases.push(global.entry(1, &Scope::default()));
        } else if global.method.is_some() {
            // Only METHOD: remember it without inventing a load case.
            control.cases.push(CaseEntry {
                method: global.method,
                ..CaseEntry::default()
            });
        }
    } else {
        control.cases = subcases
            .iter()
            .map(|(id, s)| s.entry(*id, &global))
            .collect();
    }
    Ok(control)
}
