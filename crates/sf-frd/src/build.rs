//! Turns parsed FRD blocks into result sets on the original node numbers.

use crate::expand::{self, Map, Part};
use crate::frd::{Block, Frd};
use crate::tensor;
use sf_model::results::names;
use sf_model::{Id, Location, Model, OutputVector, Quantity, ResultKind, ResultSet, V3};
use std::collections::{BTreeMap, BTreeSet};

/// Scalar values of one output vector while it is being assembled.
pub(crate) type Column = BTreeMap<Id, f64>;

pub(crate) fn vector(name: impl Into<String>, quantity: Quantity, column: Column) -> OutputVector {
    let (ids, values) = column.into_iter().unzip();
    OutputVector {
        name: name.into(),
        quantity,
        location: Location::Node,
        ids,
        values,
    }
}

/// What a result set was built from, needed to match `.dat` tables.
pub(crate) struct Built {
    pub set: ResultSet,
    /// Block value: time for static sets.
    pub value: f64,
}

/// How forces are named and which of them are kept.
pub(crate) struct Forces {
    /// Constrained translations per node (bit 0 = T1). `None` when unknown.
    pub constrained: Option<BTreeMap<Id, u8>>,
}

impl Forces {
    pub fn new(model: Option<&Model>) -> Forces {
        let mut map: BTreeMap<Id, u8> = BTreeMap::new();
        if let Some(model) = model {
            for node in model.nodes.values() {
                *map.entry(node.id).or_default() |= node.permanent_spc.0 & 7;
            }
            for spc in model.constraint_sets.values().flat_map(|s| &s.spcs) {
                // Components in a local output system cannot be matched to global ones.
                let local = model.nodes.get(&spc.node).is_some_and(|n| n.out_cs != 0);
                let bits = spc.dofs.0 & 7;
                *map.entry(spc.node).or_default() |= if local && bits != 0 { 7 } else { bits };
            }
        }
        let known = map.values().any(|&b| b != 0);
        Forces {
            constrained: known.then_some(map),
        }
    }

    pub fn names(&self) -> ([&'static str; 4], Quantity) {
        match self.constrained {
            Some(_) => (
                [names::CF1, names::CF2, names::CF3, names::CF_TOTAL],
                Quantity::ConstraintForce,
            ),
            None => (
                [
                    "T1 Nodal Force",
                    "T2 Nodal Force",
                    "T3 Nodal Force",
                    "Total Nodal Force",
                ],
                Quantity::Other,
            ),
        }
    }

    /// Zeroes the components that are not constraint forces.
    pub fn mask(&self, node: Id, mut force: V3) -> V3 {
        if let Some(map) = &self.constrained {
            let bits = map.get(&node).copied().unwrap_or(0);
            for (k, f) in force.iter_mut().enumerate() {
                if bits & (1 << k) == 0 {
                    *f = 0.0;
                }
            }
        }
        force
    }
}

/// Three component vectors and their magnitude.
pub(crate) fn triple(
    rows: &BTreeMap<Id, V3>,
    names: [&str; 4],
    quantity: Quantity,
) -> Vec<OutputVector> {
    let mut out: Vec<OutputVector> = (0..3)
        .map(|k| {
            vector(
                names[k],
                quantity,
                rows.iter().map(|(&i, v)| (i, v[k])).collect(),
            )
        })
        .collect();
    let total = rows
        .iter()
        .map(|(&i, v)| (i, (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()))
        .collect();
    out.push(vector(names[3], quantity, total));
    out
}

pub(crate) struct Builder<'a> {
    frd: &'a Frd,
    model: Option<&'a Model>,
    map: Map,
    forces: &'a Forces,
    /// Stress blocks of line elements hold section forces.
    section_forces: bool,
    /// Original nodes that are FRD nodes of a solid, shell or line element.
    solid: BTreeSet<Id>,
    shell: BTreeSet<Id>,
    line: BTreeSet<Id>,
    /// Unit normals of shell nodes, for in-plane principal stresses.
    normals: BTreeMap<Id, V3>,
    pub dropped: BTreeSet<Id>,
}

impl<'a> Builder<'a> {
    pub fn new(
        frd: &'a Frd,
        model: Option<&'a Model>,
        map: Map,
        forces: &'a Forces,
        section_forces: bool,
    ) -> Self {
        let mut b = Builder {
            frd,
            model,
            map,
            forces,
            section_forces,
            solid: BTreeSet::new(),
            shell: BTreeSet::new(),
            line: BTreeSet::new(),
            normals: BTreeMap::new(),
            dropped: BTreeSet::new(),
        };
        for element in &frd.elements {
            let into = match element.kind {
                7..=10 => &mut b.shell,
                11 | 12 => &mut b.line,
                _ => &mut b.solid,
            };
            into.extend(
                element
                    .nodes
                    .iter()
                    .copied()
                    .filter(|n| !b.map.contains_key(n)),
            );
        }
        // Nodes in no element (none in CalculiX output) are treated as solid.
        for &id in frd.nodes.keys() {
            if !b.map.contains_key(&id) && !b.shell.contains(&id) && !b.line.contains(&id) {
                b.solid.insert(id);
            }
        }
        b.normals = b.shell_normals();
        b
    }

    /// From the model where possible (full precision), else from the offset
    /// between the top and bottom expanded nodes.
    fn shell_normals(&self) -> BTreeMap<Id, V3> {
        let mut ends: BTreeMap<Id, [(V3, f64); 2]> = BTreeMap::new();
        for (id, link) in &self.map {
            let side = match link.part {
                Part::Bottom => 0,
                Part::Top => 1,
                _ => continue,
            };
            if let Some(p) = self.frd.nodes.get(id) {
                let slot = &mut ends.entry(link.node).or_insert([([0.0; 3], 0.0); 2])[side];
                slot.0 = std::array::from_fn(|k| slot.0[k] + p[k]);
                slot.1 += 1.0;
            }
        }
        let mut out: BTreeMap<Id, V3> = ends
            .into_iter()
            .filter_map(|(node, [b, t])| {
                let d = std::array::from_fn(|k| t.0[k] / t.1 - b.0[k] / b.1);
                expand::unit(d).map(|n| (node, n))
            })
            .collect();
        let Some(model) = self.model else { return out };
        let positions = model.node_positions();
        let mut sums: BTreeMap<Id, V3> = BTreeMap::new();
        for element in model.elements.values() {
            let corners: Vec<V3> = element
                .nodes
                .iter()
                .take(expand::corner_total(element.kind))
                .filter_map(|n| positions.get(n).copied())
                .collect();
            let Some(n) = expand::normal(&corners) else {
                continue;
            };
            for id in &element.nodes {
                let sum = sums.entry(*id).or_insert([0.0; 3]);
                // Neighbours with opposite node order must not cancel.
                let sign = if (0..3).map(|k| sum[k] * n[k]).sum::<f64>() < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                *sum = std::array::from_fn(|k| sum[k] + sign * n[k]);
            }
        }
        out.extend(
            sums.into_iter()
                .filter_map(|(id, s)| expand::unit(s).map(|n| (id, n))),
        );
        out
    }

    /// Original node of an FRD node, or `None` if it has no place in the model.
    fn origin(&mut self, id: Id) -> Option<(Id, Option<Part>)> {
        if let Some(link) = self.map.get(&id) {
            return Some((link.node, Some(link.part)));
        }
        if self.model.is_some_and(|m| !m.nodes.contains_key(&id)) {
            self.dropped.insert(id);
            return None;
        }
        Some((id, None))
    }

    /// One value per original node: the node's own record if the file has one,
    /// else the mean over its expanded nodes. With `sum`, everything is added.
    fn gather(&mut self, block: &Block, sum: bool) -> BTreeMap<Id, Vec<f64>> {
        let mut acc: BTreeMap<Id, (Vec<f64>, f64, bool)> = BTreeMap::new();
        for (id, row) in &block.rows {
            let Some((node, part)) = self.origin(*id) else {
                continue;
            };
            let direct = part.is_none();
            let entry = acc
                .entry(node)
                .or_insert_with(|| (vec![0.0; row.len()], 0.0, direct));
            if !sum && direct != entry.2 {
                if !direct {
                    continue;
                }
                *entry = (vec![0.0; row.len()], 0.0, true);
            }
            for (a, v) in entry.0.iter_mut().zip(row) {
                *a += v;
            }
            entry.1 += 1.0;
        }
        acc.into_iter()
            .map(|(id, (mut v, count, _))| {
                if !sum {
                    v.iter_mut().for_each(|x| *x /= count);
                }
                (id, v)
            })
            .collect()
    }

    /// Rotations of shell nodes from the displacements of their expanded nodes
    /// (see `shell`).
    fn rotations(&self, block: &Block, out: &mut Vec<OutputVector>) {
        let Some(model) = self.model else { return };
        let mut shells: BTreeSet<Id> = BTreeSet::new();
        let mut lines: BTreeSet<Id> = BTreeSet::new();
        for e in model.elements.values() {
            if expand::corner_total(e.kind) > 0 {
                shells.extend(e.nodes.iter().copied());
            } else if matches!(e.kind.shape(), sf_model::topology::Shape::Line) {
                lines.extend(e.nodes.iter().copied());
            }
        }
        let positions = model.node_positions();
        // Per node: count, sum of s, of s s, of u, of s u.
        type Fit = (f64, f64, f64, V3, V3);
        let mut fits: BTreeMap<Id, Fit> = BTreeMap::new();
        for (id, row) in &block.rows {
            let Some(link) = self.map.get(id) else {
                continue;
            };
            if link.part == Part::Line || !shells.contains(&link.node) || lines.contains(&link.node)
            {
                continue;
            }
            let (Some(n), Some(at), Some(p), [x, y, z, ..]) = (
                self.normals.get(&link.node),
                positions.get(&link.node),
                self.frd.nodes.get(id),
                row.as_slice(),
            ) else {
                continue;
            };
            let s: f64 = (0..3).map(|k| (p[k] - at[k]) * n[k]).sum();
            let u = [*x, *y, *z];
            let f = fits.entry(link.node).or_default();
            f.0 += 1.0;
            f.1 += s;
            f.2 += s * s;
            f.3 = std::array::from_fn(|k| f.3[k] + u[k]);
            f.4 = std::array::from_fn(|k| f.4[k] + s * u[k]);
        }
        let rotations: BTreeMap<Id, V3> = fits
            .into_iter()
            .filter_map(|(node, (count, s, ss, u, su))| {
                let spread = ss - s * s / count;
                let n = self.normals.get(&node)?;
                if spread <= 1e-12 * ss.max(f64::MIN_POSITIVE) {
                    return None;
                }
                let d: V3 = std::array::from_fn(|k| (su[k] - s * u[k] / count) / spread);
                Some((node, crate::shell::cross(*n, d)))
            })
            .collect();
        if !rotations.is_empty() {
            out.extend(triple(
                &rotations,
                [names::R1, names::R2, names::R3, names::R_TOTAL],
                Quantity::Rotation,
            ));
        }
    }

    /// The vectors of one block, read as if it had `name`.
    fn block(&mut self, block: &Block, name: &str, out: &mut Vec<OutputVector>) {
        let triples = |rows: BTreeMap<Id, Vec<f64>>| -> BTreeMap<Id, V3> {
            rows.into_iter()
                .filter_map(|(i, v)| Some((i, [*v.first()?, *v.get(1)?, *v.get(2)?])))
                .collect()
        };
        match name {
            "DISP" if block.comps.len() == 3 => {
                let rows = triples(self.gather(block, false));
                out.extend(triple(
                    &rows,
                    [names::T1, names::T2, names::T3, names::T_TOTAL],
                    Quantity::Displacement,
                ));
                self.rotations(block, out);
            }
            "FORC" if block.comps.len() == 3 => {
                let forces = self.forces;
                let mut rows = triples(self.gather(block, true));
                rows.iter_mut()
                    .for_each(|(&id, f)| *f = forces.mask(id, *f));
                let (names, quantity) = forces.names();
                out.extend(triple(&rows, names, quantity));
            }
            "STRESS" | "TOSTRAIN" if block.comps.len() == 6 => {
                self.tensors(block, name == "TOSTRAIN", out)
            }
            name => {
                let rows = self.gather(block, false);
                for (k, comp) in block.comps.iter().enumerate() {
                    let (label, quantity) = match (name, comp.as_str()) {
                        ("NDTEMP", _) => (names::TEMPERATURE.to_string(), Quantity::Temperature),
                        ("PE", _) => (names::PLASTIC_STRAIN.to_string(), Quantity::Strain),
                        ("FLUX", "F1") => (names::HEAT_FLUX_X.to_string(), Quantity::Other),
                        ("FLUX", "F2") => (names::HEAT_FLUX_Y.to_string(), Quantity::Other),
                        ("FLUX", "F3") => (names::HEAT_FLUX_Z.to_string(), Quantity::Other),
                        ("RFL", _) => (names::REACTION_HEAT.to_string(), Quantity::Other),
                        ("ERROR", "STR(%)") => {
                            ("Stress Error Estimate (%)".to_string(), Quantity::Other)
                        }
                        ("ENER", _) => ("Strain Energy Density".to_string(), Quantity::Energy),
                        _ => (format!("{name} {comp}"), Quantity::Other),
                    };
                    let column = rows
                        .iter()
                        .filter_map(|(&i, v)| v.get(k).map(|&x| (i, x)))
                        .collect();
                    out.push(vector(label, quantity, column));
                }
                if name == "FLUX" {
                    let total = rows
                        .iter()
                        .filter_map(|(&i, v)| {
                            Some((
                                i,
                                (v.first()?.powi(2) + v.get(1)?.powi(2) + v.get(2)?.powi(2)).sqrt(),
                            ))
                        })
                        .collect();
                    out.push(vector(names::HEAT_FLUX_TOTAL, Quantity::Other, total));
                }
            }
        }
    }

    fn tensors(&mut self, block: &Block, strain: bool, out: &mut Vec<OutputVector>) {
        // Sum and count per original node, for one kind of source node.
        type Sums = BTreeMap<Id, ([f64; 6], f64)>;
        fn add(sums: &mut Sums, node: Id, t: [f64; 6]) {
            let e = sums.entry(node).or_insert(([0.0; 6], 0.0));
            e.0 = std::array::from_fn(|k| e.0[k] + t[k]);
            e.1 += 1.0;
        }
        let (mut solid, mut top, mut bottom, mut mid) =
            (Sums::new(), Sums::new(), Sums::new(), Sums::new());
        let mut lines: BTreeMap<Id, Vec<[f64; 6]>> = BTreeMap::new();
        let mut section: Sums = Sums::new();
        for (id, row) in &block.rows {
            let Ok(t) = <[f64; 6]>::try_from(row.as_slice()) else {
                continue;
            };
            let Some((node, part)) = self.origin(*id) else {
                continue;
            };
            match part {
                Some(Part::Top) => add(&mut top, node, t),
                Some(Part::Bottom) => add(&mut bottom, node, t),
                Some(Part::Mid) => {}
                Some(Part::Line) => lines.entry(node).or_default().push(t),
                None => {
                    if self.solid.contains(&node) {
                        add(&mut solid, node, t);
                    }
                    if self.shell.contains(&node) {
                        add(&mut mid, node, t);
                    }
                    if self.line.contains(&node) {
                        add(&mut section, node, t);
                    }
                }
            }
        }
        let mean = |sums: Sums| -> BTreeMap<Id, [f64; 6]> {
            sums.into_iter()
                .map(|(i, (t, n))| (i, t.map(|x| x / n)))
                .collect()
        };
        let quantity = if strain {
            Quantity::Strain
        } else {
            Quantity::Stress
        };
        let what = if strain { "Strain" } else { "Stress" };
        let shear = if strain { "Tensor Shear" } else { "Shear" };
        let invariants = [
            format!("VonMises {what}"),
            format!("MajorPrn {what}"),
            format!("MinorPrn {what}"),
        ];
        let components = |prefix: &str,
                          labels: [String; 6],
                          rows: &BTreeMap<Id, [f64; 6]>,
                          out: &mut Vec<OutputVector>| {
            for (k, label) in labels.iter().enumerate() {
                let column = rows.iter().map(|(&i, t)| (i, t[k])).collect();
                out.push(vector(format!("{prefix} {label}"), quantity, column));
            }
        };
        let scalars = |prefix: &str, rows: BTreeMap<Id, [f64; 3]>, out: &mut Vec<OutputVector>| {
            for (k, label) in invariants.iter().enumerate() {
                let column = rows.iter().map(|(&i, v)| (i, v[k])).collect();
                out.push(vector(format!("{prefix} {label}"), quantity, column));
            }
        };
        let spatial = |t: &[f64; 6]| tensor::spatial(t, strain);

        let solid = mean(solid);
        if !solid.is_empty() {
            let labels = [
                format!("X Normal {what}"),
                format!("Y Normal {what}"),
                format!("Z Normal {what}"),
                format!("XY {shear} {what}"),
                format!("YZ {shear} {what}"),
                format!("ZX {shear} {what}"),
            ];
            components("Solid", labels, &solid, out);
            scalars(
                "Solid",
                solid.iter().map(|(&i, t)| (i, spatial(t))).collect(),
                out,
            );
        }
        let global = ["XX", "YY", "ZZ", "XY", "YZ", "ZX"];
        for (face, sums, in_plane) in [
            ("Top", top, true),
            ("Bot", bottom, true),
            ("Mid", mid, false),
        ] {
            let rows = mean(sums);
            if rows.is_empty() {
                continue;
            }
            let prefix = names::plate(face, "").trim_end().to_string();
            components(
                &prefix,
                global.map(|c| format!("Global {c} {what}")),
                &rows,
                out,
            );
            let values = rows
                .iter()
                .map(|(&i, t)| match self.normals.get(&i) {
                    Some(&n) if in_plane => (i, tensor::in_plane(t, n, strain)),
                    _ => (i, spatial(t)),
                })
                .collect();
            scalars(&prefix, values, out);
        }
        if !lines.is_empty() {
            // Components would cancel across a bending section, so report extremes.
            let extremes = lines
                .iter()
                .map(|(&i, ts)| {
                    let all: Vec<[f64; 3]> = ts.iter().map(spatial).collect();
                    let pick = |k: usize, f: fn(f64, f64) -> f64, from: f64| {
                        all.iter().map(|v| v[k]).fold(from, f)
                    };
                    let von_mises = pick(0, f64::max, f64::NEG_INFINITY);
                    (
                        i,
                        [
                            von_mises,
                            pick(1, f64::max, f64::NEG_INFINITY),
                            pick(2, f64::min, f64::INFINITY),
                        ],
                    )
                })
                .collect::<BTreeMap<_, _>>();
            scalars("Beam Section Extreme", extremes, out);
        }
        let section = mean(section);
        if !section.is_empty() {
            if self.section_forces && !strain {
                // Component order of the SECTION FORCES request (CalculiX manual).
                let layout = [
                    (0, "Shear Force 1", Quantity::Force),
                    (1, "Shear Force 2", Quantity::Force),
                    (2, "Axial Force", Quantity::Force),
                    (3, "Torque", Quantity::Moment),
                    (5, "Bending Moment Plane1", Quantity::Moment),
                    (4, "Bending Moment Plane2", Quantity::Moment),
                ];
                for (k, label, quantity) in layout {
                    let column = section.iter().map(|(&i, t)| (i, t[k])).collect();
                    out.push(vector(format!("Beam Section {label}"), quantity, column));
                }
            } else {
                let labels = global.map(|c| format!("Global {c} {what}"));
                components("Beam Section Average", labels, &section, out);
                scalars(
                    "Beam Section Average",
                    section.iter().map(|(&i, t)| (i, spatial(t))).collect(),
                    out,
                );
            }
        }
    }
}

/// Groups the blocks into result sets, in file order.
pub(crate) fn result_sets(builder: &mut Builder) -> Vec<Built> {
    let frd = builder.frd;
    let mut groups: Vec<Vec<&Block>> = Vec::new();
    let mut index: BTreeMap<(u32, u32, u32, Option<u32>, u64), usize> = BTreeMap::new();
    for block in &frd.blocks {
        // Adding zero turns -0.0 into 0.0, so both give the same key.
        let key = (
            block.step,
            block.ictype,
            block.numstp,
            block.mode,
            (block.value + 0.0).to_bits(),
        );
        let at = *index.entry(key).or_insert(groups.len());
        match groups.get_mut(at) {
            Some(group) => group.push(block),
            None => groups.push(vec![block]),
        }
    }
    let is_mode = |b: &Block| b.ictype == 2 || b.mode.is_some();
    let is_buckling = |b: &Block| b.ictype == 4 && b.value != 0.0;
    let mut increments: BTreeMap<u32, u32> = BTreeMap::new();
    for first in groups.iter().filter_map(|g| g.first()) {
        if !is_mode(first) && first.ictype != 4 {
            *increments.entry(first.step).or_default() += 1;
        }
    }
    let mut buckling: BTreeMap<u32, u32> = BTreeMap::new();
    let mut out = Vec::new();
    for group in groups {
        let Some(first) = group.first().copied() else {
            continue;
        };
        let step = first.step;
        let complex = group.iter().any(|b| imaginary(&b.name).is_some());
        let (title, kind) = if complex {
            let kind = ResultKind::Frequency {
                frequency_hz: first.value,
            };
            (format!("Step {step}, {:.6} Hz", first.value), kind)
        } else if is_mode(first) {
            let index = first.mode.unwrap_or(first.numstp);
            let eigenvalue = first
                .eigenvalue
                .unwrap_or_else(|| (std::f64::consts::TAU * first.value).powi(2));
            let kind = ResultKind::Mode {
                index,
                frequency_hz: first.value,
                eigenvalue,
            };
            (
                format!("Step {step} mode {index}, {:.6} Hz", first.value),
                kind,
            )
        } else if is_buckling(first) {
            let index = buckling.entry(step).or_default();
            *index += 1;
            let kind = ResultKind::Buckling {
                index: *index,
                factor: first.value,
            };
            (
                format!("Step {step} buckling factor {index} = {:.6}", first.value),
                kind,
            )
        } else if increments.get(&step).is_some_and(|&n| n > 1) {
            (
                format!("Step {step}, time {}", first.value),
                ResultKind::Step { time: first.value },
            )
        } else if first.ictype == 4 {
            (format!("Step {step} static preload"), ResultKind::Static)
        } else {
            (format!("Step {step}"), ResultKind::Static)
        };
        let mut vectors = Vec::new();
        for block in group {
            if !complex {
                builder.block(block, &block.name, &mut vectors);
                continue;
            }
            // Magnitude and phase follow from the two parts, and invariants
            // of one part alone mean nothing.
            if matches!(
                block.name.as_str(),
                "PDISP" | "PSTRESS" | "ERROR" | "ERRORI"
            ) {
                continue;
            }
            let start = vectors.len();
            let part = imaginary(&block.name);
            builder.block(block, part.unwrap_or(&block.name), &mut vectors);
            let added: Vec<OutputVector> = vectors.split_off(start);
            vectors.extend(
                added
                    .into_iter()
                    .filter(|v| !derived(&v.name))
                    .map(|mut v| {
                        if part.is_some() {
                            v.name.push_str(names::IMAGINARY);
                        }
                        v
                    }),
            );
        }
        let at_end = out.len();
        out.push(Built {
            set: ResultSet {
                title,
                subcase: step,
                kind,
                vectors,
                provenance: None,
                grid_forces: Vec::new(),
            },
            value: first.value,
        });
        if let Some(built) = out.get_mut(at_end).filter(|_| complex) {
            built.set.add_magnitude_phase();
        }
    }
    out
}

/// The name of the real block an imaginary block belongs to.
fn imaginary(name: &str) -> Option<&'static str> {
    match name {
        "DISPI" => Some("DISP"),
        "FORCI" => Some("FORC"),
        "STRESSI" => Some("STRESS"),
        "TOSTRAII" => Some("TOSTRAIN"),
        _ => None,
    }
}

/// Totals and invariants, which do not superpose.
fn derived(name: &str) -> bool {
    name.starts_with("Total ")
        || ["VonMises", "MajorPrn", "MinorPrn"]
            .iter()
            .any(|w| name.contains(w))
}
