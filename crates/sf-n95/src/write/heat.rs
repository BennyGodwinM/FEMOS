//! Heat transfer: the HEAT approach, rigid formats 1 (linear steady), 3
//! (nonlinear steady, with radiation) and 9 (transient). Section numbers refer
//! to um/INTR.TXT §1.8 and um/BULK.TXT §2.4.2.
//!
//! Comment lines starting `$FEMOS` record what the reader needs to give the
//! results back in the model's terms: the temperature shift, the points added
//! to the model and the element behind each boundary surface element.

use std::collections::{BTreeMap, BTreeSet};

use sf_model::validate::EntityKind;
use sf_model::{
    AnalysisKind, Element, ElementKind, FunctionDomain, Id, Load, MaterialData, PropertyData,
    Subcase, Thermal, V3,
};

use super::{plain, Deck, TITLE_WIDTH};
use crate::card::{nonzero, F};
use crate::Error;

/// Surface elements by (face, kind, property value): the CHBDY id, the grids
/// and the area.
type Surfaces = BTreeMap<(Face, u8, u64), (Id, Vec<Id>, f64)>;

/// Iterations of the nonlinear solution unless the analysis gives PARAM MAXIT
/// (NASTRAN-95's own default, 4, is too few for radiation).
const MAX_ITERATIONS: i64 = 100;
/// Relative error at which the nonlinear solution stops (PARAM EPSHT).
const TOLERANCE: f64 = 1.0e-6;
/// Conductance of the springs that hold a temperature in a transient, as a
/// multiple of the model's largest.
const HOLD: f64 = 1.0e6;

/// A temperature held at a point.
type Held = BTreeMap<Id, f64>;

/// A boundary surface of an element: element, face (0 for a shell surface).
type Face = (Id, usize, bool);

#[derive(Default)]
struct CaseLoads {
    held: Held,
    /// Initial temperatures (transient).
    initial: Held,
    initial_default: Option<f64>,
    /// Film coefficient and ambient temperature of each surface.
    films: BTreeMap<(Face, u64), (f64, f64)>,
    /// Emissivity and ambient temperature.
    radiation: BTreeMap<(Face, u64), (f64, f64)>,
    /// Heat into a surface, per area, by load set.
    flux: BTreeMap<(Id, Face), f64>,
    /// Heat generated per volume, by load set and element.
    generation: BTreeMap<(Id, Id), f64>,
    /// Heat into a point, by load set and node.
    sources: BTreeMap<(Id, Id), f64>,
    /// The load sets with heat loads.
    sets: BTreeSet<Id>,
}

/// The corners of a face, outward, for a face named by a node pair: for a
/// tetrahedron a corner of the face and the corner off it; otherwise a diagonal
/// of a quadrilateral face, or two corners of a triangular one.
fn face_corners(e: &Element, pair: Option<(Id, Id)>, bottom: bool) -> Option<(usize, Vec<Id>)> {
    use ElementKind::*;
    let faces = e.kind.faces();
    let index = match e.kind {
        Tria3 | Quad4 | Tria6 | Quad8 => 0,
        _ => {
            let pair = pair?;
            let at = |n: Id| e.nodes.iter().position(|&x| x == n);
            let a = at(pair.0)?;
            let b = at(pair.1);
            if matches!(e.kind, Tetra4 | Tetra10) {
                let b = b?;
                faces
                    .iter()
                    .position(|f| f.contains(&a) && !f.contains(&b))?
            } else {
                let diagonal = b.and_then(|b| {
                    faces.iter().position(|f| {
                        f.len() == 4 && (0..4).any(|i| f[i] == a && f[(i + 2) % 4] == b)
                    })
                });
                match diagonal {
                    Some(i) => i,
                    None => faces.iter().position(|f| {
                        f.len() == 3 && f.contains(&a) && b.is_none_or(|b| f.contains(&b))
                    })?,
                }
            }
        }
    };
    let mut nodes = faces
        .get(index)?
        .iter()
        .map(|&i| e.nodes.get(i).copied())
        .collect::<Option<Vec<Id>>>()?;
    let shell = matches!(e.kind, Tria3 | Quad4 | Tria6 | Quad8);
    if shell && bottom {
        nodes.reverse();
    }
    Some((index, nodes))
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn half_cross(a: V3, b: V3) -> f64 {
    let c = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
}

/// Area of a triangle or a quadrilateral.
fn area(corners: &[Id], positions: &BTreeMap<Id, V3>) -> Option<f64> {
    let p: Vec<V3> = corners
        .iter()
        .map(|n| positions.get(n).copied())
        .collect::<Option<_>>()?;
    match p.as_slice() {
        [a, b, c] => Some(half_cross(sub(*b, *a), sub(*c, *a))),
        [a, b, c, d] => Some(half_cross(sub(*c, *a), sub(*d, *b))),
        _ => None,
    }
}

impl Deck<'_> {
    pub(super) fn heat(&mut self) -> Result<(), Error> {
        let model = self.model;
        let analysis = self.analysis;
        let transient = matches!(analysis.kind, AnalysisKind::TransientHeat { .. });
        if analysis.subcases.is_empty() {
            self.refuse("a heat transfer analysis needs a subcase", None);
            return Ok(());
        }
        if transient && analysis.subcases.len() > 1 {
            self.refuse(
                "a NASTRAN-95 transient run takes one subcase: make one analysis per load case",
                None,
            );
        }
        let mut cases: Vec<CaseLoads> = Vec::new();
        for s in &analysis.subcases {
            let loads = self.case_loads(s, transient);
            cases.push(loads);
        }
        let Some(first) = cases.first() else {
            return Ok(());
        };
        let radiates = cases.iter().any(|c| !c.radiation.is_empty());
        if cases
            .iter()
            .any(|c| c.films != first.films || c.radiation != first.radiation)
        {
            self.refuse(
                "convection and radiation belong to the matrix in NASTRAN-95: every subcase has the same ones",
                None,
            );
        }
        let films = first.films.clone();
        let radiation = first.radiation.clone();
        if radiates && transient {
            self.refuse(
                "radiation in a transient is not written for NASTRAN-95 (not checked against a known answer)",
                None,
            );
        }
        if radiates && analysis.subcases.len() > 1 {
            self.refuse(
                "a NASTRAN-95 nonlinear heat run takes one subcase: make one analysis per load case",
                None,
            );
        }
        let settings = &analysis.settings;
        let constants = match (settings.stefan_boltzmann, settings.absolute_zero) {
            (Some(sigma), Some(zero)) if radiates => Some((sigma, zero)),
            _ => None,
        };
        if radiates && constants.is_none() {
            self.refuse(
                "radiation needs the Stefan-Boltzmann constant and absolute zero of the analysis",
                None,
            );
        }
        let solution = match (transient, radiates) {
            (true, _) => 9,
            (false, true) => 3,
            (false, false) => 1,
        };
        self.executive_control("HEAT", solution);

        // Ids above everything the model and its combinations use.
        let top_node = model.nodes.keys().max().copied().unwrap_or(0);
        let mut next_point = top_node;
        let mut next_surface = model.elements.keys().max().copied().unwrap_or(0);
        let mut next_set = self.free_load_id().max(
            model
                .constraint_sets
                .keys()
                .max()
                .copied()
                .unwrap_or(0)
                .saturating_add(1),
        );
        let mut fresh_set = || {
            let id = next_set;
            next_set = next_set.saturating_add(1);
            id
        };

        // One point per ambient temperature: a scalar point for films, a grid
        // point with a POINT surface for radiation.
        let mut film_points: BTreeMap<u64, (Id, f64)> = BTreeMap::new();
        for &(_, ambient) in films.values() {
            film_points.entry(ambient.to_bits()).or_insert_with(|| {
                next_point = next_point.saturating_add(1);
                (next_point, ambient)
            });
        }
        let mut sky_points: BTreeMap<u64, (Id, f64)> = BTreeMap::new();
        for &(_, ambient) in radiation.values() {
            sky_points.entry(ambient.to_bits()).or_insert_with(|| {
                next_point = next_point.saturating_add(1);
                (next_point, ambient)
            });
        }

        // Temperatures held in each subcase, the ambient points included.
        let held: Vec<Held> = cases
            .iter()
            .map(|c| {
                let mut h = c.held.clone();
                h.extend(film_points.values().copied());
                h.extend(sky_points.values().copied());
                h
            })
            .collect();
        if !transient && held.iter().any(BTreeMap::is_empty) {
            self.refuse(
                "no temperature is held and there is no convection or radiation: the steady temperature is not determined",
                None,
            );
        }

        // The transient holds only zero, so the temperature scale is shifted to
        // the value held most often.
        let shift = if transient {
            let mut count: BTreeMap<u64, usize> = BTreeMap::new();
            for v in held.iter().flat_map(BTreeMap::values) {
                *count.entry(v.to_bits()).or_default() += 1;
            }
            count
                .into_iter()
                .max_by_key(|&(_, n)| n)
                .map_or(0.0, |(bits, _)| f64::from_bits(bits))
        } else {
            0.0
        };

        let positions = model.node_positions();
        // Surface elements: (element, face, role) -> (id, corners, area).
        let mut surfaces: Surfaces = BTreeMap::new();
        {
            let mut wanted: Vec<(Face, u8, u64)> = Vec::new();
            wanted.extend(films.keys().map(|&(f, k)| (f, 0, k)));
            wanted.extend(radiation.keys().map(|&(f, k)| (f, 1, k)));
            wanted.extend(
                cases
                    .iter()
                    .flat_map(|c| c.flux.keys().map(|&(_, f)| (f, 2, 0))),
            );
            wanted.sort_unstable();
            wanted.dedup();
            for key in wanted {
                let ((element, index, bottom), _, _) = key;
                let Some((corners, size)) = model.elements.get(&element).and_then(|e| {
                    let mut nodes = e
                        .kind
                        .faces()
                        .get(index)?
                        .iter()
                        .map(|&i| e.nodes.get(i).copied())
                        .collect::<Option<Vec<Id>>>()?;
                    if bottom {
                        nodes.reverse();
                    }
                    let size = area(&nodes, &positions)?;
                    Some((nodes, size))
                }) else {
                    self.refuse(
                        format!("element {element}: a heat load names a face that does not exist"),
                        Some((EntityKind::Element, element)),
                    );
                    continue;
                };
                next_surface = next_surface.saturating_add(1);
                surfaces.insert(key, (next_surface, corners, size));
            }
        }

        // Case control.
        self.case_header();
        let outputs = analysis.outputs;
        for (on, line) in [
            (outputs.displacement, "THERMAL = ALL"),
            (outputs.constraint_forces, "SPCFORCES = ALL"),
            (outputs.applied_loads, "OLOAD = ALL"),
            (outputs.stress || outputs.element_forces, "ELFORCE = ALL"),
        ] {
            if on {
                self.cards.line(line);
            }
        }
        let estimate_id = fresh_set();
        let initial_id = fresh_set();
        let step_id = fresh_set();
        // Each distinct map of held temperatures is one SPC set.
        let mut spc_sets: Vec<(Id, &Held)> = Vec::new();
        let mut load_ids: Vec<Id> = Vec::new();
        for (s, h) in analysis.subcases.iter().zip(&held) {
            let spc = if h.is_empty() {
                None
            } else {
                match spc_sets.iter().find(|(_, other)| *other == h) {
                    Some(&(id, _)) => Some(id),
                    None => {
                        let id = fresh_set();
                        spc_sets.push((id, h));
                        Some(id)
                    }
                }
            };
            let load = fresh_set();
            load_ids.push(load);
            // Rigid format 3 finds TEMP(MATERIAL) above the subcase level only,
            // and it has one case: none is named.
            if !radiates {
                self.cards.line(&format!("SUBCASE {}", s.id.max(1)));
            }
            if !s.title.is_empty() {
                self.cards
                    .line(&format!("  SUBTITLE = {}", plain(&s.title, TITLE_WIDTH)));
            }
            if let Some(id) = spc {
                self.cards.line(&format!("  SPC = {id}"));
            }
            if transient {
                self.cards.line(&format!("  IC = {initial_id}"));
                self.cards.line(&format!("  TSTEP = {step_id}"));
                self.cards.line(&format!("  DLOAD = {load}"));
            } else {
                if radiates {
                    self.cards
                        .line(&format!("  TEMP(MATERIAL) = {estimate_id}"));
                }
                self.cards.line(&format!("  LOAD = {load}"));
            }
        }

        // Bulk data.
        self.cards.line("BEGIN BULK");
        self.cards.line(&format!("$FEMOS HEAT SHIFT {shift}"));
        for &(point, _) in film_points.values().chain(sky_points.values()) {
            self.cards.line(&format!("$FEMOS AUX {point}"));
        }
        for (&((element, _, _), _, _), &(id, _, _)) in &surfaces {
            self.cards.line(&format!("$FEMOS SURFACE {id} {element}"));
        }
        for (name, value) in &analysis.params {
            let fields = [F::S(name.to_ascii_uppercase()), super::param_value(value)];
            if !name.eq_ignore_ascii_case("POST") {
                self.cards.entry("PARAM", &fields)?;
            }
        }
        let given = |name: &str| {
            analysis
                .params
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case(name))
        };
        if let Some((sigma, zero)) = constants {
            for (name, value) in [
                ("SIGMA", F::R(sigma)),
                ("TABS", F::R(-zero)),
                ("MAXIT", F::I(MAX_ITERATIONS)),
                ("EPSHT", F::R(TOLERANCE)),
            ] {
                if !given(name) {
                    self.cards.entry("PARAM", &[F::S(name.into()), value])?;
                }
            }
        }
        if let AnalysisKind::TransientHeat { time_step, steps } = analysis.kind {
            let every = settings.output_every.unwrap_or(1).max(1);
            let fields = [
                F::from(step_id),
                F::from(steps),
                F::R(time_step),
                F::from(every),
            ];
            self.cards.entry("TSTEP", &fields)?;
        }

        self.heat_grids()?;
        for &(point, _) in sky_points.values() {
            let fields = [F::from(point), F::Blank, F::R(0.0), F::R(0.0), F::R(0.0)];
            self.cards.entry("GRID", &fields)?;
        }
        for &(point, _) in film_points.values() {
            self.cards.entry("SPOINT", &[F::from(point)])?;
        }
        let conductance = self.heat_elements(transient)?;

        // Surface elements and their properties.
        let top_material = model.materials.keys().max().copied().unwrap_or(0);
        let mut next_material = top_material;
        let top_property = model.properties.keys().max().copied().unwrap_or(0);
        let mut next_property = top_property;
        // (film coefficient, emissivity) -> property id
        let mut surface_properties: BTreeMap<(Option<u64>, Option<u64>), Id> = BTreeMap::new();
        let mut film_conductance = 0.0_f64;
        for (&(face, role, key), &(id, ref corners, size)) in &surfaces {
            let film = (role == 0).then(|| films.get(&(face, key))).flatten();
            let sky = (role == 1).then(|| radiation.get(&(face, key))).flatten();
            let kind = (film.map(|f| f.0.to_bits()), sky.map(|r| r.0.to_bits()));
            let pid = match surface_properties.get(&kind) {
                Some(&pid) => pid,
                None => {
                    next_property = next_property.saturating_add(1);
                    let material = match film {
                        Some(&(h, _)) => {
                            next_material = next_material.saturating_add(1);
                            let fields = [F::from(next_material), F::R(h)];
                            self.cards.entry("MAT4", &fields)?;
                            F::from(next_material)
                        }
                        None => F::Blank,
                    };
                    let emissivity = sky.map_or(F::Blank, |r| F::R(r.0));
                    let fields = [F::from(next_property), material, F::Blank, emissivity];
                    self.cards.entry("PHBDY", &fields)?;
                    surface_properties.insert(kind, next_property);
                    next_property
                }
            };
            let shape = if corners.len() == 3 { "AREA3" } else { "AREA4" };
            let mut fields = vec![F::from(id), F::from(pid), F::S(shape.into())];
            fields.extend(corners.iter().map(|&g| F::from(g)));
            if let Some(&(h, ambient)) = film {
                film_conductance = film_conductance.max(h.abs() * size);
                let point = film_points.get(&ambient.to_bits()).map_or(0, |p| p.0);
                fields.resize(8, F::Blank);
                fields.extend(corners.iter().map(|_| F::from(point)));
            }
            self.cards.entry("CHBDY", &fields)?;
        }

        // Radiation to the ambient points: a black surface as large as what
        // faces it, so that each face exchanges e sigma A (T^4 - Ta^4).
        if radiates {
            let skies: Vec<(u64, Id)> = sky_points.iter().map(|(&k, &(p, _))| (k, p)).collect();
            let radiating: Vec<(u64, Id, f64)> = surfaces
                .iter()
                .filter(|((_, role, _), _)| *role == 1)
                .filter_map(|(&(face, _, key), &(id, _, size))| {
                    let &(_, ambient) = radiation.get(&(face, key))?;
                    Some((ambient.to_bits(), id, size))
                })
                .collect();
            next_property = next_property.saturating_add(1);
            let mut enclosure = Vec::new();
            let mut sky_surfaces = Vec::new();
            for &(key, point) in &skies {
                let size: f64 = radiating.iter().filter(|r| r.0 == key).map(|r| r.2).sum();
                let pid = next_property;
                next_property = next_property.saturating_add(1);
                next_surface = next_surface.saturating_add(1);
                let fields = [F::from(pid), F::Blank, F::R(size), F::R(1.0)];
                self.cards.entry("PHBDY", &fields)?;
                let fields = [
                    F::from(next_surface),
                    F::from(pid),
                    F::S("POINT".into()),
                    F::from(point),
                ];
                self.cards.entry("CHBDY", &fields)?;
                sky_surfaces.push(next_surface);
                enclosure.push(F::from(next_surface));
            }
            enclosure.extend(radiating.iter().map(|r| F::from(r.1)));
            self.cards.entry("RADLST", &enclosure)?;
            // Column i of the symmetric exchange matrix, from the diagonal down.
            for (i, &(key, _)) in skies.iter().enumerate() {
                let mut fields = vec![F::from(i as Id + 1)];
                fields.extend((i..skies.len()).map(|_| F::R(0.0)));
                fields.extend(
                    radiating
                        .iter()
                        .map(|r| F::R(if r.0 == key { r.2 } else { 0.0 })),
                );
                self.cards.entry("RADMTX", &fields)?;
            }
        }

        // Held temperatures, loads.
        let spring_stiffness = HOLD * conductance.max(film_conductance).max(f64::MIN_POSITIVE);
        let scalar: BTreeSet<Id> = film_points.values().map(|p| p.0).collect();
        let component = |point: Id| F::I(i64::from(!scalar.contains(&point)));
        // Transient: points held away from the shift are tied to ground.
        let mut ties: Vec<(Id, f64)> = Vec::new();
        for &(sid, h) in &spc_sets {
            for (&point, &value) in h {
                if transient && value != shift {
                    ties.push((point, value - shift));
                    continue;
                }
                let held_at = if radiates {
                    F::Blank
                } else {
                    F::R(value - shift)
                };
                let fields = [F::from(sid), F::from(point), component(point), held_at];
                self.cards.entry("SPC", &fields)?;
            }
        }
        if transient {
            for &(point, _) in &ties {
                next_surface = next_surface.saturating_add(1);
                let fields = [
                    F::from(next_surface),
                    F::R(spring_stiffness),
                    F::from(point),
                    component(point),
                ];
                self.cards.entry("CELAS2", &fields)?;
            }
        }

        let mut tables = model.functions.keys().max().copied().unwrap_or(0);
        for (case, &load_id) in cases.iter().zip(&load_ids) {
            if !transient {
                let mut wrote = false;
                for (&(_, node), &power) in &case.sources {
                    let fields = [F::from(load_id), F::from(node), F::R(power)];
                    self.cards.entry("SLOAD", &fields)?;
                    wrote = true;
                }
                for (&(_, face), &flux) in &case.flux {
                    if let Some((id, _, _)) = surfaces.get(&(face, 2, 0)) {
                        let fields = [F::from(load_id), F::R(flux), F::from(*id)];
                        self.cards.entry("QBDY1", &fields)?;
                        wrote = true;
                    }
                }
                for (&(_, element), &power) in &case.generation {
                    let fields = [F::from(load_id), F::R(power), F::from(element)];
                    self.cards.entry("QVOL", &fields)?;
                    wrote = true;
                }
                // The case control names the set, so it has to exist.
                if !wrote {
                    let fields = [F::from(load_id), F::from(self.zero_point()), F::R(0.0)];
                    self.cards.entry("SLOAD", &fields)?;
                }
                continue;
            }
            let mut chain = vec![F::from(load_id), F::R(1.0)];
            let mut parts: Vec<Option<Id>> = case.sets.iter().map(|&s| Some(s)).collect();
            if !ties.is_empty() || parts.is_empty() {
                parts.push(None);
            }
            for part in parts {
                let Some(points) = (match part {
                    Some(set) => {
                        let combination = analysis.subcases.first().and_then(|s| s.load_set);
                        let sets: Vec<Id> =
                            [Some(set), combination].into_iter().flatten().collect();
                        self.load_function(&sets, FunctionDomain::Time)
                    }
                    None => Some(vec![[0.0, 1.0], [1.0, 1.0]]),
                }) else {
                    continue;
                };
                let heat = fresh_set();
                let entry = fresh_set();
                tables = tables.saturating_add(1);
                match part {
                    Some(set) => {
                        for (&(s, node), &power) in &case.sources {
                            if s == set {
                                let fields = [F::from(heat), F::from(node), F::I(1), F::R(power)];
                                self.cards.entry("DAREA", &fields)?;
                            }
                        }
                        for (&(s, face), &flux) in &case.flux {
                            if s != set {
                                continue;
                            }
                            if let Some((id, _, _)) = surfaces.get(&(face, 2, 0)) {
                                let fields = [F::from(heat), F::R(flux), F::from(*id)];
                                self.cards.entry("QBDY1", &fields)?;
                            }
                        }
                        for (&(s, element), &power) in &case.generation {
                            if s == set {
                                let fields = [F::from(heat), F::R(power), F::from(element)];
                                self.cards.entry("QVOL", &fields)?;
                            }
                        }
                    }
                    None => {
                        for &(point, value) in &ties {
                            let fields = [
                                F::from(heat),
                                F::from(point),
                                component(point),
                                F::R(spring_stiffness * value),
                            ];
                            self.cards.entry("DAREA", &fields)?;
                        }
                        if ties.is_empty() {
                            let fields = [
                                F::from(heat),
                                F::from(self.zero_point()),
                                F::I(1),
                                F::R(0.0),
                            ];
                            self.cards.entry("DAREA", &fields)?;
                        }
                    }
                }
                self.table("TABLED1", tables, &points)?;
                let fields = [
                    F::from(entry),
                    F::from(heat),
                    F::Blank,
                    F::Blank,
                    F::from(tables),
                ];
                self.cards.entry("TLOAD1", &fields)?;
                chain.extend([F::R(1.0), F::from(entry)]);
            }
            self.cards.entry("DLOAD", &chain)?;
        }

        // Initial temperatures, or the first estimate of the nonlinear solution.
        if transient {
            let uniform = first_initial(&cases).or(settings.initial_temperature);
            let uniform = uniform.unwrap_or_else(|| {
                self.warn("no initial temperature is given: the transient starts from 0");
                0.0
            });
            let fields = [F::from(initial_id), F::R(uniform - shift)];
            self.cards.entry("TEMPD", &fields)?;
            let mut start: Held = cases.first().map(|c| c.initial.clone()).unwrap_or_default();
            start.extend(held.first().into_iter().flatten().map(|(&n, &v)| (n, v)));
            for (&point, &value) in &start {
                let fields = [F::from(initial_id), F::from(point), F::R(value - shift)];
                self.cards.entry("TEMP", &fields)?;
            }
        } else if radiates {
            if let (Some((sigma, zero)), Some(h), Some(case)) =
                (constants, held.first(), cases.first())
            {
                let estimate = settings.initial_temperature.unwrap_or_else(|| {
                    let volumes = self.element_volumes(&positions);
                    estimate(sigma, zero, h, case, &surfaces, &radiation, &volumes)
                });
                let fields = [F::from(estimate_id), F::R(estimate)];
                self.cards.entry("TEMPD", &fields)?;
                for (&point, &value) in h {
                    let fields = [F::from(estimate_id), F::from(point), F::R(value)];
                    self.cards.entry("TEMP", &fields)?;
                }
            }
        }
        self.passthrough();
        self.cards.line("ENDDATA");
        Ok(())
    }

    /// The volume of each element: a shell's area times its thickness, a
    /// solid's bounding box (never less than the solid).
    fn element_volumes(&self, positions: &BTreeMap<Id, V3>) -> BTreeMap<Id, f64> {
        self.model
            .elements
            .values()
            .map(|e| {
                let thickness = match self.model.properties.get(&e.pid).map(|p| &p.data) {
                    Some(PropertyData::Shell { thickness, .. }) => Some(*thickness),
                    _ => None,
                };
                let volume = match thickness {
                    Some(t) => area(&e.nodes, positions).unwrap_or(0.0) * t,
                    None => {
                        let points = e.nodes.iter().filter_map(|n| positions.get(n));
                        let (low, high) = points.fold(
                            ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
                            |(l, h), p| {
                                (
                                    [l[0].min(p[0]), l[1].min(p[1]), l[2].min(p[2])],
                                    [h[0].max(p[0]), h[1].max(p[1]), h[2].max(p[2])],
                                )
                            },
                        );
                        (0..3).map(|i| (high[i] - low[i]).max(0.0)).product()
                    }
                };
                (e.id, volume)
            })
            .collect()
    }

    /// A node to hang a zero load on.
    fn zero_point(&self) -> Id {
        self.model.nodes.keys().next().copied().unwrap_or(1)
    }

    /// The heat loads and held temperatures of one subcase.
    fn case_loads(&mut self, s: &Subcase, transient: bool) -> CaseLoads {
        let model = self.model;
        let mut out = CaseLoads::default();
        for (&id, n) in &model.nodes {
            if n.permanent_spc.has(1) {
                out.held.insert(id, 0.0);
            }
        }
        if let Some(c) = s.constraint_set {
            match model.constraint_sets.get(&c) {
                Some(set) => {
                    for spc in set.spcs.iter().filter(|x| x.dofs.has(1)) {
                        out.held.insert(spc.node, spc.value);
                    }
                    if set
                        .spcs
                        .iter()
                        .any(|x| !x.dofs.has(1) && !x.dofs.is_empty())
                    {
                        self.warn(
                            "structural constraints are not written in a heat transfer analysis",
                        );
                    }
                }
                None => self.refuse(
                    format!("constraint set {c} does not exist"),
                    Some((EntityKind::ConstraintSet, c)),
                ),
            }
        }
        if s.mpc_set.is_some_and(|c| self.has_equations(c)) {
            self.refuse(
                "constraint equations are not written for NASTRAN-95 heat transfer",
                None,
            );
        }
        // In a transient the temperature set is the initial state.
        if let Some(t) = s.temperature_set {
            for load in self.set_loads(t) {
                match *load {
                    Load::NodalTemperature { node, temperature } if transient => {
                        out.initial.insert(node, temperature);
                    }
                    Load::DefaultTemperature { temperature } if transient => {
                        out.initial_default = Some(temperature);
                    }
                    Load::NodalTemperature { node, temperature } => {
                        out.held.insert(node, temperature);
                    }
                    _ => {}
                }
            }
        }
        let Some(sid) = s.load_set else {
            return out;
        };
        let (scale, terms) = match model.load_combinations.get(&sid) {
            Some(c) => (c.scale, c.terms.clone()),
            None => (1.0, vec![(1.0, sid)]),
        };
        for (factor, part) in terms {
            let factor = factor * scale;
            let Some(set) = model.load_sets.get(&part) else {
                self.refuse(
                    format!("load set {part} does not exist"),
                    Some((EntityKind::LoadSet, part)),
                );
                continue;
            };
            for load in &set.loads {
                self.heat_load(&mut out, part, factor, load);
            }
        }
        out
    }

    fn heat_load(&mut self, out: &mut CaseLoads, set: Id, factor: f64, load: &Load) {
        let model = self.model;
        let face = |element: Id, pair: Option<(Id, Id)>, bottom: bool| -> Option<Face> {
            let e = model.elements.get(&element)?;
            let (index, _) = face_corners(e, pair, bottom)?;
            let shell = matches!(e.kind, ElementKind::Tria3 | ElementKind::Quad4);
            Some((element, index, shell && bottom))
        };
        let missing = |deck: &mut Self, element: Id| {
            deck.refuse(
                format!("element {element}: a heat load without a matching element face"),
                Some((EntityKind::Element, element)),
            )
        };
        match *load {
            Load::NodalTemperature { node, temperature } => {
                out.held.insert(node, temperature);
            }
            Load::DefaultTemperature { .. } => {
                self.warn("a default temperature cannot be prescribed in a heat transfer analysis");
            }
            Load::HeatSource { node, power } => {
                out.sets.insert(set);
                *out.sources.entry((set, node)).or_default() += factor * power;
            }
            Load::HeatFlux {
                element,
                face: pair,
                flux,
                bottom,
            } => match face(element, pair, bottom) {
                Some(f) => {
                    out.sets.insert(set);
                    *out.flux.entry((set, f)).or_default() += factor * flux;
                }
                None => missing(self, element),
            },
            Load::Convection {
                element,
                face: pair,
                coefficient,
                ambient,
                bottom,
                function,
            } => {
                if function.is_some() {
                    self.refuse(
                        "a film coefficient that depends on temperature is not written for NASTRAN-95",
                        None,
                    );
                }
                match face(element, pair, bottom) {
                    Some(f) => {
                        let h = factor * coefficient;
                        out.films.insert((f, ambient.to_bits()), (h, ambient));
                    }
                    None => missing(self, element),
                }
            }
            Load::Radiation {
                element,
                face: pair,
                emissivity,
                ambient,
                bottom,
            } => match face(element, pair, bottom) {
                Some(f) => {
                    let e = factor * emissivity;
                    out.radiation.insert((f, ambient.to_bits()), (e, ambient));
                }
                None => missing(self, element),
            },
            Load::HeatGeneration { element, power } => {
                out.sets.insert(set);
                *out.generation.entry((set, element)).or_default() += factor * power;
            }
            _ => {
                self.warn("loads that are not heat loads are left out of a heat transfer analysis")
            }
        }
    }

    /// Grid points without their structural permanent constraints.
    fn heat_grids(&mut self) -> Result<(), Error> {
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
            let cs = if n.cs == 0 { F::Blank } else { F::from(n.cs) };
            let mut fields = vec![F::from(id), cs];
            fields.extend(n.xyz.iter().map(|&v| F::R(v)));
            self.cards.entry("GRID", &fields)?;
        }
        Ok(())
    }

    /// The conducting elements, their properties and MAT4 (um/INTR.TXT
    /// §1.8.2). Returns the largest conductance, k times a length.
    fn heat_elements(&mut self, transient: bool) -> Result<f64, Error> {
        let model = self.model;
        // (card, pid) of the properties already written.
        let mut written: BTreeSet<(&str, Id)> = BTreeSet::new();
        let mut materials: BTreeSet<Id> = BTreeSet::new();
        let positions = model.node_positions();
        let mut conductance = 0.0_f64;
        for (&id, e) in &model.elements {
            let at = Some((EntityKind::Element, id));
            let property = model.properties.get(&e.pid).map(|p| &p.data);
            let (card, mid, values): (&str, Id, Vec<F>) = match (e.kind, property) {
                (ElementKind::Rod, Some(PropertyData::Rod { mid, area, .. })) => {
                    ("PROD", *mid, vec![F::R(*area)])
                }
                (ElementKind::Bar, Some(PropertyData::Bar { mid, section, .. })) => {
                    ("PBAR", *mid, vec![F::R(section.area)])
                }
                (
                    ElementKind::Tria3 | ElementKind::Quad4,
                    Some(PropertyData::Shell {
                        mid,
                        thickness,
                        nsm,
                        ..
                    }),
                ) => {
                    let card = if e.kind == ElementKind::Tria3 {
                        "PTRMEM"
                    } else {
                        "PQDMEM"
                    };
                    (card, *mid, vec![F::R(*thickness), nonzero(*nsm)])
                }
                (
                    ElementKind::Tetra4 | ElementKind::Penta6 | ElementKind::Hexa8,
                    Some(PropertyData::Solid { mid, .. }),
                ) => ("", *mid, Vec::new()),
                _ => {
                    self.refuse(
                        format!(
                            "element {id} ({}): not written for NASTRAN-95 heat transfer (rods, bars, 3- and 4-node shells, 4-, 6- and 8-node solids are)",
                            e.kind.name()
                        ),
                        at,
                    );
                    continue;
                }
            };
            match e.kind {
                ElementKind::Tria3 | ElementKind::Quad4 => {
                    let name = if e.kind == ElementKind::Tria3 {
                        "CTRMEM"
                    } else {
                        "CQDMEM"
                    };
                    let mut fields = vec![F::from(id), F::from(e.pid)];
                    fields.extend(e.nodes.iter().map(|&n| F::from(n)));
                    self.cards.entry(name, &fields)?;
                }
                // The isoparametric hexahedra want a MAT1 beside the MAT4 of the
                // same id, which NASTRAN-95 refuses; CHEXA2 takes the material.
                ElementKind::Hexa8 => {
                    let mut fields = vec![F::from(id), F::from(mid)];
                    fields.extend(e.nodes.iter().map(|&n| F::from(n)));
                    self.cards.entry("CHEXA2", &fields)?;
                }
                _ => self.element(id, e)?,
            }
            materials.insert(mid);
            if !card.is_empty() && written.insert((card, e.pid)) {
                let mut fields = vec![F::from(e.pid), F::from(mid)];
                fields.extend(values);
                self.cards.entry(card, &fields)?;
            }
            let k = model
                .materials
                .get(&mid)
                .and_then(|m| m.thermal.as_ref())
                .map_or(0.0, |t| t.conductivity);
            let points: Vec<&V3> = e.nodes.iter().filter_map(|n| positions.get(n)).collect();
            if let Some(first) = points.first() {
                let length = points
                    .iter()
                    .map(|p| {
                        let d = sub(**p, **first);
                        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
                    })
                    .fold(0.0, f64::max);
                conductance = conductance.max(k * length);
            }
        }
        for mid in materials {
            let at = Some((EntityKind::Material, mid));
            let thermal = model.materials.get(&mid).and_then(|m| {
                let rho = match m.data {
                    MaterialData::Isotropic { rho, .. }
                    | MaterialData::Anisotropic2d { rho, .. }
                    | MaterialData::Orthotropic2d { rho, .. } => rho,
                    _ => 0.0,
                };
                m.thermal.as_ref().map(
                    |&Thermal {
                         conductivity,
                         specific_heat,
                         ..
                     }| { (conductivity, rho * specific_heat) },
                )
            });
            let Some((k, capacity)) = thermal else {
                self.refuse(format!("material {mid}: no thermal properties"), at);
                continue;
            };
            if transient && capacity <= 0.0 {
                self.refuse(
                    format!("material {mid}: a transient needs density and specific heat"),
                    at,
                );
            }
            let fields = [F::from(mid), F::R(k), nonzero(capacity)];
            self.cards.entry("MAT4", &fields)?;
        }
        Ok(conductance)
    }
}

fn first_initial(cases: &[CaseLoads]) -> Option<f64> {
    cases.first().and_then(|c| c.initial_default)
}

/// A first temperature for the nonlinear solution, well above the answer: the
/// iteration approaches a radiation equilibrium from above and diverges from
/// far below.
fn estimate(
    sigma: f64,
    zero: f64,
    held: &Held,
    case: &CaseLoads,
    surfaces: &Surfaces,
    radiation: &BTreeMap<(Face, u64), (f64, f64)>,
    volumes: &BTreeMap<Id, f64>,
) -> f64 {
    let hottest = held.values().map(|v| v - zero).fold(0.0, f64::max);
    let size = |face: &Face| {
        surfaces
            .iter()
            .find(|((f, _, _), _)| f == face)
            .map_or(0.0, |(_, s)| s.2)
    };
    let mut heat: f64 = case.sources.values().map(|q| q.abs()).sum();
    heat += case
        .flux
        .iter()
        .map(|((_, face), q)| q.abs() * size(face))
        .sum::<f64>();
    heat += case
        .generation
        .iter()
        .map(|((_, id), q)| q.abs() * volumes.get(id).copied().unwrap_or(0.0))
        .sum::<f64>();
    let exchange: f64 = radiation
        .iter()
        .map(|((face, _), (e, _))| sigma * e * size(face))
        .sum();
    let rise = if exchange > 0.0 { heat / exchange } else { 0.0 };
    // NASTRAN-95 keeps the matrix of the estimate through the iteration: it
    // converges from a little above and diverges from much above or below.
    1.1 * (hottest.powi(4) + rise).powf(0.25) + zero
}
