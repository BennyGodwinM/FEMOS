//! A uniform way to name anything in the document: kind + id (+ sub-index).

use crate::document::Document;
use crate::post::format::NumberFormat;
use sf_model::{AnalysisKind, ElementKind, Load, MaterialData, PropertyData};

/// The kinds of entity the tree, editor, table and commands understand.
/// The declaration order is the order kinds are listed in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Kind {
    CoordSys,
    Node,
    Element,
    Material,
    Property,
    LoadSet,
    /// Scale factors of load sets; shares their id space.
    LoadCombination,
    /// `id` is the load set, `sub` the index of the load in it.
    Load,
    ConstraintSet,
    Group,
    /// A rigid, interpolation, spring, glued or fastener connection.
    Connection,
    Analysis,
    /// `id` is the result set index + 1.
    OutputSet,
    /// `id` is the result set index + 1, `sub` the vector index.
    OutputVector,
    /// Geometry.
    Point,
    Curve,
    Surface,
    Solid,
}

impl Kind {
    pub const ALL: [Kind; 18] = [
        Kind::CoordSys,
        Kind::Node,
        Kind::Element,
        Kind::Material,
        Kind::Property,
        Kind::LoadSet,
        Kind::LoadCombination,
        Kind::Load,
        Kind::ConstraintSet,
        Kind::Group,
        Kind::Connection,
        Kind::Analysis,
        Kind::OutputSet,
        Kind::OutputVector,
        Kind::Point,
        Kind::Curve,
        Kind::Surface,
        Kind::Solid,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::CoordSys => "Coordinate System",
            Kind::Node => "Node",
            Kind::Element => "Element",
            Kind::Material => "Material",
            Kind::Property => "Property",
            Kind::LoadSet => "Load Set",
            Kind::LoadCombination => "Load Combination",
            Kind::Load => "Load",
            Kind::ConstraintSet => "Constraint Set",
            Kind::Group => "Group",
            Kind::Connection => "Connection",
            Kind::Analysis => "Analysis",
            Kind::OutputSet => "Output Set",
            Kind::OutputVector => "Output Vector",
            Kind::Point => "Point",
            Kind::Curve => "Curve",
            Kind::Surface => "Surface",
            Kind::Solid => "Solid",
        }
    }

    /// The word used in `--show select:<kind>:<id>`.
    pub fn key(self) -> &'static str {
        match self {
            Kind::CoordSys => "coordsys",
            Kind::Node => "node",
            Kind::Element => "element",
            Kind::Material => "material",
            Kind::Property => "property",
            Kind::LoadSet => "loadset",
            Kind::LoadCombination => "loadcombination",
            Kind::Load => "load",
            Kind::ConstraintSet => "constraintset",
            Kind::Group => "group",
            Kind::Connection => "connection",
            Kind::Analysis => "analysis",
            Kind::OutputSet => "outputset",
            Kind::OutputVector => "outputvector",
            Kind::Point => "point",
            Kind::Curve => "curve",
            Kind::Surface => "surface",
            Kind::Solid => "solid",
        }
    }

    pub fn from_key(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == s)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct EntityRef {
    pub kind: Kind,
    pub id: u32,
    pub sub: u32,
}

impl EntityRef {
    pub fn new(kind: Kind, id: u32) -> Self {
        EntityRef { kind, id, sub: 0 }
    }
    pub fn sub(kind: Kind, id: u32, sub: u32) -> Self {
        EntityRef { kind, id, sub }
    }
    /// Short name such as "Material 2" for messages.
    pub fn name(self) -> String {
        match self.kind {
            Kind::Load => format!("Load {} of set {}", self.sub + 1, self.id),
            Kind::OutputVector => format!("Output vector {} of set {}", self.sub + 1, self.id),
            k => format!("{} {}", k.label(), self.id),
        }
    }
}

pub fn element_kind_name(k: ElementKind) -> &'static str {
    match k {
        ElementKind::Rod => "Rod",
        ElementKind::Bar => "Bar",
        ElementKind::Beam => "Beam",
        ElementKind::Spring => "Spring",
        ElementKind::Bush => "Bush",
        ElementKind::Mass => "Mass",
        ElementKind::Tria3 => "Tria3",
        ElementKind::Quad4 => "Quad4",
        ElementKind::Tria6 => "Tria6",
        ElementKind::Quad8 => "Quad8",
        ElementKind::Shear => "Shear",
        ElementKind::Tetra4 => "Tetra4",
        ElementKind::Tetra10 => "Tetra10",
        ElementKind::Penta6 => "Penta6",
        ElementKind::Penta15 => "Penta15",
        ElementKind::Hexa8 => "Hexa8",
        ElementKind::Hexa20 => "Hexa20",
        ElementKind::Rigid => "Rigid",
        ElementKind::Interp => "Interpolation",
    }
}

pub fn material_type_name(d: &MaterialData) -> &'static str {
    match d {
        MaterialData::Isotropic { .. } => "Isotropic",
        MaterialData::Orthotropic2d { .. } => "2D Orthotropic",
        MaterialData::Anisotropic2d { .. } => "2D Anisotropic",
        MaterialData::Orthotropic3d { .. } => "3D Orthotropic",
    }
}

pub fn property_type_name(d: &PropertyData) -> &'static str {
    match d {
        PropertyData::Rod { .. } => "Rod",
        PropertyData::Bar { .. } => "Bar",
        PropertyData::Beam { .. } => "Beam",
        PropertyData::Shell { .. } => "Shell",
        PropertyData::Laminate { .. } => "Laminate",
        PropertyData::Solid { .. } => "Solid",
        PropertyData::Shear { .. } => "Shear Panel",
        PropertyData::Spring { .. } => "Spring",
        PropertyData::Bush { .. } => "Bush",
    }
}

pub fn analysis_kind_name(k: &AnalysisKind) -> &'static str {
    match k {
        AnalysisKind::Static => "Static",
        AnalysisKind::Modes { .. } => "Normal Modes",
        AnalysisKind::Buckling { .. } => "Buckling",
        AnalysisKind::NonlinearStatic { .. } => "Nonlinear Static",
        AnalysisKind::SteadyHeat => "Steady Heat",
        AnalysisKind::FrequencyResponse { .. } => "Frequency Response",
        AnalysisKind::Transient { .. } => "Transient",
        AnalysisKind::TransientHeat { .. } => "Transient Heat",
    }
}

pub fn load_type_name(l: &Load) -> &'static str {
    match l {
        Load::Force { .. } => "Force",
        Load::Moment { .. } => "Moment",
        Load::Pressure { .. } => "Pressure",
        Load::Gravity { .. } => "Gravity",
        Load::NodalTemperature { .. } => "Nodal Temperature",
        Load::DefaultTemperature { .. } => "Default Temperature",
        Load::EnforcedDisplacement { .. } => "Enforced Displacement",
        Load::RotationalVelocity { .. } => "Rotational Velocity",
        Load::HeatSource { .. } => "Heat Source",
        Load::HeatFlux { .. } => "Heat Flux",
        Load::Convection { .. } => "Convection",
        Load::Radiation { .. } => "Radiation",
        Load::HeatGeneration { .. } => "Heat Generation",
    }
}

/// One-line description of a load: what it is and where it acts.
pub fn load_description(l: &Load) -> String {
    let v = |a: &[f64; 3]| format!("({}, {}, {})", num(a[0]), num(a[1]), num(a[2]));
    match l {
        Load::Force { node, vector, .. } => format!("Force on node {node} {}", v(vector)),
        Load::Moment { node, vector, .. } => format!("Moment on node {node} {}", v(vector)),
        Load::Pressure {
            element, pressure, ..
        } => format!("Pressure on element {element} = {}", num(*pressure)),
        Load::Gravity { accel, .. } => format!("Gravity {}", v(accel)),
        Load::NodalTemperature { node, temperature } => {
            format!("Temperature on node {node} = {}", num(*temperature))
        }
        Load::DefaultTemperature { temperature } => {
            format!("Default temperature = {}", num(*temperature))
        }
        Load::EnforcedDisplacement { node, dofs, value } => {
            format!(
                "Enforced motion of node {node} dof {} = {}",
                dofs.digits(),
                num(*value)
            )
        }
        Load::RotationalVelocity { node, omega, .. } => {
            format!("Spin through node {node} = {}", num(*omega))
        }
        Load::HeatSource { node, power } => {
            format!("Heat source at node {node} = {}", num(*power))
        }
        Load::HeatFlux { element, flux, .. } => {
            format!("Heat flux into element {element} = {}", num(*flux))
        }
        Load::Convection {
            element,
            coefficient,
            ambient,
            ..
        } => format!(
            "Convection on element {element}, h = {}, ambient {}",
            num(*coefficient),
            num(*ambient)
        ),
        Load::Radiation {
            element,
            emissivity,
            ambient,
            ..
        } => format!(
            "Radiation from element {element}, emissivity {}, ambient {}",
            num(*emissivity),
            num(*ambient)
        ),
        Load::HeatGeneration { element, power } => {
            format!("Heat generated in element {element} = {}", num(*power))
        }
    }
}

/// Compact number for listings: no trailing noise, exponent form when very large or small.
pub fn num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if !(1e-4..1e7).contains(&a) {
        return format!("{v:.5e}");
    }
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// An output set's title as shown: a frequency or buckling factor appears
/// once, in the number format of the settings, however the solver's reader
/// wrote it into the title.
pub fn set_title(set: &sf_model::ResultSet, format: NumberFormat) -> String {
    use sf_model::ResultKind;
    // The title without a trailing ", <number> Hz", ", factor <number>" or
    // "= <number>" that repeats what is added below.
    let number = |s: &str| s.trim().parse::<f64>().is_ok();
    let title = set.title.trim();
    let without = |at: &str, unit: &str| {
        let (head, tail) = title.rsplit_once(at)?;
        number(tail.strip_suffix(unit)?).then_some(head)
    };
    let (base, value) = match set.kind {
        ResultKind::Mode { frequency_hz, .. } => (
            without(", ", " Hz"),
            format!("{} Hz", format.value(frequency_hz)),
        ),
        ResultKind::Buckling { factor, .. } => (
            without(", factor ", "").or_else(|| without(" = ", "")),
            format!("factor {}", format.value(factor)),
        ),
        ResultKind::Frequency { frequency_hz } => (
            without(", ", " Hz"),
            format!("{} Hz", format.value(frequency_hz)),
        ),
        ResultKind::Static | ResultKind::Step { .. } => return set_name(set).to_string(),
    };
    let base = base.unwrap_or(title);
    if base.is_empty() {
        value
    } else {
        format!("{base}, {value}")
    }
}

/// The title to show for an entity: its own, or when that is empty one made
/// from its type. For display only: nothing writes this back into the model or
/// into a deck. "" for an entity that does not exist.
pub fn shown_title(m: &sf_model::Model, kind: Kind, id: u32) -> String {
    let own = |t: &str, fallback: &str| {
        if t.trim().is_empty() {
            fallback.to_string()
        } else {
            t.to_string()
        }
    };
    let t = match kind {
        Kind::CoordSys => m
            .coord_systems
            .get(&id)
            .map(|e| own(&e.title, "Coordinate system")),
        Kind::Material => m
            .materials
            .get(&id)
            .map(|e| own(&e.title, material_type_name(&e.data))),
        Kind::Property => m.properties.get(&id).map(|e| {
            let name = property_type_name(&e.data);
            match &e.data {
                PropertyData::Shell { thickness, .. } => {
                    own(&e.title, &format!("{name} t={}", num(*thickness)))
                }
                _ => own(&e.title, name),
            }
        }),
        Kind::LoadSet => m.load_sets.get(&id).map(|e| own(&e.title, "Load set")),
        Kind::LoadCombination => m
            .load_combinations
            .get(&id)
            .map(|e| own(&e.title, "Load combination")),
        Kind::ConstraintSet => m
            .constraint_sets
            .get(&id)
            .map(|e| own(&e.title, "Constraint set")),
        Kind::Group => m.groups.get(&id).map(|e| own(&e.title, "Group")),
        Kind::Connection => m.connections.get(&id).map(|e| own(&e.title, "Connection")),
        Kind::Analysis => m
            .analyses
            .get(&id)
            .map(|e| own(&e.title, analysis_kind_name(&e.kind))),
        Kind::Solid => m.geometry.solids.get(&id).map(|e| own(&e.title, "Solid")),
        _ => None,
    };
    t.unwrap_or_default()
}

/// "id..title", as FEMAP lists an entity.
pub fn id_title(m: &sf_model::Model, kind: Kind, id: u32) -> String {
    format!("{id}..{}", shown_title(m, kind, id))
}

/// An output set's title as shown, never empty.
pub fn set_name(set: &sf_model::ResultSet) -> &str {
    if set.title.trim().is_empty() {
        "Output set"
    } else {
        &set.title
    }
}

/// The entity's title as shown, or "" when it does not exist.
pub fn title(doc: &Document, r: EntityRef) -> String {
    let m = &doc.model;
    let t = match r.kind {
        Kind::Node => None,
        Kind::Element => m
            .elements
            .get(&r.id)
            .map(|e| element_kind_name(e.kind).to_string()),
        Kind::Load => m
            .load_sets
            .get(&r.id)
            .and_then(|s| s.loads.get(r.sub as usize))
            .map(load_description),
        Kind::Point => m
            .geometry
            .point(r.id)
            .ok()
            .map(|p| format!("{}, {}, {}", num(p[0]), num(p[1]), num(p[2]))),
        Kind::Curve => m
            .geometry
            .curve(r.id)
            .ok()
            .map(|c| c.type_name().to_string()),
        Kind::Surface => m
            .geometry
            .surface(r.id)
            .ok()
            .map(|s| s.type_name().to_string()),
        Kind::OutputSet => result_set(doc, r.id).map(|s| set_name(s).to_string()),
        Kind::OutputVector => result_set(doc, r.id)
            .and_then(|s| s.vectors.get(r.sub as usize))
            .map(|v| v.name.clone()),
        kind => Some(shown_title(m, kind, r.id)),
    };
    t.unwrap_or_default()
}
pub fn result_set(doc: &Document, id: u32) -> Option<&sf_model::ResultSet> {
    doc.results.sets.get((id as usize).checked_sub(1)?)
}

/// Every existing entity of one kind, in id order.
pub fn all_of(doc: &Document, kind: Kind) -> Vec<EntityRef> {
    let m = &doc.model;
    let of = |it: Vec<u32>| {
        it.into_iter()
            .map(|id| EntityRef::new(kind, id))
            .collect::<Vec<_>>()
    };
    match kind {
        Kind::CoordSys => of(m.coord_systems.keys().copied().collect()),
        Kind::Node => of(m.nodes.keys().copied().collect()),
        Kind::Element => of(m.elements.keys().copied().collect()),
        Kind::Material => of(m.materials.keys().copied().collect()),
        Kind::Property => of(m.properties.keys().copied().collect()),
        Kind::LoadSet => of(m.load_sets.keys().copied().collect()),
        Kind::LoadCombination => of(m.load_combinations.keys().copied().collect()),
        Kind::Load => m
            .load_sets
            .values()
            .flat_map(|s| (0..s.loads.len() as u32).map(move |i| EntityRef::sub(kind, s.id, i)))
            .collect(),
        Kind::ConstraintSet => of(m.constraint_sets.keys().copied().collect()),
        Kind::Group => of(m.groups.keys().copied().collect()),
        Kind::Connection => of(m.connections.keys().copied().collect()),
        Kind::Analysis => of(m.analyses.keys().copied().collect()),
        Kind::Point => of(m.geometry.points.keys().copied().collect()),
        Kind::Curve => of(m.geometry.curves.keys().copied().collect()),
        Kind::Surface => of(m.geometry.surfaces.keys().copied().collect()),
        Kind::Solid => of(m.geometry.solids.keys().copied().collect()),
        Kind::OutputSet => of((1..=doc.results.sets.len() as u32).collect()),
        Kind::OutputVector => doc
            .results
            .sets
            .iter()
            .enumerate()
            .flat_map(|(s, set)| {
                (0..set.vectors.len() as u32).map(move |i| EntityRef::sub(kind, s as u32 + 1, i))
            })
            .collect(),
    }
}

pub fn exists(doc: &Document, r: EntityRef) -> bool {
    let m = &doc.model;
    match r.kind {
        Kind::CoordSys => m.coord_systems.contains_key(&r.id),
        Kind::Node => m.nodes.contains_key(&r.id),
        Kind::Element => m.elements.contains_key(&r.id),
        Kind::Material => m.materials.contains_key(&r.id),
        Kind::Property => m.properties.contains_key(&r.id),
        Kind::LoadSet => m.load_sets.contains_key(&r.id),
        Kind::LoadCombination => m.load_combinations.contains_key(&r.id),
        Kind::Load => m
            .load_sets
            .get(&r.id)
            .is_some_and(|s| (r.sub as usize) < s.loads.len()),
        Kind::ConstraintSet => m.constraint_sets.contains_key(&r.id),
        Kind::Group => m.groups.contains_key(&r.id),
        Kind::Connection => m.connections.contains_key(&r.id),
        Kind::Analysis => m.analyses.contains_key(&r.id),
        Kind::Point => m.geometry.points.contains_key(&r.id),
        Kind::Curve => m.geometry.curves.contains_key(&r.id),
        Kind::Surface => m.geometry.surfaces.contains_key(&r.id),
        Kind::Solid => m.geometry.solids.contains_key(&r.id),
        Kind::OutputSet => result_set(doc, r.id).is_some(),
        Kind::OutputVector => {
            result_set(doc, r.id).is_some_and(|s| (r.sub as usize) < s.vectors.len())
        }
    }
}

#[cfg(test)]
mod shown_title_tests {
    use super::*;

    /// The cantilever deck names none of its material, property or sets.
    #[test]
    fn an_empty_title_reads_as_the_type_and_is_never_stored() {
        let deck = crate::testing::fixture("plate_cantilever/plate_cantilever_static.bdf");
        let h = crate::testing::Harness::new(&[&deck]);
        let m = &h.state().doc.model;
        assert_eq!(id_title(m, Kind::Material, 1), "1..Isotropic");
        assert!(id_title(m, Kind::Property, 1).starts_with("1..Shell t="));
        assert_eq!(id_title(m, Kind::LoadSet, 2), "2..Load set");
        assert_eq!(id_title(m, Kind::ConstraintSet, 1), "1..Constraint set");
        assert!(m.materials.values().all(|x| x.title.is_empty()));
        assert!(m.load_sets.values().all(|x| x.title.is_empty()));
        let names = h.button_names();
        assert!(
            names
                .iter()
                .all(|n| !n.ends_with("..") || n.ends_with("...")),
            "{names:?}"
        );
        assert!(
            names.iter().any(|n| n.starts_with("Prop: 1..Shell")),
            "{names:?}"
        );
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;
    use sf_model::{ResultKind, ResultSet};

    #[test]
    fn a_mode_title_shows_its_frequency_once() {
        let format = NumberFormat::default();
        let hz = 42.108_67;
        let shown = format!("{} Hz", format.value(hz));
        let set = |title: &str, kind| ResultSet {
            title: title.into(),
            kind,
            subcase: 1,
            vectors: Vec::new(),
            provenance: None,
            grid_forces: Vec::new(),
        };
        let mode = ResultKind::Mode {
            index: 1,
            frequency_hz: hz,
            eigenvalue: 0.0,
        };
        for title in ["Mode 1, 42.11 Hz", "Mode 1, 42.108670 Hz", "Mode 1"] {
            assert_eq!(
                set_title(&set(title, mode.clone()), format),
                format!("Mode 1, {shown}"),
                "{title}"
            );
        }
        assert_eq!(set_title(&set("", mode), format), shown);
        let buckling = ResultKind::Buckling {
            index: 1,
            factor: 2.5,
        };
        let shown = format!("factor {}", format.value(2.5));
        for title in [
            "Buckling 1, factor 2.5",
            "Buckling 1 = 2.500000",
            "Buckling 1",
        ] {
            assert_eq!(
                set_title(&set(title, buckling.clone()), format),
                format!("Buckling 1, {shown}"),
                "{title}"
            );
        }
        assert_eq!(
            set_title(&set("Gravity, 1 g", ResultKind::Static), format),
            "Gravity, 1 g"
        );
    }
}
