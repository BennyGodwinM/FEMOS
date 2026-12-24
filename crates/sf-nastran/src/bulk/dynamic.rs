//! Dynamic and heat transfer definitions: frequencies, time steps, tables,
//! dynamic loads, modal damping, boundary surfaces, film and radiation.
//!
//! A card is taken into the model only when everything it says is held there;
//! otherwise it, and what it refers to, stays in the deck as text.

use std::collections::{BTreeMap, BTreeSet};

use sf_model::*;

use super::{view, Import, View};
use crate::control::{CaseEntry, Solution};
use crate::deck::{Cards, Fields};
use crate::Error;

/// The cards this module reads.
pub(super) fn is_card(name: &str) -> bool {
    matches!(
        name,
        "FREQ"
            | "FREQ1"
            | "FREQ2"
            | "TSTEP"
            | "TABLED1"
            | "TABLED2"
            | "TABDMP1"
            | "DAREA"
            | "DLOAD"
            | "RLOAD1"
            | "RLOAD2"
            | "TLOAD1"
            | "TLOAD2"
            | "DELAY"
            | "DPHASE"
            | "CHBDYG"
            | "CHBDYE"
            | "CONV"
            | "PCONV"
            | "QBDY3"
            | "QVOL"
            | "RADM"
            | "RADBC"
            | "TEMPBC"
            | "SLOAD"
    )
}

/// The sides of a solid in the order CHBDYE numbers them, as corner positions.
pub(crate) fn sides(kind: ElementKind) -> &'static [&'static [usize]] {
    use ElementKind::*;
    match kind {
        Hexa8 | Hexa20 => &[
            &[3, 2, 1, 0],
            &[0, 1, 5, 4],
            &[1, 2, 6, 5],
            &[2, 3, 7, 6],
            &[3, 0, 4, 7],
            &[4, 5, 6, 7],
        ],
        Tetra4 | Tetra10 => &[&[2, 1, 0], &[0, 1, 3], &[1, 2, 3], &[2, 0, 3]],
        Penta6 | Penta15 => &[
            &[2, 1, 0],
            &[0, 1, 4, 3],
            &[1, 2, 5, 4],
            &[2, 0, 3, 5],
            &[3, 4, 5],
        ],
        _ => &[],
    }
}

fn is_shell(kind: ElementKind) -> bool {
    use ElementKind::*;
    matches!(kind, Tria3 | Quad4 | Tria6 | Quad8)
}

/// The node pair that names a side of a solid, as PLOAD4 does.
fn pair_of(e: &Element, side: &[usize]) -> Option<(Id, Id)> {
    let node = |i: usize| e.nodes.get(i).copied();
    let first = node(*side.first()?)?;
    if matches!(e.kind, ElementKind::Tetra4 | ElementKind::Tetra10) {
        // The corner that is not on the side.
        let other = (0..4).find(|i| !side.contains(i))?;
        return Some((first, node(other)?));
    }
    Some(match side.len() {
        4 => (first, node(*side.get(2)?)?),
        _ => (first, 0),
    })
}

/// The side a node pair names.
pub(crate) fn side_of(e: &Element, pair: (Id, Id)) -> Option<usize> {
    let at = |n: Id| e.nodes.iter().position(|&x| x == n);
    let a = at(pair.0)?;
    let b = at(pair.1);
    sides(e.kind).iter().position(|side| match e.kind {
        ElementKind::Tetra4 | ElementKind::Tetra10 => {
            b.is_some_and(|b| !side.contains(&b)) && side.contains(&a)
        }
        ElementKind::Penta6 | ElementKind::Penta15 if pair.1 == 0 => {
            side.len() == 3 && side.contains(&a)
        }
        _ => side.len() == 4 && side.contains(&a) && b.is_some_and(|b| side.contains(&b)),
    })
}

/// A face of the model: element, the node pair naming it, its corners in order.
type Face = (Id, Option<(Id, Id)>, Vec<Id>);
/// Loads and the cards they came from.
type Excitation = (Vec<Load>, Vec<usize>);
/// A load set or combination, and the function each set follows.
type Selected = (Id, Vec<(Id, Id)>);
/// First and last frequency, their number, and the list where it is not even.
type Range = (f64, f64, u32, Vec<f64>);

/// A boundary surface element: a face of the model.
#[derive(Clone, Copy)]
struct Surface {
    card: usize,
    element: Id,
    face: Option<(Id, Id)>,
    bottom: bool,
    front_material: Id,
    back_material: Id,
}

/// The cards of one kind of name, by their first field.
type ById = BTreeMap<(&'static str, Id), Vec<usize>>;

struct Deck<'a, 'c, 'd> {
    cards: &'a Cards<'c, 'd>,
    by_id: ById,
    used: BTreeSet<usize>,
    scratch: Fields,
}

const NAMES: [&str; 25] = [
    "FREQ", "FREQ1", "FREQ2", "TSTEP", "TABLED1", "TABLED2", "TABDMP1", "DAREA", "DLOAD", "RLOAD1",
    "RLOAD2", "TLOAD1", "TLOAD2", "DELAY", "DPHASE", "CHBDYG", "CHBDYE", "CONV", "PCONV", "QBDY3",
    "QVOL", "RADM", "RADBC", "TEMPBC", "SLOAD",
];

impl Deck<'_, '_, '_> {
    fn found(&self, name: &str, id: Id) -> Vec<usize> {
        NAMES
            .iter()
            .find(|n| **n == name)
            .and_then(|n| self.by_id.get(&(*n, id)))
            .cloned()
            .unwrap_or_default()
    }

    fn all(&self, name: &str) -> Vec<usize> {
        self.by_id
            .iter()
            .filter(|(k, _)| k.0 == name)
            .flat_map(|(_, v)| v.iter().copied())
            .collect()
    }

    fn view(&mut self, k: usize) -> View<'_> {
        view(self.cards, k, &mut self.scratch)
    }
}

/// Real value in a field that may instead hold an integer id.
enum Entry {
    Zero,
    Id(Id),
    Value(f64),
}

fn entry(v: View, i: usize) -> Result<Entry, Error> {
    let text = v.text(i);
    if text.is_empty() {
        return Ok(Entry::Zero);
    }
    if crate::num::parse_int(text).is_some() {
        return Ok(match v.id0(i)? {
            0 => Entry::Zero,
            id => Entry::Id(id),
        });
    }
    let value = v.real(i)?;
    Ok(if value == 0.0 {
        Entry::Zero
    } else {
        Entry::Value(value)
    })
}

/// The value pairs of a table from field 8 to ENDT.
fn pairs(v: View) -> Result<Vec<[f64; 2]>, Error> {
    let mut out = Vec::new();
    let mut i = 8;
    while i < v.len() {
        let text = v.text(i);
        if text.eq_ignore_ascii_case("ENDT") {
            break;
        }
        if text.is_empty() && v.text(i + 1).is_empty() {
            i += 2;
            continue;
        }
        if !text.eq_ignore_ascii_case("SKIP") && !v.text(i + 1).eq_ignore_ascii_case("SKIP") {
            out.push([v.real(i)?, v.real(i + 1)?]);
        }
        i += 2;
    }
    Ok(out)
}

/// Ids listed from field `from`, with THRU ranges.
fn id_list(v: View, from: usize, budget: &mut crate::control::Budget) -> Result<Vec<Id>, Error> {
    let mut out = Vec::new();
    let mut i = from;
    while i < v.len() {
        if v.text(i).is_empty() {
            i += 1;
        } else if v.text(i + 1) == "THRU" {
            let (first, last) = (v.id(i)?, v.id(i + 2)?);
            if last < first {
                return Err(v.error("bad range"));
            }
            budget
                .charge((last - first) as usize + 1)
                .map_err(|e| v.error(e))?;
            out.extend(first..=last);
            i += 3;
        } else {
            out.push(v.id(i)?);
            i += 1;
        }
    }
    Ok(out)
}

/// What the cards of a deck with case control amount to, beyond the static
/// ones.
pub(super) struct Taken {
    pub kind: AnalysisKind,
    pub settings: AnalysisSettings,
    pub subcases: Vec<Subcase>,
    /// Case control lines of what stays text.
    pub extra: Vec<String>,
}

impl Import {
    /// Loads that stand on their own set id, with or without case control.
    /// Returns the cards taken.
    fn set_loads(
        &mut self,
        deck: &mut Deck,
        surfaces: &BTreeMap<Id, Surface>,
    ) -> Result<(), Error> {
        for k in deck.all("QBDY3") {
            let v = deck.view(k);
            let (sid, flux) = (v.id(0)?, v.real(1)?);
            if !v.blank(2..3) {
                continue;
            }
            let ids = id_list(v, 3, &mut self.budget)?;
            if ids.iter().any(|e| !surfaces.contains_key(e)) {
                continue;
            }
            for e in ids {
                let s = surfaces[&e];
                self.push_load(
                    sid,
                    Load::HeatFlux {
                        element: s.element,
                        face: s.face,
                        flux,
                        bottom: s.bottom,
                    },
                );
                deck.used.insert(s.card);
            }
            deck.used.insert(k);
        }
        for k in deck.all("QVOL") {
            let v = deck.view(k);
            let (sid, power) = (v.id(0)?, v.real(1)?);
            if !v.blank(2..3) {
                continue;
            }
            let ids = id_list(v, 3, &mut self.budget)?;
            if ids.iter().any(|e| !self.model.elements.contains_key(e)) {
                continue;
            }
            for element in ids {
                self.push_load(sid, Load::HeatGeneration { element, power });
            }
            deck.used.insert(k);
        }
        Ok(())
    }

    fn surfaces(&mut self, deck: &mut Deck) -> Result<BTreeMap<Id, Surface>, Error> {
        let mut out = BTreeMap::new();
        for k in deck.all("CHBDYE") {
            let v = deck.view(k);
            let (id, element, side) = (v.id(0)?, v.id(1)?, v.id(2)? as usize);
            let materials = (v.id0(5)?, v.id0(6)?);
            let plain = v.blank(3..5);
            let Some(e) = self.model.elements.get(&element) else {
                continue;
            };
            let place = if is_shell(e.kind) {
                (1..=2).contains(&side).then_some((None, side == 2))
            } else {
                sides(e.kind)
                    .get(side.wrapping_sub(1))
                    .and_then(|s| pair_of(e, s))
                    .map(|p| (Some(p), false))
            };
            if let (Some((face, bottom)), true) = (place, plain) {
                out.insert(
                    id,
                    Surface {
                        card: k,
                        element,
                        face,
                        bottom,
                        front_material: materials.0,
                        back_material: materials.1,
                    },
                );
            }
        }
        let grids = deck.all("CHBDYG");
        if grids.is_empty() {
            return Ok(out);
        }
        // Faces of the model by their corner nodes.
        let mut faces: BTreeMap<Vec<Id>, Face> = BTreeMap::new();
        for e in self.model.elements.values() {
            if is_shell(e.kind) {
                let corners = if matches!(e.kind, ElementKind::Tria3 | ElementKind::Tria6) {
                    3
                } else {
                    4
                };
                let order: Vec<Id> = e.nodes.iter().take(corners).copied().collect();
                let mut key = order.clone();
                key.sort_unstable();
                faces.insert(key, (e.id, None, order));
            }
            for side in sides(e.kind) {
                let order: Vec<Id> = side
                    .iter()
                    .filter_map(|&i| e.nodes.get(i).copied())
                    .collect();
                let mut key = order.clone();
                key.sort_unstable();
                if let Some(pair) = pair_of(e, side) {
                    faces.entry(key).or_insert((e.id, Some(pair), order));
                }
            }
        }
        for k in grids {
            let v = deck.view(k);
            let id = v.id(0)?;
            let count = match v.text(2) {
                "AREA3" | "AREA6" => 3,
                "AREA4" | "AREA8" => 4,
                _ => continue,
            };
            if !v.blank(3..5) {
                continue;
            }
            let materials = (v.id0(5)?, v.id0(6)?);
            let corners = (0..count)
                .map(|i| v.id(8 + i))
                .collect::<Result<Vec<_>, _>>()?;
            let mut key = corners.clone();
            key.sort_unstable();
            let Some((element, face, order)) = faces.get(&key) else {
                continue;
            };
            // A shell surface given the other way round is its underside.
            let bottom = face.is_none() && {
                let start = order.iter().position(|n| Some(n) == corners.first());
                start.is_none_or(|s| order.get((s + 1) % order.len()) != corners.get(1))
            };
            out.insert(
                id,
                Surface {
                    card: k,
                    element: *element,
                    face: *face,
                    bottom,
                    front_material: materials.0,
                    back_material: materials.1,
                },
            );
        }
        Ok(out)
    }

    /// The function of a TABLEDi card in the domain it is used in.
    fn table(
        &mut self,
        deck: &mut Deck,
        tid: Id,
        domain: FunctionDomain,
    ) -> Result<Option<Id>, Error> {
        if let Some(f) = self.model.functions.get(&tid) {
            return Ok((f.domain == domain).then_some(tid));
        }
        let (one, two) = (deck.found("TABLED1", tid), deck.found("TABLED2", tid));
        let function = match (one.first(), two.first()) {
            (Some(&k), _) => {
                let v = deck.view(k);
                let log = |i| match v.text(i) {
                    "" | "LINEAR" => Some(false),
                    "LOG" => Some(true),
                    _ => None,
                };
                let (Some(x_log), Some(y_log)) = (log(1), log(2)) else {
                    return Ok(None);
                };
                Some((k, pairs(v)?, x_log, y_log))
            }
            (None, Some(&k)) => {
                let v = deck.view(k);
                // TABLED2 is read at x - X1.
                let x1 = v.real_or(1, 0.0)?;
                let points = pairs(v)?.iter().map(|p| [p[0] + x1, p[1]]).collect();
                Some((k, points, false, false))
            }
            _ => None,
        };
        let Some((card, points, x_log, y_log)) = function else {
            return Ok(None);
        };
        if points.is_empty() || points.windows(2).any(|w| w[1][0] < w[0][0]) {
            return Ok(None);
        }
        let n = points.len();
        if n > 1 && (points[0][1] != points[1][1] || points[n - 1][1] != points[n - 2][1]) {
            self.warnings.add(
                "TABLEDi: beyond its ends Nastran extends the last segment; FEMOS holds the end value",
            );
        }
        deck.used.insert(card);
        self.model.functions.insert(
            tid,
            Function {
                id: tid,
                title: String::new(),
                domain,
                points,
                x_log,
                y_log,
            },
        );
        Ok(Some(tid))
    }

    /// An id that no load set or combination has, `wanted` if it is free.
    fn load_id(&self, wanted: Id) -> Id {
        let taken = |id| {
            self.model.load_sets.contains_key(&id) || self.model.load_combinations.contains_key(&id)
        };
        if wanted > 0 && !taken(wanted) {
            return wanted;
        }
        (1..=Id::MAX).find(|&id| !taken(id)).unwrap_or(Id::MAX)
    }

    /// The loads of a DAREA set.
    fn darea(&mut self, deck: &mut Deck, sid: Id) -> Result<Option<Excitation>, Error> {
        let found = deck.found("DAREA", sid);
        let mut by_node: BTreeMap<(Id, bool), V3> = BTreeMap::new();
        for &k in &found {
            let v = deck.view(k);
            for i in [1, 4] {
                if v.blank(i..i + 3) {
                    continue;
                }
                let (node, component, value) = (v.id(i)?, v.component(i + 1)?, v.real(i + 2)?);
                if !(1..=6).contains(&component) || !self.model.nodes.contains_key(&node) {
                    return Ok(None);
                }
                by_node.entry((node, component > 3)).or_default()
                    [usize::from((component - 1) % 3)] += value;
            }
        }
        let loads: Vec<Load> = by_node
            .into_iter()
            .map(|((node, moment), vector)| {
                let cs = self.model.nodes.get(&node).map_or(0, |n| n.out_cs);
                if moment {
                    Load::Moment { node, cs, vector }
                } else {
                    Load::Force { node, cs, vector }
                }
            })
            .collect();
        Ok((!loads.is_empty()).then_some((loads, found)))
    }

    /// The time shift of a TLOAD1: a number, or a DELAY set giving every point
    /// of the excitation the same one.
    fn delay(
        &mut self,
        deck: &mut Deck,
        field: Entry,
        loads: &[Load],
    ) -> Result<Option<(f64, Vec<usize>)>, Error> {
        match field {
            Entry::Zero => Ok(Some((0.0, Vec::new()))),
            Entry::Value(t) => Ok(Some((t, Vec::new()))),
            Entry::Id(sid) => {
                let found = deck.found("DELAY", sid);
                let mut values: BTreeMap<Id, f64> = BTreeMap::new();
                for &k in &found {
                    let v = deck.view(k);
                    for i in [1, 4] {
                        if !v.blank(i..i + 3) {
                            values.insert(v.id(i)?, v.real(i + 2)?);
                        }
                    }
                }
                let delays: Vec<f64> = loads
                    .iter()
                    .filter_map(|l| match l {
                        Load::Force { node, .. } | Load::Moment { node, .. } => {
                            Some(values.get(node).copied().unwrap_or(0.0))
                        }
                        _ => None,
                    })
                    .collect();
                let first = delays.first().copied().unwrap_or(0.0);
                let same = !found.is_empty()
                    && delays.len() == loads.len()
                    && delays.iter().all(|&d| d == first);
                Ok(same.then_some((first, found)))
            }
        }
    }

    /// One RLOAD or TLOAD: the load set it excites (made from a DAREA set) and
    /// the function it follows. `None` when the model cannot hold it.
    fn excitation(
        &mut self,
        deck: &mut Deck,
        sid: Id,
        domain: FunctionDomain,
    ) -> Result<Option<(Id, Option<Id>)>, Error> {
        let names: &[&str] = match domain {
            FunctionDomain::Frequency => &["RLOAD1", "RLOAD2"],
            _ => &["TLOAD1"],
        };
        let Some((name, k)) = names
            .iter()
            .find_map(|n| deck.found(n, sid).first().map(|&k| (*n, k)))
        else {
            return Ok(None);
        };
        let v = deck.view(k);
        let excite = v.id(1)?;
        let delay = entry(v, 2)?;
        let (table, delay_field) = match name {
            "TLOAD1" => {
                // TYPE, TID, US0, VS0.
                let load = matches!(v.text(3), "" | "0" | "L" | "LO" | "LOA" | "LOAD");
                let rest =
                    matches!(entry(v, 5)?, Entry::Zero) && matches!(entry(v, 6)?, Entry::Zero);
                if !load || !rest {
                    return Ok(None);
                }
                (entry(v, 4)?, delay)
            }
            _ => {
                // DPHASE, TC or TB, TD or TP, TYPE.
                let load = matches!(v.text(6), "" | "0" | "L" | "LO" | "LOA" | "LOAD");
                let plain = load
                    && matches!(delay, Entry::Zero)
                    && matches!(entry(v, 3)?, Entry::Zero)
                    && matches!(entry(v, 5)?, Entry::Zero);
                if !plain {
                    return Ok(None);
                }
                (entry(v, 4)?, Entry::Zero)
            }
        };
        let (mut loads, mut cards, existing) = match self.darea(deck, excite)? {
            Some((loads, cards)) => (loads, cards, false),
            None => match self.model.load_sets.get(&excite) {
                Some(s) => (s.loads.clone(), Vec::new(), true),
                None => return Ok(None),
            },
        };
        let Some((shift, delay_cards)) = self.delay(deck, delay_field, &loads)? else {
            return Ok(None);
        };
        cards.extend(delay_cards);
        cards.push(k);
        let mut factor = 1.0;
        let function = match table {
            Entry::Zero => return Ok(None),
            Entry::Value(value) => {
                factor = value;
                None
            }
            Entry::Id(tid) => {
                let known = self.model.functions.contains_key(&tid);
                let Some(id) = self.table(deck, tid, domain)? else {
                    return Ok(None);
                };
                // A table that is one everywhere is a constant load.
                let constant =
                    self.model.functions.get(&id).is_some_and(|f| {
                        !f.x_log && !f.y_log && f.points.iter().all(|p| p[1] == 1.0)
                    });
                if constant && !known {
                    self.model.functions.remove(&id);
                }
                (!constant).then_some(id)
            }
        };
        let function = match (function, shift != 0.0) {
            (Some(id), true) => {
                // F(t - tau), nothing before tau.
                let Some(mut f) = self.model.functions.get(&id).cloned() else {
                    return Ok(None);
                };
                if shift < 0.0 || f.x_log {
                    return Ok(None);
                }
                let first = f.points.first().copied().unwrap_or([0.0, 0.0]);
                let mut points = vec![[0.0, 0.0], [first[0] + shift, 0.0]];
                points.extend(f.points.iter().map(|p| [p[0] + shift, p[1]]));
                f.points = points;
                f.id = self
                    .model
                    .functions
                    .keys()
                    .next_back()
                    .map_or(1, |i| i.saturating_add(1));
                let new = f.id;
                self.model.functions.insert(new, f);
                self.warnings
                    .add("DELAY: the function is written shifted by the delay");
                Some(new)
            }
            (None, true) => return Ok(None),
            (function, false) => function,
        };
        if factor != 1.0 {
            for load in &mut loads {
                if let Load::Force { vector, .. } | Load::Moment { vector, .. } = load {
                    vector.iter_mut().for_each(|x| *x *= factor);
                } else {
                    return Ok(None);
                }
            }
        }
        let set = if existing && factor == 1.0 {
            excite
        } else {
            let id = self.load_id(sid);
            self.model.load_sets.insert(
                id,
                LoadSet {
                    id,
                    title: String::new(),
                    loads,
                },
            );
            id
        };
        deck.used.extend(cards);
        Ok(Some((set, function)))
    }

    /// The load set or combination of a DLOAD selection, and what each set
    /// follows. `None` when any part cannot be held.
    fn dynamic_load(
        &mut self,
        deck: &mut Deck,
        sid: Id,
        domain: FunctionDomain,
    ) -> Result<Option<Selected>, Error> {
        let combination = deck.found("DLOAD", sid);
        let mut terms: Vec<(f64, Id)> = Vec::new();
        let mut scale = 1.0;
        if let Some(&k) = combination.first() {
            let v = deck.view(k);
            scale = v.real(1)?;
            let mut i = 2;
            while i + 1 < v.len() {
                if !v.blank(i..i + 2) {
                    terms.push((v.real(i)?, v.id(i + 1)?));
                }
                i += 2;
            }
        } else {
            terms.push((1.0, sid));
        }
        let functions = self.model.functions.clone();
        let sets = self.model.load_sets.clone();
        let used = deck.used.clone();
        let mut made = Vec::new();
        let mut followed = Vec::new();
        for (factor, part) in terms {
            let Some((set, function)) = self.excitation(deck, part, domain)? else {
                // All or nothing: what was made for earlier parts goes again.
                self.model.functions = functions;
                self.model.load_sets = sets;
                deck.used = used;
                return Ok(None);
            };
            if let Some(f) = function {
                followed.push((set, f));
            }
            made.push((factor, set));
        }
        if let Some(&k) = combination.first() {
            deck.used.insert(k);
        }
        if let ([(factor, set)], true) = (&made[..], scale == 1.0) {
            if *factor == 1.0 {
                return Ok(Some((*set, followed)));
            }
        }
        let id = self.load_id(sid);
        self.model.load_combinations.insert(
            id,
            LoadCombination {
                id,
                title: String::new(),
                scale,
                terms: made,
            },
        );
        Ok(Some((id, followed)))
    }

    /// The frequencies of the FREQ cards of a set: a plain range where one
    /// FREQ1 gives them, a list otherwise.
    fn frequencies(&mut self, deck: &mut Deck, sid: Id) -> Result<Option<Range>, Error> {
        let (plain, ranged, logarithmic) = (
            deck.found("FREQ", sid),
            deck.found("FREQ1", sid),
            deck.found("FREQ2", sid),
        );
        let mut list = Vec::new();
        if let (true, true, &[k]) = (plain.is_empty(), logarithmic.is_empty(), &ranged[..]) {
            let v = deck.view(k);
            let (first, step) = (v.real(1)?, v.real(2)?);
            let count = v.id0(3)?.max(1);
            deck.used.insert(k);
            return Ok(Some((
                first,
                first + step * f64::from(count),
                count.saturating_add(1),
                Vec::new(),
            )));
        }
        for &k in &plain {
            let v = deck.view(k);
            for i in 1..v.len() {
                if !v.text(i).is_empty() {
                    list.push(v.real(i)?);
                }
            }
        }
        for (cards, log) in [(&ranged, false), (&logarithmic, true)] {
            for &k in cards {
                let v = deck.view(k);
                let (first, second) = (v.real(1)?, v.real(2)?);
                let count = v.id0(3)?.max(1);
                self.budget
                    .charge(count as usize + 1)
                    .map_err(|e| v.error(e))?;
                if log && !(first > 0.0 && second > first) {
                    return Err(v.error("FREQ2 needs rising positive frequencies"));
                }
                for i in 0..=count {
                    list.push(if log {
                        first * (second / first).powf(f64::from(i) / f64::from(count))
                    } else {
                        first + second * f64::from(i)
                    });
                }
            }
        }
        list.retain(|f| f.is_finite());
        list.sort_by(f64::total_cmp);
        list.dedup();
        let (Some(&first), Some(&last)) = (list.first(), list.last()) else {
            return Ok(None);
        };
        deck.used
            .extend(plain.into_iter().chain(ranged).chain(logarithmic));
        let count = u32::try_from(list.len()).unwrap_or(u32::MAX);
        Ok(Some((first, last, count, list)))
    }

    /// Convection and radiation: they belong to no load set in Nastran, so
    /// they go into the load set of every subcase. The grids that only carry
    /// their ambient temperature leave the model.
    #[allow(clippy::too_many_arguments)]
    fn surface_conditions(
        &mut self,
        deck: &mut Deck,
        cards: &Cards,
        surfaces: &BTreeMap<Id, Surface>,
        films: &BTreeMap<Id, (f64, usize, usize)>,
        subcases: &mut [Subcase],
    ) -> Result<(), Error> {
        let used_nodes: BTreeSet<Id> = self
            .model
            .elements
            .values()
            .flat_map(|e| e.nodes.iter().copied())
            .collect();
        // The one temperature every subcase holds a grid at.
        let ambient = |model: &Model, node: Id| -> Option<f64> {
            let held: Vec<Option<f64>> = subcases
                .iter()
                .map(|s| {
                    let set = model.constraint_sets.get(&s.constraint_set?)?;
                    set.spcs
                        .iter()
                        .find(|c| c.node == node && c.dofs.has(1))
                        .map(|c| c.value)
                })
                .collect();
            let first = held.first().copied().flatten()?;
            held.iter().all(|&h| h == Some(first)).then_some(first)
        };
        let mut loads = Vec::new();
        let mut ambient_nodes = BTreeSet::new();
        for k in deck.all("CONV") {
            let v = deck.view(k);
            let (id, property) = (v.id(0)?, v.id(1)?);
            let grids: Vec<Id> = (4..v.len())
                .filter(|&i| !v.text(i).is_empty())
                .map(|i| v.id0(i))
                .collect::<Result<_, _>>()?;
            let plain = v.blank(2..4);
            let (Some(&s), Some(&(coefficient, pconv, mat4))) =
                (surfaces.get(&id), films.get(&property))
            else {
                continue;
            };
            let Some(&grid) = grids.first().filter(|&&g| g > 0) else {
                continue;
            };
            if !plain || grids.iter().any(|&g| g != grid && g != 0) || used_nodes.contains(&grid) {
                continue;
            }
            let Some(temperature) = ambient(&self.model, grid) else {
                continue;
            };
            loads.push(Load::Convection {
                element: s.element,
                face: s.face,
                coefficient,
                ambient: temperature,
                bottom: s.bottom,
                function: None,
            });
            ambient_nodes.insert(grid);
            deck.used.extend([k, s.card, pconv, mat4]);
        }
        let mut emissivities = BTreeMap::new();
        for k in deck.all("RADM") {
            let v = deck.view(k);
            emissivities.insert(v.id(0)?, (v.real_or(2, 0.0)?, k));
        }
        for k in deck.all("RADBC") {
            let v = view(cards, k, &mut deck.scratch);
            let node = v
                .int(0)?
                .and_then(|n| Id::try_from(n.unsigned_abs()).ok())
                .unwrap_or(0);
            let view_factor = v.real_or(1, 1.0)?;
            let plain = v.blank(2..3);
            let ids = id_list(v, 3, &mut self.budget)?;
            let found: Option<Vec<(Surface, f64, usize)>> = ids
                .iter()
                .map(|e| {
                    let s = *surfaces.get(e)?;
                    let material = if s.front_material > 0 {
                        s.front_material
                    } else {
                        s.back_material
                    };
                    let &(emissivity, radm) = emissivities.get(&material)?;
                    Some((s, emissivity, radm))
                })
                .collect();
            let (Some(found), true, false) = (found, plain, used_nodes.contains(&node)) else {
                continue;
            };
            let Some(temperature) = ambient(&self.model, node) else {
                continue;
            };
            for (s, emissivity, radm) in found {
                loads.push(Load::Radiation {
                    element: s.element,
                    face: s.face,
                    emissivity: emissivity * view_factor,
                    ambient: temperature,
                    bottom: s.bottom,
                });
                deck.used.extend([s.card, radm]);
            }
            ambient_nodes.insert(node);
            deck.used.insert(k);
        }
        if loads.is_empty() {
            return Ok(());
        }
        let mut given = BTreeSet::new();
        for s in subcases.iter_mut() {
            match s.load_set {
                Some(id) if self.model.load_combinations.contains_key(&id) => {
                    let new = self.load_id(0);
                    self.model.load_sets.insert(
                        new,
                        LoadSet {
                            id: new,
                            title: String::new(),
                            loads: loads.clone(),
                        },
                    );
                    if let Some(c) = self.model.load_combinations.get_mut(&id) {
                        c.terms.push((1.0 / c.scale, new));
                    }
                }
                Some(id) => {
                    if given.insert(id) {
                        for load in &loads {
                            self.push_load(id, load.clone());
                        }
                    }
                }
                None => {
                    let id = self.load_id(s.id);
                    for load in &loads {
                        self.push_load(id, load.clone());
                    }
                    given.insert(id);
                    s.load_set = Some(id);
                }
            }
        }
        for node in ambient_nodes {
            self.model.nodes.remove(&node);
            for set in self.model.constraint_sets.values_mut() {
                set.spcs.retain(|c| c.node != node);
            }
        }
        self.model
            .constraint_sets
            .retain(|_, c| !c.spcs.is_empty() || !c.equations.is_empty());
        for s in subcases {
            s.constraint_set = s
                .constraint_set
                .filter(|id| self.model.constraint_sets.contains_key(id));
        }
        Ok(())
    }

    /// The film coefficient each PCONV gives, from the H of its MAT4.
    fn films(
        &mut self,
        deck: &mut Deck,
        film_materials: &BTreeMap<Id, (f64, usize)>,
    ) -> Result<BTreeMap<Id, (f64, usize, usize)>, Error> {
        let mut out = BTreeMap::new();
        for k in deck.all("PCONV") {
            let v = deck.view(k);
            let (id, material) = (v.id(0)?, v.id(1)?);
            let free = v.text(2).parse::<i64>().unwrap_or(0) == 0 && v.real_or(3, 0.0)? == 0.0;
            let plain = free && v.blank(4..v.len().max(4));
            if let (true, Some(&(h, mat4))) = (plain, film_materials.get(&material)) {
                out.insert(id, (h, k, mat4));
            }
        }
        Ok(out)
    }

    /// Reads the dynamic and heat cards. With case control the analysis takes
    /// its frequencies, time steps, loads and damping from them; `cards_left`
    /// gets every card that stays as text.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dynamic(
        &mut self,
        cards: &Cards,
        listed: &[usize],
        film_materials: &BTreeMap<Id, (f64, usize)>,
        solution: Option<(Solution, &[CaseEntry])>,
        eigs: &mut BTreeMap<Id, (super::Eig, usize)>,
        params: &mut BTreeMap<String, String>,
    ) -> Result<(Option<Taken>, BTreeSet<usize>), Error> {
        let mut scratch = Fields::default();
        let mut by_id: ById = BTreeMap::new();
        for &k in listed {
            let v = view(cards, k, &mut scratch);
            let Some(name) = NAMES.iter().find(|n| **n == v.name) else {
                continue;
            };
            // RADBC names its ambient point with a sign.
            let id = crate::num::parse_int(v.text(0))
                .and_then(|n| Id::try_from(n.unsigned_abs()).ok())
                .unwrap_or(0);
            by_id.entry((name, id)).or_default().push(k);
        }
        let mut deck = Deck {
            cards,
            by_id,
            used: BTreeSet::new(),
            scratch,
        };
        let surfaces = self.surfaces(&mut deck)?;
        self.set_loads(&mut deck, &surfaces)?;
        // TEMPBC and SLOAD belong to heat solutions.
        let heat = matches!(
            solution,
            Some((Solution::Heat | Solution::TransientHeat, _))
        );
        if heat {
            for k in deck.all("TEMPBC") {
                let v = deck.view(k);
                let sid = v.id(0)?;
                if !matches!(v.text(1), "" | "STAT") {
                    continue;
                }
                for i in [2, 4, 6] {
                    if !v.blank(i..i + 2) {
                        let (value, node) = (v.real(i)?, v.id(i + 1)?);
                        self.set(sid).spcs.push(Spc {
                            node,
                            dofs: Dofs(1),
                            value,
                        });
                    }
                }
                deck.used.insert(k);
            }
            for k in deck.all("SLOAD") {
                let v = deck.view(k);
                let sid = v.id(0)?;
                for i in [1, 3, 5] {
                    if !v.blank(i..i + 2) {
                        let (node, power) = (v.id(i)?, v.real(i + 1)?);
                        self.push_load(sid, Load::HeatSource { node, power });
                    }
                }
                deck.used.insert(k);
            }
        }
        let taken = match solution {
            Some((solution, cases)) if solution.dynamic_or_heat() => Some(self.take(
                &mut deck,
                cards,
                &surfaces,
                film_materials,
                solution,
                cases,
                eigs,
                params,
            )?),
            _ => None,
        };
        for &k in listed {
            if !deck.used.contains(&k) {
                let name = cards.name(k);
                self.unsupported(
                    k,
                    &format!("{name}: kept unchanged (not held by the model)"),
                );
            }
        }
        Ok((taken, deck.used))
    }

    #[allow(clippy::too_many_arguments)]
    fn take(
        &mut self,
        deck: &mut Deck,
        cards: &Cards,
        surfaces: &BTreeMap<Id, Surface>,
        film_materials: &BTreeMap<Id, (f64, usize)>,
        solution: Solution,
        cases: &[CaseEntry],
        eigs: &mut BTreeMap<Id, (super::Eig, usize)>,
        params: &mut BTreeMap<String, String>,
    ) -> Result<Taken, Error> {
        let mut settings = AnalysisSettings::default();
        let mut extra = Vec::new();
        let first = |get: fn(&CaseEntry) -> Option<Id>| cases.iter().find_map(get);
        let (frequency, tstep, sdamping, method, initial) = (
            first(|c| c.frequency),
            first(|c| c.tstep),
            first(|c| c.sdamping),
            first(|c| c.method),
            first(|c| c.initial),
        );
        let dloads: Vec<Option<Id>> = cases.iter().map(|c| c.dload).collect();
        let mut subcases: Vec<Subcase> = cases
            .iter()
            .map(|c| c.subcase.clone())
            .filter(|s| s.id != 0)
            .collect();
        let direct = matches!(
            solution,
            Solution::Frequency { direct: true } | Solution::Transient { direct: true }
        );
        if direct {
            settings.method = DynamicMethod::Direct;
        }

        let kind = match solution {
            Solution::Heat => AnalysisKind::SteadyHeat,
            Solution::Frequency { .. } => {
                let range = match frequency {
                    Some(sid) => self.frequencies(deck, sid)?,
                    None => None,
                };
                if range.is_none() {
                    self.warnings
                        .add("no FREQUENCY set could be read for the analysis");
                    if let Some(sid) = frequency {
                        extra.push(format!("CASE:FREQUENCY = {sid}"));
                    }
                }
                let (f_start, f_end, steps, list) = range.unwrap_or((0.0, 0.0, 0, Vec::new()));
                settings.frequencies = list;
                AnalysisKind::FrequencyResponse {
                    f_start,
                    f_end,
                    steps,
                    damping: 0.0,
                }
            }
            _ => {
                let mut time = None;
                if let Some(sid) = tstep {
                    if let &[k] = &deck.found("TSTEP", sid)[..] {
                        let v = deck.view(k);
                        let one = v.blank(4..v.len().max(4));
                        let (steps, step) = (v.id0(1)?, v.real(2)?);
                        if one {
                            settings.output_every = Some(v.id0(3)?).filter(|&n| n > 1);
                            time = Some((step, steps));
                            deck.used.insert(k);
                        }
                    }
                }
                if time.is_none() {
                    self.warnings
                        .add("no TSTEP of one segment could be read for the analysis");
                    if let Some(sid) = tstep {
                        extra.push(format!("CASE:TSTEP = {sid}"));
                    }
                }
                let (time_step, steps) = time.unwrap_or((0.0, 0));
                if solution == Solution::TransientHeat {
                    AnalysisKind::TransientHeat { time_step, steps }
                } else {
                    AnalysisKind::Transient {
                        time_step,
                        steps,
                        damping: 0.0,
                    }
                }
            }
        };

        // Dynamic loads.
        let domain = if matches!(kind, AnalysisKind::FrequencyResponse { .. }) {
            FunctionDomain::Frequency
        } else {
            FunctionDomain::Time
        };
        let mut done: BTreeMap<Id, Option<Id>> = BTreeMap::new();
        for (s, dload) in subcases.iter_mut().zip(&dloads) {
            let Some(sid) = *dload else { continue };
            let set = match done.get(&sid) {
                Some(&set) => set,
                None => {
                    let found = self.dynamic_load(deck, sid, domain)?;
                    let set = found.map(|(set, followed)| {
                        settings.load_functions.extend(followed);
                        set
                    });
                    done.insert(sid, set);
                    set
                }
            };
            match set {
                Some(set) => s.load_set = Some(set),
                None => {
                    self.warnings.add(format!(
                        "DLOAD = {sid} cannot be held: its cards are kept unchanged"
                    ));
                    extra.push(format!("CASE:DLOAD = {sid}"));
                }
            }
        }

        // Retained modes.
        let modal = !direct
            && matches!(
                solution,
                Solution::Frequency { .. } | Solution::Transient { .. }
            );
        if modal {
            match method.and_then(|sid| eigs.remove(&sid)) {
                Some((eig, _)) => {
                    if eig.f_min.is_some() || eig.f_max.is_some() {
                        self.warnings
                            .add("the frequency range of the mode extraction is not used: the number of modes is");
                    }
                    settings.modes = Some(eig.count).filter(|&n| n > 0);
                }
                None => self
                    .warnings
                    .add("no eigenvalue extraction card found for the modal solution"),
            }
        }

        // Damping.
        if let (false, Some(sid)) = (modal, sdamping) {
            extra.push(format!("CASE:SDAMPING = {sid}"));
        }
        let mut kind = kind;
        let mut uniform = 0.0;
        if let Some(sid) = sdamping.filter(|_| modal) {
            match self.damping(deck, sid)? {
                Some(Damping::Uniform(z)) => uniform = z,
                Some(Damping::Table(table)) => settings.frequency_damping = Some(table),
                None => {
                    self.warnings
                        .add(format!("SDAMPING = {sid} cannot be held: kept unchanged"));
                    extra.push(format!("CASE:SDAMPING = {sid}"));
                }
            }
        }
        if let AnalysisKind::Transient { damping, .. }
        | AnalysisKind::FrequencyResponse { damping, .. } = &mut kind
        {
            *damping = uniform;
        }
        let number = |params: &mut BTreeMap<String, String>, name: &str| -> Option<f64> {
            let v = params.get(name).and_then(|t| crate::num::parse_real(t))?;
            params.remove(name);
            Some(v)
        };
        if modal {
            settings.structural_damping = number(params, "G").filter(|&g| g != 0.0);
        }
        if matches!(
            kind,
            AnalysisKind::Transient { .. } | AnalysisKind::FrequencyResponse { .. }
        ) {
            let (a, b) = (number(params, "ALPHA1"), number(params, "ALPHA2"));
            if a.is_some() || b.is_some() {
                settings.rayleigh = Some([a.unwrap_or(0.0), b.unwrap_or(0.0)]);
            }
        }

        if matches!(solution, Solution::Heat | Solution::TransientHeat) {
            settings.absolute_zero = number(params, "TABS").map(|t| -t);
            settings.stefan_boltzmann = number(params, "SIGMA");
            let films = self.films(deck, film_materials)?;
            self.surface_conditions(deck, cards, surfaces, &films, &mut subcases)?;
        }

        // Initial temperature: one value for every node.
        if let Some(sid) = initial {
            let uniform = self
                .model
                .load_sets
                .get(&sid)
                .and_then(|s| match s.loads[..] {
                    [Load::DefaultTemperature { temperature }] => Some(temperature),
                    _ => None,
                });
            match uniform {
                Some(t) => {
                    settings.initial_temperature = Some(t);
                    if !subcases.iter().any(|s| s.load_set == Some(sid)) {
                        self.model.load_sets.remove(&sid);
                    }
                }
                None => {
                    self.warnings.add(
                        "an initial condition that is not one temperature is kept in the case control",
                    );
                    extra.push(format!("CASE:TEMPERATURE(INITIAL) = {sid}"));
                }
            }
        }
        Ok(Taken {
            kind,
            settings,
            subcases,
            extra,
        })
    }

    fn damping(&mut self, deck: &mut Deck, sid: Id) -> Result<Option<Damping>, Error> {
        let &[k] = &deck.found("TABDMP1", sid)[..] else {
            return Ok(None);
        };
        let v = deck.view(k);
        let form = match v.text(1) {
            "" | "G" => DampingForm::Structural,
            "CRIT" => DampingForm::Critical,
            "Q" => DampingForm::Q,
            _ => return Ok(None),
        };
        let points = pairs(v)?;
        let Some(&[_, value]) = points.first() else {
            return Ok(None);
        };
        deck.used.insert(k);
        if form == DampingForm::Critical && points.iter().all(|p| p[1] == value) {
            return Ok(Some(Damping::Uniform(value)));
        }
        let id = match self.model.functions.contains_key(&sid) {
            true => self
                .model
                .functions
                .keys()
                .next_back()
                .map_or(1, |i| i.saturating_add(1)),
            false => sid,
        };
        self.model.functions.insert(
            id,
            Function {
                id,
                title: String::new(),
                domain: FunctionDomain::Frequency,
                points,
                ..Function::default()
            },
        );
        Ok(Some(Damping::Table(FrequencyDamping {
            function: id,
            form,
        })))
    }
}

enum Damping {
    Uniform(f64),
    Table(FrequencyDamping),
}
