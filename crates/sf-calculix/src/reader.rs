//! Model definition part of a deck: everything outside `*STEP`.

mod heat;
mod sections;
mod steps;

use crate::deck::{self, Block, DataLine, SourceLine};
use crate::include::ReadOptions;
use crate::{order, Error, Imported};
use sf_model::*;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// Reads deck text. `*INCLUDE` cannot be resolved here (use [`read_inp_file`]);
/// it is kept as passthrough.
pub fn read_inp(text: &str) -> Result<Imported, Error> {
    read_inp_with(text, &ReadOptions::default())
}

/// As [`read_inp`], with other limits.
pub fn read_inp_with(text: &str, opts: &ReadOptions) -> Result<Imported, Error> {
    read_lines(&deck::source_lines(text), opts)
}

/// Reads a deck file, following `*INCLUDE, INPUT=`. Only files in the deck's
/// folder tree are opened; see [`ReadOptions`].
pub fn read_inp_file(path: impl AsRef<Path>) -> Result<Imported, Error> {
    read_inp_file_with(path, &ReadOptions::default())
}

/// As [`read_inp_file`], with other limits and include rules.
pub fn read_inp_file_with(path: impl AsRef<Path>, opts: &ReadOptions) -> Result<Imported, Error> {
    let sources = deck::Sources::load(path.as_ref(), opts)?;
    read_lines(&sources.lines(), opts)
}

/// Entries that may still be generated from the deck.
struct Budget {
    limit: usize,
    left: Cell<usize>,
}

impl Budget {
    fn new(limit: usize) -> Budget {
        Budget {
            limit,
            left: Cell::new(limit),
        }
    }

    fn charge(&self, b: &Block, n: usize) -> Result<(), Error> {
        match self.left.get().checked_sub(n) {
            Some(left) => {
                self.left.set(left);
                Ok(())
            }
            None => {
                self.left.set(0);
                Err(b.error(format!(
                    "the deck generates more than {} entries (ReadOptions::max_generated)",
                    self.limit
                )))
            }
        }
    }
}

fn read_lines(lines: &[SourceLine], opts: &ReadOptions) -> Result<Imported, Error> {
    let mut warnings = Vec::new();
    let blocks = deck::blocks(lines, &mut warnings);

    let mut model_blocks: Vec<&Block> = Vec::new();
    let mut step_blocks: Vec<(&Block, Vec<&Block>)> = Vec::new();
    let mut open: Option<(&Block, Vec<&Block>)> = None;
    for b in &blocks {
        match b.keyword.as_str() {
            "STEP" => {
                if let Some(s) = open.replace((b, Vec::new())) {
                    warnings.push(format!("line {}: *STEP without *END STEP", s.0.line));
                    step_blocks.push(s);
                }
            }
            "END STEP" => match open.take() {
                Some(s) => step_blocks.push(s),
                None => warnings.push(format!(
                    "line {}: *END STEP without *STEP was ignored",
                    b.line
                )),
            },
            _ => match &mut open {
                Some(s) => s.1.push(b),
                None => model_blocks.push(b),
            },
        }
    }
    if let Some(s) = open {
        warnings.push(format!("line {}: *STEP without *END STEP", s.0.line));
        step_blocks.push(s);
    }

    let budget = Budget::new(
        opts.max_generated
            .saturating_add(lines.len().saturating_mul(8)),
    );
    let mut r = Reader::new(warnings, budget);
    r.heat = step_blocks
        .iter()
        .any(|s| s.1.iter().any(|b| b.keyword == "HEAT TRANSFER"));
    r.definitions(&model_blocks)?;
    r.run_steps(&step_blocks)?;
    r.finish();
    Ok(Imported {
        model: r.model,
        warnings: r.warnings,
    })
}

#[derive(Default)]
struct Set {
    title: String,
    nodes: BTreeSet<Id>,
    elements: BTreeSet<Id>,
}

#[derive(Default)]
struct MatBuild {
    id: Id,
    title: String,
    /// Line of the constants, for messages.
    line: usize,
    /// E, nu.
    iso: Option<(f64, f64)>,
    /// E1 E2 E3 nu12 nu13 nu23 G12 G13 G23.
    ortho: Option<[f64; 9]>,
    rho: f64,
    alpha: [f64; 3],
    tref: f64,
    conductivity: Option<f64>,
    specific_heat: Option<f64>,
}

enum Orientation {
    Cs(Id),
    /// Writer-generated material direction: vector on local x.
    Angle(V3),
}

/// The values accumulated from loads and boundary conditions.
#[derive(Clone, Default)]
struct State {
    bc: BTreeMap<(Id, u8), f64>,
    cload: BTreeMap<(Id, u8), f64>,
    /// (element, face 1.. or 0 for a shell)
    pressure: BTreeMap<(Id, u8), f64>,
    /// elset -> acceleration
    gravity: Vec<(String, V3)>,
    /// (omega squared, point on axis, axis direction)
    centrif: Vec<(f64, V3, V3)>,
    temps: BTreeMap<Id, f64>,
    default_temp: Option<f64>,
    enforced: BTreeMap<(Id, u8), f64>,
    cflux: BTreeMap<Id, f64>,
    /// (element, face 1..; 1 and 2 are the surfaces of a shell)
    dflux: BTreeMap<(Id, u8), f64>,
    body: BTreeMap<Id, f64>,
    /// (coefficient, ambient temperature)
    film: BTreeMap<(Id, u8), (f64, f64)>,
    /// (emissivity, ambient temperature)
    radiate: BTreeMap<(Id, u8), (f64, f64)>,
    /// The amplitude, upper case, a load follows.
    amps: BTreeMap<heat::Key, String>,
}

/// What the current step (or the model level) has already set.
#[derive(Default)]
struct Touched {
    cload: BTreeSet<(Id, u8)>,
    pressure: BTreeSet<(Id, u8)>,
    cleared: BTreeSet<&'static str>,
    heat: BTreeSet<heat::Key>,
}

struct Reader {
    budget: Budget,
    /// Ids given to materials.
    material_ids: BTreeMap<Id, ()>,
    /// Coordinate systems by kind and points.
    systems: HashMap<(u8, [u64; 9]), Vec<Id>>,
    /// Rotation axis point to its node.
    axis_nodes: HashMap<[u64; 3], Id>,
    model: Model,
    warnings: Vec<String>,
    unknown: BTreeMap<String, usize>,
    ignored: BTreeMap<String, usize>,
    sets: BTreeMap<String, Set>,
    set_order: Vec<String>,
    materials: BTreeMap<String, MatBuild>,
    orientations: BTreeMap<String, Orientation>,
    surfaces: BTreeMap<String, usize>,
    /// Element type (upper case) of spring elements.
    spring_types: BTreeMap<Id, String>,
    /// DCOUP3D element -> reference node.
    dcoup: BTreeMap<Id, Id>,
    /// Ids used by elements that stay in passthrough.
    foreign_elements: BTreeSet<Id>,
    /// Rotation node of a rigid body -> reference node.
    rot_nodes: BTreeMap<Id, Id>,
    transforms: Vec<(String, Id, usize)>,
    equations: Vec<Equation>,
    initial_temps: BTreeMap<Id, f64>,
    /// `*INITIAL CONDITIONS, TYPE=VELOCITY` on all nodes.
    initial_velocity: Option<V3>,
    /// Upper-case name to the name, the points and the text of an amplitude.
    amplitudes: BTreeMap<String, (String, Vec<[f64; 2]>, String)>,
    /// Upper-case name of an amplitude in use to its function.
    functions: BTreeMap<String, Id>,
    absolute_zero: Option<f64>,
    stefan_boltzmann: Option<f64>,
    base: State,
    /// The deck has a heat transfer step, so dof 11 means temperature.
    heat: bool,
    /// Number of the step being read; passthrough is tagged with it.
    current_step: Option<usize>,
}

const MATERIAL_EXTRAS: &[&str] = &[
    "PLASTIC",
    "CYCLIC HARDENING",
    "CREEP",
    "HYPERELASTIC",
    "HYPERFOAM",
    "DEFORMATION PLASTICITY",
    "USER MATERIAL",
    "DEPVAR",
    "DAMPING",
    "ELECTRICAL CONDUCTIVITY",
    "MAGNETIC PERMEABILITY",
    "FLUID CONSTANTS",
    "SPECIFIC GAS CONSTANT",
    "MOHR COULOMB",
    "MOHR COULOMB HARDENING",
];

/// Id taken from a generated name such as "P12" or "SF_R7" ("P12_2" also gives 12).
fn id_in_name(name: &str, prefix: &str) -> Option<Id> {
    let rest = name
        .get(..prefix.len())
        .filter(|p| p.eq_ignore_ascii_case(prefix))
        .map(|_| &name[prefix.len()..])?;
    let digits = rest.split('_').next()?;
    digits.parse().ok().filter(|&n| n > 0)
}

fn free_id<T>(map: &BTreeMap<Id, T>, preferred: Option<Id>) -> Id {
    match preferred {
        Some(p) if !map.contains_key(&p) => p,
        _ => match map.keys().next_back() {
            // No gaps: do not walk over every id in use.
            Some(&last) if last as usize == map.len() => last.saturating_add(1),
            _ => (1..=Id::MAX)
                .find(|i| !map.contains_key(i))
                .unwrap_or(Id::MAX),
        },
    }
}

/// The bit patterns of `values`, with both zeros alike.
fn bits<const N: usize>(values: [f64; N]) -> [u64; N] {
    values.map(|v| (v + 0.0).to_bits())
}

impl Reader {
    fn new(warnings: Vec<String>, budget: Budget) -> Reader {
        Reader {
            budget,
            warnings,
            material_ids: BTreeMap::new(),
            systems: HashMap::new(),
            axis_nodes: HashMap::new(),
            model: Model::default(),
            unknown: BTreeMap::new(),
            ignored: BTreeMap::new(),
            sets: BTreeMap::new(),
            set_order: Vec::new(),
            materials: BTreeMap::new(),
            orientations: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            spring_types: BTreeMap::new(),
            dcoup: BTreeMap::new(),
            foreign_elements: BTreeSet::new(),
            rot_nodes: BTreeMap::new(),
            transforms: Vec::new(),
            equations: Vec::new(),
            initial_temps: BTreeMap::new(),
            initial_velocity: None,
            amplitudes: BTreeMap::new(),
            functions: BTreeMap::new(),
            absolute_zero: None,
            stefan_boltzmann: None,
            base: State::default(),
            heat: false,
            current_step: None,
        }
    }

    fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(message.into());
    }

    /// Counts parameters that are not acted upon.
    fn check_params(&mut self, b: &Block, known: &[&str]) {
        for (name, _) in &b.params {
            if !known.contains(&name.as_str()) {
                *self
                    .ignored
                    .entry(format!("*{} parameter {name}", b.keyword))
                    .or_default() += 1;
            }
        }
    }

    fn keep_text(&mut self, keyword: &str, text: String) {
        *self.unknown.entry(keyword.to_string()).or_default() += 1;
        let text = match self.current_step {
            Some(n) => format!("** SF-STEP: {n}\n{text}"),
            None => text,
        };
        self.model.passthrough.push(Passthrough {
            dialect: Dialect::CalculiX,
            text,
        });
    }

    fn keep(&mut self, b: &Block) {
        self.keep_text(&b.keyword, b.text());
    }

    fn set_mut(&mut self, name: &str) -> &mut Set {
        let key = name.to_ascii_uppercase();
        if !self.sets.contains_key(&key) {
            self.set_order.push(key.clone());
        }
        let set = self.sets.entry(key).or_default();
        if set.title.is_empty() {
            set.title = name.to_string();
        }
        set
    }

    /// A field naming one node or a node set.
    fn nodes_named(&self, b: &Block, d: &DataLine, field: &str) -> Result<Vec<Id>, Error> {
        if let Ok(n) = field.parse::<Id>() {
            return Ok(vec![n]);
        }
        match self.sets.get(&field.to_ascii_uppercase()) {
            Some(s) => {
                self.budget.charge(b, s.nodes.len())?;
                Ok(s.nodes.iter().copied().collect())
            }
            None => Err(b.error_at(d, format!("unknown node set \"{field}\""))),
        }
    }

    fn elements_named(&self, b: &Block, d: &DataLine, field: &str) -> Result<Vec<Id>, Error> {
        if let Ok(n) = field.parse::<Id>() {
            return Ok(vec![n]);
        }
        match self.sets.get(&field.to_ascii_uppercase()) {
            Some(s) => {
                self.budget.charge(b, s.elements.len())?;
                Ok(s.elements.iter().copied().collect())
            }
            None => Err(b.error_at(d, format!("unknown element set \"{field}\""))),
        }
    }

    fn definitions(&mut self, blocks: &[&Block]) -> Result<(), Error> {
        let mut deferred: Vec<&Block> = Vec::new();
        let mut material: Option<String> = None;
        let mut touched = Touched::default();
        let mut i = 0;
        while i < blocks.len() {
            let b = blocks[i];
            i += 1;
            match b.keyword.as_str() {
                "ELASTIC" | "DENSITY" | "EXPANSION" | "CONDUCTIVITY" | "SPECIFIC HEAT" => {
                    self.material_data(b, material.as_deref())?;
                    continue;
                }
                k if MATERIAL_EXTRAS.contains(&k) => {
                    match &material {
                        Some(m) => {
                            let text = format!("** SF-MATERIAL: {m}\n{}", b.text());
                            self.keep_text(&b.keyword, text);
                        }
                        None => self.keep(b),
                    }
                    continue;
                }
                _ => material = None,
            }
            match b.keyword.as_str() {
                "HEADING" => {
                    let text: Vec<&str> = b
                        .raw()
                        .skip(1)
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty())
                        .collect();
                    self.model.title = text.join("\n");
                }
                "NODE" => self.nodes(b)?,
                "ELEMENT" => self.elements(b)?,
                "NSET" => self.set_block(b, true)?,
                "ELSET" => self.set_block(b, false)?,
                "MATERIAL" => {
                    let name = b.req_param("NAME")?.to_string();
                    material = Some(name.clone());
                    let key = name.to_ascii_uppercase();
                    if !self.materials.contains_key(&key) {
                        let id = free_id(&self.material_ids, id_in_name(&name, "M"));
                        self.material_ids.insert(id, ());
                        self.materials.insert(
                            key,
                            MatBuild {
                                id,
                                title: name,
                                ..MatBuild::default()
                            },
                        );
                    }
                }
                "ORIENTATION" => self.orientation(b)?,
                "TRANSFORM" => self.transform(b)?,
                "SURFACE" => {
                    let name = b.req_param("NAME")?.to_ascii_uppercase();
                    self.surfaces.insert(name, i - 1);
                }
                "SOLID SECTION"
                | "SHELL SECTION"
                | "BEAM SECTION"
                | "SPRING"
                | "MASS"
                | "RIGID BODY"
                | "DISTRIBUTING COUPLING" => deferred.push(b),
                "COUPLING" => {
                    deferred.push(b);
                    if let Some(next) = blocks.get(i) {
                        if matches!(next.keyword.as_str(), "KINEMATIC" | "DISTRIBUTING") {
                            deferred.push(next);
                            i += 1;
                        }
                    }
                }
                "BOUNDARY" => {
                    let mut state = std::mem::take(&mut self.base);
                    let r = self.boundary(b, &mut state, &mut touched, self.heat);
                    self.base = state;
                    r?;
                }
                "CLOAD" | "DLOAD" | "TEMPERATURE" => {
                    let mut state = std::mem::take(&mut self.base);
                    let r = self.load_block(b, &mut state, &mut touched);
                    self.base = state;
                    r?;
                }
                "CFLUX" | "DFLUX" | "FILM" | "RADIATE" => {
                    let mut state = std::mem::take(&mut self.base);
                    let r = self.heat_block(b, &mut state, &mut touched);
                    self.base = state;
                    r?;
                }
                "AMPLITUDE" => self.amplitude(b)?,
                "PHYSICAL CONSTANTS" => self.physical_constants(b)?,
                "EQUATION" => self.equation(b)?,
                "INITIAL CONDITIONS" => self.initial_conditions(b)?,
                _ => self.keep(b),
            }
        }
        self.finish_materials()?;
        self.apply_transforms()?;
        self.apply_sections(&deferred, blocks)?;
        // Surfaces used by couplings become part of the Rigid / Interp elements.
        let used: BTreeSet<String> = deferred
            .iter()
            .filter(|b| b.keyword == "COUPLING")
            .filter_map(|b| b.param("SURFACE").map(str::to_ascii_uppercase))
            .collect();
        let surfaces: Vec<(String, usize)> =
            self.surfaces.iter().map(|(n, i)| (n.clone(), *i)).collect();
        let kept: Vec<String> = self
            .model
            .passthrough
            .iter()
            .map(|p| p.text.to_ascii_uppercase())
            .collect();
        for (name, index) in surfaces {
            let b = blocks[index];
            let consumed = used.contains(&name)
                && self.is_node_surface(b)
                && !kept.iter().any(|t| t.contains(&name));
            if !consumed {
                self.keep(b);
            }
        }
        Ok(())
    }

    fn is_node_surface(&self, b: &Block) -> bool {
        b.param("TYPE")
            .is_some_and(|t| t.eq_ignore_ascii_case("NODE"))
    }

    fn nodes(&mut self, b: &Block) -> Result<(), Error> {
        self.check_params(b, &["NSET"]);
        let mut ids = Vec::new();
        for ref d in b.lines() {
            let id = b.int(d, 0)?;
            if id == 0 {
                return Err(b.error_at(d, "node number 0 is not allowed"));
            }
            let xyz = [b.real(d, 1)?, b.real(d, 2)?, b.real(d, 3)?];
            if self
                .model
                .nodes
                .insert(
                    id,
                    Node {
                        id,
                        xyz,
                        ..Node::default()
                    },
                )
                .is_some()
            {
                self.warn(format!(
                    "line {}: node {id} is defined twice; the later definition is used",
                    d.line
                ));
            }
            ids.push(id);
        }
        if let Some(name) = b.param("NSET") {
            self.set_mut(name).nodes.extend(ids);
        }
        Ok(())
    }

    fn elements(&mut self, b: &Block) -> Result<(), Error> {
        use ElementKind::*;
        let kind_name = b.req_param("TYPE")?.to_ascii_uppercase();
        let (kind, count) = match kind_name.as_str() {
            "T3D2" => (Some(Rod), 2),
            "B31" | "B31R" => (Some(Bar), 2),
            "B32" | "B32R" => (Some(Bar), 3),
            "S3" => (Some(Tria3), 3),
            "S4" | "S4R" => (Some(Quad4), 4),
            "S6" => (Some(Tria6), 6),
            "S8" | "S8R" => (Some(Quad8), 8),
            "C3D4" => (Some(Tetra4), 4),
            "C3D10" | "C3D10T" => (Some(Tetra10), 10),
            "C3D6" => (Some(Penta6), 6),
            "C3D15" => (Some(Penta15), 15),
            "C3D8" | "C3D8R" | "C3D8I" => (Some(Hexa8), 8),
            "C3D20" | "C3D20R" => (Some(Hexa20), 20),
            "SPRINGA" | "SPRING2" => (Some(Spring), 2),
            "SPRING1" => (Some(Spring), 1),
            "MASS" => (Some(Mass), 1),
            "DCOUP3D" => (None, 1),
            _ => (None, 0),
        };
        self.check_params(b, &["TYPE", "ELSET"]);
        let mut ids = Vec::new();
        let mut lines = b.lines();
        while let Some(ref first) = lines.next() {
            let id = b.int(first, 0)?;
            if id == 0 {
                return Err(b.error_at(first, "element number 0 is not allowed"));
            }
            let mut nodes = Vec::new();
            for i in 1..first.fields.len() {
                nodes.push(b.int(first, i)?);
            }
            let mut continued = first.continued;
            while continued && (count == 0 || nodes.len() < count) {
                let Some(ref d) = lines.next() else { break };
                for i in 0..d.fields.len() {
                    nodes.push(b.int(d, i)?);
                }
                continued = d.continued;
            }
            if count != 0 && nodes.len() != count {
                return Err(b.error_at(
                    first,
                    format!(
                        "element {id} of type {kind_name} needs {count} nodes, found {}",
                        nodes.len()
                    ),
                ));
            }
            ids.push(id);
            if kind_name == "DCOUP3D" {
                self.dcoup.insert(id, nodes[0]);
                continue;
            }
            let Some(kind) = kind else {
                self.foreign_elements.insert(id);
                continue;
            };
            let nodes = match (kind, count) {
                (Bar, 3) => vec![nodes[0], nodes[2]],
                _ => order::to_nastran(kind, &nodes),
            };
            let extra = match kind {
                Spring => {
                    self.spring_types.insert(id, kind_name.clone());
                    ElementExtra::Spring {
                        dof_a: 0,
                        dof_b: 0,
                        k: None,
                        ge: 0.0,
                        s: 0.0,
                    }
                }
                Mass => ElementExtra::Mass {
                    cs: 0,
                    mass: 0.0,
                    offset: [0.0; 3],
                    inertia: [0.0; 6],
                },
                _ => ElementExtra::None,
            };
            if self
                .model
                .elements
                .insert(
                    id,
                    Element {
                        id,
                        kind,
                        pid: 0,
                        nodes,
                        extra,
                    },
                )
                .is_some()
            {
                self.warn(format!(
                    "line {}: element {id} is defined twice; the later definition is used",
                    first.line
                ));
            }
        }
        if count == 3 && kind == Some(Bar) && !ids.is_empty() {
            self.warn(format!(
                "{} {kind_name} element(s): the mid-side node is dropped (Bar has two nodes)",
                ids.len()
            ));
        }
        if kind.is_none() && kind_name != "DCOUP3D" {
            self.keep(b);
            self.warn(format!(
                "element type {kind_name} is not supported: {} element(s) kept as passthrough",
                ids.len()
            ));
        }
        if let Some(name) = b.param("ELSET") {
            self.set_mut(name).elements.extend(ids);
        }
        Ok(())
    }

    fn set_block(&mut self, b: &Block, nodes: bool) -> Result<(), Error> {
        let what = if nodes { "NSET" } else { "ELSET" };
        let name = b.req_param(what)?.to_string();
        self.check_params(b, &[what, "GENERATE"]);
        let mut ids = Vec::new();
        for ref d in b.lines() {
            if b.has("GENERATE") {
                let (start, stop) = (b.int(d, 0)?, b.int(d, 1)?);
                let step = if d.fields.get(2).is_some_and(|f| !f.is_empty()) {
                    b.int(d, 2)?
                } else {
                    1
                };
                if step == 0 || stop < start {
                    return Err(b.error_at(d, "invalid GENERATE range"));
                }
                self.budget
                    .charge(b, (((stop - start) / step) as usize).saturating_add(1))?;
                ids.extend((start..=stop).step_by(step as usize));
                continue;
            }
            for field in d.fields.iter().filter(|f| !f.is_empty()) {
                ids.extend(if nodes {
                    self.nodes_named(b, d, field)?
                } else {
                    self.elements_named(b, d, field)?
                });
            }
        }
        let set = self.set_mut(&name);
        if nodes {
            set.nodes.extend(ids);
        } else {
            set.elements.extend(ids);
        }
        Ok(())
    }

    fn material_data(&mut self, b: &Block, material: Option<&str>) -> Result<(), Error> {
        let Some(name) = material else {
            self.keep(b);
            return Ok(());
        };
        let key = name.to_ascii_uppercase();
        let tagged = format!("** SF-MATERIAL: {name}\n{}", b.text());
        let Some(mut m) = self.materials.remove(&key) else {
            return Ok(());
        };
        let kind = b.param("TYPE").map(deck::normalize).unwrap_or_default();
        let rows: Vec<DataLine> = b.lines().collect();
        let mut table_rows = rows.len();
        let mut unsupported = false;
        if let Some(first) = rows.first() {
            match b.keyword.as_str() {
                "ELASTIC" if matches!(kind.as_str(), "" | "ISO" | "ISOTROPIC") => {
                    self.check_params(b, &["TYPE"]);
                    m.iso = Some((b.real(first, 0)?, b.real(first, 1)?));
                }
                "ELASTIC" if kind == "ENGINEERING CONSTANTS" => {
                    self.check_params(b, &["TYPE"]);
                    let mut values = [0.0; 9];
                    let fields = rows
                        .iter()
                        .flat_map(|d| (0..d.fields.len()).map(move |i| (d, i)));
                    for (slot, (d, i)) in values.iter_mut().zip(fields) {
                        *slot = b.real(d, i)?;
                    }
                    m.ortho = Some(values);
                    m.line = first.line;
                    table_rows = rows.len().div_ceil(2);
                }
                "DENSITY" => m.rho = b.real(first, 0)?,
                "EXPANSION" if matches!(kind.as_str(), "" | "ISO" | "ORTHO") => {
                    self.check_params(b, &["TYPE", "ZERO"]);
                    m.alpha = if kind == "ORTHO" {
                        [b.real(first, 0)?, b.real(first, 1)?, b.real(first, 2)?]
                    } else {
                        [b.real(first, 0)?; 3]
                    };
                    if let Some(z) = b.param("ZERO") {
                        m.tref = deck::parse_real(z)
                            .ok_or_else(|| b.error("ZERO should be a number"))?;
                    }
                }
                "CONDUCTIVITY" if matches!(kind.as_str(), "" | "ISO") => {
                    m.conductivity = Some(b.real(first, 0)?)
                }
                "SPECIFIC HEAT" => m.specific_heat = Some(b.real(first, 0)?),
                _ => unsupported = true,
            }
        }
        if unsupported {
            self.keep_text(&b.keyword, tagged);
        } else if table_rows > 1 {
            self.warn(format!(
                "material {name}: *{} depends on temperature; only the first row is used",
                b.keyword
            ));
        }
        self.materials.insert(key, m);
        Ok(())
    }

    fn finish_materials(&mut self) -> Result<(), Error> {
        for m in self.materials.values() {
            if let Some([e1, _, e3, _, nu13, ..]) = m.ortho {
                if e1 != 0.0 && !(nu13 * e3 / e1).is_finite() {
                    return Err(Error::Parse {
                        file: None,
                        line: m.line,
                        keyword: "ELASTIC".into(),
                        message: format!(
                            "material {}: the constants are too large: nu31 overflows",
                            m.title
                        ),
                    });
                }
            }
            let data = match m.ortho {
                Some([e1, e2, e3, nu12, nu13, nu23, g12, g13, g23]) => {
                    MaterialData::Orthotropic3d {
                        e: [e1, e2, e3],
                        nu: [nu12, nu23, if e1 != 0.0 { nu13 * e3 / e1 } else { 0.0 }],
                        g: [g12, g23, g13],
                        rho: m.rho,
                        alpha: m.alpha,
                        tref: m.tref,
                        ge: 0.0,
                    }
                }
                None => MaterialData::Isotropic {
                    e: m.iso.map(|v| v.0),
                    g: None,
                    nu: m.iso.map(|v| v.1),
                    rho: m.rho,
                    alpha: m.alpha[0],
                    tref: m.tref,
                    ge: 0.0,
                    allowables: [0.0; 3],
                },
            };
            let thermal =
                (m.conductivity.is_some() || m.specific_heat.is_some()).then(|| Thermal {
                    conductivity: m.conductivity.unwrap_or(0.0),
                    specific_heat: m.specific_heat.unwrap_or(0.0),
                });
            self.model.materials.insert(
                m.id,
                Material {
                    id: m.id,
                    title: m.title.clone(),
                    data,
                    plastic: Vec::new(),
                    thermal,
                },
            );
        }
        Ok(())
    }

    /// Adds a coordinate system, reusing an identical one.
    fn coord_system(
        &mut self,
        preferred: Option<Id>,
        title: String,
        kind: CoordKind,
        a: V3,
        b: V3,
        origin: Option<V3>,
    ) -> Option<Id> {
        let (origin, z_point, xz_point) = match kind {
            CoordKind::Rectangular => {
                let o = origin.unwrap_or([0.0; 3]);
                let x = order::unit(order::sub(a, o))?;
                let z = order::unit(order::cross(x, order::sub(b, o)))?;
                (o, order::add(o, z), order::add(o, x))
            }
            _ => {
                let axis = order::unit(order::sub(b, a))?;
                let helper = if axis[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                };
                let x = order::unit(order::sub(
                    helper,
                    order::scale(axis, order::dot(helper, axis)),
                ))?;
                (a, b, order::add(a, x))
            }
        };
        let points = [origin, z_point, xz_point].concat();
        if !points.iter().all(|v| v.is_finite()) {
            return None;
        }
        let mut key = [0.0; 9];
        key.copy_from_slice(&points);
        let same = self.systems.entry((kind as u8, bits(key))).or_default();
        let found = match preferred {
            Some(p) => same.binary_search(&p).ok().map(|_| p),
            None => same.first().copied(),
        };
        if found.is_some() {
            return found;
        }
        let id = free_id(&self.model.coord_systems, preferred);
        if let Err(at) = same.binary_search(&id) {
            same.insert(at, id);
        }
        let cs = CoordSys {
            id,
            title,
            kind,
            ref_cs: 0,
            origin,
            z_point,
            xz_point,
        };
        self.model.coord_systems.insert(id, cs);
        Some(id)
    }

    fn triples(&self, b: &Block) -> Result<(V3, V3, Option<V3>), Error> {
        let d = &b
            .lines()
            .next()
            .ok_or_else(|| b.error("a data line with two points is required"))?;
        let t = |i: usize| -> Result<V3, Error> {
            Ok([b.real(d, i)?, b.real(d, i + 1)?, b.real(d, i + 2)?])
        };
        let c = if d.fields.len() > 6 {
            Some(t(6)?)
        } else {
            None
        };
        Ok((t(0)?, t(3)?, c))
    }

    fn orientation(&mut self, b: &Block) -> Result<(), Error> {
        let name = b.req_param("NAME")?.to_string();
        let system = b.param("SYSTEM").map(deck::normalize).unwrap_or_default();
        let kind = if system.starts_with('C') {
            CoordKind::Cylindrical
        } else {
            CoordKind::Rectangular
        };
        self.check_params(b, &["NAME", "SYSTEM"]);
        if system.starts_with('S') || b.lines().count() > 1 {
            self.warn(format!(
                "orientation {name}: spherical systems and extra rotations are not supported"
            ));
            self.keep(b);
            return Ok(());
        }
        let (a, c2, origin) = self.triples(b)?;
        let key = name.to_ascii_uppercase();
        if key.starts_with("SF_A") {
            self.orientations.insert(key, Orientation::Angle(a));
            return Ok(());
        }
        let id = self
            .coord_system(id_in_name(&name, "CS"), name.clone(), kind, a, c2, origin)
            .ok_or_else(|| b.error("the orientation points are degenerate"))?;
        self.orientations.insert(key, Orientation::Cs(id));
        Ok(())
    }

    fn transform(&mut self, b: &Block) -> Result<(), Error> {
        let nset = b.req_param("NSET")?.to_string();
        let kind = if b
            .param("TYPE")
            .is_some_and(|t| t.trim().to_ascii_uppercase().starts_with('C'))
        {
            CoordKind::Cylindrical
        } else {
            CoordKind::Rectangular
        };
        self.check_params(b, &["NSET", "TYPE"]);
        let (a, c, _) = self.triples(b)?;
        let preferred = id_in_name(&nset, "SF_TR");
        let id = self
            .coord_system(preferred, format!("TRANSFORM {nset}"), kind, a, c, None)
            .ok_or_else(|| b.error("the transform points are degenerate"))?;
        self.transforms
            .push((nset.to_ascii_uppercase(), id, b.line));
        Ok(())
    }

    fn apply_transforms(&mut self) -> Result<(), Error> {
        for (nset, cs, line) in std::mem::take(&mut self.transforms) {
            let Some(set) = self.sets.get(&nset) else {
                self.warn(format!("*TRANSFORM refers to the unknown node set {nset}"));
                continue;
            };
            if self.budget.left.get() < set.nodes.len() {
                return Err(Error::Parse {
                    file: None,
                    line,
                    keyword: "TRANSFORM".into(),
                    message: format!(
                        "the deck generates more than {} entries (ReadOptions::max_generated)",
                        self.budget.limit
                    ),
                });
            }
            self.budget
                .left
                .set(self.budget.left.get() - set.nodes.len());
            for id in &set.nodes {
                if let Some(n) = self.model.nodes.get_mut(id) {
                    n.out_cs = cs;
                }
            }
        }
        Ok(())
    }

    fn equation(&mut self, b: &Block) -> Result<(), Error> {
        self.check_params(b, &[]);
        let mut lines = b.lines();
        while let Some(ref head) = lines.next() {
            let count = b.int(head, 0)? as usize;
            let mut terms = Vec::new();
            while terms.len() < count {
                let d = &lines.next().ok_or_else(|| {
                    b.error_at(head, "the equation has fewer terms than announced")
                })?;
                for t in (0..d.fields.len()).step_by(3) {
                    let dof = b.int(d, t + 1)?;
                    if !(1..=6).contains(&dof) {
                        return Err(b.error_at(
                            d,
                            format!("degree of freedom {dof} is not supported in an equation"),
                        ));
                    }
                    terms.push((b.int(d, t)?, dof as u8, b.real(d, t + 2)?));
                }
            }
            self.equations.push(Equation { terms });
        }
        Ok(())
    }

    fn initial_conditions(&mut self, b: &Block) -> Result<(), Error> {
        if b.param("TYPE")
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("VELOCITY"))
        {
            // Only one velocity of every node can be held.
            let mut velocity = [0.0; 3];
            let mut whole = b.params.len() == 1;
            for ref d in b.lines() {
                let dof = b.int(d, 1)?;
                if d.fields[0].eq_ignore_ascii_case("SF_NALL") && (1..=3).contains(&dof) {
                    velocity[dof as usize - 1] = b.real(d, 2)?;
                } else {
                    whole = false;
                }
            }
            if whole && self.initial_velocity.is_none() {
                self.initial_velocity = Some(velocity);
            } else {
                self.keep(b);
            }
            return Ok(());
        }
        if !b
            .param("TYPE")
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("TEMPERATURE"))
        {
            self.keep(b);
            return Ok(());
        }
        self.check_params(b, &["TYPE"]);
        for ref d in b.lines() {
            let t = b.real(d, 1)?;
            for n in self.nodes_named(b, d, d.fields[0])? {
                self.initial_temps.insert(n, t);
            }
        }
        Ok(())
    }

    fn finish(&mut self) {
        let idle: Vec<String> = self
            .amplitudes
            .iter()
            .filter(|(name, _)| !self.functions.contains_key(*name))
            .map(|(_, a)| a.2.clone())
            .collect();
        for text in idle {
            self.keep_text("AMPLITUDE", text);
        }
        let used: BTreeSet<Id> = self
            .model
            .elements
            .values()
            .flat_map(|e| e.nodes.iter().copied())
            .collect();
        // Helper nodes written for rotation nodes and B32 mid nodes.
        for name in ["SF_ROT", "SF_MID"] {
            if let Some(set) = self.sets.get(name) {
                for id in set.nodes.iter().filter(|id| !used.contains(id)) {
                    self.model.nodes.remove(id);
                }
            }
        }
        let missing = used
            .iter()
            .filter(|id| !self.model.nodes.contains_key(id))
            .count();
        if missing > 0 {
            self.warn(format!(
                "{missing} node(s) used by elements are not defined"
            ));
        }
        let loose = self
            .model
            .elements
            .values()
            .filter(|e| {
                e.pid == 0
                    && !matches!(
                        e.kind,
                        ElementKind::Mass | ElementKind::Rigid | ElementKind::Interp
                    )
            })
            .count();
        if loose > 0 {
            self.warn(format!(
                "{loose} element(s) have no section and therefore no property"
            ));
        }
        let mut dropped = 0;
        for key in std::mem::take(&mut self.set_order) {
            let Some(set) = self.sets.remove(&key) else {
                continue;
            };
            if key.starts_with("SF_") {
                continue;
            }
            let nodes: BTreeSet<Id> = set
                .nodes
                .iter()
                .copied()
                .filter(|n| self.model.nodes.contains_key(n))
                .collect();
            let elements: BTreeSet<Id> = set
                .elements
                .iter()
                .copied()
                .filter(|e| self.model.elements.contains_key(e))
                .collect();
            dropped += set.nodes.len() - nodes.len() + set.elements.len() - elements.len();
            let id = self.model.groups.len() as Id + 1;
            self.model.groups.insert(
                id,
                Group {
                    id,
                    title: set.title,
                    nodes,
                    elements,
                },
            );
        }
        if dropped > 0 {
            self.warn(format!("{dropped} set member(s) refer to entities that were not imported; left out of the groups"));
        }
        for (keyword, n) in std::mem::take(&mut self.unknown) {
            self.warn(format!(
                "*{keyword}: not understood, {n} block(s) kept as passthrough"
            ));
        }
        for (what, n) in std::mem::take(&mut self.ignored) {
            self.warn(format!("{what} ignored ({n} time(s))"));
        }
    }
}
