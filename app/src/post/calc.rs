//! Model > Output > Vector / Set / Calculate: new output vectors from
//! expressions, envelopes and linear combinations of output sets, and renaming,
//! copying and deleting sets and vectors. The arithmetic knows no units.

use sf_model::{Id, Location, OutputVector, Quantity, ResultKind, ResultSet, Results};
use std::collections::BTreeSet;

/// Title of the sets this module makes.
pub const DERIVED_SUBCASE: Id = 0;

// ------------------------------------------------------------- expressions

#[derive(Clone, PartialEq, Debug)]
enum Node {
    Number(f64),
    /// Output set number (1 based) if written, and the vector name.
    Vector(Option<usize>, String),
    Negate(Box<Node>),
    Binary(char, Box<Node>, Box<Node>),
    Call(Function, Vec<Node>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Function {
    Abs,
    Sqrt,
    Min,
    Max,
}

/// A parsed expression, such as `sqrt([T1]^2 + [2:T2]^2)`.
#[derive(Clone, PartialEq, Debug)]
pub struct Expression(Node);

struct Parser<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

/// Deeper nesting than this is refused, so that no text can exhaust the stack.
const DEEPEST: usize = 100;

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn skip(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip();
        let found = self.rest().starts_with(c);
        if found {
            self.at += c.len_utf8();
        }
        found
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        let column = self.text[..self.at].chars().count() + 1;
        Err(format!("{what} at character {column}"))
    }

    fn deeper(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return self.fail("The expression is nested too deeply");
        }
        Ok(())
    }

    fn sum(&mut self) -> Result<Node, String> {
        self.deeper()?;
        let mut left = self.product()?;
        loop {
            let op = if self.eat('+') {
                '+'
            } else if self.eat('-') {
                '-'
            } else {
                break;
            };
            self.deeper()?;
            left = Node::Binary(op, Box::new(left), Box::new(self.product()?));
        }
        self.depth -= 1;
        Ok(left)
    }

    fn product(&mut self) -> Result<Node, String> {
        let mut left = self.signed()?;
        loop {
            let op = if self.eat('*') {
                '*'
            } else if self.eat('/') {
                '/'
            } else {
                break;
            };
            self.deeper()?;
            left = Node::Binary(op, Box::new(left), Box::new(self.signed()?));
        }
        Ok(left)
    }

    /// `-2^2` is -4, as written mathematics has it.
    fn signed(&mut self) -> Result<Node, String> {
        self.deeper()?;
        let node = if self.eat('-') {
            Node::Negate(Box::new(self.signed()?))
        } else if self.eat('+') {
            self.signed()?
        } else {
            let base = self.atom()?;
            if self.eat('^') {
                Node::Binary('^', Box::new(base), Box::new(self.signed()?))
            } else {
                base
            }
        };
        self.depth -= 1;
        Ok(node)
    }

    fn atom(&mut self) -> Result<Node, String> {
        if self.eat('(') {
            let inner = self.sum()?;
            if !self.eat(')') {
                return self.fail("A closing bracket is missing");
            }
            return Ok(inner);
        }
        if self.eat('[') {
            let Some(end) = self.rest().find(']') else {
                return self.fail("A closing ] is missing");
            };
            let inside = self.rest()[..end].trim().to_string();
            self.at += end + 1;
            let (set, name) = match inside.split_once(':') {
                Some((n, name)) => match n.trim().parse::<usize>() {
                    Ok(n) if n >= 1 => (Some(n), name.trim().to_string()),
                    _ => return self.fail("The set number before ':' must be 1 or more"),
                },
                None => (None, inside),
            };
            if name.is_empty() {
                return self.fail("A vector name is missing");
            }
            return Ok(Node::Vector(set, name));
        }
        self.skip();
        let rest = self.rest();
        if rest.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            let bytes = rest.as_bytes();
            let mut end = 0;
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
                end += 1;
            }
            if end < bytes.len() && (bytes[end] == b'e' || bytes[end] == b'E') {
                let mut after = end + 1;
                if after < bytes.len() && (bytes[after] == b'+' || bytes[after] == b'-') {
                    after += 1;
                }
                if after < bytes.len() && bytes[after].is_ascii_digit() {
                    end = after;
                    while end < bytes.len() && bytes[end].is_ascii_digit() {
                        end += 1;
                    }
                }
            }
            let Ok(v) = rest[..end].parse::<f64>() else {
                return self.fail("That is not a number");
            };
            self.at += end;
            return Ok(Node::Number(v));
        }
        let word: String = rest.chars().take_while(char::is_ascii_alphabetic).collect();
        let function = match word.to_ascii_lowercase().as_str() {
            "abs" => Function::Abs,
            "sqrt" => Function::Sqrt,
            "min" => Function::Min,
            "max" => Function::Max,
            "" => return self.fail("A number, a [vector] or a function is expected"),
            _ => {
                return self.fail(&format!(
                    "'{word}' is not known (use abs, sqrt, min, max and [vector names])"
                ))
            }
        };
        self.at += word.len();
        if !self.eat('(') {
            return self.fail("'(' is expected after the function name");
        }
        let mut args = vec![self.sum()?];
        while self.eat(',') {
            args.push(self.sum()?);
        }
        if !self.eat(')') {
            return self.fail("A closing bracket is missing");
        }
        let wanted = match function {
            Function::Abs | Function::Sqrt => args.len() == 1,
            Function::Min | Function::Max => args.len() >= 2,
        };
        if !wanted {
            return self.fail("Wrong number of values for that function");
        }
        Ok(Node::Call(function, args))
    }
}

impl Expression {
    pub fn parse(text: &str) -> Result<Expression, String> {
        let mut p = Parser {
            text,
            at: 0,
            depth: 0,
        };
        let node = p.sum()?;
        p.skip();
        if !p.rest().is_empty() {
            return p.fail("Unexpected text");
        }
        Ok(Expression(node))
    }

    /// Every `(set, vector)` written.
    fn references(&self) -> Vec<(Option<usize>, String)> {
        fn walk(n: &Node, out: &mut BTreeSet<(Option<usize>, String)>) {
            match n {
                Node::Number(_) => {}
                Node::Vector(s, name) => {
                    out.insert((*s, name.clone()));
                }
                Node::Negate(a) => walk(a, out),
                Node::Binary(_, a, b) => {
                    walk(a, out);
                    walk(b, out);
                }
                Node::Call(_, args) => args.iter().for_each(|a| walk(a, out)),
            }
        }
        let mut out = BTreeSet::new();
        walk(&self.0, &mut out);
        out.into_iter().collect()
    }
}

fn value(n: &Node, look: &impl Fn(Option<usize>, &str) -> f64) -> f64 {
    match n {
        Node::Number(v) => *v,
        Node::Vector(s, name) => look(*s, name),
        Node::Negate(a) => -value(a, look),
        Node::Binary(op, a, b) => {
            let (a, b) = (value(a, look), value(b, look));
            match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => a / b,
                _ => a.powf(b),
            }
        }
        Node::Call(f, args) => {
            let mut values = args.iter().map(|a| value(a, look));
            let first = values.next().unwrap_or(f64::NAN);
            match f {
                Function::Abs => first.abs(),
                Function::Sqrt => first.sqrt(),
                // A value that is not a number must not be passed over.
                Function::Min => values.fold(first, |m, v| if v < m || v.is_nan() { v } else { m }),
                Function::Max => values.fold(first, |m, v| if v > m || v.is_nan() { v } else { m }),
            }
        }
    }
}

fn set_at(results: &Results, number: usize) -> Result<&ResultSet, String> {
    number
        .checked_sub(1)
        .and_then(|i| results.sets.get(i))
        .ok_or_else(|| format!("There is no output set {number}"))
}

fn vector_in<'a>(results: &'a Results, set: usize, name: &str) -> Result<&'a OutputVector, String> {
    set_at(results, set)?
        .vector(name)
        .ok_or_else(|| format!("Output set {set} has no vector '{name}'"))
}

/// Ids present in every vector, in order. O(total length * log).
fn common(vectors: &[&OutputVector]) -> Result<(Location, Vec<Id>), String> {
    let Some((first, rest)) = vectors.split_first() else {
        return Err("Name at least one vector".into());
    };
    if rest.iter().any(|v| v.location != first.location) {
        return Err("Nodal and elemental vectors cannot be mixed".into());
    }
    let ids: Vec<Id> = first
        .ids
        .iter()
        .copied()
        .filter(|i| rest.iter().all(|v| v.ids.binary_search(i).is_ok()))
        .collect();
    if ids.is_empty() {
        return Err("The vectors have no node or element in common".into());
    }
    Ok((first.location, ids))
}

/// Evaluates the expression for output set `set` (1 based; references without
/// a set number mean this one) into a vector called `name`.
pub fn evaluate(
    results: &Results,
    set: usize,
    name: &str,
    expression: &Expression,
) -> Result<OutputVector, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the new vector a name".into());
    }
    let references = expression.references();
    let mut vectors = Vec::new();
    for (s, n) in &references {
        vectors.push(vector_in(results, s.unwrap_or(set), n)?);
    }
    let (location, ids) = common(&vectors)?;
    let mut values = Vec::with_capacity(ids.len());
    for &id in &ids {
        let v = value(&expression.0, &|s, n| {
            references
                .iter()
                .position(|r| r.0 == s && r.1 == n)
                .and_then(|i| vectors[i].get(id))
                .unwrap_or(f64::NAN)
        });
        if !v.is_finite() {
            let what = match location {
                Location::Node => "node",
                Location::Element => "element",
            };
            return Err(format!(
                "The result at {what} {id} is not a finite number (division by zero or the root of a negative value?)"
            ));
        }
        values.push(v);
    }
    let quantity = match vectors.first() {
        Some(v) if vectors.iter().all(|x| x.quantity == v.quantity) => v.quantity,
        _ => Quantity::Other,
    };
    Ok(OutputVector {
        name: name.to_string(),
        quantity,
        location,
        ids,
        values,
    })
}

/// Adds the vector to the set, replacing one of the same name.
fn put(set: &mut ResultSet, vector: OutputVector) {
    match set.vectors.iter_mut().find(|v| v.name == vector.name) {
        Some(v) => *v = vector,
        None => set.vectors.push(vector),
    }
}

/// Calculates in each of the chosen sets. All or nothing.
pub fn calculate(
    results: &mut Results,
    sets: &[usize],
    name: &str,
    expression: &str,
) -> Result<usize, String> {
    if sets.is_empty() {
        return Err("Choose at least one output set".into());
    }
    let e = Expression::parse(expression)?;
    let made = sets
        .iter()
        .map(|&s| evaluate(results, s, name, &e).map(|v| (s, v)))
        .collect::<Result<Vec<_>, _>>()?;
    for (s, v) in made {
        if let Some(set) = results.sets.get_mut(s - 1) {
            put(set, v);
        }
    }
    Ok(sets.len())
}

// ------------------------------------------------- envelopes and combinations

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Envelope {
    #[default]
    Max,
    Min,
    /// The value of largest magnitude, keeping its sign.
    AbsMax,
}

impl Envelope {
    pub const ALL: [Envelope; 3] = [Envelope::Max, Envelope::Min, Envelope::AbsMax];

    pub fn label(self) -> &'static str {
        match self {
            Envelope::Max => "Maximum",
            Envelope::Min => "Minimum",
            Envelope::AbsMax => "Absolute maximum",
        }
    }

    fn beats(self, new: f64, old: f64) -> bool {
        match self {
            Envelope::Max => new > old,
            Envelope::Min => new < old,
            Envelope::AbsMax => new.abs() > old.abs(),
        }
    }
}

fn derived(title: String, vectors: Vec<OutputVector>) -> ResultSet {
    ResultSet {
        title,
        subcase: DERIVED_SUBCASE,
        kind: ResultKind::Static,
        vectors,
        provenance: None,
        grid_forces: Vec::new(),
    }
}

/// Names of the vectors every chosen set has.
fn shared_names(results: &Results, sets: &[usize]) -> Result<Vec<String>, String> {
    let Some((&first, rest)) = sets.split_first() else {
        return Err("Choose at least one output set".into());
    };
    let mut names: Vec<String> = set_at(results, first)?
        .vectors
        .iter()
        .map(|v| v.name.clone())
        .collect();
    for &s in rest {
        let set = set_at(results, s)?;
        names.retain(|n| set.vector(n).is_some());
    }
    Ok(names)
}

/// A new output set holding, for each chosen vector (all shared ones when
/// `vectors` is empty), its envelope over `sets` and a second vector saying
/// which set governs. Returns the new set's number.
pub fn envelope(
    results: &mut Results,
    sets: &[usize],
    vectors: &[String],
    kind: Envelope,
    title: &str,
) -> Result<usize, String> {
    let names = if vectors.is_empty() {
        shared_names(results, sets)?
    } else {
        vectors.to_vec()
    };
    if names.is_empty() {
        return Err("The chosen sets have no vector in common".into());
    }
    let mut out = Vec::new();
    for name in &names {
        let list = sets
            .iter()
            .map(|&s| vector_in(results, s, name))
            .collect::<Result<Vec<_>, _>>()?;
        let Some(first) = list.first() else { continue };
        if list.iter().any(|v| v.location != first.location) {
            return Err(format!("'{name}' is not at the same place in every set"));
        }
        // An entity missing from some sets is enveloped over the others.
        let ids: Vec<Id> = list
            .iter()
            .flat_map(|v| v.ids.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut values = Vec::with_capacity(ids.len());
        let mut governing = Vec::with_capacity(ids.len());
        for &id in &ids {
            let mut best: Option<(f64, usize)> = None;
            for (v, &s) in list.iter().zip(sets) {
                let Some(x) = v.get(id).filter(|x| x.is_finite()) else {
                    continue;
                };
                if best.is_none_or(|b| kind.beats(x, b.0)) {
                    best = Some((x, s));
                }
            }
            values.push(best.map_or(f64::NAN, |b| b.0));
            governing.push(best.map_or(0.0, |b| b.1 as f64));
        }
        out.push(OutputVector {
            name: name.clone(),
            quantity: first.quantity,
            location: first.location,
            ids: ids.clone(),
            values,
        });
        out.push(OutputVector {
            name: format!("{name} governing set"),
            quantity: Quantity::Other,
            location: first.location,
            ids,
            values: governing,
        });
    }
    let title = if title.trim().is_empty() {
        format!("{} envelope of {} sets", kind.label(), sets.len())
    } else {
        title.trim().to_string()
    };
    results.sets.push(derived(title, out));
    Ok(results.sets.len())
}

/// A new output set, the sum of `factor * set` over the terms, for every
/// vector all the sets share. Returns the new set's number.
pub fn combine(
    results: &mut Results,
    terms: &[(usize, f64)],
    title: &str,
) -> Result<usize, String> {
    if terms.iter().any(|t| !t.1.is_finite()) {
        return Err("The factors must be numbers".into());
    }
    let sets: Vec<usize> = terms.iter().map(|t| t.0).collect();
    let mut out = Vec::new();
    for name in shared_names(results, &sets)? {
        let list = sets
            .iter()
            .map(|&s| vector_in(results, s, &name))
            .collect::<Result<Vec<_>, _>>()?;
        let Ok((location, ids)) = common(&list) else {
            continue;
        };
        let values = ids
            .iter()
            .map(|&id| {
                list.iter()
                    .zip(terms)
                    .map(|(v, t)| t.1 * v.get(id).unwrap_or(f64::NAN))
                    .sum()
            })
            .collect();
        out.push(OutputVector {
            name,
            quantity: list[0].quantity,
            location,
            ids,
            values,
        });
    }
    if out.is_empty() {
        return Err("The chosen sets have no vector in common".into());
    }
    let title = if title.trim().is_empty() {
        terms
            .iter()
            .map(|t| format!("{} x set {}", t.1, t.0))
            .collect::<Vec<_>>()
            .join(" + ")
    } else {
        title.trim().to_string()
    };
    results.sets.push(derived(title, out));
    Ok(results.sets.len())
}

// ----------------------------------------------------------- sets and vectors

fn set_mut(results: &mut Results, number: usize) -> Result<&mut ResultSet, String> {
    number
        .checked_sub(1)
        .and_then(|i| results.sets.get_mut(i))
        .ok_or_else(|| format!("There is no output set {number}"))
}

fn named(text: &str) -> Result<String, String> {
    let t = text.trim();
    if t.is_empty() {
        Err("Give a name".into())
    } else {
        Ok(t.to_string())
    }
}

pub fn rename_set(results: &mut Results, set: usize, title: &str) -> Result<(), String> {
    let title = named(title)?;
    set_mut(results, set)?.title = title;
    Ok(())
}

/// Returns the number of the copy, which is added at the end.
pub fn copy_set(results: &mut Results, set: usize) -> Result<usize, String> {
    let mut copy = set_at(results, set)?.clone();
    copy.title = format!("Copy of {}", copy.title);
    results.sets.push(copy);
    Ok(results.sets.len())
}

pub fn delete_set(results: &mut Results, set: usize) -> Result<(), String> {
    set_at(results, set)?;
    results.sets.remove(set - 1);
    Ok(())
}

pub fn rename_vector(
    results: &mut Results,
    set: usize,
    from: &str,
    to: &str,
) -> Result<(), String> {
    let to = named(to)?;
    let s = set_mut(results, set)?;
    if from != to && s.vector(&to).is_some() {
        return Err(format!("The set already has a vector '{to}'"));
    }
    let v = s
        .vectors
        .iter_mut()
        .find(|v| v.name == from)
        .ok_or_else(|| format!("No vector '{from}'"))?;
    v.name = to;
    Ok(())
}

pub fn copy_vector(results: &mut Results, set: usize, name: &str) -> Result<(), String> {
    let mut copy = vector_in(results, set, name)?.clone();
    let s = set_mut(results, set)?;
    let mut new = format!("Copy of {name}");
    let mut n = 2;
    while s.vector(&new).is_some() {
        new = format!("Copy {n} of {name}");
        n += 1;
    }
    copy.name = new;
    s.vectors.push(copy);
    Ok(())
}

pub fn delete_vector(results: &mut Results, set: usize, name: &str) -> Result<(), String> {
    let s = set_mut(results, set)?;
    let before = s.vectors.len();
    s.vectors.retain(|v| v.name != name);
    if s.vectors.len() == before {
        return Err(format!("No vector '{name}'"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector(name: &str, values: &[f64]) -> OutputVector {
        OutputVector {
            name: name.into(),
            quantity: Quantity::Displacement,
            location: Location::Node,
            ids: (1..=values.len() as Id).collect(),
            values: values.to_vec(),
        }
    }

    fn results() -> Results {
        Results {
            sets: vec![
                derived(
                    "a".into(),
                    vec![vector("X", &[3.0, -1.0]), vector("Y", &[4.0, 2.0])],
                ),
                derived(
                    "b".into(),
                    vec![vector("X", &[1.0, -5.0]), vector("Y", &[0.0, 1.0])],
                ),
            ],
        }
    }

    #[test]
    fn expressions_follow_the_usual_rules() {
        let mut r = results();
        calculate(&mut r, &[1], "R", "sqrt([X]^2 + [Y]^2)").unwrap();
        assert_eq!(r.sets[0].vector("R").unwrap().values, [5.0, 5f64.sqrt()]);
        calculate(&mut r, &[1], "Q", "-2^2 + 10 - 4 - 1 + 8/4/2 + 0*[X]").unwrap();
        assert_eq!(r.sets[0].vector("Q").unwrap().values, [2.0, 2.0]);
        calculate(&mut r, &[1, 2], "M", "max(abs([X]), [Y], 2.5e0)").unwrap();
        assert_eq!(r.sets[0].vector("M").unwrap().values, [4.0, 2.5]);
        assert_eq!(r.sets[1].vector("M").unwrap().values, [2.5, 5.0]);
        calculate(&mut r, &[1], "D", "min([X], [2:X]) - [2:Y]").unwrap();
        assert_eq!(r.sets[0].vector("D").unwrap().values, [1.0, -6.0]);
    }

    #[test]
    fn bad_expressions_are_explained() {
        let mut r = results();
        let before = r.clone();
        for (text, says) in [
            ("[X] +", "expected"),
            ("[Z]", "no vector 'Z'"),
            ("[3:X]", "no output set 3"),
            ("sin([X])", "not known"),
            ("sqrt([X])", "node 2"),
            ("[X]/([X]-[X])", "node 1"),
            ("1 + 1", "at least one vector"),
            ("abs([X], 1)", "Wrong number"),
            ("[X] [Y]", "Unexpected"),
        ] {
            let e = calculate(&mut r, &[1], "N", text).unwrap_err();
            assert!(e.contains(says), "{text}: {e}");
        }
        assert_eq!(r, before);
        let deep = "(".repeat(100_000);
        assert!(Expression::parse(&deep).unwrap_err().contains("nested"));
        assert!(Expression::parse(&"-".repeat(100_000)).is_err());
    }

    #[test]
    fn envelopes_record_the_governing_set() {
        for (kind, values, sets) in [
            (Envelope::Max, [3.0, -1.0], [1.0, 1.0]),
            (Envelope::Min, [1.0, -5.0], [2.0, 2.0]),
            (Envelope::AbsMax, [3.0, -5.0], [1.0, 2.0]),
        ] {
            let mut r = results();
            let n = envelope(&mut r, &[1, 2], &["X".into()], kind, "").unwrap();
            assert_eq!(n, 3);
            assert_eq!(r.sets[2].vector("X").unwrap().values, values);
            assert_eq!(r.sets[2].vector("X governing set").unwrap().values, sets);
        }
    }

    #[test]
    fn combinations_and_housekeeping() {
        let mut r = results();
        combine(&mut r, &[(1, 2.0), (2, -1.0)], "").unwrap();
        assert_eq!(r.sets[2].vector("X").unwrap().values, [5.0, 3.0]);
        assert_eq!(r.sets[2].vector("Y").unwrap().values, [8.0, 3.0]);
        assert!(combine(&mut r, &[(9, 1.0)], "").is_err());
        rename_set(&mut r, 3, "sum").unwrap();
        assert_eq!(copy_set(&mut r, 3).unwrap(), 4);
        copy_vector(&mut r, 4, "X").unwrap();
        rename_vector(&mut r, 4, "Copy of X", "Z").unwrap();
        assert!(rename_vector(&mut r, 4, "Z", "Y").is_err());
        delete_vector(&mut r, 4, "Z").unwrap();
        delete_set(&mut r, 4).unwrap();
        assert_eq!(r.sets.len(), 3);
        assert!(delete_set(&mut r, 0).is_err());
    }
}
