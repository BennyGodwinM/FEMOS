//! Model checks. Nothing is changed; problems are listed.

use crate::coords::{CoordError, Frames};
use crate::edit::Grid;
use crate::topology::{line_ends, measure_of_corners, Shape};
use crate::types::*;
use crate::vec3::{norm, sub};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// How serious an issue is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    /// The model cannot be analysed as it stands.
    Error,
    /// Suspicious but usable.
    Warning,
}

/// Kind of model entity.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum EntityKind {
    /// Coordinate system.
    CoordSystem,
    /// Node.
    Node,
    /// Element.
    Element,
    /// Property.
    Property,
    /// Material.
    Material,
    /// Load set.
    LoadSet,
    /// Load combination.
    LoadCombination,
    /// Constraint set.
    ConstraintSet,
    /// Group.
    Group,
    /// Analysis.
    Analysis,
}

/// Names one entity of a model.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct EntityRef {
    /// What it is.
    pub kind: EntityKind,
    /// Its id.
    pub id: Id,
}

impl EntityRef {
    /// Shorthand constructor.
    pub fn new(kind: EntityKind, id: Id) -> EntityRef {
        EntityRef { kind, id }
    }
}

impl fmt::Display for EntityRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.kind {
            EntityKind::CoordSystem => "coordinate system",
            EntityKind::Node => "node",
            EntityKind::Element => "element",
            EntityKind::Property => "property",
            EntityKind::Material => "material",
            EntityKind::LoadSet => "load set",
            EntityKind::LoadCombination => "load combination",
            EntityKind::ConstraintSet => "constraint set",
            EntityKind::Group => "group",
            EntityKind::Analysis => "analysis",
        };
        write!(f, "{name} {}", self.id)
    }
}

/// One finding.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Issue {
    /// How serious it is.
    pub severity: Severity,
    /// The entity at fault.
    pub entity: EntityRef,
    /// What is wrong.
    pub message: String,
}

/// Tolerances used by [`validate_with`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ValidateOptions {
    /// Nodes no farther apart than this are reported as coincident; `None` skips the check.
    pub coincident_tol: Option<f64>,
    /// An element is degenerate when its length, area or volume is at most this
    /// fraction of its size (to the matching power).
    pub degenerate_tol: f64,
}

impl Default for ValidateOptions {
    fn default() -> Self {
        ValidateOptions {
            coincident_tol: None,
            degenerate_tol: 1e-10,
        }
    }
}

/// Checks `model` with the default [`ValidateOptions`] (no coincident-node check).
pub fn validate(model: &Model) -> Vec<Issue> {
    validate_with(model, &ValidateOptions::default())
}

/// Checks `model` and returns every finding.
pub fn validate_with(model: &Model, options: &ValidateOptions) -> Vec<Issue> {
    let (frames, coord_errors) = Frames::new(model);
    let mut c = Check {
        model,
        frames,
        positions: model.node_positions(),
        options: *options,
        issues: Vec::new(),
    };
    c.coordinate_systems(&coord_errors);
    c.nodes();
    c.elements();
    c.properties();
    c.materials();
    c.loads();
    c.constraints();
    c.groups();
    c.analyses();
    c.issues
}

struct Check<'a> {
    model: &'a Model,
    frames: Frames,
    positions: BTreeMap<Id, V3>,
    options: ValidateOptions,
    issues: Vec<Issue>,
}

impl Check<'_> {
    fn error(&mut self, kind: EntityKind, id: Id, message: impl Into<String>) {
        self.issues.push(Issue {
            severity: Severity::Error,
            entity: EntityRef::new(kind, id),
            message: message.into(),
        });
    }

    fn warning(&mut self, kind: EntityKind, id: Id, message: impl Into<String>) {
        self.issues.push(Issue {
            severity: Severity::Warning,
            entity: EntityRef::new(kind, id),
            message: message.into(),
        });
    }

    /// Reports a reference from `(kind, id)` to a coordinate system that is absent or unusable.
    fn cs(&mut self, kind: EntityKind, id: Id, cs: Id, what: &str) {
        if self.frames.get(cs).is_some() {
            return;
        }
        let why = if self.model.coord_systems.contains_key(&cs) {
            "cannot be resolved"
        } else {
            "does not exist"
        };
        self.error(kind, id, format!("{what} coordinate system {cs} {why}"));
    }

    fn node_ref(&mut self, kind: EntityKind, id: Id, node: Id, what: &str) {
        if !self.model.nodes.contains_key(&node) {
            self.error(
                kind,
                id,
                format!("{what} refers to node {node}, which does not exist"),
            );
        }
    }

    fn coordinate_systems(&mut self, errors: &[CoordError]) {
        if self.model.coord_systems.contains_key(&0) {
            self.error(
                EntityKind::CoordSystem,
                0,
                "id 0 is reserved for the basic system",
            );
        }
        for e in errors {
            let (CoordError::Missing(id) | CoordError::Cycle(id) | CoordError::Degenerate(id)) = *e;
            self.error(EntityKind::CoordSystem, id, e.to_string());
        }
    }

    fn nodes(&mut self) {
        let model = self.model;
        for (&id, n) in &model.nodes {
            self.cs(EntityKind::Node, id, n.cs, "position");
            self.cs(EntityKind::Node, id, n.out_cs, "displacement");
        }
        let Some(tol) = self.options.coincident_tol else {
            return;
        };
        let grid = Grid::new(&self.positions, tol);
        let mut found = Vec::new();
        for (&id, &p) in &self.positions {
            if let Some(other) = grid
                .near(p, &self.positions)
                .into_iter()
                .filter(|&o| o < id)
                .min()
            {
                found.push((id, other));
            }
        }
        for (id, other) in found {
            self.warning(EntityKind::Node, id, format!("coincides with node {other}"));
        }
    }

    fn elements(&mut self) {
        let model = self.model;
        for (&id, e) in &model.elements {
            use EntityKind::Element as E;
            let count = e.nodes.len();
            let count_ok = match e.kind.node_count() {
                Some(n) => count == n,
                None => match e.kind {
                    ElementKind::Spring | ElementKind::Bush => (1..=2).contains(&count),
                    _ => count >= 2,
                },
            };
            if !count_ok {
                self.error(E, id, format!("{} has {count} nodes", e.kind.name()));
            }
            // Corner positions are looked up once, here, and reused for the
            // size check. A node with a position exists, so only the others
            // need a second look. Nothing is allocated unless one is missing.
            let shape = e.kind.shape();
            let wanted = if matches!(shape, Shape::Surface | Shape::Solid) {
                e.kind.corner_count()
            } else {
                0
            };
            let mut corners = [[0.0; 3]; 8];
            let mut placed = 0;
            let mut missing = Vec::new();
            for (i, &n) in e.nodes.iter().enumerate() {
                if i < wanted {
                    if let Some(&p) = self.positions.get(&n) {
                        if let Some(slot) = corners.get_mut(i) {
                            *slot = p;
                            placed += 1;
                        }
                        continue;
                    }
                }
                if !model.nodes.contains_key(&n) {
                    missing.push(n);
                }
            }
            missing.sort_unstable();
            missing.dedup();
            for &n in &missing {
                self.node_ref(E, id, n, "element");
            }
            self.element_extra(id, e);
            self.element_property(id, e);
            if count_ok && missing.is_empty() {
                // Short of a corner position, there is no size to check.
                let corners = corners.get(..wanted).filter(|_| placed == wanted);
                self.element_size(id, e, corners);
            }
        }
    }

    #[allow(clippy::neg_cmp_op_on_partial_ord)] // `!(x > 0.0)` also rejects NaN
    fn element_extra(&mut self, id: Id, e: &Element) {
        use EntityKind::Element as E;
        match &e.extra {
            ElementExtra::Line {
                orient: Orient::Node(n),
                ..
            } => self.node_ref(E, id, *n, "orientation"),
            ElementExtra::Shell {
                material_angle,
                corner_thickness,
                ..
            } => {
                if let MaterialAngle::Cs(cs) = material_angle {
                    self.cs(E, id, *cs, "material angle");
                }
                if let Some(t) = corner_thickness {
                    if t.iter().take(e.kind.corner_count()).any(|&t| !(t > 0.0)) {
                        self.error(E, id, "corner thickness is not positive");
                    }
                }
            }
            ElementExtra::Mass { cs, .. } => self.cs(E, id, *cs, "mass"),
            ElementExtra::Interp { terms, .. } => {
                let expected = e
                    .nodes
                    .first()
                    .copied()
                    .into_iter()
                    .chain(terms.iter().flat_map(|t| t.nodes.iter().copied()));
                if !expected.eq(e.nodes.iter().copied()) {
                    self.error(
                        E,
                        id,
                        "node list does not match the reference node and interpolation terms",
                    );
                }
            }
            _ => {}
        }
        if e.kind == ElementKind::Mass && !matches!(e.extra, ElementExtra::Mass { .. }) {
            self.error(E, id, "mass element without mass data");
        }
    }

    fn element_property(&mut self, id: Id, e: &Element) {
        use ElementKind as K;
        use PropertyData as P;
        let inline_spring = matches!(e.extra, ElementExtra::Spring { k: Some(_), .. });
        if matches!(e.kind, K::Mass | K::Rigid | K::Interp)
            || (e.kind == K::Spring && inline_spring && e.pid == 0)
        {
            return;
        }
        let Some(p) = self.model.properties.get(&e.pid) else {
            let message = match e.pid {
                0 => format!("{} has no property", e.kind.name()),
                pid => format!("property {pid} does not exist"),
            };
            self.error(EntityKind::Element, id, message);
            return;
        };
        let valid = match e.kind {
            K::Rod => matches!(p.data, P::Rod { .. }),
            K::Bar => matches!(p.data, P::Bar { .. }),
            K::Beam => matches!(p.data, P::Beam { .. }),
            K::Spring => matches!(p.data, P::Spring { .. }),
            K::Bush => matches!(p.data, P::Bush { .. }),
            K::Tria3 | K::Quad4 | K::Tria6 | K::Quad8 => {
                matches!(p.data, P::Shell { .. } | P::Laminate { .. })
            }
            K::Shear => matches!(p.data, P::Shear { .. }),
            K::Tetra4 | K::Tetra10 | K::Penta6 | K::Penta15 | K::Hexa8 | K::Hexa20 => {
                matches!(p.data, P::Solid { .. })
            }
            K::Mass | K::Rigid | K::Interp => true,
        };
        if !valid {
            self.error(
                EntityKind::Element,
                id,
                format!(
                    "property {} is the wrong type for a {}",
                    e.pid,
                    e.kind.name()
                ),
            );
        }
    }

    /// `corners` holds the corner positions of a shell or solid, if all are known.
    fn element_size(&mut self, id: Id, e: &Element, corners: Option<&[V3]>) {
        let tol = self.options.degenerate_tol;
        let shape = e.kind.shape();
        // Springs and bushes may join coincident nodes.
        if matches!(
            e.kind,
            ElementKind::Rod | ElementKind::Bar | ElementKind::Beam
        ) {
            if let Some([a, b]) = line_ends(self.model, &self.frames, e, &self.positions) {
                if norm(sub(b, a)) <= tol * norm(a).max(norm(b)) {
                    self.error(EntityKind::Element, id, "has zero length");
                }
            }
        } else if matches!(shape, Shape::Surface | Shape::Solid) {
            let Some(corners) = corners else {
                return;
            };
            let Some((measure, _)) = measure_of_corners(shape, corners) else {
                return;
            };
            let size = e
                .kind
                .edges()
                .iter()
                .filter_map(|&[i, j]| Some(norm(sub(*corners.get(j)?, *corners.get(i)?))))
                .fold(0.0, f64::max);
            let (power, what) = if shape == Shape::Surface {
                (2, "area")
            } else {
                (3, "volume")
            };
            if measure.abs() <= tol * size.powi(power) {
                self.error(EntityKind::Element, id, format!("has zero {what}"));
            } else if measure < 0.0 && shape == Shape::Solid {
                self.warning(
                    EntityKind::Element,
                    id,
                    "is inside out (negative volume); check its node order",
                );
            }
        }
    }

    fn material_ref(&mut self, property: Id, mid: Id) {
        if !self.model.materials.contains_key(&mid) {
            let message = match mid {
                0 => "has no material".to_string(),
                _ => format!("material {mid} does not exist"),
            };
            self.error(EntityKind::Property, property, message);
        }
    }

    #[allow(clippy::neg_cmp_op_on_partial_ord)] // `!(x > 0.0)` also rejects NaN
    fn positive(&mut self, property: Id, value: f64, what: &str) {
        if !(value > 0.0) {
            self.error(
                EntityKind::Property,
                property,
                format!("{what} is not positive"),
            );
        }
    }

    fn properties(&mut self) {
        let model = self.model;
        // A shell thickness may be left out when every element gives its own.
        let mut needs_thickness = BTreeSet::new();
        let mut used = BTreeSet::new();
        for e in model.elements.values() {
            used.insert(e.pid);
            if !matches!(
                e.extra,
                ElementExtra::Shell {
                    corner_thickness: Some(_),
                    ..
                }
            ) {
                needs_thickness.insert(e.pid);
            }
        }
        for (&id, p) in &model.properties {
            match &p.data {
                PropertyData::Rod { mid, area, .. } => {
                    self.material_ref(id, *mid);
                    self.positive(id, *area, "area");
                }
                PropertyData::Bar { mid, section, .. } => {
                    self.material_ref(id, *mid);
                    self.positive(id, section.area, "area");
                }
                PropertyData::Beam { mid, a, b, .. } => {
                    self.material_ref(id, *mid);
                    self.positive(id, a.area, "area at end A");
                    if let Some(b) = b {
                        self.positive(id, b.area, "area at end B");
                    }
                }
                PropertyData::Shell {
                    mid,
                    thickness,
                    mid_bend,
                    mid_shear,
                    mid_coupling,
                    ..
                } => {
                    // Bending-only shells have no membrane material.
                    if *mid != 0 || mid_bend.is_none() {
                        self.material_ref(id, *mid);
                    }
                    for &m in [mid_bend, mid_shear, mid_coupling].into_iter().flatten() {
                        if m != 0 {
                            self.material_ref(id, m);
                        }
                    }
                    if needs_thickness.contains(&id) || !used.contains(&id) {
                        self.positive(id, *thickness, "thickness");
                    }
                }
                PropertyData::Laminate { plies, .. } => {
                    if plies.is_empty() {
                        self.error(EntityKind::Property, id, "laminate has no plies");
                    }
                    for ply in plies {
                        self.material_ref(id, ply.mid);
                        self.positive(id, ply.thickness, "ply thickness");
                    }
                }
                PropertyData::Solid { mid, material_cs } => {
                    self.material_ref(id, *mid);
                    if let Some(cs) = material_cs {
                        self.cs(EntityKind::Property, id, *cs, "material");
                    }
                }
                PropertyData::Shear { mid, thickness, .. } => {
                    self.material_ref(id, *mid);
                    self.positive(id, *thickness, "thickness");
                }
                PropertyData::Spring { .. } | PropertyData::Bush { .. } => {}
            }
        }
    }

    fn materials(&mut self) {
        let model = self.model;
        for (&id, m) in &model.materials {
            if let MaterialData::Isotropic { e, g, nu, .. } = m.data {
                if [e, g, nu].iter().flatten().count() >= 2 {
                    continue;
                }
                // E alone is enough for rods and bars, and Nastran accepts it.
                if e.is_some() {
                    let message = "only E is given; shell and solid elements need at least two of E, G and nu";
                    self.warning(EntityKind::Material, id, message);
                } else {
                    self.error(
                        EntityKind::Material,
                        id,
                        "needs at least two of E, G and nu",
                    );
                }
            }
        }
    }

    fn loads(&mut self) {
        let model = self.model;
        use EntityKind::LoadSet as L;
        for (&id, set) in &model.load_sets {
            for load in &set.loads {
                match *load {
                    Load::Force { node, cs, .. } => {
                        self.node_ref(L, id, node, "force");
                        self.cs(L, id, cs, "force");
                    }
                    Load::Moment { node, cs, .. } => {
                        self.node_ref(L, id, node, "moment");
                        self.cs(L, id, cs, "moment");
                    }
                    Load::Pressure {
                        element,
                        face,
                        direction,
                        ..
                    } => {
                        if let Some((cs, _)) = direction {
                            self.cs(L, id, cs, "pressure direction");
                        }
                        self.pressure(id, element, face);
                    }
                    Load::Gravity { cs, .. } => self.cs(L, id, cs, "gravity"),
                    Load::NodalTemperature { node, .. } => {
                        self.node_ref(L, id, node, "temperature")
                    }
                    Load::DefaultTemperature { .. } => {}
                    Load::HeatSource { node, .. } => self.node_ref(L, id, node, "heat source"),
                    Load::HeatFlux { element, face, .. }
                    | Load::Radiation { element, face, .. }
                    | Load::Convection { element, face, .. } => self.pressure(id, element, face),
                    Load::HeatGeneration { element, .. } => {
                        if !self.model.elements.contains_key(&element) {
                            self.error(L, id, format!("heat generation refers to element {element}, which does not exist"));
                        }
                    }
                    Load::EnforcedDisplacement { node, .. } => {
                        self.node_ref(L, id, node, "enforced displacement")
                    }
                    Load::RotationalVelocity { node, cs, .. } => {
                        // Node 0 means the basic origin.
                        if node != 0 {
                            self.node_ref(L, id, node, "rotational velocity");
                        }
                        self.cs(L, id, cs, "rotational velocity");
                    }
                }
            }
        }
        for (&id, comb) in &model.load_combinations {
            if model.load_sets.contains_key(&id) {
                self.warning(
                    EntityKind::LoadCombination,
                    id,
                    "shares its id with a load set",
                );
            }
            for &(_, set) in &comb.terms {
                if !model.load_sets.contains_key(&set) {
                    self.error(
                        EntityKind::LoadCombination,
                        id,
                        format!("load set {set} does not exist"),
                    );
                }
            }
        }
    }

    fn pressure(&mut self, set: Id, element: Id, face: Option<(Id, Id)>) {
        use EntityKind::LoadSet as L;
        let Some(e) = self.model.elements.get(&element) else {
            self.error(
                L,
                set,
                format!("pressure refers to element {element}, which does not exist"),
            );
            return;
        };
        match e.kind.shape() {
            Shape::Surface => {}
            Shape::Solid => match face {
                None => self.error(
                    L,
                    set,
                    format!("pressure on solid element {element} does not name a face"),
                ),
                Some((a, b)) => {
                    if !e.nodes.contains(&a) || (b != 0 && !e.nodes.contains(&b)) {
                        self.error(
                            L,
                            set,
                            format!("pressure face nodes are not part of element {element}"),
                        );
                    }
                }
            },
            _ => self.error(
                L,
                set,
                format!(
                    "pressure on element {element}, which is a {}",
                    e.kind.name()
                ),
            ),
        }
    }

    fn constraints(&mut self) {
        let model = self.model;
        use EntityKind::ConstraintSet as C;
        for (&id, set) in &model.constraint_sets {
            for spc in &set.spcs {
                self.node_ref(C, id, spc.node, "constraint");
            }
            for eq in &set.equations {
                for &(node, _, _) in &eq.terms {
                    self.node_ref(C, id, node, "equation");
                }
            }
        }
    }

    fn groups(&mut self) {
        let model = self.model;
        for (&id, g) in &model.groups {
            for &n in &g.nodes {
                self.node_ref(EntityKind::Group, id, n, "group");
            }
            for &e in &g.elements {
                if !model.elements.contains_key(&e) {
                    self.error(EntityKind::Group, id, format!("element {e} does not exist"));
                }
            }
        }
    }

    fn analyses(&mut self) {
        let model = self.model;
        for (&id, a) in &model.analyses {
            for s in &a.subcases {
                let load = |i| {
                    model.load_sets.contains_key(&i) || model.load_combinations.contains_key(&i)
                };
                let constraints = |i| model.constraint_sets.contains_key(&i);
                let temperatures = |i| model.load_sets.contains_key(&i);
                let checks = [
                    (s.load_set, "load set", s.load_set.map(load)),
                    (
                        s.constraint_set,
                        "constraint set",
                        s.constraint_set.map(constraints),
                    ),
                    (s.mpc_set, "constraint set", s.mpc_set.map(constraints)),
                    (
                        s.temperature_set,
                        "load set",
                        s.temperature_set.map(temperatures),
                    ),
                ];
                for (set, what, found) in checks {
                    if let (Some(set), Some(false)) = (set, found) {
                        self.error(
                            EntityKind::Analysis,
                            id,
                            format!("subcase {}: {what} {set} does not exist", s.id),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{block, element, every_variant_model};

    fn has(issues: &[Issue], kind: EntityKind, id: Id, text: &str) -> bool {
        issues
            .iter()
            .any(|i| i.entity == EntityRef::new(kind, id) && i.message.contains(text))
    }

    #[test]
    fn the_every_variant_model_is_clean() {
        assert_eq!(validate(&every_variant_model()), vec![]);
        assert_eq!(validate(&block([2, 2, 2], [1.0; 3])), vec![]);
    }

    /// A model with one of nearly every fault.
    fn broken_model() -> Model {
        let mut m = block([1, 1, 1], [1.0; 3]);
        m.nodes.insert(
            20,
            Node {
                id: 20,
                cs: 7,
                ..Node::default()
            },
        );
        m.nodes.insert(
            21,
            Node {
                id: 21,
                ..Node::default()
            },
        );
        m.nodes.insert(
            22,
            Node {
                id: 22,
                ..Node::default()
            },
        );
        m.elements
            .insert(2, element(2, ElementKind::Quad4, &[1, 2, 3]));
        m.elements.insert(3, element(3, ElementKind::Rod, &[1, 99]));
        let mut wrong = element(4, ElementKind::Rod, &[21, 22]);
        wrong.pid = 1;
        m.elements.insert(4, wrong);
        let mut flat = element(5, ElementKind::Tria3, &[1, 2, 2]);
        flat.pid = 44;
        m.elements.insert(5, flat);
        // Inside out: top and bottom swapped.
        let mut inverted = m.elements[&1].clone();
        inverted.id = 6;
        inverted.nodes.rotate_left(4);
        m.elements.insert(6, inverted);
        m.properties.insert(
            2,
            Property {
                id: 2,
                title: String::new(),
                data: PropertyData::Shear {
                    mid: 8,
                    thickness: 0.0,
                    nsm: 0.0,
                },
            },
        );
        if let MaterialData::Isotropic { nu, g, .. } = &mut m.materials.get_mut(&1).unwrap().data {
            (*nu, *g) = (None, None);
        }
        m.load_sets.insert(
            1,
            LoadSet {
                id: 1,
                title: String::new(),
                loads: vec![
                    Load::Force {
                        node: 50,
                        cs: 9,
                        vector: [1.0; 3],
                    },
                    Load::Pressure {
                        element: 77,
                        pressure: 1.0,
                        face: None,
                        direction: None,
                    },
                    Load::Pressure {
                        element: 1,
                        pressure: 1.0,
                        face: None,
                        direction: None,
                    },
                ],
            },
        );
        m.load_combinations.insert(
            2,
            LoadCombination {
                id: 2,
                terms: vec![(1.0, 5)],
                ..Default::default()
            },
        );
        m.constraint_sets.insert(
            1,
            ConstraintSet {
                id: 1,
                spcs: vec![Spc {
                    node: 51,
                    dofs: Dofs::ALL,
                    value: 0.0,
                }],
                equations: vec![Equation {
                    terms: vec![(52, 1, 1.0)],
                }],
                ..Default::default()
            },
        );
        m.groups.insert(
            1,
            Group {
                id: 1,
                nodes: [53].into(),
                elements: [54].into(),
                ..Default::default()
            },
        );
        m.analyses.insert(
            1,
            Analysis {
                id: 1,
                title: String::new(),
                solver: "mystran".into(),
                kind: AnalysisKind::Static,
                subcases: vec![Subcase {
                    id: 3,
                    load_set: Some(60),
                    constraint_set: Some(61),
                    ..Default::default()
                }],
                outputs: OutputRequests::default(),
                params: Default::default(),
                extra_lines: Vec::new(),
                solution: Default::default(),
                settings: Default::default(),
            },
        );
        m
    }

    #[test]
    fn broken_references_and_values_are_found() {
        use EntityKind as K;
        let m = broken_model();
        let i = validate_with(
            &m,
            &ValidateOptions {
                coincident_tol: Some(1e-6),
                ..Default::default()
            },
        );
        for (kind, id, text) in [
            (K::Node, 20, "coordinate system 7 does not exist"),
            (K::Node, 22, "coincides with node"),
            (K::Element, 2, "has 3 nodes"),
            (K::Element, 2, "no property"),
            (K::Element, 3, "node 99"),
            (K::Element, 4, "wrong type"),
            (K::Element, 4, "zero length"),
            (K::Element, 5, "property 44"),
            (K::Element, 5, "zero area"),
            (K::Element, 6, "inside out"),
            (K::Property, 2, "material 8"),
            (K::Property, 2, "thickness"),
            (K::Material, 1, "at least two"),
            (K::LoadSet, 1, "node 50"),
            (K::LoadSet, 1, "coordinate system 9"),
            (K::LoadSet, 1, "element 77"),
            (K::LoadSet, 1, "does not name a face"),
            (K::LoadCombination, 2, "load set 5"),
            (K::ConstraintSet, 1, "node 51"),
            (K::ConstraintSet, 1, "node 52"),
            (K::Group, 1, "node 53"),
            (K::Group, 1, "element 54"),
            (K::Analysis, 1, "load set 60"),
            (K::Analysis, 1, "constraint set 61"),
        ] {
            assert!(
                has(&i, kind, id, text),
                "missing {kind:?} {id} {text}: {i:#?}"
            );
        }
        assert!(!validate(&m).iter().any(|i| i.message.contains("coincides")));
    }

    #[test]
    fn findings_and_their_order_are_unchanged() {
        let expected = "\
Error|node 20|position coordinate system 7 does not exist
Warning|node 21|coincides with node 1
Warning|node 22|coincides with node 1
Error|element 2|Quad4 has 3 nodes
Error|element 2|Quad4 has no property
Error|element 3|element refers to node 99, which does not exist
Error|element 3|Rod has no property
Error|element 4|property 1 is the wrong type for a Rod
Error|element 4|has zero length
Error|element 5|property 44 does not exist
Error|element 5|has zero area
Warning|element 6|is inside out (negative volume); check its node order
Error|element 10|has zero volume
Error|element 11|element refers to node 97, which does not exist
Error|element 11|element refers to node 98, which does not exist
Error|element 12|Tetra4 has 3 nodes
Error|element 13|element refers to node 96, which does not exist
Warning|element 14|is inside out (negative volume); check its node order
Error|element 15|property 1 is the wrong type for a Quad4
Error|element 16|property 1 is the wrong type for a Tria3
Error|property 2|material 8 does not exist
Error|property 2|thickness is not positive
Warning|material 1|only E is given; shell and solid elements need at least two of E, G and nu
Error|load set 1|force refers to node 50, which does not exist
Error|load set 1|force coordinate system 9 does not exist
Error|load set 1|pressure refers to element 77, which does not exist
Error|load set 1|pressure on solid element 1 does not name a face
Error|load combination 2|load set 5 does not exist
Error|constraint set 1|constraint refers to node 51, which does not exist
Error|constraint set 1|equation refers to node 52, which does not exist
Error|group 1|group refers to node 53, which does not exist
Error|group 1|element 54 does not exist
Error|analysis 1|subcase 3: load set 60 does not exist
Error|analysis 1|subcase 3: constraint set 61 does not exist";
        assert_eq!(snapshot().join("\n"), expected);
    }

    #[test]
    fn an_isotropic_material_needs_two_constants_unless_only_e_is_given() {
        let case = |e, g, nu| {
            let mut m = block([1, 1, 1], [1.0; 3]);
            if let Some(MaterialData::Isotropic {
                e: a, g: b, nu: c, ..
            }) = m.materials.get_mut(&1).map(|m| &mut m.data)
            {
                (*a, *b, *c) = (e, g, nu);
            }
            validate(&m).first().map(|i| i.severity)
        };
        assert_eq!(case(Some(1.0), None, None), Some(Severity::Warning));
        assert_eq!(case(None, Some(1.0), None), Some(Severity::Error));
        assert_eq!(case(None, None, Some(0.3)), Some(Severity::Error));
        assert_eq!(case(None, None, None), Some(Severity::Error));
        assert_eq!(case(Some(1.0), None, Some(0.3)), None);
    }

    /// Every finding, in order, for the broken model plus awkward elements.
    fn snapshot() -> Vec<String> {
        let mut m = broken_model();
        let mut extra = |id, kind, nodes: &[Id]| {
            let mut e = element(id, kind, nodes);
            e.pid = 1;
            m.elements.insert(id, e);
        };
        // Flat solid, missing and repeated missing nodes, short and long node lists.
        extra(10, ElementKind::Hexa8, &[1, 2, 4, 3, 1, 2, 4, 3]);
        extra(11, ElementKind::Hexa8, &[1, 2, 4, 3, 98, 97, 98, 7]);
        extra(12, ElementKind::Tetra4, &[1, 2, 3]);
        extra(13, ElementKind::Tetra10, &[1, 2, 3, 5, 1, 1, 1, 1, 1, 96]);
        extra(14, ElementKind::Penta6, &[5, 6, 7, 1, 2, 3]);
        extra(15, ElementKind::Quad4, &[1, 2, 4, 20]);
        extra(16, ElementKind::Tria3, &[20, 1, 2]);
        let options = ValidateOptions {
            coincident_tol: Some(1e-6),
            ..Default::default()
        };
        let found = validate_with(&m, &options);
        found
            .iter()
            .map(|i| format!("{:?}|{}|{}", i.severity, i.entity, i.message))
            .collect()
    }

    #[test]
    fn coordinate_cycles_are_reported() {
        let mut m = Model::default();
        for (id, ref_cs) in [(1, 2), (2, 1)] {
            m.coord_systems.insert(
                id,
                crate::testutil::sys(
                    id,
                    CoordKind::Rectangular,
                    ref_cs,
                    [0.0; 3],
                    [0.0, 0.0, 1.0],
                    [1.0, 0.0, 0.0],
                ),
            );
        }
        let i = validate(&m);
        assert!(
            has(&i, EntityKind::CoordSystem, 1, "circular")
                && has(&i, EntityKind::CoordSystem, 2, "circular")
        );
    }
}
