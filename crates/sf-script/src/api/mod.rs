//! Every function a script can call. Each is registered together with its
//! documentation; `docs/scripting-api.md` is generated from the same text.

mod app;
mod basics;
mod calc;
mod io;
mod model;
mod object;
mod results;
mod strength;

use crate::{Ctx, Host, MemoryHost};
use rhai::{Array, Dynamic, Engine, EvalAltResult, Position, Scope};
use serde_json::Value;
use sf_model::Id;
use std::collections::BTreeMap;

/// The documentation of one function (one set of arguments).
#[derive(Clone, PartialEq, Debug)]
pub struct FnDoc {
    /// "model", "results", ... or "" for a plain function.
    pub object: &'static str,
    /// `name(a, b) -> result`.
    pub signature: &'static str,
    pub about: &'static str,
    /// One line.
    pub example: &'static str,
}

impl FnDoc {
    pub fn name(&self) -> &'static str {
        self.signature.split('(').next().unwrap_or(self.signature)
    }
    /// The number of arguments the signature shows.
    pub fn arguments(&self) -> usize {
        let inner = self
            .signature
            .split_once('(')
            .and_then(|(_, r)| r.split_once(')'))
            .map_or("", |(a, _)| a);
        inner.split(',').filter(|a| !a.trim().is_empty()).count()
    }
}

pub(crate) struct Reg<'a> {
    pub engine: &'a mut Engine,
    pub docs: &'a mut Vec<FnDoc>,
    pub object: &'static str,
}

impl Reg<'_> {
    pub fn note(
        &mut self,
        signature: &'static str,
        about: &'static str,
        example: &'static str,
    ) -> &'static str {
        let doc = FnDoc {
            object: self.object,
            signature,
            about,
            example,
        };
        let name = doc.name();
        self.docs.push(doc);
        name
    }
}

/// Registers a function and its documentation in one place.
macro_rules! def {
    ($reg:expr, $signature:literal, $about:literal, $example:literal, $f:expr) => {{
        let name = $reg.note($signature, $about, $example);
        $reg.engine.register_fn(name, $f);
    }};
}
pub(crate) use def;

/// The scope constants standing for the objects of the model.
macro_rules! objects {
    ($($type:ident => $name:literal, $shown:literal;)*) => {
        $(#[derive(Clone, Copy, Debug)] pub(crate) struct $type;)*
        fn types(engine: &mut Engine) {
            $(engine.register_type_with_name::<$type>($shown);)*
        }
        fn constants(scope: &mut Scope) {
            $(scope.push_constant($name, $type);)*
        }
        /// (name in scripts, type name in signatures)
        pub const OBJECTS: &[(&str, &str)] = &[$(($name, $shown)),*];
    };
}
objects! {
    ModelObj => "model", "Model";
    ResultsObj => "results", "Results";
    IoObj => "io", "Io";
    FileObj => "file", "File";
    LogObj => "log", "Log";
    StrengthObj => "strength", "Strength";
    AppObj => "app", "App";
    MeshObj => "mesh", "Mesh";
    GeometryObj => "geometry", "Geometry";
    CadObj => "cad", "Cad";
    ConnectObj => "connect", "Connect";
    GroupObj => "groups", "Groups";
    MeasureObj => "measure", "Measure";
    AnalysisObj => "analysis", "Analyses";
    SolveObj => "solve", "Solve";
    PostObj => "post", "Post";
    ChartObj => "chart", "Chart";
    ChecksObj => "checks", "Checks";
    CalcObj => "calc", "Calc";
    LayoutObj => "layout", "Layout";
    PrefsObj => "prefs", "Prefs";
    LaminateObj => "laminate", "LaminateLib";
    JointsObj => "joints", "JointsLib";
    MetallicObj => "metallic", "MetallicLib";
    FatigueObj => "fatigue", "FatigueLib";
    PanelsObj => "panels", "PanelsLib";
}

pub(crate) type Fallible<T> = Result<T, Box<EvalAltResult>>;

pub(crate) fn fail(message: impl ToString) -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorRuntime(
        Dynamic::from(message.to_string()),
        Position::NONE,
    ))
}

pub(crate) fn number(d: &Dynamic, what: &str) -> Fallible<f64> {
    let v = d
        .as_float()
        .ok()
        .or_else(|| d.as_int().ok().map(|i| i as f64));
    v.filter(|v| v.is_finite())
        .ok_or_else(|| fail(format!("{what} must be a finite number")))
}

pub(crate) fn id(i: i64) -> Fallible<Id> {
    Id::try_from(i).map_err(|_| fail(format!("{i} is not an id")))
}

pub(crate) fn id_list(a: &Array, what: &str) -> Fallible<Vec<Id>> {
    a.iter()
        .map(|d| {
            d.as_int()
                .map_err(|_| fail(format!("{what} must be a list of ids")))
                .and_then(id)
        })
        .collect()
}

pub(crate) fn numbers(a: &Array, what: &str) -> Fallible<Vec<f64>> {
    a.iter().map(|d| number(d, what)).collect()
}

pub(crate) fn vector(a: &Array, what: &str) -> Fallible<[f64; 3]> {
    match numbers(a, what)?.as_slice() {
        [x, y, z] => Ok([*x, *y, *z]),
        _ => Err(fail(format!("{what} needs three numbers"))),
    }
}

pub(crate) fn json(d: &Dynamic) -> Fallible<Value> {
    crate::convert::to_json(d).map_err(fail)
}

fn register_all<H: Host>(engine: &mut Engine, ctx: &Ctx<H>, docs: &mut Vec<FnDoc>) {
    types(engine);
    basics::register(
        &mut Reg {
            engine,
            docs,
            object: "",
        },
        ctx,
    );
    model::register(
        &mut Reg {
            engine,
            docs,
            object: "model",
        },
        ctx,
    );
    results::register(
        &mut Reg {
            engine,
            docs,
            object: "results",
        },
        ctx,
    );
    io::register_io(
        &mut Reg {
            engine,
            docs,
            object: "io",
        },
        ctx,
    );
    io::register_file(
        &mut Reg {
            engine,
            docs,
            object: "file",
        },
        ctx,
    );
    basics::register_log(
        &mut Reg {
            engine,
            docs,
            object: "log",
        },
        ctx,
    );
    strength::register(
        &mut Reg {
            engine,
            docs,
            object: "strength",
        },
        ctx,
    );
    app::register(
        &mut Reg {
            engine,
            docs,
            object: "app",
        },
        ctx,
    );
    object::register(engine, docs, ctx);
    calc::register(engine, docs);
}

pub(crate) fn register<H: Host>(engine: &mut Engine, ctx: &Ctx<H>) {
    register_all(engine, ctx, &mut Vec::new());
}

pub(crate) fn scope(scope: &mut Scope, args: &BTreeMap<String, String>) {
    constants(scope);
    let map: rhai::Map = args
        .iter()
        .map(|(k, v)| (k.as_str().into(), Dynamic::from(v.clone())))
        .collect();
    scope.push_constant("args", map);
}

/// The documentation of everything registered, in the order registered.
pub fn documented() -> Vec<FnDoc> {
    let ctx = Ctx::<MemoryHost> {
        host: Default::default(),
        grants: Default::default(),
        limits: Default::default(),
        stop: Default::default(),
        deadline: Default::default(),
        operations: Default::default(),
        waited: Default::default(),
        refused: Default::default(),
    };
    let mut docs = Vec::new();
    register_all(&mut Engine::new_raw(), &ctx, &mut docs);
    docs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (first parameter type, name, parameter count) of everything registered.
    fn registered() -> Vec<(String, String, usize)> {
        let ctx = Ctx::<MemoryHost> {
            host: Default::default(),
            grants: Default::default(),
            limits: Default::default(),
            stop: Default::default(),
            deadline: Default::default(),
            operations: Default::default(),
            waited: Default::default(),
            refused: Default::default(),
        };
        let mut engine = Engine::new_raw();
        register(&mut engine, &ctx);
        engine
            .gen_fn_signatures(false)
            .into_iter()
            .map(|s| {
                let (name, rest) = s.split_once('(').unwrap_or((&s, ""));
                let mut depth = 0;
                let mut params = vec![String::new()];
                for c in rest.chars() {
                    match c {
                        '<' | '(' | '[' => depth += 1,
                        ')' if depth == 0 => break,
                        '>' | ')' | ']' => depth -= 1,
                        ',' if depth == 0 => {
                            params.push(String::new());
                            continue;
                        }
                        _ => {}
                    }
                    if let Some(last) = params.last_mut() {
                        last.push(c);
                    }
                }
                params.retain(|p| !p.trim().is_empty());
                let first = params
                    .first()
                    .map(|p| p.rsplit(':').next().unwrap_or("").trim().to_string())
                    .unwrap_or_default();
                (first, name.to_string(), params.len())
            })
            .collect()
    }

    #[test]
    fn every_registered_function_is_documented() {
        let docs = documented();
        let all = registered();
        assert!(all.len() > 100, "{}", all.len());
        for (first, name, count) in &all {
            let object = OBJECTS.iter().find(|o| first.ends_with(o.1)).map(|o| o.0);
            let found = docs.iter().any(|d| {
                d.name() == name
                    && match object {
                        Some(o) => d.object == o && d.arguments() + 1 == *count,
                        None => d.object.is_empty() && d.arguments() == *count,
                    }
            });
            assert!(
                found,
                "undocumented: {name}({count} parameters, first {first})"
            );
        }
        for d in &docs {
            assert!(
                all.iter().any(|a| a.1 == d.name()),
                "documented but not registered: {}",
                d.signature
            );
            assert!(
                !d.about.is_empty() && !d.example.is_empty() && !d.example.contains('\n'),
                "{}",
                d.signature
            );
        }
    }

    #[test]
    fn every_example_parses() {
        let engine = Engine::new();
        for d in documented() {
            assert!(
                engine.compile(d.example).is_ok(),
                "{}: {:?}",
                d.signature,
                engine.compile(d.example).err()
            );
        }
    }
}
