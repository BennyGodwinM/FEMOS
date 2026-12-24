//! Neutral model to a NASTRAN-95 deck. Section numbers refer to the NASTRAN-95
//! user's manual, `um/*.TXT` in the NASA source (bulk data: um/BULK.TXT §2.4.2).

use std::collections::{BTreeMap, BTreeSet};

use sf_model::validate::EntityKind;
use sf_model::{
    Analysis, AnalysisKind, Dialect, Element, ElementExtra, ElementKind, Id, Load, MaterialAngle,
    MaterialData, Model, Orient, PropertyData, Subcase,
};

use crate::card::{dofs, nonzero, Cards, F};
use crate::Error;

mod dynamic;
mod heat;

/// Element kinds NASTRAN-95 has no element for, with the reason.
pub const UNSUPPORTED_ELEMENTS: &[(ElementKind, &str)] = &[
    (
        ElementKind::Beam,
        "NASTRAN-95 has no CBEAM (um/BULK.TXT §2.4.2)",
    ),
    (
        ElementKind::Bush,
        "NASTRAN-95 has no CBUSH (um/BULK.TXT §2.4.2)",
    ),
    (
        ElementKind::Tria6,
        "NASTRAN-95 has no 6-node shell equal to CTRIA6 (CTRIM6 is a membrane)",
    ),
    (
        ElementKind::Quad8,
        "NASTRAN-95 has no 8-node quadrilateral shell",
    ),
    (
        ElementKind::Tetra10,
        "NASTRAN-95 has no 10-node tetrahedron (CTETRA has 4 nodes)",
    ),
    (
        ElementKind::Penta15,
        "NASTRAN-95 has no 15-node wedge (CWEDGE has 6 nodes)",
    ),
];

/// Extraction methods written for a normal modes analysis (EIGR).
const MODE_METHODS: &[&str] = &["FEER", "INV", "DET", "GIV", "MGIV"];
/// Extraction methods written for buckling (EIGB). INV and DET need an
/// eigenvalue range, which the neutral model does not carry.
const BUCKLING_METHODS: &[&str] = &["FEER"];

/// The eigenvalue methods the writer accepts for this kind of analysis.
pub fn eigen_methods(kind: &AnalysisKind) -> &'static [&'static str] {
    match kind {
        AnalysisKind::Modes { .. } => MODE_METHODS,
        AnalysisKind::Buckling { .. } => BUCKLING_METHODS,
        _ => &[],
    }
}

/// Bulk cards kept from an imported deck that are written through: cards of
/// NASTRAN-95 the neutral model has no entity for (um/BULK.TXT §2.4.2).
const KEPT_CARDS: &[&str] = &[
    "ASET", "ASET1", "DMI", "DMIG", "EPOINT", "OMIT", "OMIT1", "PARAM", "PLOTEL", "SEQGP",
    "SPOINT", "SUPORT", "TABLED1", "TABLEM1",
];

/// Case control lines taken from the analysis as they are (um/CASE.TXT).
const KEPT_CASE: &[&str] = &["ECHO", "LABEL", "LINE", "MAXLINES"];

/// Longest case control value: column 72 minus the keyword.
const TITLE_WIDTH: usize = 60;

/// Choices of the writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// `TIME` executive statement, CPU minutes (um/EXEC.TXT).
    pub time_minutes: u32,
    /// Write `PARAM AUTOSPC 1`. NASTRAN-95 leaves it off by default
    /// (um/BULK.TXT, PARAM), and shells and solids are then singular in the
    /// components they have no stiffness in.
    pub autospc: bool,
    /// `PARAM COUPMASS 1`: coupled mass for bars, rods and plates.
    pub coupled_mass: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            time_minutes: 60,
            autospc: true,
            coupled_mass: false,
        }
    }
}

/// A written deck.
#[derive(Clone, Debug)]
pub struct Written {
    pub text: String,
    pub warnings: Vec<String>,
}

/// Why a model cannot be written, and what it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub message: String,
    pub entity: Option<(EntityKind, Id)>,
}

/// Everything that stops this model and analysis being written. Empty means
/// [`write_deck`] succeeds, apart from numbers that do not fit a field.
pub fn refusals(model: &Model, analysis: &Analysis) -> Vec<Refusal> {
    let (expanded, _) = model.expand_geometry();
    match Deck::new(&expanded, analysis, &Options::default()).build() {
        Ok(deck) => deck.refused,
        Err(e) => vec![Refusal {
            message: e.to_string(),
            entity: None,
        }],
    }
}

/// Writes the deck of one analysis.
pub fn write_deck(model: &Model, analysis: &Analysis, options: &Options) -> Result<Written, Error> {
    // Loads and constraints on geometry become ones on nodes and elements.
    let (expanded, notes) = model.expand_geometry();
    let mut deck = Deck::new(&expanded, analysis, options);
    deck.warnings.extend(notes);
    let deck = deck.build()?;
    if let Some(first) = deck.refused.first() {
        let more = match deck.refused.len() - 1 {
            0 => String::new(),
            n => format!(" (and {n} more)"),
        };
        return Err(Error::Write(format!("{}{more}", first.message)));
    }
    let mut warnings = deck.warnings;
    if deck.cards.rounded > 0 {
        warnings.push(format!(
            "{} real value(s) lost precision beyond 1e-5 in 8-column fields",
            deck.cards.rounded
        ));
    }
    let mut seen = BTreeSet::new();
    warnings.retain(|w| seen.insert(w.clone()));
    Ok(Written {
        text: deck.cards.out,
        warnings,
    })
}

struct Deck<'a> {
    model: &'a Model,
    analysis: &'a Analysis,
    options: &'a Options,
    cards: Cards,
    warnings: Vec<String>,
    refused: Vec<Refusal>,
}

/// ASCII, single line, cut to `width`.
fn plain(s: &str, width: usize) -> String {
    s.chars()
        .map(|c| match c {
            ' '..='~' => c,
            _ => '?',
        })
        .take(width)
        .collect()
}

fn first_word(line: &str) -> String {
    line.split([' ', '\t', ',', '(', '='])
        .find(|w| !w.is_empty())
        .unwrap_or("")
        .to_ascii_uppercase()
}

/// An integer, a real with its decimal point, or text.
fn param_value(text: &str) -> F {
    let t = text.trim();
    if t.is_empty() {
        F::Blank
    } else if let Ok(i) = t.parse::<i64>() {
        F::I(i)
    } else if let Ok(r) = t.parse::<f64>() {
        F::R(r)
    } else {
        F::S(t.to_ascii_uppercase())
    }
}

/// FEMOS (Nastran CHEXA20) node order to CIHEX2 order: the lower face as
/// a ring of 8, the 4 middle nodes, the upper face as a ring of 8
/// (um/BULK.TXT, CIHEX2).
const CIHEX2_ORDER: [usize; 20] = [
    0, 8, 1, 9, 2, 10, 3, 11, 12, 13, 14, 15, 4, 16, 5, 17, 6, 18, 7, 19,
];

impl<'a> Deck<'a> {
    fn new(model: &'a Model, analysis: &'a Analysis, options: &'a Options) -> Deck<'a> {
        Deck {
            model,
            analysis,
            options,
            cards: Cards::default(),
            warnings: Vec::new(),
            refused: Vec::new(),
        }
    }

    fn refuse(&mut self, message: impl Into<String>, entity: Option<(EntityKind, Id)>) {
        self.refused.push(Refusal {
            message: message.into(),
            entity,
        });
    }

    fn warn(&mut self, message: impl Into<String>) {
        self.warnings.push(message.into());
    }

    fn build(mut self) -> Result<Deck<'a>, Error> {
        match self.analysis.kind {
            AnalysisKind::FrequencyResponse { .. } | AnalysisKind::Transient { .. } => {
                self.dynamic()?;
                return Ok(self);
            }
            AnalysisKind::SteadyHeat | AnalysisKind::TransientHeat { .. } => {
                self.heat()?;
                return Ok(self);
            }
            _ => {}
        }
        self.executive();
        self.case_control();
        self.cards.line("BEGIN BULK");
        self.parameters()?;
        self.eigen()?;
        self.grids()?;
        self.elements()?;
        self.properties()?;
        self.constraints()?;
        self.loads()?;
        self.passthrough();
        self.cards.line("ENDDATA");
        Ok(self)
    }

    /// um/EXEC.TXT: `ID`, `APP`, `SOL` (rigid formats, §2.2), `TIME`, `CEND`.
    fn executive(&mut self) {
        let solution = match self.analysis.kind {
            AnalysisKind::Static => 1,
            AnalysisKind::Modes { .. } => 3,
            AnalysisKind::Buckling { .. } => 5,
            _ => {
                self.refuse("this analysis type is not written for NASTRAN-95", None);
                0
            }
        };
        self.executive_control("DISPLACEMENT", solution);
    }

    fn executive_control(&mut self, approach: &str, solution: u32) {
        let analysis = self.analysis;
        let extra: Vec<&str> = analysis
            .extra_lines
            .iter()
            .filter_map(|l| l.strip_prefix("EXEC:"))
            .map(str::trim)
            .collect();
        self.cards.line("ID STRESSFI,SOLVE");
        self.cards.line(&format!("APP {approach}"));
        for line in &extra {
            match first_word(line).as_str() {
                "DIAG" => self.cards.line(&plain(line, 72)),
                "TIME" | "SOL" | "ID" | "APP" | "CEND" => {}
                other => self.warn(format!("executive statement {other} left out")),
            }
        }
        self.cards.line(&format!("SOL {solution}"));
        match extra.iter().find(|l| first_word(l) == "TIME") {
            Some(line) => self.cards.line(&plain(line, 72)),
            None => self
                .cards
                .line(&format!("TIME {}", self.options.time_minutes.max(1))),
        }
        self.cards.line("CEND");
    }

    /// The id the EIGR or EIGB entry gets, not used by a kept card.
    fn method_id(&self) -> Id {
        let used: BTreeSet<Id> = self
            .kept_lines()
            .filter(|l| first_word(l).starts_with("EIG"))
            .filter_map(|l| l.get(8..16.min(l.len()))?.trim().parse().ok())
            .collect();
        (1..).find(|id| !used.contains(id)).unwrap_or(1)
    }

    fn has_spcs(&self, id: Id) -> bool {
        self.model
            .constraint_sets
            .get(&id)
            .is_some_and(|c| !c.spcs.is_empty())
    }

    fn has_equations(&self, id: Id) -> bool {
        self.model
            .constraint_sets
            .get(&id)
            .is_some_and(|c| !c.equations.is_empty())
    }

    /// The loads of a set, or of the sets a combination refers to.
    fn set_loads(&self, id: Id) -> impl Iterator<Item = &'a Load> + '_ {
        let model = self.model;
        let ids: Vec<Id> = match model.load_combinations.get(&id) {
            Some(c) => c.terms.iter().map(|t| t.1).collect(),
            None => vec![id],
        };
        ids.into_iter()
            .filter_map(move |i| model.load_sets.get(&i))
            .flat_map(|s| &s.loads)
    }

    fn is_temperature(load: &Load) -> bool {
        matches!(
            load,
            Load::NodalTemperature { .. } | Load::DefaultTemperature { .. }
        )
    }

    /// um/CASE.TXT.
    /// Title, kept lines and MAXLINES.
    fn case_header(&mut self) {
        let analysis = self.analysis;
        let model = self.model;
        if !model.title.is_empty() {
            self.cards
                .line(&format!("TITLE = {}", plain(&model.title, TITLE_WIDTH)));
        }
        for line in analysis
            .extra_lines
            .iter()
            .filter_map(|l| l.strip_prefix("CASE:"))
        {
            let word = first_word(line);
            if KEPT_CASE.contains(&word.as_str()) {
                self.cards.line(&plain(line.trim(), 72));
            } else if !word.is_empty() && !word.starts_with('$') {
                self.warn(format!("case control {word} left out"));
            }
        }
        // The listing is cut off with USER FATAL MESSAGE 3019 after 20000 lines
        // unless MAXLINES says otherwise.
        if !analysis.extra_lines.iter().any(|l| {
            l.strip_prefix("CASE:")
                .is_some_and(|l| first_word(l) == "MAXLINES")
        }) {
            self.cards.line("MAXLINES = 99999999");
        }
    }

    fn case_control(&mut self) {
        self.case_header();
        let analysis = self.analysis;
        let outputs = analysis.outputs;
        if outputs.strain {
            self.warn("strain output is not written for NASTRAN-95");
        }
        if outputs.strain_energy {
            self.warn("strain energy output is not written for NASTRAN-95");
        }
        if outputs.grid_point_forces {
            self.warn("grid point force balance is not read from NASTRAN-95 and is not requested");
        }
        for (on, name) in [
            (outputs.displacement, "DISPLACEMENT"),
            (outputs.constraint_forces, "SPCFORCES"),
            (outputs.applied_loads, "OLOAD"),
            (outputs.stress, "STRESS"),
            (outputs.element_forces, "FORCE"),
        ] {
            if on {
                self.cards.line(&format!("{name} = ALL"));
            }
        }

        let method = self.method_id();
        let modes = matches!(analysis.kind, AnalysisKind::Modes { .. });
        let buckling = matches!(analysis.kind, AnalysisKind::Buckling { .. });
        if modes && analysis.subcases.len() > 1 {
            self.refuse(
                "a NASTRAN-95 normal modes run takes one subcase: make one analysis per constraint case",
                None,
            );
        }
        if buckling && analysis.subcases.len() != 1 {
            self.refuse(
                "NASTRAN-95 buckling (rigid format 5) takes exactly one static preload subcase",
                None,
            );
        }
        if analysis.subcases.is_empty() && modes {
            self.cards.line(&format!("METHOD = {method}"));
        }
        for s in &analysis.subcases {
            self.subcase(s, modes.then_some(method));
        }
        if buckling {
            if let Some(first) = analysis.subcases.first() {
                let next = first.id.saturating_add(1);
                let eigen = Subcase {
                    id: next,
                    constraint_set: first.constraint_set,
                    mpc_set: first.mpc_set,
                    ..Default::default()
                };
                self.subcase(&eigen, Some(method));
            }
        }
    }

    fn subcase(&mut self, s: &Subcase, method: Option<Id>) {
        if s.id == 0 {
            self.refuse("subcase id 0", None);
        }
        self.cards.line(&format!("SUBCASE {}", s.id));
        if !s.title.is_empty() {
            self.cards
                .line(&format!("  SUBTITLE = {}", plain(&s.title, TITLE_WIDTH)));
        }
        if let Some(id) = s.load_set {
            if self.set_loads(id).any(|l| !Self::is_temperature(l)) {
                self.cards.line(&format!("  LOAD = {id}"));
            }
        }
        if let Some(id) = s.constraint_set.filter(|&id| self.has_spcs(id)) {
            self.cards.line(&format!("  SPC = {id}"));
        }
        if let Some(id) = s.mpc_set.filter(|&id| self.has_equations(id)) {
            self.cards.line(&format!("  MPC = {id}"));
        }
        if let Some(id) = s.temperature_set {
            if self.set_loads(id).any(Self::is_temperature) {
                self.cards.line(&format!("  TEMPERATURE(LOAD) = {id}"));
            }
        }
        if let Some(id) = method {
            self.cards.line(&format!("  METHOD = {id}"));
        }
    }

    /// PARAM (um/BULK.TXT, PARAM).
    fn parameters(&mut self) -> Result<(), Error> {
        let mut params: BTreeMap<String, String> = BTreeMap::new();
        if self.options.autospc {
            params.insert("AUTOSPC".into(), "1".into());
        }
        if self.options.coupled_mass {
            params.insert("COUPMASS".into(), "1".into());
        }
        for (name, value) in &self.analysis.params {
            params.insert(name.to_ascii_uppercase(), value.clone());
        }
        for (name, value) in params {
            // For other programs' output files; NASTRAN-95 warns that it is unused.
            if name == "POST" {
                continue;
            }
            let mut fields = vec![F::S(name)];
            fields.extend(value.split(',').map(param_value));
            self.cards.entry("PARAM", &fields)?;
        }
        Ok(())
    }

    /// EIGR and EIGB (um/BULK.TXT). Both need their continuation card.
    fn eigen(&mut self) -> Result<(), Error> {
        let id = F::from(self.method_id());
        let asked = self.analysis.solution.eigen_method.as_deref();
        let count_field = |n: u32| if n == 0 { F::Blank } else { F::from(n) };
        let (own, count) = match &self.analysis.kind {
            AnalysisKind::Modes { method, count, .. } => (method.as_str(), *count),
            AnalysisKind::Buckling { count } => ("", *count),
            _ => return Ok(()),
        };
        let mut how = asked
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(own)
            .trim()
            .to_ascii_uppercase();
        if how.is_empty() {
            how = "FEER".into();
        } else if how == "LANCZOS" {
            self.warn("NASTRAN-95 has no Lanczos method: FEER is used");
            how = "FEER".into();
        }
        let known = eigen_methods(&self.analysis.kind);
        if !known.contains(&how.as_str()) {
            self.refuse(
                format!(
                    "eigenvalue method {how} is not written for this analysis ({})",
                    known.join(", ")
                ),
                None,
            );
            return Ok(());
        }
        if let AnalysisKind::Modes { f_min, f_max, .. } = self.analysis.kind {
            self.eigr(id, &how, f_min, f_max, count)
        } else {
            // L1 is ignored by FEER; NEP is the number of roots.
            let mut fields = vec![id, F::S(how)];
            fields.extend([F::Blank, F::Blank, count_field(count)]);
            fields.resize(8, F::Blank);
            fields.push(F::S("MAX".into()));
            self.cards.entry("EIGB", &fields)
        }
    }

    /// EIGR (um/BULK.TXT), with its continuation card.
    fn eigr(
        &mut self,
        id: F,
        how: &str,
        f_min: Option<f64>,
        f_max: Option<f64>,
        count: u32,
    ) -> Result<(), Error> {
        let count_field = |n: u32| if n == 0 { F::Blank } else { F::from(n) };
        let real = |v: Option<f64>| v.map_or(F::Blank, F::R);
        let mut fields = vec![id, F::S(how.to_string())];
        match how {
            // F1 is the centre of the range, F2 an error tolerance.
            "FEER" => {
                if f_max.is_some() {
                    self.warn("EIGR FEER takes no upper frequency: it is not written");
                }
                fields.extend([real(f_min), F::Blank, F::Blank, count_field(count)]);
            }
            "INV" | "DET" => {
                if f_max.is_none() || count == 0 {
                    self.refuse(
                        format!("EIGR {how} needs an upper frequency and a number of modes"),
                        None,
                    );
                }
                fields.extend([
                    F::R(f_min.unwrap_or(0.0)),
                    real(f_max),
                    count_field(count),
                    count_field(count),
                ]);
            }
            // GIV, MGIV: the first ND roots, or the range when ND is blank.
            _ => fields.extend([real(f_min), real(f_max), F::Blank, count_field(count)]),
        }
        fields.resize(8, F::Blank);
        fields.push(F::S("MASS".into()));
        self.cards.entry("EIGR", &fields)
    }

    /// CORD2R / CORD2C / CORD2S and GRID.
    fn grids(&mut self) -> Result<(), Error> {
        let model = self.model;
        for (&id, c) in &model.coord_systems {
            let name = match format!("{:?}", c.kind).as_str() {
                "Cylindrical" => "CORD2C",
                "Spherical" => "CORD2S",
                _ => "CORD2R",
            };
            let mut fields = vec![F::from(id), F::from(c.ref_cs)];
            let points = [c.origin, c.z_point, c.xz_point];
            fields.extend(points.iter().flatten().map(|&v| F::R(v)));
            self.cards.entry(name, &fields)?;
        }
        for (&id, n) in &model.nodes {
            let cs = |id: Id| if id == 0 { F::Blank } else { F::from(id) };
            let mut fields = vec![F::from(id), cs(n.cs)];
            fields.extend(n.xyz.iter().map(|&v| F::R(v)));
            fields.extend([cs(n.out_cs), dofs(n.permanent_spc)]);
            self.cards.entry("GRID", &fields)?;
        }
        Ok(())
    }

    fn elements(&mut self) -> Result<(), Error> {
        let model = self.model;
        for (&id, e) in &model.elements {
            self.element(id, e)?;
        }
        Ok(())
    }

    fn element(&mut self, id: Id, e: &Element) -> Result<(), Error> {
        let at = Some((EntityKind::Element, id));
        let kind = e.kind;
        if let Some((_, why)) = UNSUPPORTED_ELEMENTS.iter().find(|u| u.0 == kind) {
            self.refuse(format!("element {id} ({}): {why}", kind.name()), at);
            return Ok(());
        }
        let n = e.nodes.len();
        let right = match kind {
            ElementKind::Rod | ElementKind::Bar => n == 2,
            ElementKind::Spring => n == 1 || n == 2,
            ElementKind::Mass => n == 1,
            ElementKind::Tria3 => n == 3,
            ElementKind::Quad4 | ElementKind::Shear | ElementKind::Tetra4 => n == 4,
            ElementKind::Penta6 => n == 6,
            ElementKind::Hexa8 => n == 8,
            ElementKind::Hexa20 => n == 20,
            _ => n >= 2,
        };
        if !right {
            self.refuse(format!("element {id}: wrong number of nodes"), at);
            return Ok(());
        }
        let nodes = |ids: &[Id]| ids.iter().map(|&i| F::from(i)).collect::<Vec<F>>();
        let property = model_property(self.model, e.pid);
        let needs_property = !matches!(
            kind,
            ElementKind::Mass | ElementKind::Rigid | ElementKind::Interp
        ) && !matches!(e.extra, ElementExtra::Spring { k: Some(_), .. });
        if needs_property && property.is_none() {
            self.refuse(format!("element {id}: no property {}", e.pid), at);
            return Ok(());
        }
        let fits = match (kind, property) {
            _ if !needs_property => true,
            (ElementKind::Rod, Some(PropertyData::Rod { .. })) => true,
            (ElementKind::Bar, Some(PropertyData::Bar { .. })) => true,
            (ElementKind::Spring, Some(PropertyData::Spring { .. })) => true,
            (
                ElementKind::Tria3 | ElementKind::Quad4,
                Some(PropertyData::Shell { .. } | PropertyData::Laminate { .. }),
            ) => true,
            (ElementKind::Shear, Some(PropertyData::Shear { .. })) => true,
            (
                ElementKind::Tetra4
                | ElementKind::Penta6
                | ElementKind::Hexa8
                | ElementKind::Hexa20,
                Some(PropertyData::Solid { .. }),
            ) => true,
            _ => false,
        };
        if !fits {
            self.refuse(
                format!(
                    "element {id} ({}): property {} is of another kind",
                    kind.name(),
                    e.pid
                ),
                at,
            );
            return Ok(());
        }
        let mut fields = vec![F::from(id)];
        match kind {
            ElementKind::Rod => {
                fields.push(F::from(e.pid));
                fields.extend(nodes(&e.nodes));
                self.cards.entry("CROD", &fields)
            }
            ElementKind::Bar => self.bar(id, e),
            ElementKind::Spring => self.spring(id, e),
            ElementKind::Mass => {
                let ElementExtra::Mass {
                    cs,
                    mass,
                    offset,
                    inertia,
                } = e.extra
                else {
                    self.refuse(format!("element {id}: mass element without mass data"), at);
                    return Ok(());
                };
                fields.extend(nodes(&e.nodes));
                fields.extend([F::from(cs), F::R(mass)]);
                fields.extend(offset.map(nonzero));
                if inertia.iter().any(|&v| v != 0.0) {
                    fields.resize(8, F::Blank);
                    fields.extend(inertia.map(nonzero));
                }
                self.cards.entry("CONM2", &fields)
            }
            ElementKind::Tria3 | ElementKind::Quad4 => {
                fields.push(F::from(e.pid));
                fields.extend(nodes(&e.nodes));
                if let ElementExtra::Shell {
                    material_angle,
                    z_offset,
                    corner_thickness,
                } = &e.extra
                {
                    // TM: a real is an angle, an integer a coordinate system.
                    fields.push(match *material_angle {
                        MaterialAngle::Theta(t) => nonzero(t),
                        MaterialAngle::Cs(c) => F::from(c),
                    });
                    fields.push(nonzero(*z_offset));
                    if let Some(t) = corner_thickness {
                        // T1.. are fields 4.. of the continuation.
                        fields.resize(10, F::Blank);
                        fields.extend(t.iter().take(n).map(|&v| F::R(v)));
                    }
                }
                let name = if kind == ElementKind::Tria3 {
                    "CTRIA3"
                } else {
                    "CQUAD4"
                };
                self.cards.entry(name, &fields)
            }
            ElementKind::Shear => {
                fields.push(F::from(e.pid));
                fields.extend(nodes(&e.nodes));
                self.cards.entry("CSHEAR", &fields)
            }
            ElementKind::Tetra4 | ElementKind::Penta6 => {
                // These carry the material id, not a property id.
                let Some(PropertyData::Solid { mid, .. }) = property else {
                    return Ok(());
                };
                fields.push(F::from(*mid));
                fields.extend(nodes(&e.nodes));
                let name = if kind == ElementKind::Tetra4 {
                    "CTETRA"
                } else {
                    "CWEDGE"
                };
                self.cards.entry(name, &fields)
            }
            ElementKind::Hexa8 => {
                fields.push(F::from(e.pid));
                fields.extend(nodes(&e.nodes));
                self.cards.entry("CIHEX1", &fields)
            }
            ElementKind::Hexa20 => {
                fields.push(F::from(e.pid));
                let ordered = CIHEX2_ORDER.iter().filter_map(|&k| e.nodes.get(k));
                fields.extend(ordered.map(|&i| F::from(i)));
                self.cards.entry("CIHEX2", &fields)
            }
            ElementKind::Rigid => self.rigid(id, e),
            ElementKind::Interp => self.interpolation(id, e),
            other => {
                self.refuse(format!("element {id}: {} is not written", other.name()), at);
                Ok(())
            }
        }
    }

    /// CBAR (um/BULK.TXT).
    fn bar(&mut self, id: Id, e: &Element) -> Result<(), Error> {
        let ElementExtra::Line {
            orient,
            offset_a,
            offset_b,
            pins_a,
            pins_b,
        } = &e.extra
        else {
            self.refuse(
                format!("element {id}: bar without an orientation"),
                Some((EntityKind::Element, id)),
            );
            return Ok(());
        };
        let mut fields = vec![F::from(id), F::from(e.pid)];
        fields.extend(e.nodes.iter().map(|&i| F::from(i)));
        match *orient {
            Orient::Vector(v) => {
                fields.extend(v.map(F::R));
                fields.push(F::I(1));
            }
            Orient::Node(g) => fields.extend([F::from(g), F::Blank, F::Blank, F::I(2)]),
        }
        fields.extend([dofs(*pins_a), dofs(*pins_b)]);
        fields.extend(offset_a.map(nonzero));
        fields.extend(offset_b.map(nonzero));
        self.cards.entry("CBAR", &fields)
    }

    /// CELAS1 with PELAS, or CELAS2 when the element carries its stiffness.
    fn spring(&mut self, id: Id, e: &Element) -> Result<(), Error> {
        let ElementExtra::Spring {
            dof_a,
            dof_b,
            k,
            ge,
            s,
        } = e.extra
        else {
            self.refuse(
                format!("element {id}: spring without components"),
                Some((EntityKind::Element, id)),
            );
            return Ok(());
        };
        let end = |k: usize, component: u8| match e.nodes.get(k) {
            Some(&g) => [F::from(g), F::I(i64::from(component))],
            None => [F::Blank, F::Blank],
        };
        let mut fields = vec![F::from(id)];
        let name = match k {
            Some(k) => {
                fields.push(F::R(k));
                "CELAS2"
            }
            None => {
                fields.push(F::from(e.pid));
                "CELAS1"
            }
        };
        fields.extend(end(0, dof_a));
        fields.extend(end(1, dof_b));
        if k.is_some() {
            fields.extend([nonzero(ge), nonzero(s)]);
        }
        self.cards.entry(name, &fields)
    }

    /// CRBE2: the first node is independent.
    fn rigid(&mut self, id: Id, e: &Element) -> Result<(), Error> {
        let (dependent, alpha) = match e.extra {
            ElementExtra::Rigid {
                dependent_dofs,
                alpha,
            } => (dependent_dofs, alpha),
            _ => (sf_model::Dofs::ALL, 0.0),
        };
        if e.nodes.len() < 2 || dependent.is_empty() {
            self.refuse(
                format!("element {id}: rigid element without dependent nodes or components"),
                Some((EntityKind::Element, id)),
            );
            return Ok(());
        }
        if alpha != 0.0 {
            self.warn("thermal expansion of rigid elements is not available: left out");
        }
        let mut fields = vec![F::from(id)];
        for (k, &g) in e.nodes.iter().enumerate() {
            fields.push(F::from(g));
            if k == 0 {
                fields.push(dofs(dependent));
            }
        }
        self.cards.entry("CRBE2", &fields)
    }

    /// CRBE3: field 3 blank, then the reference grid and its components, then
    /// weight, components and grids for each group.
    fn interpolation(&mut self, id: Id, e: &Element) -> Result<(), Error> {
        let ElementExtra::Interp { ref_dofs, terms } = &e.extra else {
            self.refuse(
                format!("element {id}: interpolation element without weights"),
                Some((EntityKind::Element, id)),
            );
            return Ok(());
        };
        let Some(&reference) = e.nodes.first() else {
            return Ok(());
        };
        let mut fields = vec![F::from(id), F::Blank, F::from(reference), dofs(*ref_dofs)];
        for t in terms {
            fields.extend([F::R(t.weight), dofs(t.dofs)]);
            fields.extend(t.nodes.iter().map(|&g| F::from(g)));
        }
        self.cards.entry("CRBE3", &fields)
    }

    /// Properties and materials used by the elements.
    fn properties(&mut self) -> Result<(), Error> {
        let model = self.model;
        let mut used: BTreeMap<Id, BTreeSet<&'static str>> = BTreeMap::new();
        for e in model.elements.values() {
            let own_stiffness = matches!(e.extra, ElementExtra::Spring { k: Some(_), .. });
            let kind = match e.kind {
                ElementKind::Mass | ElementKind::Rigid | ElementKind::Interp => continue,
                _ if own_stiffness => continue,
                ElementKind::Hexa8 | ElementKind::Hexa20 => "iso hexahedron",
                _ => "other",
            };
            used.entry(e.pid).or_default().insert(kind);
        }
        let mut materials: BTreeMap<Id, bool> = BTreeMap::new();
        // `shell` materials may be MAT2 or MAT8; every other use needs MAT1.
        let mut use_material = |mid: Id, shell: bool| {
            let only_shell = materials.entry(mid).or_insert(true);
            *only_shell &= shell;
        };
        for (pid, kinds) in used {
            let Some(p) = model.properties.get(&pid) else {
                continue;
            };
            let at = Some((EntityKind::Property, pid));
            match &p.data {
                PropertyData::Rod {
                    mid,
                    area,
                    j,
                    c,
                    nsm,
                } => {
                    use_material(*mid, false);
                    let fields = [
                        F::from(pid),
                        F::from(*mid),
                        F::R(*area),
                        F::R(*j),
                        nonzero(*c),
                        nonzero(*nsm),
                    ];
                    self.cards.entry("PROD", &fields)?;
                }
                PropertyData::Bar {
                    mid,
                    section,
                    k1,
                    k2,
                    ..
                } => {
                    use_material(*mid, false);
                    let mut fields = vec![F::from(pid), F::from(*mid)];
                    fields.extend([section.area, section.i1, section.i2, section.j].map(F::R));
                    fields.push(nonzero(section.nsm));
                    let points: Vec<f64> = section.stress_points.concat();
                    let shear = k1.is_some() || k2.is_some() || section.i12 != 0.0;
                    if shear || points.iter().any(|&v| v != 0.0) {
                        fields.resize(8, F::Blank);
                        fields.extend(points.iter().map(|&v| F::R(v)));
                    }
                    if shear {
                        fields.push(k1.map_or(F::Blank, F::R));
                        fields.push(k2.map_or(F::Blank, F::R));
                        fields.push(nonzero(section.i12));
                    }
                    self.cards.entry("PBAR", &fields)?;
                }
                PropertyData::Spring { k, ge, s } => {
                    let fields = [F::from(pid), F::R(*k), nonzero(*ge), nonzero(*s)];
                    self.cards.entry("PELAS", &fields)?;
                }
                PropertyData::Shell {
                    mid,
                    thickness,
                    mid_bend,
                    bend_ratio,
                    mid_shear,
                    shear_ratio,
                    nsm,
                    z1,
                    z2,
                    mid_coupling,
                } => {
                    for m in [Some(*mid), *mid_bend, *mid_shear, *mid_coupling]
                        .into_iter()
                        .flatten()
                    {
                        use_material(m, true);
                    }
                    let id = |m: Option<Id>| m.map_or(F::Blank, F::from);
                    let ratio = |v: f64, default: f64| {
                        if (v - default).abs() < 1e-6 {
                            F::Blank
                        } else {
                            F::R(v)
                        }
                    };
                    let mut fields = vec![
                        F::from(pid),
                        F::from(*mid),
                        F::R(*thickness),
                        id(*mid_bend),
                        ratio(*bend_ratio, 1.0),
                        id(*mid_shear),
                        ratio(*shear_ratio, 0.833_333),
                        nonzero(*nsm),
                    ];
                    if z1.is_some() || z2.is_some() || mid_coupling.is_some() {
                        let fibre = |z: Option<f64>| z.map_or(F::Blank, F::R);
                        fields.extend([fibre(*z1), fibre(*z2), id(*mid_coupling)]);
                    }
                    self.cards.entry("PSHELL", &fields)?;
                }
                PropertyData::Laminate {
                    plies,
                    z0,
                    nsm,
                    allowable_shear,
                    failure_theory,
                    tref,
                    ge,
                    layup,
                } => {
                    let layup = layup.to_ascii_uppercase();
                    let theory = failure_theory.to_ascii_uppercase();
                    if pid >= 1_000_000 {
                        self.refuse(format!("property {pid}: PCOMP ids stop at 999999"), at);
                    }
                    if !["", "SYM", "MEM"].contains(&layup.as_str()) {
                        self.refuse(
                            format!("property {pid}: NASTRAN-95 PCOMP has no {layup} layup"),
                            at,
                        );
                    }
                    if !["", "HILL", "HOFF", "TSAI", "STRESS", "STRAIN"].contains(&theory.as_str())
                    {
                        self.refuse(
                            format!("property {pid}: unknown failure theory {theory}"),
                            at,
                        );
                    }
                    if *tref != 0.0 || *ge != 0.0 {
                        self.warn("PCOMP reference temperature and damping are left out");
                    }
                    let text = |s: String| if s.is_empty() { F::Blank } else { F::S(s) };
                    let mut fields = vec![
                        F::from(pid),
                        z0.map_or(F::Blank, F::R),
                        nonzero(*nsm),
                        nonzero(*allowable_shear),
                        text(theory),
                        F::Blank,
                        F::Blank,
                        text(layup),
                    ];
                    for ply in plies {
                        use_material(ply.mid, true);
                        fields.extend([
                            F::from(ply.mid),
                            F::R(ply.thickness),
                            F::R(ply.angle),
                            F::S(if ply.output { "YES" } else { "NO" }.into()),
                        ]);
                    }
                    self.cards.entry("PCOMP", &fields)?;
                }
                PropertyData::Shear {
                    mid,
                    thickness,
                    nsm,
                } => {
                    use_material(*mid, false);
                    let fields = [F::from(pid), F::from(*mid), F::R(*thickness), nonzero(*nsm)];
                    self.cards.entry("PSHEAR", &fields)?;
                }
                PropertyData::Solid { mid, material_cs } => {
                    use_material(*mid, false);
                    if material_cs.is_some_and(|c| c != 0) {
                        self.refuse(
                            format!(
                                "property {pid}: solids with a material coordinate system are not written for NASTRAN-95"
                            ),
                            at,
                        );
                    }
                    // Tetrahedra and wedges name the material themselves.
                    if kinds.contains("iso hexahedron") {
                        self.cards.entry("PIHEX", &[F::from(pid), F::from(*mid)])?;
                    }
                }
                _ => self.refuse(
                    format!("property {pid}: its kind is not written for NASTRAN-95"),
                    at,
                ),
            }
        }
        for (mid, only_shell) in materials {
            self.material(mid, only_shell)?;
        }
        Ok(())
    }

    /// MAT1, MAT2, MAT8 (um/BULK.TXT).
    fn material(&mut self, mid: Id, only_shell: bool) -> Result<(), Error> {
        let at = Some((EntityKind::Material, mid));
        let Some(m) = self.model.materials.get(&mid) else {
            self.refuse(format!("material {mid} does not exist"), at);
            return Ok(());
        };
        if !m.plastic.is_empty() {
            self.warn("plastic hardening curves are ignored by a linear solution");
        }
        match &m.data {
            MaterialData::Isotropic {
                e,
                g,
                nu,
                rho,
                alpha,
                tref,
                ge,
                allowables,
            } => {
                let given = |v: &Option<f64>| v.map_or(F::Blank, F::R);
                let mut fields = vec![F::from(mid), given(e), given(g), given(nu)];
                fields.extend([*rho, *alpha, *tref, *ge].map(nonzero));
                if allowables.iter().any(|&v| v != 0.0) {
                    fields.extend(allowables.map(nonzero));
                }
                self.cards.entry("MAT1", &fields)
            }
            MaterialData::Anisotropic2d {
                g,
                rho,
                alpha,
                tref,
                ge,
                allowables,
            } if only_shell => {
                let mut fields = vec![F::from(mid)];
                fields.extend(g.map(F::R));
                fields.push(nonzero(*rho));
                fields.extend(alpha.map(nonzero));
                fields.extend([nonzero(*tref), nonzero(*ge)]);
                fields.extend(allowables.map(nonzero));
                self.cards.entry("MAT2", &fields)
            }
            MaterialData::Orthotropic2d {
                e1,
                e2,
                nu12,
                g12,
                g1z,
                g2z,
                rho,
                alpha,
                tref,
                allowables,
                ge,
            } if only_shell => {
                let mut fields = vec![F::from(mid), F::R(*e1), F::R(*e2), F::R(*nu12), F::R(*g12)];
                fields.extend([*g1z, *g2z, *rho].map(nonzero));
                fields.extend(alpha.map(nonzero));
                fields.push(nonzero(*tref));
                fields.extend(allowables.map(nonzero));
                if *ge != 0.0 {
                    fields.resize(16, F::Blank);
                    fields.push(F::R(*ge));
                }
                self.cards.entry("MAT8", &fields)
            }
            _ => {
                self.refuse(
                    format!(
                        "material {mid}: NASTRAN-95 takes orthotropic and anisotropic materials on shells only, and no 3-D orthotropic material (um/BULK.TXT, MAT1-MAT8)"
                    ),
                    at,
                );
                Ok(())
            }
        }
    }

    /// The constraint sets the subcases select.
    fn used_constraint_sets(&self) -> BTreeSet<Id> {
        self.analysis
            .subcases
            .iter()
            .flat_map(|s| [s.constraint_set, s.mpc_set])
            .flatten()
            .collect()
    }

    /// SPC1, SPC and MPC (um/BULK.TXT).
    fn constraints(&mut self) -> Result<(), Error> {
        let model = self.model;
        // Dependent components of rigid elements may not be constrained.
        let mut dependent: BTreeMap<Id, u8> = BTreeMap::new();
        for e in model.elements.values() {
            if let (ElementKind::Rigid, ElementExtra::Rigid { dependent_dofs, .. }) =
                (e.kind, &e.extra)
            {
                for &g in e.nodes.iter().skip(1) {
                    *dependent.entry(g).or_default() |= dependent_dofs.0;
                }
            }
        }
        for sid in self.used_constraint_sets() {
            let Some(set) = model.constraint_sets.get(&sid) else {
                self.refuse(
                    format!("constraint set {sid} does not exist"),
                    Some((EntityKind::ConstraintSet, sid)),
                );
                continue;
            };
            let mut fixed: BTreeMap<String, Vec<Id>> = BTreeMap::new();
            for spc in &set.spcs {
                if spc.dofs.is_empty() {
                    continue;
                }
                if dependent
                    .get(&spc.node)
                    .is_some_and(|d| d & spc.dofs.0 != 0)
                {
                    self.refuse(
                        format!(
                            "node {}: a dependent component of a rigid element cannot be constrained",
                            spc.node
                        ),
                        Some((EntityKind::Node, spc.node)),
                    );
                }
                if spc.value == 0.0 {
                    fixed.entry(spc.dofs.digits()).or_default().push(spc.node);
                } else {
                    let fields = [
                        F::from(sid),
                        F::from(spc.node),
                        dofs(spc.dofs),
                        F::R(spc.value),
                    ];
                    self.cards.entry("SPC", &fields)?;
                }
            }
            for (components, nodes) in fixed {
                let mut fields = vec![F::from(sid), F::S(components)];
                fields.extend(nodes.into_iter().map(F::from));
                self.cards.entry("SPC1", &fields)?;
            }
            for equation in &set.equations {
                let mut fields = vec![F::from(sid)];
                for (k, &(node, dof, coefficient)) in equation.terms.iter().enumerate() {
                    // Two terms to a line: fields 3-5 and 6-8.
                    if k > 0 && k % 2 == 0 {
                        fields.extend([F::Blank, F::Blank]);
                    }
                    fields.extend([F::from(node), F::I(i64::from(dof)), F::R(coefficient)]);
                }
                self.cards.entry("MPC", &fields)?;
            }
        }
        Ok(())
    }

    fn spc_covers(&self, subcase: &Subcase, node: Id, components: u8) -> bool {
        let permanent = self.model.nodes.get(&node).map_or(0, |n| n.permanent_spc.0);
        let constrained = subcase
            .constraint_set
            .and_then(|id| self.model.constraint_sets.get(&id))
            .map_or(0, |set| {
                set.spcs
                    .iter()
                    .filter(|s| s.node == node)
                    .fold(0, |d, s| d | s.dofs.0)
            });
        (permanent | constrained) & components == components
    }

    /// An id above every load set and combination.
    fn free_load_id(&self) -> Id {
        let ids = self
            .model
            .load_sets
            .keys()
            .chain(self.model.load_combinations.keys());
        ids.max().copied().unwrap_or(0).saturating_add(1)
    }

    /// Loads. GRAV cannot share a set id with other loads and is joined to them
    /// by a LOAD entry (um/BULK.TXT, LOAD remark 4).
    fn loads(&mut self) -> Result<(), Error> {
        let model = self.model;
        let analysis = self.analysis;
        let mut sets = BTreeSet::new();
        let mut combinations = BTreeSet::new();
        for s in &analysis.subcases {
            for id in [s.load_set, s.temperature_set].into_iter().flatten() {
                if let Some(c) = model.load_combinations.get(&id) {
                    combinations.insert(id);
                    sets.extend(c.terms.iter().map(|t| t.1));
                } else {
                    sets.insert(id);
                }
            }
        }
        let mut next = self.free_load_id();
        // The set ids each load set ends up under.
        let mut parts: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        let mut enforced = BTreeSet::new();
        for &sid in &sets {
            let at = Some((EntityKind::LoadSet, sid));
            let Some(set) = model.load_sets.get(&sid) else {
                self.refuse(format!("load set {sid} does not exist"), at);
                continue;
            };
            let gravities = set
                .loads
                .iter()
                .filter(|l| matches!(l, Load::Gravity { .. }))
                .count();
            let others = set
                .loads
                .iter()
                .filter(|l| !matches!(l, Load::Gravity { .. }) && !Self::is_temperature(l))
                .count();
            let split = gravities > 1 || (gravities == 1 && others > 0);
            let mut under = Vec::new();
            let plain_id = if split { next } else { sid };
            if split {
                next = next.saturating_add(1);
            }
            let mut wrote_plain = false;
            let mut forces = false;
            let mut displaced = None;
            for load in &set.loads {
                if let Load::Gravity { cs, accel } = load {
                    let id = if split { next } else { sid };
                    if split {
                        next = next.saturating_add(1);
                    }
                    under.push(id);
                    let mut fields = vec![F::from(id), F::from(*cs), F::R(1.0)];
                    fields.extend(accel.map(F::R));
                    self.cards.entry("GRAV", &fields)?;
                    continue;
                }
                if matches!(load, Load::Force { .. }) {
                    forces = true;
                }
                if let Load::EnforcedDisplacement { node, .. } = load {
                    displaced = Some(*node);
                    enforced.insert(sid);
                }
                if self.load(plain_id, sid, load)? {
                    wrote_plain = true;
                }
            }
            // SPCD needs a load entry in the selected set (SPCD remark 4).
            if let Some(node) = displaced {
                if split {
                    self.refuse(
                        format!("load set {sid}: enforced displacements cannot be combined with gravity"),
                        at,
                    );
                } else if !forces {
                    let fields = [
                        F::from(sid),
                        F::from(node),
                        F::I(0),
                        F::R(0.0),
                        F::R(1.0),
                        F::R(0.0),
                        F::R(0.0),
                    ];
                    self.cards.entry("FORCE", &fields)?;
                }
            }
            if split {
                if wrote_plain {
                    under.insert(0, plain_id);
                }
                let mut fields = vec![F::from(sid), F::R(1.0)];
                for &id in &under {
                    fields.extend([F::R(1.0), F::from(id)]);
                }
                self.cards.entry("LOAD", &fields)?;
                parts.insert(sid, under);
            } else if wrote_plain || !under.is_empty() {
                parts.insert(sid, vec![sid]);
            }
        }
        for cid in combinations {
            let Some(c) = model.load_combinations.get(&cid) else {
                continue;
            };
            let at = Some((EntityKind::LoadSet, cid));
            let mut fields = vec![F::from(cid), F::R(c.scale)];
            for &(factor, sid) in &c.terms {
                if enforced.contains(&sid) {
                    self.refuse(
                        format!("load combination {cid}: LOAD does not carry enforced displacements (set {sid})"),
                        at,
                    );
                }
                if model
                    .load_sets
                    .get(&sid)
                    .is_some_and(|s| s.loads.iter().any(Self::is_temperature))
                {
                    self.warn(format!(
                        "load combination {cid}: temperatures of set {sid} are not combined"
                    ));
                }
                for &id in parts.get(&sid).map_or(&[][..], Vec::as_slice) {
                    fields.extend([F::R(factor), F::from(id)]);
                }
            }
            if fields.len() > 2 {
                self.cards.entry("LOAD", &fields)?;
            }
        }
        Ok(())
    }

    /// One load under set id `sid`; false when it wrote no static load entry.
    fn load(&mut self, sid: Id, set: Id, load: &Load) -> Result<bool, Error> {
        match *load {
            Load::Force { node, cs, vector } | Load::Moment { node, cs, vector } => {
                let name = if matches!(load, Load::Force { .. }) {
                    "FORCE"
                } else {
                    "MOMENT"
                };
                let mut fields = vec![F::from(sid), F::from(node), F::from(cs), F::R(1.0)];
                fields.extend(vector.map(F::R));
                self.cards.entry(name, &fields)?;
            }
            Load::Pressure {
                element,
                pressure,
                face,
                direction,
            } => self.pressure(sid, element, pressure, face, direction)?,
            Load::NodalTemperature { node, temperature } => {
                let fields = [F::from(set), F::from(node), F::R(temperature)];
                self.cards.entry("TEMP", &fields)?;
                return Ok(false);
            }
            Load::DefaultTemperature { temperature } => {
                self.cards
                    .entry("TEMPD", &[F::from(set), F::R(temperature)])?;
                return Ok(false);
            }
            Load::EnforcedDisplacement {
                node,
                dofs: components,
                value,
            } => {
                for s in &self.analysis.subcases {
                    if s.load_set == Some(set) && !self.spc_covers(s, node, components.0) {
                        self.refuse(
                            format!(
                                "node {node}: an enforced displacement needs the same components constrained in subcase {}",
                                s.id
                            ),
                            Some((EntityKind::Node, node)),
                        );
                    }
                }
                let fields = [F::from(set), F::from(node), dofs(components), F::R(value)];
                self.cards.entry("SPCD", &fields)?;
                return Ok(false);
            }
            Load::RotationalVelocity {
                node,
                cs,
                omega,
                axis,
            } => {
                let at = if node == 0 { F::Blank } else { F::from(node) };
                let mut fields = vec![F::from(sid), at, F::from(cs), F::R(omega)];
                fields.extend(axis.map(F::R));
                self.cards.entry("RFORCE", &fields)?;
            }
            _ => {
                self.warn(format!("load set {set}: thermal loads are not written"));
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// PLOAD4 on CTRIA3 / CQUAD4, PLOAD2 on CSHEAR, PLOAD3 on the faces of
    /// isoparametric hexahedra (um/BULK.TXT).
    fn pressure(
        &mut self,
        sid: Id,
        element: Id,
        pressure: f64,
        face: Option<(Id, Id)>,
        direction: Option<(Id, sf_model::V3)>,
    ) -> Result<(), Error> {
        let at = Some((EntityKind::Element, element));
        let kind = self.model.elements.get(&element).map(|e| e.kind);
        match kind {
            Some(ElementKind::Tria3 | ElementKind::Quad4) => {
                let mut fields = vec![F::from(sid), F::from(element), F::R(pressure)];
                if let Some((cs, v)) = direction {
                    fields.resize(8, F::Blank);
                    fields.push(F::from(cs));
                    fields.extend(v.map(F::R));
                }
                self.cards.entry("PLOAD4", &fields)
            }
            Some(ElementKind::Shear) if direction.is_none() => {
                let fields = [F::from(sid), F::R(pressure), F::from(element)];
                self.cards.entry("PLOAD2", &fields)
            }
            Some(ElementKind::Hexa8 | ElementKind::Hexa20) if direction.is_none() => {
                let Some((g1, g2)) = face else {
                    self.refuse(format!("element {element}: pressure without a face"), at);
                    return Ok(());
                };
                // PLOAD3 is positive outward (remark 4), the model inward.
                let fields = [
                    F::from(sid),
                    F::R(-pressure),
                    F::from(element),
                    F::from(g1),
                    F::from(g2),
                ];
                self.cards.entry("PLOAD3", &fields)
            }
            _ => {
                let what = kind.map_or("a missing element", ElementKind::name);
                self.refuse(
                    format!(
                        "element {element}: NASTRAN-95 has no such pressure load on {what} (PLOAD3 covers hexahedron faces only, without a direction)"
                    ),
                    at,
                );
                Ok(())
            }
        }
    }

    /// Lines of an imported deck and of the analysis that belong in bulk data.
    fn kept_lines(&self) -> impl Iterator<Item = &'a str> {
        let model = self.model;
        let analysis = self.analysis;
        model
            .passthrough
            .iter()
            .filter(|p| p.dialect == Dialect::Nastran)
            .flat_map(|p| p.text.lines())
            .chain(analysis.extra_lines.iter().map(String::as_str).filter(|l| {
                !["EXEC:", "CASE:", "MODEL:"]
                    .iter()
                    .any(|p| l.starts_with(p))
            }))
    }

    /// Writes kept fixed-format cards NASTRAN-95 knows; names the others.
    fn passthrough(&mut self) {
        let mut keeping = false;
        let mut left_out: BTreeSet<String> = BTreeSet::new();
        let lines: Vec<&str> = self.kept_lines().collect();
        for line in lines {
            let continuation = line.starts_with([' ', '+', '*']);
            if line.trim().is_empty() || line.starts_with('$') {
                continue;
            }
            if !continuation {
                let word = first_word(line);
                let free = line.contains(',') || line.contains('\t');
                keeping = !free && line.len() <= 80 && KEPT_CARDS.contains(&word.as_str());
                if !keeping {
                    left_out.insert(word);
                }
            }
            if keeping {
                self.cards.line(&plain(line.trim_end(), 80));
            }
        }
        let foreign = self
            .model
            .passthrough
            .iter()
            .any(|p| p.dialect != Dialect::Nastran);
        if foreign {
            left_out.insert("text kept from another solver's deck".into());
        }
        if !left_out.is_empty() {
            let names: Vec<String> = left_out.into_iter().collect();
            self.warn(format!(
                "not written to the NASTRAN-95 deck (unknown to it, or not fixed format): {}",
                names.join(", ")
            ));
        }
    }
}

fn model_property(model: &Model, pid: Id) -> Option<&PropertyData> {
    model.properties.get(&pid).map(|p| &p.data)
}
