//! Deck import and export and result loading. Everything except [`start_job`]
//! and [`poll_job`] works on plain data, so it can be tested without a window.

use crate::log::Level;
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use sf_calculix::{BarType, Hexa20Type, Hexa8Type, Quad4Type, Quad8Type, RigidStyle, Tetra10Type};
use sf_model::validate::Severity;
use sf_model::{Dialect, Id, Location, Model, Passthrough, Results};
use sf_nastran::{FieldFormat, Flavor};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::sync::mpsc;

/// Lines for the Messages pane.
pub type Messages = Vec<(Level, String)>;

/// Most validation findings written to the log; the count of the rest is given.
const MOST_FINDINGS: usize = 200;

/// Starts a message line that quotes the deck: shown, but kept out of files.
const VERBATIM: &str = "    | ";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Nastran,
    CalculiX,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Format::Nastran => "Nastran bulk data",
            Format::CalculiX => "CalculiX / Abaqus input",
        }
    }
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Format::Nastran => &["bdf", "dat", "nas"],
            Format::CalculiX => &["inp"],
        }
    }
    fn dialect(self) -> Dialect {
        match self {
            Format::Nastran => Dialect::Nastran,
            Format::CalculiX => Dialect::CalculiX,
        }
    }
}

/// What a file is, judged by its extension (and, for `.dat`, its content).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileType {
    Model,
    Deck(Format),
    Results,
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn file_type(path: &Path) -> FileType {
    match extension(path).as_str() {
        "bdf" | "nas" => FileType::Deck(Format::Nastran),
        "inp" => FileType::Deck(Format::CalculiX),
        "f06" | "frd" => FileType::Results,
        "dat" if holds_calculix_tables(path) => FileType::Results,
        "dat" => FileType::Deck(Format::Nastran),
        _ => FileType::Model,
    }
}

/// `.dat` is both a Nastran deck and CalculiX's printed results.
fn holds_calculix_tables(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    sf_frd::read_dat(&String::from_utf8_lossy(&bytes)).is_ok_and(|d| {
        !(d.displacements.is_empty()
            && d.forces.is_empty()
            && d.stresses.is_empty()
            && d.eigenfrequencies.is_empty()
            && d.buckling_factors.is_empty())
    })
}

pub struct DeckImport {
    pub model: Model,
    pub log: Messages,
}

/// Reads a deck and describes what was read.
pub fn import_deck(path: &Path, format: Format) -> Result<DeckImport, String> {
    let (model, warnings) = match format {
        Format::Nastran => sf_nastran::read_bdf_file(path)
            .map(|i| (i.model, i.warnings))
            .map_err(|e| e.to_string())?,
        Format::CalculiX => sf_calculix::read_inp_file(path)
            .map(|i| (i.model, i.warnings))
            .map_err(|e| e.to_string())?,
    };
    if model == Model::default() {
        return Err("the file holds nothing that could be read".into());
    }
    let mut log: Messages = vec![(
        Level::Info,
        format!("Importing {} ({}).", path.display(), format.label()),
    )];
    log.extend(
        warnings
            .into_iter()
            .map(|w| (Level::Warning, format!("Import: {w}"))),
    );
    log.extend(passthrough_report(&model));
    log.extend(findings(&model));
    // Several short lines, so none runs off the Messages pane.
    let [mesh, kinds, data, sets] = counts(&model);
    log.push((
        Level::Info,
        format!("Imported {}: {mesh}.", file_name(path)),
    ));
    log.extend([kinds, data, sets].map(|line| (Level::Info, format!("    {line}."))));
    Ok(DeckImport { model, log })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Entity counts in four lines: mesh, element types, definitions, sets.
fn counts(m: &Model) -> [String; 4] {
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for e in m.elements.values() {
        *kinds
            .entry(crate::entity::element_kind_name(e.kind))
            .or_default() += 1;
    }
    let kinds: Vec<String> = kinds.into_iter().map(|(k, n)| format!("{k} {n}")).collect();
    let kinds = if kinds.is_empty() {
        "no elements".to_string()
    } else {
        kinds.join(", ")
    };
    let loads: usize = m.load_sets.values().map(|s| s.loads.len()).sum();
    let spcs: usize = m.constraint_sets.values().map(|s| s.spcs.len()).sum();
    let equations: usize = m.constraint_sets.values().map(|s| s.equations.len()).sum();
    let mesh = format!("{} nodes, {} elements", m.nodes.len(), m.elements.len());
    let data = format!(
        "{} coordinate systems, {} materials, {} properties, {} groups, {} analyses",
        m.coord_systems.len(),
        m.materials.len(),
        m.properties.len(),
        m.groups.len(),
        m.analyses.len(),
    );
    let sets = format!(
        "{} load sets ({loads} loads), {} combinations, {} constraint sets ({spcs} SPCs, {equations} equations)",
        m.load_sets.len(),
        m.load_combinations.len(),
        m.constraint_sets.len(),
    );
    [mesh, kinds, data, sets]
}

/// The card or keyword a block of kept text starts with.
fn card_name(p: &Passthrough) -> String {
    let comment = |l: &&str| match p.dialect {
        Dialect::Nastran => l.starts_with('$'),
        Dialect::CalculiX => l.starts_with("**"),
    };
    let line = p
        .text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !comment(l))
        .unwrap_or("");
    let name = match p.dialect {
        Dialect::Nastran => line
            .split([',', ' ', '\t', '=', '('])
            .next()
            .unwrap_or("")
            .trim_end_matches('*'),
        Dialect::CalculiX => line.split(',').next().unwrap_or("").trim(),
    };
    if name.is_empty() {
        "comment".into()
    } else {
        name.to_ascii_uppercase()
    }
}

/// Kept deck text by card name, and the deck control lines kept on analyses.
fn passthrough_report(m: &Model) -> Messages {
    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    for p in &m.passthrough {
        *names.entry(card_name(p)).or_default() += 1;
    }
    let mut out = Messages::new();
    if !names.is_empty() {
        let list: Vec<String> = names.iter().map(|(n, c)| format!("{n} x{c}")).collect();
        out.push((
            Level::Warning,
            format!(
                "Import: kept as text, written back on export to the same format: {}.",
                list.join(", ")
            ),
        ));
    }
    for a in m.analyses.values() {
        if !a.extra_lines.is_empty() {
            out.push((
                Level::Info,
                format!(
                    "Import: {} deck line(s) kept verbatim on analysis {}:",
                    a.extra_lines.len(),
                    a.id
                ),
            ));
            out.extend(
                a.extra_lines
                    .iter()
                    .map(|l| (Level::Info, format!("{VERBATIM}{l}"))),
            );
        }
    }
    out
}

fn findings(m: &Model) -> Messages {
    let issues = sf_model::validate::validate(m);
    let mut out: Messages = issues
        .iter()
        .take(MOST_FINDINGS)
        .map(|i| {
            let level = match i.severity {
                Severity::Error => Level::Error,
                Severity::Warning => Level::Warning,
            };
            (level, format!("Check: {}: {}", i.entity, i.message))
        })
        .collect();
    if issues.len() > MOST_FINDINGS {
        out.push((
            Level::Warning,
            format!(
                "Check: {} more findings not listed.",
                issues.len() - MOST_FINDINGS
            ),
        ));
    }
    out
}

/// Reads an F06, FRD or DAT file and checks that it belongs to `model`.
pub fn load_results(path: &Path, model: &Model) -> Result<(Results, Messages), String> {
    if model.nodes.is_empty() {
        return Err(
            "the model has no nodes; open or import the model the results belong to first".into(),
        );
    }
    let (results, warnings) = if extension(path) == "f06" {
        sf_f06::read_f06_file(path, Some(model)).map_err(|e| e.to_string())?
    } else {
        if !path.is_file() {
            return Err("the file does not exist".into());
        }
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let job = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        sf_frd::read_job(dir, &job, Some(model)).map_err(|e| e.to_string())?
    };
    let mut log: Messages = warnings
        .into_iter()
        .map(|w| (Level::Warning, format!("Results: {w}")))
        .collect();

    let (mut nodes, mut elements) = (BTreeSet::<Id>::new(), BTreeSet::<Id>::new());
    for v in results.sets.iter().flat_map(|s| &s.vectors) {
        match v.location {
            Location::Node => nodes.extend(&v.ids),
            Location::Element => elements.extend(&v.ids),
        }
    }
    let known_nodes = nodes.iter().filter(|i| model.nodes.contains_key(i)).count();
    let known_elements = elements
        .iter()
        .filter(|i| model.elements.contains_key(i))
        .count();
    if results.sets.is_empty() {
        return Err(with_warnings("the file holds no result sets", &log));
    }
    if known_nodes == 0 && known_elements == 0 {
        return Err(with_warnings("no node or element id in the results exists in this model; they belong to another model", &log));
    }
    for (what, known, all) in [
        ("node", known_nodes, nodes.len()),
        ("element", known_elements, elements.len()),
    ] {
        if known < all {
            log.push((
                Level::Warning,
                format!(
                    "Results: {} {what} id(s) are not in the model.",
                    all - known
                ),
            ));
        }
    }
    let vectors: usize = results.sets.iter().map(|s| s.vectors.len()).sum();
    log.push((
        Level::Info,
        format!(
            "Loaded results from {}: {} output set(s), {vectors} vectors.",
            file_name(path),
            results.sets.len()
        ),
    ));
    Ok((results, log))
}

fn with_warnings(why: &str, log: &Messages) -> String {
    let mut s = why.to_string();
    for (_, w) in log {
        s.push_str("; ");
        s.push_str(w);
    }
    s
}

// ------------------------------------------------------------------ export

#[derive(Serialize, Deserialize)]
#[serde(remote = "FieldFormat")]
enum FieldDef {
    Small,
    Large,
    Free,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Flavor")]
enum FlavorDef {
    Mystran,
    Nastran95,
    Msc,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Quad4Type")]
enum Quad4Def {
    S4,
    S4R,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Quad8Type")]
enum Quad8Def {
    S8,
    S8R,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Hexa8Type")]
enum Hexa8Def {
    C3D8,
    C3D8R,
    C3D8I,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Hexa20Type")]
enum Hexa20Def {
    C3D20,
    C3D20R,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "Tetra10Type")]
enum Tetra10Def {
    C3D10,
    C3D10T,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "BarType")]
enum BarDef {
    B31,
    B31R,
    B32,
    B32R,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "RigidStyle")]
enum RigidDef {
    RigidBody,
    Kinematic,
}

/// The Nastran writer's choices, as remembered in the settings.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NastranExport {
    #[serde(with = "FieldDef")]
    pub field: FieldFormat,
    #[serde(with = "FlavorDef")]
    pub flavor: Flavor,
    pub auto_large: bool,
    pub output_options: String,
    pub comments: bool,
    pub nastran95_time: u32,
    pub mystran_solid_in: Option<u32>,
    pub mystran_solid_isop: Option<String>,
}

impl Default for NastranExport {
    fn default() -> Self {
        let o = sf_nastran::Options::default();
        NastranExport {
            field: o.field,
            flavor: o.flavor,
            auto_large: o.auto_large,
            output_options: o.output_options,
            comments: o.comments,
            nastran95_time: o.nastran95_time,
            mystran_solid_in: o.mystran_solid_in,
            mystran_solid_isop: o.mystran_solid_isop,
        }
    }
}

impl NastranExport {
    pub fn options(&self) -> sf_nastran::Options {
        sf_nastran::Options {
            field: self.field,
            flavor: self.flavor,
            auto_large: self.auto_large,
            output_options: self.output_options.clone(),
            comments: self.comments,
            nastran95_time: self.nastran95_time,
            mystran_solid_in: self.mystran_solid_in,
            mystran_solid_isop: self.mystran_solid_isop.clone(),
        }
    }
}

/// The CalculiX writer's choices, as remembered in the settings.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CalculixExport {
    #[serde(with = "Quad4Def")]
    pub quad4: Quad4Type,
    #[serde(with = "Quad8Def")]
    pub quad8: Quad8Type,
    #[serde(with = "Hexa8Def")]
    pub hexa8: Hexa8Type,
    #[serde(with = "Hexa20Def")]
    pub hexa20: Hexa20Type,
    #[serde(with = "Tetra10Def")]
    pub tetra10: Tetra10Type,
    #[serde(with = "BarDef")]
    pub bar: BarType,
    #[serde(with = "RigidDef")]
    pub rigid: RigidStyle,
    pub precision: Option<usize>,
    pub write_groups: bool,
    pub print_dat: bool,
}

impl Default for CalculixExport {
    fn default() -> Self {
        let o = sf_calculix::Options::default();
        CalculixExport {
            quad4: o.quad4,
            quad8: o.quad8,
            hexa8: o.hexa8,
            hexa20: o.hexa20,
            tetra10: o.tetra10,
            bar: o.bar,
            rigid: o.rigid,
            precision: o.precision,
            write_groups: o.write_groups,
            print_dat: o.print_dat,
        }
    }
}

impl CalculixExport {
    pub fn options(&self) -> sf_calculix::Options {
        sf_calculix::Options {
            quad4: self.quad4,
            quad8: self.quad8,
            hexa8: self.hexa8,
            hexa20: self.hexa20,
            tetra10: self.tetra10,
            bar: self.bar,
            rigid: self.rigid,
            precision: self.precision,
            write_groups: self.write_groups,
            print_dat: self.print_dat,
            mode_frequencies: Vec::new(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    pub nastran: NastranExport,
    pub calculix: CalculixExport,
    /// Whether the export dialog starts with an analysis selected.
    pub include_analysis: bool,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            nastran: NastranExport::default(),
            calculix: CalculixExport::default(),
            include_analysis: true,
        }
    }
}

/// Kept text blocks that will and will not be written in `format`.
pub fn passthrough_split(m: &Model, format: Format) -> (usize, usize) {
    let same = m
        .passthrough
        .iter()
        .filter(|p| p.dialect == format.dialect())
        .count();
    (same, m.passthrough.len() - same)
}

/// The deck of an analysis written for its own solver: the same text as the
/// Analysis Manager previews and a job runs, solution choices included.
/// `None` when the format is not that solver's.
fn solver_deck(
    model: &Model,
    analysis: Id,
    format: Format,
    settings: &ExportSettings,
) -> Result<Option<(String, Vec<String>)>, String> {
    let Some(a) = model.analyses.get(&analysis) else {
        return Ok(None);
    };
    let Some(solver) = sf_solve::Registry::builtin().get(&a.solver) else {
        return Ok(None);
    };
    let other_flavor =
        format == Format::Nastran && settings.nastran.flavor != sf_nastran::Flavor::Mystran;
    if solver.def().dialect != format.dialect() || other_flavor {
        return Ok(None);
    }
    let mut calculix = settings.calculix.options();
    calculix.print_dat = true;
    // The dialog fills an open choice with the user's preference; without one
    // the mesh is exported as it is.
    let mut solution = a.solution.clone();
    solution.quadratic_shells.get_or_insert(false);
    let job = sf_solve::JobSettings {
        solution,
        nastran: settings.nastran.options(),
        calculix,
        ..sf_solve::JobSettings::default()
    };
    let (model, notes) = crate::connect::prepared(model, &a.solver);
    sf_solve::deck_for(solver.as_ref(), &model, a, &job)
        .map(|(deck, _)| Some((deck.text, deck.warnings.into_iter().chain(notes).collect())))
        .map_err(|e| e.to_string())
}

/// The deck text and what the writer could not express.
pub fn deck_text(
    model: &Model,
    analysis: Option<Id>,
    format: Format,
    settings: &ExportSettings,
) -> Result<(String, Vec<String>), String> {
    if let Some(id) = analysis {
        if let Some(deck) = solver_deck(model, id, format, settings)? {
            return Ok(deck);
        }
    }
    let analysis = match analysis {
        Some(id) => Some(
            model
                .analyses
                .get(&id)
                .ok_or_else(|| format!("analysis {id} does not exist"))?,
        ),
        None => None,
    };
    // Lines a Nastran import tagged as executive or case control mean nothing in
    // a CalculiX deck, where they would be read as data. They are left out, by name.
    let mut left_out = Vec::new();
    let without_control;
    let analysis = match (analysis, format) {
        (Some(a), Format::CalculiX) => {
            let mut a = a.clone();
            a.extra_lines.retain(|l| {
                let control = l.starts_with("EXEC:") || l.starts_with("CASE:");
                if control {
                    left_out.push(format!(
                        "Nastran control line not written to a CalculiX deck: {l}"
                    ));
                }
                !control
            });
            without_control = a;
            Some(&without_control)
        }
        (a, _) => a,
    };
    let dialect = if format == Format::CalculiX {
        "calculix"
    } else {
        "nastran"
    };
    let (model, notes) = crate::connect::prepared(model, dialect);
    left_out.extend(notes);
    let model = model.as_ref();
    match format {
        Format::Nastran => {
            sf_nastran::write_bdf_with_warnings(model, analysis, &settings.nastran.options())
                .map(|w| (w.text, left_out.into_iter().chain(w.warnings).collect()))
                .map_err(|e| e.to_string())
        }
        Format::CalculiX => sf_calculix::write_inp(model, analysis, &settings.calculix.options())
            .map(|w| (w.text, left_out.into_iter().chain(w.warnings).collect()))
            .map_err(|e| e.to_string()),
    }
}

/// Writes a deck through a temporary file, so a failure leaves no half file.
pub fn export(
    path: &Path,
    model: &Model,
    analysis: Option<Id>,
    format: Format,
    settings: &ExportSettings,
) -> Result<Messages, String> {
    let (text, warnings) = deck_text(model, analysis, format, settings)?;
    crate::safeio::write_atomic(path, text.as_bytes())?;
    let mut log: Messages = warnings
        .into_iter()
        .map(|w| (Level::Warning, format!("Export: {w}")))
        .collect();
    let what = analysis.map_or_else(|| "no analysis".to_string(), |id| format!("analysis {id}"));
    log.push((
        Level::Info,
        format!("Exported {} ({}, {what}).", path.display(), format.label()),
    ));
    Ok(log)
}

// ------------------------------------------------------- background reading

/// What a finished job does to the application.
pub type Finish = Box<dyn FnOnce(&mut AppState) + Send>;

pub struct Job {
    pub label: String,
    done: mpsc::Receiver<Finish>,
}

/// Runs `work` on its own thread when the window is up, at once otherwise
/// (start-up, picture runs, tests).
pub fn start_job(s: &mut AppState, label: String, work: impl FnOnce() -> Finish + Send + 'static) {
    if !s.background {
        work()(s);
        return;
    }
    let (send, done) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("file-read".into())
        .spawn(move || {
            // The receiver is gone only if the window closed meanwhile.
            let _ = send.send(work());
        });
    match spawned {
        Ok(_) => s.job = Some(Job { label, done }),
        Err(e) => s
            .log
            .error(format!("{label} failed: cannot start a thread: {e}")),
    }
}

/// Applies the result of a finished job. Call once per frame.
pub fn poll_job(s: &mut AppState) {
    let Some(job) = s.job.take() else { return };
    match job.done.try_recv() {
        Ok(finish) => finish(s),
        Err(mpsc::TryRecvError::Empty) => s.job = Some(job),
        Err(mpsc::TryRecvError::Disconnected) => {
            s.log.error(format!("{} failed unexpectedly.", job.label))
        }
    }
}

pub fn log_all(s: &mut AppState, messages: Messages) {
    for (level, text) in messages {
        if text.starts_with(VERBATIM) {
            s.log.content(text);
        } else {
            s.log.push(level, text);
        }
    }
}

#[cfg(test)]
#[path = "interop_tests.rs"]
mod tests;
