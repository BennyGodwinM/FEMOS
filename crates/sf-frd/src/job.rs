//! Putting the files of one job together.

use crate::build::{self, Builder, Built, Forces};
use crate::dat::{Dat, NodeTable};
use crate::{expand, frd, Context, Error};
use sf_model::results::names;
use sf_model::{Id, Model, OutputVector, Quantity, ResultKind, ResultSet, Results, V3};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) struct Converted {
    pub sets: Vec<Built>,
    /// Node numbers of the `.frd` file.
    frd_nodes: BTreeSet<Id>,
    mapped: bool,
}

pub(crate) fn convert(
    text: &str,
    ctx: &Context,
    forces: &Forces,
    section_forces: bool,
    warnings: &mut Vec<String>,
) -> Result<Converted, Error> {
    let frd = frd::parse(&crate::normalize(text), warnings)?;
    let mut map = match ctx.expansion_log {
        Some(log) => expand::from_log(log, &frd.nodes, warnings),
        None => expand::Map::new(),
    };
    if let Some(model) = ctx.model {
        expand::from_model(&frd, model, &model.node_positions(), &mut map);
        crate::shell::map_layered(&frd, model, &mut map);
    }
    let mapped = !map.is_empty();
    if frd.elements.iter().any(|e| (7..=12).contains(&e.kind)) {
        warnings.push(
            "2D output: shell and beam stresses are averaged through the thickness, so bending stresses are missing".into(),
        );
        if frd.elements.iter().any(|e| e.kind >= 11) && !section_forces {
            warnings.push(
                "if the deck asked for SECTION FORCES, the beam 'stresses' are section forces"
                    .into(),
            );
        }
    }
    let mut builder = Builder::new(&frd, ctx.model, map, forces, section_forces);
    let sets = build::result_sets(&mut builder);
    if !builder.dropped.is_empty() {
        warnings.push(format!(
            "{} result nodes are not in the model and were left out",
            builder.dropped.len()
        ));
    }
    if let Some(model) = ctx.model {
        if let Some(t1) = sets.first().and_then(|b| b.set.vector(names::T1)) {
            let used: BTreeSet<Id> = model
                .elements
                .values()
                .flat_map(|e| e.nodes.iter().copied())
                .collect();
            let missing = used.iter().filter(|&&n| t1.get(n).is_none()).count();
            if missing > 0 {
                warnings.push(format!(
                    "{missing} model nodes have no displacement in the .frd file"
                ));
            }
        }
    }
    Ok(Converted {
        sets,
        frd_nodes: frd.nodes.keys().copied().collect(),
        mapped,
    })
}

fn optional(path: &Path, warnings: &mut Vec<String>) -> Result<Option<String>, Error> {
    match std::fs::read(path) {
        // Titles may hold bytes that are not UTF-8; the data is ASCII.
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            if matches!(text, std::borrow::Cow::Owned(_)) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                warnings.push(format!(
                    "{name} holds bytes that are not UTF-8; they were replaced before reading"
                ));
            }
            Ok(Some(text.into_owned()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn asks_for_section_forces(deck: &str) -> bool {
    deck.lines().any(|l| {
        let upper = l.to_ascii_uppercase();
        upper.trim_start().starts_with("*EL FILE") && upper.contains("SECTION FORCES")
    })
}

pub(crate) fn read_job(
    dir: &Path,
    job: &str,
    model: Option<&Model>,
) -> Result<(Results, Vec<String>), Error> {
    let file = |ext: &str| dir.join(format!("{job}.{ext}"));
    let mut warnings = Vec::new();
    let frd_text = optional(&file("frd"), &mut warnings)?;
    let dat = match optional(&file("dat"), &mut warnings)? {
        Some(text) => {
            let mut dat = crate::read_dat(&text)?;
            // A static run that prints nothing leaves an empty .dat.
            let found = std::mem::take(&mut dat.warnings);
            if !text.trim().is_empty() {
                warnings.extend(found.into_iter().map(|w| format!(".dat: {w}")));
            }
            Some(dat)
        }
        None => None,
    };
    let log = optional(&file("12d"), &mut warnings)?;
    let section_forces =
        optional(&file("inp"), &mut warnings)?.is_some_and(|d| asks_for_section_forces(&d));
    let forces = Forces::new(model);

    let mut sets = match &frd_text {
        Some(text) => {
            let ctx = Context {
                model,
                expansion_log: log.as_deref(),
            };
            let mut read = convert(text, &ctx, &forces, section_forces, &mut warnings)?;
            if let (Some(dat), None, false) = (&dat, model, read.mapped) {
                let mut ids = dat
                    .displacements
                    .iter()
                    .flat_map(|t| t.rows.iter().map(|r| r.0))
                    .peekable();
                if ids.peek().is_some() && !ids.any(|i| read.frd_nodes.contains(&i)) {
                    warnings.push("the .frd mesh cannot be mapped to the deck (no .12d or model); using the .dat only".into());
                    read.sets.iter_mut().for_each(|b| b.set.vectors.clear());
                }
            }
            read.sets
        }
        None => {
            let Some(dat) = &dat else {
                let source =
                    std::io::Error::new(std::io::ErrorKind::NotFound, "no .frd or .dat file");
                return Err(Error::Io {
                    path: file("frd"),
                    source,
                });
            };
            warnings.push("no .frd file; only the .dat tables are available".into());
            sets_from_dat(dat)
        }
    };
    if let Some(dat) = &dat {
        for built in &mut sets {
            merge(built, dat, model, &forces, &mut warnings);
        }
    }
    let mut sets: Vec<ResultSet> = sets.into_iter().map(|b| b.set).collect();
    if sets.is_empty() {
        warnings.push("no result sets were found".into());
    }
    crate::drop_non_finite(&mut sets, &mut warnings);
    Ok((Results { sets }, warnings))
}

/// Empty sets for every point in the run that has a nodal table or eigenvalue.
fn sets_from_dat(dat: &Dat) -> Vec<Built> {
    let mut sets: Vec<Built> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push = |title: String, step: u32, kind: ResultKind, value: f64| {
        sets.push(Built {
            set: ResultSet {
                title,
                subcase: step,
                kind,
                vectors: Vec::new(),
                provenance: None,
                grid_forces: Vec::new(),
            },
            value,
        });
    };
    for table in dat.displacements.iter().chain(&dat.forces) {
        let s = &table.stamp;
        if s.mode.is_none() && seen.insert((s.step, s.time.to_bits())) {
            push(
                format!("Step {}, time {}", s.step, s.time),
                s.step,
                ResultKind::Static,
                s.time,
            );
        }
    }
    for e in &dat.eigenfrequencies {
        let kind = ResultKind::Mode {
            index: e.index,
            frequency_hz: e.frequency_hz,
            eigenvalue: e.eigenvalue,
        };
        push(
            format!("Step {} mode {}", e.step, e.index),
            e.step,
            kind,
            e.frequency_hz,
        );
    }
    for b in &dat.buckling_factors {
        let kind = ResultKind::Buckling {
            index: b.index,
            factor: b.factor,
        };
        push(
            format!("Step {} buckling factor {}", b.step, b.index),
            b.step,
            kind,
            b.factor,
        );
    }
    sets
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance * a.abs().max(b.abs())
}

/// Printed rows belonging to one result set, on deck node numbers.
fn rows(
    tables: &[NodeTable],
    set: &ResultSet,
    value: f64,
    model: Option<&Model>,
) -> BTreeMap<Id, V3> {
    let mode = match set.kind {
        ResultKind::Mode { index, .. } | ResultKind::Buckling { index, .. } => Some(index),
        ResultKind::Static | ResultKind::Step { .. } | ResultKind::Frequency { .. } => None,
    };
    tables
        .iter()
        .filter(|t| t.stamp.step == set.subcase && t.stamp.mode == mode)
        .filter(|t| mode.is_some() || close(t.stamp.time, value, 1e-5))
        .flat_map(|t| t.rows.iter().copied())
        .filter(|(id, _)| model.is_none_or(|m| m.nodes.contains_key(id)))
        .collect()
}

/// Overwrites or adds the printed nodes in a set of three vectors and a total.
fn overlay(set: &mut ResultSet, printed: BTreeMap<Id, V3>, labels: [&str; 4], quantity: Quantity) {
    if printed.is_empty() {
        return;
    }
    let mut all: BTreeMap<Id, V3> = BTreeMap::new();
    let part = |k: usize| set.vector(labels[k]);
    if let (Some(x), Some(y), Some(z)) = (part(0), part(1), part(2)) {
        for (i, &id) in x.ids.iter().enumerate() {
            all.insert(
                id,
                [
                    x.values[i],
                    y.get(id).unwrap_or(0.0),
                    z.get(id).unwrap_or(0.0),
                ],
            );
        }
    }
    all.extend(printed);
    let fresh: Vec<OutputVector> = build::triple(&all, labels, quantity);
    for vector in fresh {
        match set.vectors.iter_mut().find(|v| v.name == vector.name) {
            Some(slot) => *slot = vector,
            None => set.vectors.push(vector),
        }
    }
}

fn merge(
    built: &mut Built,
    dat: &Dat,
    model: Option<&Model>,
    forces: &Forces,
    warnings: &mut Vec<String>,
) {
    let value = built.value;
    let set = &mut built.set;
    let step = set.subcase;
    match &mut set.kind {
        ResultKind::Mode {
            index,
            frequency_hz,
            eigenvalue,
        } => {
            if let Some(e) = dat
                .eigenfrequencies
                .iter()
                .find(|e| e.step == step && e.index == *index)
            {
                if !close(e.frequency_hz, *frequency_hz, 1e-5) {
                    warnings.push(format!(
                        "mode {index}: .frd says {frequency_hz} Hz, .dat says {} Hz",
                        e.frequency_hz
                    ));
                }
                *eigenvalue = e.eigenvalue;
            }
        }
        ResultKind::Buckling { index, factor } => {
            if let Some(b) = dat
                .buckling_factors
                .iter()
                .find(|b| b.step == step && b.index == *index)
            {
                if !close(b.factor, *factor, 1e-5) {
                    warnings.push(format!(
                        "buckling factor {index}: .frd says {factor}, .dat says {}",
                        b.factor
                    ));
                }
            }
        }
        ResultKind::Static | ResultKind::Step { .. } | ResultKind::Frequency { .. } => {}
    }
    if matches!(set.kind, ResultKind::Frequency { .. }) {
        merge_complex(set, value, dat, model, forces);
        set.add_magnitude_phase();
        return;
    }
    let displacements = rows(&dat.displacements, set, value, model);
    let labels = [names::T1, names::T2, names::T3, names::T_TOTAL];
    overlay(set, displacements, labels, Quantity::Displacement);
    let mut reactions = rows(&dat.forces, set, value, model);
    reactions
        .iter_mut()
        .for_each(|(&id, f)| *f = forces.mask(id, *f));
    let (labels, quantity) = forces.names();
    overlay(set, reactions, labels, quantity);
}

/// The `.dat` of a steady state response holds each quantity twice for a
/// frequency: the real part, then the imaginary part.
fn merge_complex(
    set: &mut ResultSet,
    value: f64,
    dat: &Dat,
    model: Option<&Model>,
    forces: &Forces,
) {
    for (part, suffix) in ["", names::IMAGINARY].into_iter().enumerate() {
        for (tables, force) in [(&dat.displacements, false), (&dat.forces, true)] {
            let found: Vec<&NodeTable> = tables
                .iter()
                .filter(|t| t.stamp.step == set.subcase && close(t.stamp.time, value, 1e-5))
                .collect();
            // Tables of several printed sets come in pairs as well.
            let chosen: Vec<NodeTable> = found
                .iter()
                .enumerate()
                .filter(|(i, t)| {
                    found[..*i]
                        .iter()
                        .filter(|o| o.stamp.set == t.stamp.set)
                        .count()
                        == part
                })
                .map(|(_, t)| (*t).clone())
                .collect();
            let mut printed = rows(&chosen, set, value, model);
            if printed.is_empty() {
                continue;
            }
            let (labels, quantity) = if force {
                printed
                    .iter_mut()
                    .for_each(|(&id, f)| *f = forces.mask(id, *f));
                forces.names()
            } else {
                (
                    [names::T1, names::T2, names::T3, names::T_TOTAL],
                    Quantity::Displacement,
                )
            };
            let named: Vec<String> = labels.iter().map(|l| format!("{l}{suffix}")).collect();
            let labels = [&*named[0], &*named[1], &*named[2], &*named[3]];
            overlay(set, printed, labels, quantity);
            set.vectors.retain(|v| !v.name.starts_with("Total "));
        }
    }
}
