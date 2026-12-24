//! Bulk data cards to the neutral model.

pub(crate) mod dynamic;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use sf_model::*;

use crate::control::{self, expand, id_ranges, Budget, Control, IdRange, Solution};
use crate::deck::{self, Cards, Fields, Line};
use crate::include::ReadOptions;
use crate::sections::{dim_count, section_properties};
use crate::{num, Error, Imported, Warnings};

const DIALECT: Dialect = Dialect::Nastran;

/// Typed access to the fields of one card. `i` counts data fields from field 2.
#[derive(Clone, Copy)]
struct View<'a> {
    name: &'a str,
    fields: &'a Fields,
    line: Line<'a>,
}

/// The card `k`, its fields split into `scratch`.
fn view<'s>(cards: &'s Cards<'_, '_>, k: usize, scratch: &'s mut Fields) -> View<'s> {
    cards.fields(k, scratch);
    View {
        name: cards.name(k),
        fields: scratch,
        line: cards.line(k),
    }
}

/// Fails unless every number is finite: huge fields can overflow once combined.
fn finite(v: View, values: &[f64]) -> Result<(), Error> {
    if values.iter().all(|x| x.is_finite()) {
        Ok(())
    } else {
        Err(v.error("the values are too large: a number computed from them overflows"))
    }
}

impl<'a> View<'a> {
    fn error(&self, message: impl Into<String>) -> Error {
        self.line.error(self.name, message)
    }

    fn bad(&self, i: usize, what: &str) -> Error {
        let line = i / 8;
        let field = i % 8 + 2;
        let place = if line == 0 {
            format!("field {field}")
        } else {
            format!("field {field} of continuation {line}")
        };
        self.error(format!(
            "{place}: expected {what}, found '{}'",
            self.text(i)
        ))
    }

    fn text(&self, i: usize) -> &'a str {
        self.fields.get(i)
    }

    fn len(&self) -> usize {
        self.fields.len()
    }

    fn blank(&self, range: std::ops::Range<usize>) -> bool {
        range.into_iter().all(|i| self.text(i).is_empty())
    }

    fn int(&self, i: usize) -> Result<Option<i64>, Error> {
        match self.text(i) {
            "" => Ok(None),
            s => num::parse_int(s)
                .map(Some)
                .ok_or_else(|| self.bad(i, "an integer")),
        }
    }

    /// An optional non-negative id.
    fn opt_id(&self, i: usize) -> Result<Option<Id>, Error> {
        match self.int(i)? {
            None => Ok(None),
            Some(v) => Id::try_from(v)
                .map(Some)
                .map_err(|_| self.bad(i, "a non-negative id")),
        }
    }

    /// An id, blank meaning 0.
    fn id0(&self, i: usize) -> Result<Id, Error> {
        Ok(self.opt_id(i)?.unwrap_or(0))
    }

    /// A required positive id.
    fn id(&self, i: usize) -> Result<Id, Error> {
        match self.opt_id(i)? {
            Some(v) if v > 0 => Ok(v),
            _ => Err(self.bad(i, "a positive id")),
        }
    }

    fn opt_real(&self, i: usize) -> Result<Option<f64>, Error> {
        match self.text(i) {
            "" => Ok(None),
            s => num::parse_real(s)
                .map(Some)
                .ok_or_else(|| self.bad(i, "a number")),
        }
    }

    fn real(&self, i: usize) -> Result<f64, Error> {
        Ok(self.opt_real(i)?.unwrap_or(0.0))
    }

    fn real_or(&self, i: usize, default: f64) -> Result<f64, Error> {
        Ok(self.opt_real(i)?.unwrap_or(default))
    }

    fn reals<const N: usize>(&self, i: usize) -> Result<[f64; N], Error> {
        let mut out = [0.0; N];
        for (k, v) in out.iter_mut().enumerate() {
            *v = self.real(i + k)?;
        }
        Ok(out)
    }

    fn dofs(&self, i: usize) -> Result<Dofs, Error> {
        Dofs::from_digits(self.text(i)).ok_or_else(|| self.bad(i, "component numbers 1-6"))
    }

    /// A single component number, blank or 0 meaning none.
    fn component(&self, i: usize) -> Result<u8, Error> {
        match self.int(i)? {
            None => Ok(0),
            Some(v @ 0..=6) => Ok(v as u8),
            Some(_) => Err(self.bad(i, "a component 0-6")),
        }
    }

    /// Ids and `THRU` / `BY` ranges from field `from` to the end.
    fn ranges(&self, from: usize) -> Result<Vec<IdRange>, Error> {
        let tokens: Vec<&str> = (from..self.len()).map(|i| self.text(i)).collect();
        let ranges = id_ranges(&tokens).ok_or_else(|| self.error("bad id list"))?;
        if ranges
            .iter()
            .any(|r| r.first < 0 || r.last > i64::from(Id::MAX))
        {
            return Err(self.error("negative id or id beyond 4294967295 in list"));
        }
        Ok(ranges)
    }
}

#[derive(Default)]
struct Orientation {
    pid: Option<Id>,
    orient: Option<Orient>,
}

struct Eig {
    count: u32,
    f_min: Option<f64>,
    f_max: Option<f64>,
    method: String,
}

struct Import {
    model: Model,
    warnings: Warnings,
    keep: BTreeSet<usize>,
    budget: Budget,
    grdset: (Id, Id, Dofs),
    baror: Orientation,
    beamor: Orientation,
}

fn insert<T: PartialEq>(map: &mut BTreeMap<Id, T>, id: Id, value: T, v: View) -> Result<(), Error> {
    match map.get(&id) {
        Some(old) if *old != value => Err(v.error(format!("id {id} is defined twice"))),
        _ => {
            map.insert(id, value);
            Ok(())
        }
    }
}

fn is_property_card(name: &str) -> bool {
    matches!(
        name,
        "PROD"
            | "PBAR"
            | "PBARL"
            | "PBEAM"
            | "PBEAML"
            | "PSHELL"
            | "PQUAD1"
            | "PTRIA1"
            | "PCOMP"
            | "PSOLID"
            | "PSHEAR"
            | "PELAS"
            | "PBUSH"
    )
}

fn is_element_card(name: &str) -> bool {
    matches!(
        name,
        "CROD"
            | "CONROD"
            | "CBAR"
            | "CBEAM"
            | "CBUSH"
            | "CELAS1"
            | "CELAS2"
            | "CONM2"
            | "CTRIA3"
            | "CQUAD4"
            | "CQUAD1"
            | "CTRIA1"
            | "CTRIA6"
            | "CQUAD8"
            | "CSHEAR"
            | "CTETRA"
            | "CPENTA"
            | "CHEXA"
            | "RBE2"
            | "RBE3"
    )
}

pub(crate) fn import(lines: Vec<Line>, opts: &ReadOptions) -> Result<Imported, Error> {
    let mut warnings = Warnings::default();
    let mut budget = Budget::new(opts.max_generated);
    let comments = Comments::read(&lines, &mut budget, &mut warnings);
    let begin = deck::begin_bulk(&lines);
    let bulk: &[Line] = match begin {
        Some(i) => &lines[i + 1..],
        None => {
            if let Some(l) = lines.iter().find(|l| {
                let code = l.code().trim();
                code.eq_ignore_ascii_case("CEND")
                    || code
                        .get(..4)
                        .is_some_and(|w| w.eq_ignore_ascii_case("SOL "))
            }) {
                return Err(l.error("BEGIN BULK", "deck has control sections but no BEGIN BULK"));
            }
            &lines
        }
    };

    // Replicator lines are written out before the entries are put together.
    let written_out;
    let expanded: Vec<Line>;
    let bulk = if bulk.iter().any(|l| l.text.starts_with('=')) {
        written_out = deck::replicate(bulk, &mut budget)?;
        expanded = written_out
            .iter()
            .map(|l| Line {
                file: l.file,
                number: l.number,
                text: &l.text,
            })
            .collect();
        &expanded[..]
    } else {
        bulk
    };

    let head: &[Line] = begin.map_or(&[], |i| &lines[..i]);
    let mut control = if head
        .iter()
        .any(|l| !l.code().trim().is_empty() && deck::include_rest(l.text).is_none())
    {
        Some(control::parse(head, &mut warnings, &mut budget)?)
    } else {
        None
    };

    let mut im = Import {
        model: Model::default(),
        warnings,
        budget,
        keep: BTreeSet::new(),
        grdset: (0, 0, Dofs::NONE),
        baror: Orientation::default(),
        beamor: Orientation::default(),
    };
    if control.is_none() {
        // INCLUDE statements ahead of BEGIN BULK have nowhere else to go.
        for l in head.iter().filter(|l| deck::include_rest(l.text).is_some()) {
            im.warnings
                .add("INCLUDE before BEGIN BULK was not followed");
            im.model.passthrough.push(Passthrough {
                dialect: DIALECT,
                text: l.text.to_string(),
            });
        }
    }

    let cards = deck::cards(bulk)?;
    let mut scratch = Fields::default();

    for k in 0..cards.len() {
        if matches!(cards.name(k), "GRDSET" | "BAROR" | "BEAMOR") {
            im.defaults(view(&cards, k, &mut scratch))?;
        }
    }

    let mut cord1 = Vec::new();
    let mut absolute_mass = Vec::new();
    let mut conrods = Vec::new();
    let mut thermal = Vec::new();
    let mut used_pids = BTreeSet::new();
    for k in 0..cards.len() {
        let name = cards.name(k);
        // Ids of property cards, including kinds kept as text.
        if name.starts_with('P') && !name.starts_with("PLO") && name != "PARAM" {
            used_pids.extend(view(&cards, k, &mut scratch).text(0).parse::<Id>().ok());
        }
        match name {
            "GRID" => im.grid(view(&cards, k, &mut scratch))?,
            "CORD2R" | "CORD2C" | "CORD2S" => im.cord2(view(&cards, k, &mut scratch))?,
            "CORD1R" | "CORD1C" | "CORD1S" => {
                let v = view(&cards, k, &mut scratch);
                for base in [0, 4] {
                    if base == 0 || !v.blank(4..8) {
                        let g = [v.id(base + 1)?, v.id(base + 2)?, v.id(base + 3)?];
                        cord1.push((v.id(base)?, coord_kind(name), g, k));
                    }
                }
            }
            "MAT1" | "MAT2" | "MAT8" => im.material(view(&cards, k, &mut scratch))?,
            "MAT9" => im.mat9(view(&cards, k, &mut scratch), k)?,
            "MAT4" => thermal.push(k),
            "CONROD" => conrods.push(k),
            "CONM2" if view(&cards, k, &mut scratch).int(2)? == Some(-1) => absolute_mass.push(k),
            name if is_property_card(name) => im.property(view(&cards, k, &mut scratch), k)?,
            name if is_element_card(name) => im.element(view(&cards, k, &mut scratch), k)?,
            _ => {}
        }
    }

    // CORD1x need grid positions, which may depend on other systems.
    while !cord1.is_empty() {
        let at = im.model.node_positions();
        let mut left = Vec::new();
        let before = cord1.len();
        for (cid, kind, g, k) in cord1 {
            match (at.get(&g[0]), at.get(&g[1]), at.get(&g[2])) {
                (Some(&origin), Some(&z_point), Some(&xz_point)) => {
                    let cs = CoordSys {
                        id: cid,
                        title: String::new(),
                        kind,
                        ref_cs: 0,
                        origin,
                        z_point,
                        xz_point,
                    };
                    let v = view(&cards, k, &mut scratch);
                    finite(v, &[origin, z_point, xz_point].concat())?;
                    insert(&mut im.model.coord_systems, cid, cs, v)?;
                    im.warnings.add(
                        "CORD1x converted to the three-point (CORD2x) form in basic coordinates",
                    );
                }
                _ => left.push((cid, kind, g, k)),
            }
        }
        if left.len() == before {
            if let Some(&(cid, _, _, k)) = left.first() {
                let v = view(&cards, k, &mut scratch);
                return Err(v.error(format!(
                    "system {cid}: grid points missing or circular definition"
                )));
            }
        }
        cord1 = left;
    }

    if !absolute_mass.is_empty() {
        let at = im.model.node_positions();
        for k in absolute_mass {
            let v = view(&cards, k, &mut scratch);
            let g = v.id(1)?;
            let p = at
                .get(&g)
                .ok_or_else(|| v.error(format!("CID -1 needs the position of grid {g}")))?;
            let x: [f64; 3] = v.reals(4)?;
            let offset = [x[0] - p[0], x[1] - p[1], x[2] - p[2]];
            finite(v, &offset)?;
            im.mass(v, 0, offset)?;
            im.warnings
                .add("CONM2 with CID -1 converted to an offset in the basic system");
        }
    }

    im.conrods(&conrods, &used_pids, &cards, &mut scratch)?;

    // A MAT4 that only gives a film coefficient belongs to PCONV.
    let mut film_materials = BTreeMap::new();
    for k in thermal {
        let v = view(&cards, k, &mut scratch);
        let mid = v.id(0)?;
        let film = !im.model.materials.contains_key(&mid)
            && v.blank(1..4)
            && !v.text(4).is_empty()
            && v.blank(5..v.len().max(5));
        if film {
            film_materials.insert(mid, (v.real(4)?, k));
            continue;
        }
        match im.model.materials.get_mut(&mid) {
            Some(m) if m.thermal.is_none() && v.blank(3..v.len().max(3)) => {
                m.thermal = Some(Thermal {
                    conductivity: v.real(1)?,
                    specific_heat: v.real(2)?,
                });
            }
            _ => im.unsupported(
                k,
                "MAT4: kept unchanged (no matching material, or fields the model cannot hold)",
            ),
        }
    }

    // Loads, constraints, solution data.
    let mut eigs: BTreeMap<Id, (Eig, usize)> = BTreeMap::new();
    let mut params: BTreeMap<String, String> = BTreeMap::new();
    let mut adds = Vec::new();
    let mut later = Vec::new();
    for k in 0..cards.len() {
        match cards.name(k) {
            name if dynamic::is_card(name) => later.push(k),
            "FORCE" | "MOMENT" | "PLOAD2" | "PLOAD4" | "GRAV" | "TEMP" | "TEMPD" | "SPCD"
            | "RFORCE" => im.load(view(&cards, k, &mut scratch))?,
            "LOAD" => im.combination(view(&cards, k, &mut scratch))?,
            "SPC" | "SPC1" | "MPC" => im.constraint(view(&cards, k, &mut scratch))?,
            "SPCADD" | "MPCADD" => adds.push(k),
            "EIGRL" | "EIGR" | "EIGB" if control.is_some() => {
                let v = view(&cards, k, &mut scratch);
                let sid = v.id(0)?;
                eigs.insert(sid, (im.eig(v)?, k));
            }
            "PARAM" if control.is_some() => {
                let v = view(&cards, k, &mut scratch);
                let values: Vec<&str> = (1..v.len())
                    .map(|i| v.text(i))
                    .filter(|s| !s.is_empty())
                    .collect();
                if v.text(0).is_empty() {
                    return Err(v.error("parameter name missing"));
                }
                params.insert(v.text(0).to_string(), values.join(","));
            }
            name @ ("EIGRL" | "EIGR" | "EIGB" | "PARAM") => {
                im.unsupported(
                    k,
                    &format!("{name}: kept unchanged (deck has no case control)"),
                );
            }
            "GRID" | "GRDSET" | "BAROR" | "BEAMOR" | "CORD2R" | "CORD2C" | "CORD2S" | "CORD1R"
            | "CORD1C" | "CORD1S" | "MAT1" | "MAT2" | "MAT4" | "MAT8" | "MAT9" => {}
            name if is_property_card(name) || is_element_card(name) => {}
            "INCLUDE" => im.unsupported(
                k,
                "INCLUDE: not followed, kept unchanged (read the deck from a file)",
            ),
            name => im.unsupported(k, &format!("{name}: card not recognised, kept unchanged")),
        }
    }
    for k in adds {
        im.add_sets(view(&cards, k, &mut scratch))?;
    }

    if let Some(c) = &mut control {
        params.extend(std::mem::take(&mut c.params));
    }
    let (taken, used) = im.dynamic(
        &cards,
        &later,
        &film_materials,
        control.as_ref().map(|c| (c.solution, &c.cases[..])),
        &mut eigs,
        &mut params,
    )?;
    for &(_, k) in film_materials.values() {
        if !used.contains(&k) {
            im.unsupported(k, "MAT4: kept unchanged (film coefficient not used)");
        }
    }
    let analysis = control.map(|c| im.analysis(c, &mut eigs, params, &comments, taken));
    for (_, (_, k)) in eigs {
        let name = cards.name(k);
        im.unsupported(
            k,
            &format!("{name}: kept unchanged (not used by the solution)"),
        );
    }
    if let Some((analysis, title)) = analysis {
        im.model.title = title;
        im.model.analyses.insert(analysis.id, analysis);
    } else {
        im.model.title = comments.title.clone().unwrap_or_default();
    }

    for &k in &im.keep {
        im.model.passthrough.push(Passthrough {
            dialect: DIALECT,
            text: cards.text(k),
        });
    }
    comments.apply(&mut im.model);

    Ok(Imported {
        model: im.model,
        warnings: im.warnings.finish(),
    })
}

/// The ids of a list, each charged to `budget` when it came from a range. A
/// range skips ids `map` does not hold, unless `map` is empty.
fn listed<T>(
    ranges: &[IdRange],
    map: &BTreeMap<Id, T>,
    budget: &mut Budget,
) -> Result<Vec<Id>, String> {
    let mut out = Vec::new();
    for r in ranges {
        // `View::ranges` has checked that both ends are ids.
        let (first, last, step) = (r.first as Id, r.last as Id, r.step);
        if !r.ranged {
            out.extend((first != 0).then_some(first));
        } else if map.is_empty() {
            budget.charge(r.count())?;
            out.extend(
                (0..r.count() as i64)
                    .map(|k| (r.first + k * step) as Id)
                    .filter(|&id| id != 0),
            );
        } else {
            let found = map
                .range(first..=last)
                .map(|e| *e.0)
                .filter(|&id| id != 0 && i64::from(id - first) % step == 0);
            let before = out.len();
            out.extend(found);
            budget.charge(out.len() - before)?;
        }
    }
    Ok(out)
}

fn coord_kind(name: &str) -> CoordKind {
    match name.chars().last() {
        Some('C') => CoordKind::Cylindrical,
        Some('S') => CoordKind::Spherical,
        _ => CoordKind::Rectangular,
    }
}

impl Import {
    /// Keeps card `k` as text.
    fn unsupported(&mut self, k: usize, warning: &str) {
        self.keep.insert(k);
        self.warnings.add(warning);
    }

    fn defaults(&mut self, v: View) -> Result<(), Error> {
        match v.name {
            "GRDSET" => self.grdset = (v.id0(1)?, v.id0(5)?, v.dofs(6)?),
            name @ ("BAROR" | "BEAMOR") => {
                let orient = if v.blank(4..7) {
                    None
                } else {
                    Some(orientation(v, 4)?)
                };
                let value = Orientation {
                    pid: v.opt_id(1)?,
                    orient,
                };
                if name == "BAROR" {
                    self.baror = value;
                } else {
                    self.beamor = value;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn grid(&mut self, v: View) -> Result<(), Error> {
        let id = v.id(0)?;
        let cs = v.opt_id(1)?.unwrap_or(self.grdset.0);
        let out_cs = match v.text(5) {
            "" => self.grdset.1,
            "-1" => {
                self.warnings.add("GRID CD = -1 (fluid point) read as 0");
                0
            }
            _ => v.id0(5)?,
        };
        let permanent_spc = if v.text(6).is_empty() {
            self.grdset.2
        } else {
            v.dofs(6)?
        };
        if !v.text(7).is_empty() && v.text(7) != "0" {
            self.warnings.add("GRID superelement id dropped");
        }
        let node = Node {
            id,
            cs,
            xyz: v.reals(2)?,
            out_cs,
            permanent_spc,
        };
        insert(&mut self.model.nodes, id, node, v)
    }

    fn cord2(&mut self, v: View) -> Result<(), Error> {
        let id = v.id(0)?;
        let cs = CoordSys {
            id,
            title: String::new(),
            kind: coord_kind(v.name),
            ref_cs: v.id0(1)?,
            origin: v.reals(2)?,
            z_point: v.reals(5)?,
            xz_point: v.reals(8)?,
        };
        insert(&mut self.model.coord_systems, id, cs, v)
    }

    fn element(&mut self, v: View, k: usize) -> Result<(), Error> {
        let id = v.id(0)?;
        let name = v.name;
        let pid_or_eid = |i: usize| -> Result<Id, Error> { Ok(v.opt_id(i)?.unwrap_or(id)) };
        let ids = |from: usize, n: usize| -> Result<Vec<Id>, Error> {
            (from..from + n).map(|i| v.id(i)).collect()
        };
        let element = |kind, pid, nodes, extra| Element {
            id,
            kind,
            pid,
            nodes,
            extra,
        };
        let e = match name {
            "CROD" => element(
                ElementKind::Rod,
                pid_or_eid(1)?,
                ids(2, 2)?,
                ElementExtra::None,
            ),
            "CBAR" | "CBEAM" => {
                let beam = name == "CBEAM";
                let oror = if beam { &self.beamor } else { &self.baror };
                let pid = v.opt_id(1)?.or(oror.pid).unwrap_or(id);
                let orient = if v.blank(4..7) {
                    oror.orient
                        .clone()
                        .ok_or_else(|| v.error("no orientation vector or node"))?
                } else {
                    orientation(v, 4)?
                };
                let offt = v.text(7);
                if !offt.is_empty() && offt != "GGG" {
                    self.warnings
                        .add(format!("{name}: OFFT / BIT value dropped"));
                }
                if beam && !v.blank(16..18) {
                    self.warnings.add("CBEAM: warping scalar points dropped");
                }
                let extra = ElementExtra::Line {
                    orient,
                    pins_a: v.dofs(8)?,
                    pins_b: v.dofs(9)?,
                    offset_a: v.reals(10)?,
                    offset_b: v.reals(13)?,
                };
                let kind = if beam {
                    ElementKind::Beam
                } else {
                    ElementKind::Bar
                };
                element(kind, pid, ids(2, 2)?, extra)
            }
            "CBUSH" => {
                // CID, S, OCID, S1-S3. S = 0.5 and OCID = -1 are the defaults
                // (S1-S3 are then ignored).
                if !v.blank(13..v.len().max(13)) {
                    self.unsupported(k, "CBUSH: fields after S3 cannot be held, kept unchanged");
                    return Ok(());
                }
                let ocid = match v.text(9) {
                    "" | "-1" => None,
                    _ => v.opt_id(9)?,
                };
                let data = sf_model::BushData {
                    cid: v.opt_id(7)?,
                    s: v.opt_real(8)?.filter(|&s| s != 0.5),
                    ocid,
                    offset: if ocid.is_some() {
                        v.reals(10)?
                    } else {
                        [0.0; 3]
                    },
                };
                if data != sf_model::BushData::default() {
                    self.model.bush_data.insert(id, data);
                }
                let mut nodes = vec![v.id(2)?];
                nodes.extend(v.opt_id(3)?.filter(|&g| g > 0));
                let orient = if v.blank(4..7) {
                    Orient::Vector([0.0; 3])
                } else {
                    orientation(v, 4)?
                };
                let extra = ElementExtra::Line {
                    orient,
                    offset_a: [0.0; 3],
                    offset_b: [0.0; 3],
                    pins_a: Dofs::NONE,
                    pins_b: Dofs::NONE,
                };
                element(ElementKind::Bush, pid_or_eid(1)?, nodes, extra)
            }
            "CELAS1" | "CELAS2" => {
                let inline = name == "CELAS2";
                let ends = [(v.id0(2)?, v.component(3)?), (v.id0(4)?, v.component(5)?)];
                let used: Vec<(Id, u8)> = ends.into_iter().filter(|e| e.0 > 0).collect();
                let Some(&first) = used.first() else {
                    return Err(v.error("spring has no grid or scalar point"));
                };
                let extra = ElementExtra::Spring {
                    dof_a: first.1,
                    dof_b: used.get(1).map_or(0, |e| e.1),
                    k: if inline { Some(v.real(1)?) } else { None },
                    ge: if inline { v.real(6)? } else { 0.0 },
                    s: if inline { v.real(7)? } else { 0.0 },
                };
                let pid = if inline { 0 } else { pid_or_eid(1)? };
                element(
                    ElementKind::Spring,
                    pid,
                    used.iter().map(|e| e.0).collect(),
                    extra,
                )
            }
            "CONM2" => return self.mass(v, v.id0(2)?, v.reals(4)?),
            "CTRIA3" => self.shell(v, ElementKind::Tria3, ids(2, 3)?, 5, 6, 9, 10)?,
            "CQUAD4" => self.shell(v, ElementKind::Quad4, ids(2, 4)?, 6, 7, 9, 10)?,
            // NASTRAN-95 plate elements: read as the CQUAD4 / CTRIA3 of today.
            "CQUAD1" => {
                self.warnings.add("CQUAD1: read as CQUAD4");
                self.shell(v, ElementKind::Quad4, ids(2, 4)?, 6, 7, 9, 10)?
            }
            "CTRIA1" => {
                self.warnings.add("CTRIA1: read as CTRIA3");
                self.shell(v, ElementKind::Tria3, ids(2, 3)?, 5, 6, 9, 10)?
            }
            "CTRIA6" => {
                let (kind, nodes) =
                    self.midsides(v, 3, 6, ElementKind::Tria3, ElementKind::Tria6)?;
                self.shell(v, kind, nodes, 8, 9, 13, 10)?
            }
            "CQUAD8" => {
                let (kind, nodes) =
                    self.midsides(v, 4, 8, ElementKind::Quad4, ElementKind::Quad8)?;
                self.shell(v, kind, nodes, 14, 15, 16, 10)?
            }
            "CSHEAR" => element(
                ElementKind::Shear,
                pid_or_eid(1)?,
                ids(2, 4)?,
                ElementExtra::None,
            ),
            "CTETRA" | "CPENTA" | "CHEXA" => {
                let (corners, all, low, high) = match name {
                    "CTETRA" => (4, 10, ElementKind::Tetra4, ElementKind::Tetra10),
                    "CPENTA" => (6, 15, ElementKind::Penta6, ElementKind::Penta15),
                    _ => (8, 20, ElementKind::Hexa8, ElementKind::Hexa20),
                };
                let (kind, nodes) = self.midsides(v, corners, all, low, high)?;
                element(kind, pid_or_eid(1)?, nodes, ElementExtra::None)
            }
            "RBE2" => {
                let independent = v.id(1)?;
                let dependent_dofs = v.dofs(2)?;
                let mut end = v.len();
                while end > 3 && v.text(end - 1).is_empty() {
                    end -= 1;
                }
                let mut alpha = 0.0;
                if end > 3 && num::looks_real(v.text(end - 1)) {
                    alpha = v.real(end - 1)?;
                    end -= 1;
                }
                let tokens: Vec<&str> = (3..end).map(|i| v.text(i)).collect();
                let ranges = id_ranges(&tokens).ok_or_else(|| v.error("bad grid list"))?;
                let list = expand(&ranges, &mut self.budget).map_err(|e| v.error(e))?;
                let mut nodes = vec![independent];
                for (g, _) in list {
                    nodes.push(Id::try_from(g).map_err(|_| v.error("negative grid id"))?);
                }
                element(
                    ElementKind::Rigid,
                    0,
                    nodes,
                    ElementExtra::Rigid {
                        dependent_dofs,
                        alpha,
                    },
                )
            }
            "RBE3" => return self.rbe3(v, k),
            _ => return Ok(()),
        };
        insert(&mut self.model.elements, id, e, v)
    }

    fn mass(&mut self, v: View, cs: Id, offset: V3) -> Result<(), Error> {
        let id = v.id(0)?;
        let e = Element {
            id,
            kind: ElementKind::Mass,
            pid: 0,
            nodes: vec![v.id(1)?],
            extra: ElementExtra::Mass {
                cs,
                mass: v.real(3)?,
                offset,
                inertia: v.reals(8)?,
            },
        };
        insert(&mut self.model.elements, id, e, v)
    }

    /// Reads `all` node fields from field index 2; drops to the linear element
    /// when every midside field is blank.
    fn midsides(
        &mut self,
        v: View,
        corners: usize,
        all: usize,
        linear: ElementKind,
        quadratic: ElementKind,
    ) -> Result<(ElementKind, Vec<Id>), Error> {
        let mut nodes: Vec<Id> = (2..2 + corners)
            .map(|i| v.id(i))
            .collect::<Result<_, _>>()?;
        let mid: Vec<Id> = (2 + corners..2 + all)
            .map(|i| v.id0(i))
            .collect::<Result<_, _>>()?;
        if mid.iter().all(|&g| g == 0) {
            if matches!(v.name, "CTRIA6" | "CQUAD8") {
                self.warnings.add(format!(
                    "{} without midside nodes read as a linear element",
                    v.name
                ));
            }
            return Ok((linear, nodes));
        }
        if mid.contains(&0) {
            self.warnings.add(format!(
                "{}: missing midside nodes are recorded as 0",
                v.name
            ));
        }
        nodes.extend(mid);
        Ok((quadratic, nodes))
    }

    #[allow(clippy::too_many_arguments)]
    fn shell(
        &mut self,
        v: View,
        kind: ElementKind,
        nodes: Vec<Id>,
        theta: usize,
        zoffs: usize,
        tflag: usize,
        thick: usize,
    ) -> Result<Element, Error> {
        let id = v.id(0)?;
        let material_angle = match v.text(theta) {
            "" => MaterialAngle::Theta(0.0),
            s if num::parse_int(s).is_some() => MaterialAngle::Cs(v.id0(theta)?),
            _ => MaterialAngle::Theta(v.real(theta)?),
        };
        let corners = if matches!(kind, ElementKind::Tria3 | ElementKind::Tria6) {
            3
        } else {
            4
        };
        let mut corner_thickness = None;
        if !v.blank(thick..thick + corners) {
            if v.int(tflag)?.unwrap_or(0) == 0 {
                let mut t = [0.0; 4];
                for (i, t) in t.iter_mut().enumerate().take(corners) {
                    *t = v.real(thick + i)?;
                }
                corner_thickness = Some(t);
            } else {
                self.warnings
                    .add("relative corner thickness (TFLAG = 1) dropped");
            }
        }
        let extra = ElementExtra::Shell {
            material_angle,
            z_offset: v.real(zoffs)?,
            corner_thickness,
        };
        Ok(Element {
            id,
            kind,
            pid: v.opt_id(1)?.unwrap_or(id),
            nodes,
            extra,
        })
    }

    fn rbe3(&mut self, v: View, k: usize) -> Result<(), Error> {
        let id = v.id(0)?;
        let reference = v.id(2)?;
        let ref_dofs = v.dofs(3)?;
        let mut terms: Vec<InterpTerm> = Vec::new();
        let mut i = 4;
        while i < v.len() {
            let s = v.text(i);
            if s.is_empty() {
                i += 1;
            } else if s == "UM" {
                self.unsupported(k, "RBE3: a UM set cannot be held, card kept unchanged");
                return Ok(());
            } else if s == "ALPHA" {
                let alpha = (i + 1..v.len()).find(|&j| !v.text(j).is_empty());
                if let Some(j) = alpha {
                    if v.real(j)? != 0.0 {
                        self.unsupported(k, "RBE3: ALPHA cannot be held, card kept unchanged");
                        return Ok(());
                    }
                }
                break;
            } else if num::looks_real(s) {
                let weight = v.real(i)?;
                let c = (i + 1..v.len())
                    .find(|&j| !v.text(j).is_empty())
                    .ok_or_else(|| v.error("weight without components"))?;
                terms.push(InterpTerm {
                    weight,
                    dofs: v.dofs(c)?,
                    nodes: Vec::new(),
                });
                i = c + 1;
            } else {
                let g = v.id(i)?;
                match terms.last_mut() {
                    Some(t) => t.nodes.push(g),
                    None => return Err(v.bad(i, "a weight factor")),
                }
                i += 1;
            }
        }
        if terms.is_empty() {
            return Err(v.error("no weight groups"));
        }
        let mut nodes = vec![reference];
        nodes.extend(terms.iter().flat_map(|t| t.nodes.iter().copied()));
        let e = Element {
            id,
            kind: ElementKind::Interp,
            pid: 0,
            nodes,
            extra: ElementExtra::Interp { ref_dofs, terms },
        };
        insert(&mut self.model.elements, id, e, v)
    }

    fn conrods(
        &mut self,
        conrods: &[usize],
        used: &BTreeSet<Id>,
        cards: &Cards,
        scratch: &mut Fields,
    ) -> Result<(), Error> {
        let mut next = used
            .iter()
            .chain(self.model.properties.keys())
            .max()
            .copied()
            .unwrap_or(0);
        let mut made: HashMap<[u64; 5], Id> = HashMap::new();
        for &k in conrods {
            let v = view(cards, k, scratch);
            let id = v.id(0)?;
            let (mid, area, j, c, nsm) = (v.id(3)?, v.real(4)?, v.real(5)?, v.real(6)?, v.real(7)?);
            let key = [
                u64::from(mid),
                area.to_bits(),
                j.to_bits(),
                c.to_bits(),
                nsm.to_bits(),
            ];
            let pid = match made.get(&key) {
                Some(&p) => p,
                None => {
                    next = next
                        .checked_add(1)
                        .ok_or_else(|| v.error("no free property id"))?;
                    let data = PropertyData::Rod {
                        mid,
                        area,
                        j,
                        c,
                        nsm,
                    };
                    self.model.properties.insert(
                        next,
                        Property {
                            id: next,
                            title: String::new(),
                            data,
                        },
                    );
                    made.insert(key, next);
                    self.warnings.add(format!(
                        "CONROD: property {next} created to hold its section"
                    ));
                    next
                }
            };
            let e = Element {
                id,
                kind: ElementKind::Rod,
                pid,
                nodes: vec![v.id(1)?, v.id(2)?],
                extra: ElementExtra::None,
            };
            insert(&mut self.model.elements, id, e, v)?;
        }
        Ok(())
    }

    fn add_property(&mut self, v: View, id: Id, data: PropertyData) -> Result<(), Error> {
        insert(
            &mut self.model.properties,
            id,
            Property {
                id,
                title: String::new(),
                data,
            },
            v,
        )
    }

    fn property(&mut self, v: View, k: usize) -> Result<(), Error> {
        let id = v.id(0)?;
        let data = match v.name {
            "PROD" => PropertyData::Rod {
                mid: v.id(1)?,
                area: v.real(2)?,
                j: v.real(3)?,
                c: v.real(4)?,
                nsm: v.real(5)?,
            },
            "PBAR" => {
                let shear =
                    |i| -> Result<Option<f64>, Error> { Ok(v.opt_real(i)?.filter(|&k| k != 0.0)) };
                let mut stress_points = [[0.0; 2]; 4];
                for (n, p) in stress_points.iter_mut().enumerate() {
                    *p = v.reals(8 + 2 * n)?;
                }
                let section = BarSection {
                    area: v.real(2)?,
                    i1: v.real(3)?,
                    i2: v.real(4)?,
                    j: v.real(5)?,
                    nsm: v.real(6)?,
                    i12: v.real(18)?,
                    stress_points,
                };
                PropertyData::Bar {
                    mid: v.id(1)?,
                    section,
                    k1: shear(16)?,
                    k2: shear(17)?,
                    shape: None,
                }
            }
            "PBARL" => self.pbarl(v)?,
            "PBEAM" => self.pbeam(v)?,
            "PBEAML" => match self.pbeaml(v)? {
                Some(data) => data,
                None => {
                    self.unsupported(
                        k,
                        "PBEAML: stations of an unknown shape, card kept unchanged",
                    );
                    return Ok(());
                }
            },
            "PSHELL" => {
                let mid2 = match v.text(3) {
                    "-1" => {
                        self.warnings
                            .add("PSHELL: MID2 = -1 (plane strain) dropped");
                        None
                    }
                    _ => v.opt_id(3)?,
                };
                PropertyData::Shell {
                    mid: v.id0(1)?,
                    thickness: v.real(2)?,
                    mid_bend: mid2,
                    bend_ratio: v.real_or(4, 1.0)?,
                    mid_shear: v.opt_id(5)?,
                    shear_ratio: v.real_or(6, 0.833333)?,
                    nsm: v.real(7)?,
                    z1: v.opt_real(8)?,
                    z2: v.opt_real(9)?,
                    mid_coupling: v.opt_id(10)?,
                }
            }
            "PQUAD1" | "PTRIA1" => {
                let thickness = v.real(2)?;
                // PID MID1 T1 MID2 I MID3 T3 NSM Z1 Z2. PSHELL states the
                // bending stiffness as 12 I / T^3, which needs a membrane.
                if thickness.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                    return Err(v.error("a plate without membrane thickness cannot be held"));
                }
                self.warnings
                    .add("PQUAD1 / PTRIA1: read as PSHELL (12I/T^3, T3/T)");
                let mid_bend = v.opt_id(3)?;
                let mid_shear = v.opt_id(5)?;
                let shear = v.real(6)?;
                PropertyData::Shell {
                    mid: v.id0(1)?,
                    thickness,
                    mid_bend,
                    bend_ratio: match mid_bend {
                        Some(_) => 12.0 * v.real(4)? / thickness.powi(3),
                        None => 1.0,
                    },
                    mid_shear,
                    shear_ratio: if shear > 0.0 {
                        shear / thickness
                    } else {
                        0.833333
                    },
                    nsm: v.real(7)?,
                    z1: v.opt_real(8)?,
                    z2: v.opt_real(9)?,
                    mid_coupling: None,
                }
            }
            "PCOMP" => {
                let mut plies: Vec<Ply> = Vec::new();
                let mut i = 8;
                while i < v.len() {
                    if !v.blank(i..i + 4) {
                        let last = plies.last();
                        let mid = v
                            .opt_id(i)?
                            .or(last.map(|p| p.mid))
                            .ok_or_else(|| v.bad(i, "a material id"))?;
                        let thickness = match v.opt_real(i + 1)? {
                            Some(t) => t,
                            None => last
                                .map(|p| p.thickness)
                                .ok_or_else(|| v.bad(i + 1, "a ply thickness"))?,
                        };
                        let output = match v.text(i + 3) {
                            "YES" => true,
                            "" | "NO" => false,
                            _ => return Err(v.bad(i + 3, "YES or NO")),
                        };
                        plies.push(Ply {
                            mid,
                            thickness,
                            angle: v.real(i + 2)?,
                            output,
                        });
                    }
                    i += 4;
                }
                PropertyData::Laminate {
                    z0: v.opt_real(1)?,
                    nsm: v.real(2)?,
                    allowable_shear: v.real(3)?,
                    failure_theory: v.text(4).to_string(),
                    tref: v.real(5)?,
                    ge: v.real(6)?,
                    layup: v.text(7).to_string(),
                    plies,
                }
            }
            "PSOLID" => {
                let material_cs = match v.text(2) {
                    "-1" => {
                        self.warnings
                            .add("PSOLID: CORDM = -1 (element system) dropped");
                        None
                    }
                    _ => v.opt_id(2)?,
                };
                let options = sf_model::SolidOptions {
                    integration: v.text(3).to_string(),
                    stress: v.text(4).to_string(),
                    isop: v.text(5).to_string(),
                    fctn: match v.text(6) {
                        "SMECH" => String::new(),
                        other => other.to_string(),
                    },
                };
                if !options.is_blank() {
                    self.model.solid_options.insert(id, options);
                }
                PropertyData::Solid {
                    mid: v.id(1)?,
                    material_cs,
                }
            }
            "PSHEAR" => {
                if v.real(4)? != 0.0 || v.real(5)? != 0.0 {
                    self.warnings.add("PSHEAR: F1 / F2 dropped");
                }
                PropertyData::Shear {
                    mid: v.id(1)?,
                    thickness: v.real(2)?,
                    nsm: v.real(3)?,
                }
            }
            "PELAS" => {
                if !v.blank(4..8) {
                    let second = v.id(4)?;
                    self.add_property(
                        v,
                        second,
                        PropertyData::Spring {
                            k: v.real(5)?,
                            ge: v.real(6)?,
                            s: v.real(7)?,
                        },
                    )?;
                }
                PropertyData::Spring {
                    k: v.real(1)?,
                    ge: v.real(2)?,
                    s: v.real(3)?,
                }
            }
            "PBUSH" => {
                let (mut stiffness, mut damping, mut ge) = ([0.0; 6], [0.0; 6], 0.0);
                let mut i = 1;
                while i < v.len() {
                    match v.text(i) {
                        "K" => stiffness = v.reals(i + 1)?,
                        "B" => damping = v.reals(i + 1)?,
                        "GE" => {
                            let all: [f64; 6] = v.reals(i + 1)?;
                            ge = all[0];
                            if all[1..].iter().any(|&g| g != 0.0 && g != ge) {
                                self.warnings.add("PBUSH: only the first GE value is kept");
                            }
                        }
                        "" => {}
                        _ => self.warnings.add("PBUSH: recovery or mass data dropped"),
                    }
                    i += 8;
                }
                PropertyData::Bush {
                    k: stiffness,
                    b: damping,
                    ge,
                }
            }
            _ => return Ok(()),
        };
        self.add_property(v, id, data)
    }

    fn pbarl(&mut self, v: View) -> Result<PropertyData, Error> {
        let (mid, kind, mut dims, nsm) = self.library_header(v)?;
        let count = dim_count(&kind);
        if let Some(n) = count {
            if (8 + n + 1..v.len()).any(|i| !v.text(i).is_empty()) {
                return Err(v.error(format!("too many dimensions for {kind}")));
            }
        }
        dims.shrink_to_fit();
        let mut section = self.shape_section(v, &kind, &dims)?;
        section.nsm = nsm;
        Ok(PropertyData::Bar {
            mid,
            section,
            k1: None,
            k2: None,
            shape: Some(SectionShape { kind, dims }),
        })
    }

    /// Material, shape name, end A dimensions and NSM of PBARL / PBEAML.
    fn library_header(&mut self, v: View) -> Result<(Id, String, Vec<f64>, f64), Error> {
        let mid = v.id(1)?;
        if !matches!(v.text(2), "" | "MSCBML0") {
            self.warnings.add(format!(
                "{}: section library name replaced by MSCBML0",
                v.name
            ));
        }
        let kind = v.text(3).to_string();
        if kind.is_empty() {
            return Err(v.bad(3, "a section type"));
        }
        let (mut dims, mut nsm) = (Vec::new(), 0.0);
        match dim_count(&kind) {
            Some(n) => {
                for i in 8..8 + n {
                    dims.push(
                        v.opt_real(i)?
                            .ok_or_else(|| v.bad(i, "a section dimension"))?,
                    );
                }
                nsm = v.real(8 + n)?;
            }
            None => {
                for i in 8..v.len() {
                    if let Some(d) = v.opt_real(i)? {
                        dims.push(d);
                    }
                }
            }
        }
        Ok((mid, kind, dims, nsm))
    }

    fn shape_section(&mut self, v: View, kind: &str, dims: &[f64]) -> Result<BarSection, Error> {
        match section_properties(kind, dims) {
            Some(s) => {
                let points = s.stress_points.concat();
                finite(v, &[s.area, s.i1, s.i2, s.i12, s.j])?;
                finite(v, &points)?;
                Ok(s)
            }
            None => {
                self.warnings.add(format!(
                    "{}: constants of shape {kind} are not computed (left zero), the shape is kept",
                    v.name
                ));
                Ok(BarSection::default())
            }
        }
    }

    fn pbeaml(&mut self, v: View) -> Result<Option<PropertyData>, Error> {
        let kind = v.text(3);
        if dim_count(kind).is_none()
            && (8..v.len()).any(|i| matches!(v.text(i), "YES" | "NO" | "YESA"))
        {
            return Ok(None);
        }
        let (mid, kind, dims, nsm) = self.library_header(v)?;
        let mut a = self.shape_section(v, &kind, &dims)?;
        a.nsm = nsm;
        let mut end: Option<BarSection> = None;
        let mut stations = 0;
        if let Some(n) = dim_count(&kind) {
            let mut i = 8 + n + 1;
            let filled = (0..v.len())
                .rev()
                .find(|&j| !v.text(j).is_empty())
                .map_or(0, |j| j + 1);
            while i < filled {
                // SO, X/XB, dimensions, NSM
                if !matches!(v.text(i), "" | "YES" | "NO" | "YESA") {
                    return Err(v.bad(i, "a stress output flag YES or NO"));
                }
                let x = v.real_or(i + 1, 1.0)?;
                let mut d = Vec::new();
                for (j, &default) in dims.iter().enumerate() {
                    d.push(v.real_or(i + 2 + j, default)?);
                }
                let mut s = self.shape_section(v, &kind, &d)?;
                s.nsm = v.real_or(i + 2 + n, nsm)?;
                stations += 1;
                if (x - 1.0).abs() < 1e-9 || end.is_none() {
                    end = Some(s);
                }
                i += n + 3;
            }
        }
        if stations > 1 {
            self.warnings
                .add("PBEAML: intermediate stations dropped, the two ends are used");
        }
        let b = end.filter(|b| *b != a);
        let shape = if b.is_some() {
            self.warnings
                .add("PBEAML: tapered beam kept as section constants, the shape name is dropped");
            None
        } else {
            Some(SectionShape { kind, dims })
        };
        Ok(Some(PropertyData::Beam {
            mid,
            a,
            b,
            k1: None,
            k2: None,
            shape,
        }))
    }

    fn pbeam(&mut self, v: View) -> Result<PropertyData, Error> {
        let points = |from: usize| -> Result<[[f64; 2]; 4], Error> {
            Ok([
                v.reals(from)?,
                v.reals(from + 2)?,
                v.reals(from + 4)?,
                v.reals(from + 6)?,
            ])
        };
        let is_station = |from: usize| matches!(v.text(from), "YES" | "YESA" | "NO");
        let mut a = BarSection {
            area: v.real(2)?,
            i1: v.real(3)?,
            i2: v.real(4)?,
            i12: v.real(5)?,
            j: v.real(6)?,
            nsm: v.real(7)?,
            stress_points: [[0.0; 2]; 4],
        };
        let mut at = 8;
        if at < v.len() && !is_station(at) {
            a.stress_points = points(at)?;
            at += 8;
        }
        let mut end: Option<BarSection> = None;
        let mut stations = 0;
        while at < v.len() && is_station(at) {
            let x = v.real_or(at + 1, 1.0)?;
            let flag = v.text(at);
            let mut s = BarSection {
                area: v.real_or(at + 2, a.area)?,
                i1: v.real_or(at + 3, a.i1)?,
                i2: v.real_or(at + 4, a.i2)?,
                i12: v.real_or(at + 5, a.i12)?,
                j: v.real_or(at + 6, a.j)?,
                nsm: v.real_or(at + 7, a.nsm)?,
                stress_points: if flag == "YESA" {
                    a.stress_points
                } else {
                    [[0.0; 2]; 4]
                },
            };
            at += 8;
            if flag == "YES" {
                s.stress_points = points(at)?;
                at += 8;
            }
            stations += 1;
            if (x - 1.0).abs() < 1e-9 || end.is_none() {
                end = Some(s);
            }
        }
        if stations > 1 {
            self.warnings
                .add("PBEAM: intermediate stations dropped, the two ends are used");
        }
        // Shear factors default to 1; zero means no shear flexibility.
        let shear = |i| -> Result<Option<f64>, Error> {
            Ok(Some(v.real_or(i, 1.0)?).filter(|&k| k != 0.0))
        };
        let (k1, k2) = (shear(at)?, shear(at + 1)?);
        if (at + 2..v.len()).any(|i| v.opt_real(i).ok().flatten().is_some_and(|x| x != 0.0)) {
            self.warnings
                .add("PBEAM: shear relief, warping and mass offset data dropped");
        }
        Ok(PropertyData::Beam {
            mid: v.id(1)?,
            a,
            b: end,
            k1,
            k2,
            shape: None,
        })
    }

    fn material(&mut self, v: View) -> Result<(), Error> {
        let id = v.id(0)?;
        let data = match v.name {
            "MAT1" => {
                if !matches!(v.text(11), "" | "0") {
                    self.warnings.add("MAT1: MCSID dropped");
                }
                let (e, g, nu) = (v.opt_real(1)?, v.opt_real(2)?, v.opt_real(3)?);
                if e.is_none() && g.is_none() {
                    return Err(v.error("E and G are both blank"));
                }
                MaterialData::Isotropic {
                    e,
                    g,
                    nu,
                    rho: v.real(4)?,
                    alpha: v.real(5)?,
                    tref: v.real(6)?,
                    ge: v.real(7)?,
                    allowables: v.reals(8)?,
                }
            }
            "MAT2" => {
                if !matches!(v.text(16), "" | "0") {
                    self.warnings.add("MAT2: MCSID dropped");
                }
                MaterialData::Anisotropic2d {
                    g: v.reals(1)?,
                    rho: v.real(7)?,
                    alpha: v.reals(8)?,
                    tref: v.real(11)?,
                    ge: v.real(12)?,
                    allowables: v.reals(13)?,
                }
            }
            _ => {
                if v.real(17)? != 0.0 || v.real(18)? != 0.0 {
                    self.warnings.add("MAT8: F12 / STRN dropped");
                }
                MaterialData::Orthotropic2d {
                    e1: v.real(1)?,
                    e2: v.real(2)?,
                    nu12: v.real(3)?,
                    g12: v.real(4)?,
                    g1z: v.real(5)?,
                    g2z: v.real(6)?,
                    rho: v.real(7)?,
                    alpha: v.reals(8)?,
                    tref: v.real(10)?,
                    allowables: v.reals(11)?,
                    ge: v.real(16)?,
                }
            }
        };
        insert(
            &mut self.model.materials,
            id,
            Material {
                id,
                title: String::new(),
                data,
                plastic: Vec::new(),
                thermal: None,
            },
            v,
        )
    }

    /// MAT9 becomes engineering constants when it is orthotropic in the
    /// material axes; otherwise it stays as text.
    fn mat9(&mut self, v: View, k: usize) -> Result<(), Error> {
        let id = v.id(0)?;
        // Upper triangle of the 6x6 stiffness, row by row.
        let t: [f64; 21] = v.reals(1)?;
        let c = [[t[0], t[1], t[2]], [t[1], t[6], t[7]], [t[2], t[7], t[11]]];
        let coupling = [3, 4, 5, 8, 9, 10, 12, 13, 14, 16, 17, 19];
        let alpha: [f64; 6] = v.reals(23)?;
        let orthotropic =
            coupling.iter().all(|&i| t[i] == 0.0) && alpha[3..].iter().all(|&a| a == 0.0);
        let Some(s) =
            invert3(c).filter(|s| orthotropic && s[0][0] > 0.0 && s[1][1] > 0.0 && s[2][2] > 0.0)
        else {
            self.unsupported(k, "MAT9: general anisotropic material, card kept unchanged");
            return Ok(());
        };
        let e = [1.0 / s[0][0], 1.0 / s[1][1], 1.0 / s[2][2]];
        let nu = [-s[0][1] / s[0][0], -s[1][2] / s[1][1], -s[2][0] / s[2][2]];
        finite(v, &[e, nu].concat())?;
        let data = MaterialData::Orthotropic3d {
            e,
            nu,
            g: [t[15], t[18], t[20]],
            rho: v.real(22)?,
            alpha: [alpha[0], alpha[1], alpha[2]],
            tref: v.real(29)?,
            ge: v.real(30)?,
        };
        insert(
            &mut self.model.materials,
            id,
            Material {
                id,
                title: String::new(),
                data,
                plastic: Vec::new(),
                thermal: None,
            },
            v,
        )
    }

    fn push_load(&mut self, sid: Id, load: Load) {
        let set = self.model.load_sets.entry(sid).or_insert_with(|| LoadSet {
            id: sid,
            ..Default::default()
        });
        set.loads.push(load);
    }

    fn load(&mut self, v: View) -> Result<(), Error> {
        match v.name {
            name @ ("FORCE" | "MOMENT") => {
                let (sid, node, cs, f) = (v.id(0)?, v.id(1)?, v.id0(2)?, v.real(3)?);
                let n: V3 = v.reals(4)?;
                let vector = [f * n[0], f * n[1], f * n[2]];
                finite(v, &vector)?;
                let load = if name == "FORCE" {
                    Load::Force { node, cs, vector }
                } else {
                    Load::Moment { node, cs, vector }
                };
                self.push_load(sid, load);
            }
            "PLOAD2" => {
                let (sid, pressure) = (v.id(0)?, v.real(1)?);
                let ids = listed(&v.ranges(2)?, &self.model.elements, &mut self.budget)
                    .map_err(|e| v.error(e))?;
                for element in ids {
                    self.push_load(
                        sid,
                        Load::Pressure {
                            element,
                            pressure,
                            face: None,
                            direction: None,
                        },
                    );
                }
            }
            "PLOAD4" => self.pload4(v)?,
            "GRAV" => {
                let (sid, cs, a) = (v.id(0)?, v.id0(1)?, v.real(2)?);
                let n: V3 = v.reals(3)?;
                if !matches!(v.text(6), "" | "0") {
                    self.warnings.add("GRAV: MB dropped");
                }
                let accel = [a * n[0], a * n[1], a * n[2]];
                finite(v, &accel)?;
                self.push_load(sid, Load::Gravity { cs, accel });
            }
            "TEMP" => {
                let sid = v.id(0)?;
                for i in [1, 3, 5] {
                    if !v.text(i).is_empty() {
                        let load = Load::NodalTemperature {
                            node: v.id(i)?,
                            temperature: v.real(i + 1)?,
                        };
                        self.push_load(sid, load);
                    }
                }
            }
            "TEMPD" => {
                for i in [0, 2, 4, 6] {
                    if !v.text(i).is_empty() {
                        self.push_load(
                            v.id(i)?,
                            Load::DefaultTemperature {
                                temperature: v.real(i + 1)?,
                            },
                        );
                    }
                }
            }
            "SPCD" => {
                let sid = v.id(0)?;
                for i in [1, 4] {
                    if !v.text(i).is_empty() {
                        let load = Load::EnforcedDisplacement {
                            node: v.id(i)?,
                            dofs: v.dofs(i + 1)?,
                            value: v.real(i + 2)?,
                        };
                        self.push_load(sid, load);
                    }
                }
            }
            "RFORCE" => {
                let sid = v.id(0)?;
                if v.real(8)? != 0.0 {
                    self.warnings.add("RFORCE: angular acceleration dropped");
                }
                if !matches!(v.text(7), "" | "1") {
                    self.warnings.add("RFORCE: METHOD dropped");
                }
                let load = Load::RotationalVelocity {
                    node: v.id0(1)?,
                    cs: v.id0(2)?,
                    omega: v.real(3)?,
                    axis: v.reals(4)?,
                };
                self.push_load(sid, load);
            }
            _ => {}
        }
        Ok(())
    }

    fn pload4(&mut self, v: View) -> Result<(), Error> {
        let (sid, first) = (v.id(0)?, v.id(1)?);
        let p1 = v.real(2)?;
        let mut sum = p1;
        let mut uneven = false;
        for i in 3..6 {
            let p = v.real_or(i, p1)?;
            uneven |= p != p1;
            sum += p;
        }
        let pressure = if uneven {
            self.warnings
                .add("PLOAD4: varying corner pressures replaced by their mean");
            sum / 4.0
        } else {
            p1
        };
        let mut face = None;
        let mut last = first;
        if v.text(6) == "THRU" {
            last = v.id(7)?;
            if last < first {
                return Err(v.error("bad element range"));
            }
        } else if let Some(g1) = v.opt_id(6)?.filter(|&g| g > 0) {
            face = Some((g1, v.id0(7)?));
        }
        let direction = if v.blank(9..12) {
            None
        } else {
            Some((v.id0(8)?, v.reals(9)?))
        };
        if !matches!(v.text(12), "" | "SURF") || !matches!(v.text(13), "" | "NORM") {
            self.warnings.add("PLOAD4: SORL / LDIR options dropped");
        }
        let push = |im: &mut Import, element| {
            im.push_load(
                sid,
                Load::Pressure {
                    element,
                    pressure,
                    face,
                    direction,
                },
            );
        };
        finite(v, &[pressure])?;
        if first == last {
            push(self, first);
        } else if self.model.elements.is_empty() {
            let count = (last - first) as usize + 1;
            self.budget.charge(count).map_err(|e| v.error(e))?;
            (first..=last).for_each(|element| push(self, element));
        } else {
            // Gaps in a THRU range are skipped.
            let found: Vec<Id> = self
                .model
                .elements
                .range(first..=last)
                .map(|e| *e.0)
                .collect();
            self.budget.charge(found.len()).map_err(|e| v.error(e))?;
            found.into_iter().for_each(|element| push(self, element));
        }
        Ok(())
    }

    fn combination(&mut self, v: View) -> Result<(), Error> {
        let id = v.id(0)?;
        let mut terms = Vec::new();
        let mut i = 2;
        while i + 1 < v.len() {
            if !v.blank(i..i + 2) {
                terms.push((v.real(i)?, v.id(i + 1)?));
            }
            i += 2;
        }
        let c = LoadCombination {
            id,
            title: String::new(),
            scale: v.real_or(1, 1.0)?,
            terms,
        };
        insert(&mut self.model.load_combinations, id, c, v)
    }

    fn set(&mut self, sid: Id) -> &mut ConstraintSet {
        self.model
            .constraint_sets
            .entry(sid)
            .or_insert_with(|| ConstraintSet {
                id: sid,
                ..Default::default()
            })
    }

    fn constraint(&mut self, v: View) -> Result<(), Error> {
        let sid = v.id(0)?;
        match v.name {
            "SPC" => {
                for i in [1, 4] {
                    if !v.text(i).is_empty() {
                        let spc = Spc {
                            node: v.id(i)?,
                            dofs: v.dofs(i + 1)?,
                            value: v.real(i + 2)?,
                        };
                        self.set(sid).spcs.push(spc);
                    }
                }
            }
            "SPC1" => {
                let dofs = v.dofs(1)?;
                let ids = listed(&v.ranges(2)?, &self.model.nodes, &mut self.budget)
                    .map_err(|e| v.error(e))?;
                self.set(sid).spcs.extend(ids.into_iter().map(|node| Spc {
                    node,
                    dofs,
                    value: 0.0,
                }));
            }
            _ => {
                let mut terms = Vec::new();
                for base in (0..v.len()).step_by(8) {
                    for i in [base + 1, base + 4] {
                        if !v.text(i).is_empty() {
                            terms.push((v.id(i)?, v.component(i + 1)?, v.real(i + 2)?));
                        }
                    }
                }
                if terms.is_empty() {
                    return Err(v.error("equation has no terms"));
                }
                self.set(sid).equations.push(Equation { terms });
            }
        }
        Ok(())
    }

    fn add_sets(&mut self, v: View) -> Result<(), Error> {
        let sid = v.id(0)?;
        let mpc = v.name == "MPCADD";
        let (mut spcs, mut equations) = (Vec::new(), Vec::new());
        for other in listed(&v.ranges(1)?, &self.model.constraint_sets, &mut self.budget)
            .map_err(|e| v.error(e))?
        {
            match self.model.constraint_sets.get(&other) {
                Some(s) if mpc => {
                    let terms: usize = s.equations.iter().map(|e| e.terms.len() + 1).sum();
                    self.budget.charge(terms).map_err(|e| v.error(e))?;
                    equations.extend(s.equations.iter().cloned());
                }
                Some(s) => {
                    self.budget.charge(s.spcs.len()).map_err(|e| v.error(e))?;
                    spcs.extend(s.spcs.iter().cloned());
                }
                None => self
                    .warnings
                    .add(format!("{}: set {other} is not defined", v.name)),
            }
        }
        let set = self.set(sid);
        set.spcs.extend(spcs);
        set.equations.extend(equations);
        self.warnings.add(format!(
            "{}: set {sid} flattened into one constraint set",
            v.name
        ));
        Ok(())
    }

    fn eig(&mut self, v: View) -> Result<Eig, Error> {
        let count = |i| -> Result<u32, Error> { v.id0(i) };
        Ok(match v.name {
            "EIGRL" => {
                if !v.blank(4..7) || !matches!(v.text(7), "" | "MASS") {
                    self.warnings.add("EIGRL: solver tuning options dropped");
                }
                Eig {
                    f_min: v.opt_real(1)?,
                    f_max: v.opt_real(2)?,
                    count: count(3)?,
                    method: "LANCZOS".into(),
                }
            }
            "EIGR" => {
                if !matches!(v.text(8), "" | "MASS") {
                    self.warnings.add("EIGR: NORM option dropped");
                }
                Eig {
                    method: v.text(1).to_string(),
                    f_min: v.opt_real(2)?,
                    f_max: v.opt_real(3)?,
                    count: count(5)?,
                }
            }
            _ => Eig {
                method: v.text(1).to_string(),
                f_min: None,
                f_max: None,
                count: count(5)?,
            },
        })
    }

    fn analysis(
        &mut self,
        c: Control,
        eigs: &mut BTreeMap<Id, (Eig, usize)>,
        mut params: BTreeMap<String, String>,
        comments: &Comments,
        taken: Option<dynamic::Taken>,
    ) -> (Analysis, String) {
        let title = c
            .title
            .clone()
            .or_else(|| comments.title.clone())
            .unwrap_or_default();
        let mut cases = c.cases;
        let mut settings = AnalysisSettings::default();
        let mut extra_lines = c.extra;
        let mut subcases = None;
        let mut solver = "mystran";
        let kind = if let Some(taken) = taken {
            settings = taken.settings;
            extra_lines.extend(taken.extra);
            subcases = Some(taken.subcases);
            // MYSTRAN runs none of these.
            solver = "calculix";
            taken.kind
        } else {
            match c.solution {
                Solution::Static => {
                    if cases.iter().any(|e| e.method.is_some()) {
                        self.warnings.add("METHOD ignored in a static analysis");
                    }
                    AnalysisKind::Static
                }
                solution => {
                    let methods: BTreeSet<Id> = cases.iter().filter_map(|e| e.method).collect();
                    if methods.len() > 1 {
                        self.warnings.add("more than one METHOD: the first is used");
                    }
                    let sid = cases
                        .iter()
                        .find_map(|e| e.method)
                        .or_else(|| eigs.keys().next().copied().filter(|_| eigs.len() == 1));
                    let eig = sid.and_then(|s| eigs.remove(&s)).map(|e| e.0);
                    if eig.is_none() {
                        self.warnings
                            .add("no eigenvalue extraction card found for the analysis");
                    }
                    let eig = eig.unwrap_or(Eig {
                        count: 0,
                        f_min: None,
                        f_max: None,
                        method: String::new(),
                    });
                    if solution == Solution::Modes {
                        AnalysisKind::Modes {
                            count: eig.count,
                            f_min: eig.f_min,
                            f_max: eig.f_max,
                            method: eig.method,
                        }
                    } else {
                        // The extraction subcase carries no load of its own.
                        cases.retain(|e| e.method.is_none() || e.subcase.load_set.is_some());
                        AnalysisKind::Buckling { count: eig.count }
                    }
                }
            }
        };
        params.extend(c.params);
        for (&id, &(nodes, elements)) in &c.set_use {
            let Some(ids) = c.sets.get(&id) else { continue };
            let mut group = Group {
                id,
                ..Default::default()
            };
            for &n in ids {
                let Ok(n) = Id::try_from(n) else { continue };
                if nodes && self.model.nodes.contains_key(&n) {
                    group.nodes.insert(n);
                }
                if elements && self.model.elements.contains_key(&n) {
                    group.elements.insert(n);
                }
            }
            self.model.groups.insert(id, group);
        }
        let analysis = Analysis {
            id: 1,
            title: comments.analysis.clone().unwrap_or_else(|| title.clone()),
            solver: solver.to_string(),
            kind,
            subcases: subcases.unwrap_or_else(|| {
                cases
                    .into_iter()
                    .map(|e| e.subcase)
                    .filter(|s| s.id != 0)
                    .collect()
            }),
            outputs: c.outputs,
            params,
            extra_lines,
            solution: Default::default(),
            settings,
        };
        (analysis, title)
    }
}

/// An orientation given as a grid point (one integer) or a vector.
fn orientation(v: View, i: usize) -> Result<Orient, Error> {
    if num::parse_int(v.text(i)).is_some() && v.blank(i + 1..i + 3) {
        Ok(Orient::Node(v.id(i)?))
    } else {
        Ok(Orient::Vector(v.reals(i)?))
    }
}

pub(crate) fn invert3(m: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let co = |r: usize, c: usize| {
        let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
        m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
    };
    let det = (0..3).map(|c| m[0][c] * co(0, c)).sum::<f64>();
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let mut out = [[0.0; 3]; 3];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, value) in row.iter_mut().enumerate() {
            *value = co(c, r) / det;
        }
    }
    Some(out)
}

/// Titles and groups carried in `$` comments.
#[derive(Default)]
struct Comments {
    title: Option<String>,
    units: Option<String>,
    analysis: Option<String>,
    titles: Vec<(String, Id, String)>,
    groups: BTreeMap<Id, Group>,
}

impl Comments {
    fn read(lines: &[Line], budget: &mut Budget, warnings: &mut Warnings) -> Comments {
        let mut out = Comments::default();
        for line in lines.iter().filter(|l| l.is_comment()) {
            let body = line.text.trim_start().trim_start_matches('$').trim_start();
            let Some((head, value)) = body.split_once(':') else {
                continue;
            };
            let value = value.strip_prefix(' ').unwrap_or(value);
            let words: Vec<String> = head
                .split_whitespace()
                .map(str::to_ascii_lowercase)
                .collect();
            let Some((source, rest)) = words.split_first() else {
                continue;
            };
            if !matches!(source.as_str(), "femap" | "femos" | "stressfield") {
                continue;
            }
            let id = rest.last().and_then(|w| w.parse::<Id>().ok());
            match id {
                None => {
                    let slot = match rest.join(" ").as_str() {
                        "title" => &mut out.title,
                        "units" => &mut out.units,
                        "analysis" => &mut out.analysis,
                        _ => continue,
                    };
                    *slot = Some(value.to_string());
                }
                Some(id) => {
                    let kind = rest[..rest.len() - 1].join(" ");
                    match kind.as_str() {
                        "groupnodes" | "groupelements" => {
                            let tokens: Vec<&str> = value.split_whitespace().collect();
                            let Some(ranges) = id_ranges(&tokens) else {
                                continue;
                            };
                            let ids = match expand(&ranges, budget) {
                                Ok(ids) => ids,
                                Err(e) => {
                                    warnings.add(format!("group comment not read: {e}"));
                                    continue;
                                }
                            };
                            let group = out.groups.entry(id).or_insert_with(|| Group {
                                id,
                                ..Default::default()
                            });
                            let target = if kind == "groupnodes" {
                                &mut group.nodes
                            } else {
                                &mut group.elements
                            };
                            target
                                .extend(ids.into_iter().filter_map(|(n, _)| Id::try_from(n).ok()));
                        }
                        "group" => {
                            let group = out.groups.entry(id).or_insert_with(|| Group {
                                id,
                                ..Default::default()
                            });
                            group.title = value.to_string();
                        }
                        _ => out.titles.push((kind, id, value.to_string())),
                    }
                }
            }
        }
        out
    }

    fn apply(&self, model: &mut Model) {
        if let Some(units) = &self.units {
            model.units = units.clone();
        }
        for (kind, id, title) in &self.titles {
            let slot = match kind.as_str() {
                "property" | "prop" => model.properties.get_mut(id).map(|x| &mut x.title),
                "material" => model.materials.get_mut(id).map(|x| &mut x.title),
                "load set" => model.load_sets.get_mut(id).map(|x| &mut x.title),
                "constraint set" => model.constraint_sets.get_mut(id).map(|x| &mut x.title),
                "coordinate system" | "csys" | "coord sys" => {
                    model.coord_systems.get_mut(id).map(|x| &mut x.title)
                }
                "load combination" => model.load_combinations.get_mut(id).map(|x| &mut x.title),
                _ => None,
            };
            if let Some(slot) = slot {
                *slot = title.clone();
            }
        }
        for (id, group) in &self.groups {
            model.groups.insert(*id, group.clone());
        }
    }
}
