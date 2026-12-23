//! The built-in example: a small stiffened panel that fills every tree branch.

use sf_model::*;

const NX: u32 = 9;
const NY: u32 = 7;
const PITCH: f64 = 50.0;

fn node_id(i: u32, j: u32) -> Id {
    j * NX + i + 1
}

pub fn model() -> Model {
    let mut m = Model {
        title: "Stiffened panel example".into(),
        units: "N, mm, t, s".into(),
        ..Model::default()
    };

    m.coord_systems.insert(
        1,
        CoordSys {
            id: 1,
            title: "Panel cylindrical".into(),
            kind: CoordKind::Cylindrical,
            ref_cs: 0,
            origin: [200.0, 150.0, 0.0],
            z_point: [200.0, 150.0, 100.0],
            xz_point: [300.0, 150.0, 0.0],
        },
    );

    for j in 0..NY {
        for i in 0..NX {
            let id = node_id(i, j);
            let xyz = [f64::from(i) * PITCH, f64::from(j) * PITCH, 0.0];
            m.nodes.insert(
                id,
                Node {
                    id,
                    xyz,
                    ..Node::default()
                },
            );
        }
    }

    m.materials.insert(
        1,
        Material {
            id: 1,
            title: "Aluminium 2024-T3".into(),
            data: MaterialData::Isotropic {
                e: Some(73_100.0),
                g: None,
                nu: Some(0.33),
                rho: 2.78e-9,
                alpha: 2.32e-5,
                tref: 20.0,
                ge: 0.0,
                allowables: [345.0, 345.0, 207.0],
            },
            plastic: Vec::new(),
            thermal: Some(Thermal {
                conductivity: 121.0,
                specific_heat: 8.75e8,
            }),
        },
    );
    m.materials.insert(
        2,
        Material {
            id: 2,
            title: "CFRP UD ply".into(),
            data: MaterialData::Orthotropic2d {
                e1: 135_000.0,
                e2: 9_500.0,
                nu12: 0.30,
                g12: 4_900.0,
                g1z: 4_900.0,
                g2z: 3_200.0,
                rho: 1.58e-9,
                alpha: [-3.0e-7, 2.8e-5],
                tref: 20.0,
                allowables: [1_500.0, 1_200.0, 50.0, 200.0, 70.0],
                ge: 0.0,
            },
            plastic: Vec::new(),
            thermal: None,
        },
    );

    let mut skin = crate::model_ops::PropKind::Shell.blank(1);
    if let PropertyData::Shell { thickness, .. } = &mut skin {
        *thickness = 1.6;
    }
    m.properties.insert(
        1,
        Property {
            id: 1,
            title: "Skin 1.6 mm".into(),
            data: skin,
        },
    );
    m.properties.insert(
        2,
        Property {
            id: 2,
            title: "Stringer L 20x15x1.6".into(),
            data: PropertyData::Bar {
                mid: 1,
                section: BarSection {
                    area: 53.44,
                    i1: 2_180.0,
                    i2: 1_050.0,
                    i12: -880.0,
                    j: 45.6,
                    nsm: 0.0,
                    stress_points: [[10.0, 7.5], [-10.0, 7.5], [-10.0, -7.5], [10.0, -7.5]],
                },
                k1: Some(0.5),
                k2: Some(0.4),
                shape: Some(SectionShape {
                    kind: "L".into(),
                    dims: vec![20.0, 15.0, 1.6, 1.6],
                }),
            },
        },
    );
    let plies = [45.0, -45.0, 0.0, 90.0, 90.0, 0.0, -45.0, 45.0]
        .into_iter()
        .map(|angle| Ply {
            mid: 2,
            thickness: 0.184,
            angle,
            output: true,
        })
        .collect();
    m.properties.insert(
        3,
        Property {
            id: 3,
            title: "Doubler [45/-45/0/90]s".into(),
            data: PropertyData::Laminate {
                plies,
                z0: None,
                nsm: 0.0,
                allowable_shear: 70.0,
                failure_theory: "TSAI".into(),
                tref: 20.0,
                ge: 0.0,
                layup: String::new(),
            },
        },
    );

    // Skin, with a composite doubler patch in the middle.
    let mut eid = 0;
    let mut skin_elements = std::collections::BTreeSet::new();
    for j in 0..NY - 1 {
        for i in 0..NX - 1 {
            eid += 1;
            let doubler = (3..5).contains(&i) && (2..4).contains(&j);
            skin_elements.insert(eid);
            m.elements.insert(
                eid,
                Element {
                    id: eid,
                    kind: ElementKind::Quad4,
                    pid: if doubler { 3 } else { 1 },
                    nodes: vec![
                        node_id(i, j),
                        node_id(i + 1, j),
                        node_id(i + 1, j + 1),
                        node_id(i, j + 1),
                    ],
                    extra: ElementExtra::Shell {
                        material_angle: MaterialAngle::Theta(0.0),
                        z_offset: 0.0,
                        corner_thickness: None,
                    },
                },
            );
        }
    }
    let mut stiffeners = std::collections::BTreeSet::new();
    for j in [1, 3, 5] {
        for i in 0..NX - 1 {
            eid += 1;
            stiffeners.insert(eid);
            m.elements.insert(
                eid,
                Element {
                    id: eid,
                    kind: ElementKind::Bar,
                    pid: 2,
                    nodes: vec![node_id(i, j), node_id(i + 1, j)],
                    extra: ElementExtra::Line {
                        orient: Orient::Vector([0.0, 0.0, 1.0]),
                        offset_a: [0.0, 0.0, 8.0],
                        offset_b: [0.0, 0.0, 8.0],
                        pins_a: Dofs::NONE,
                        pins_b: Dofs::NONE,
                    },
                },
            );
        }
    }

    // A lumped mass on a rigid spider above the doubler.
    let hub = NX * NY + 1;
    m.nodes.insert(
        hub,
        Node {
            id: hub,
            xyz: [200.0, 150.0, 60.0],
            ..Node::default()
        },
    );
    let spider = vec![
        hub,
        node_id(3, 2),
        node_id(5, 2),
        node_id(5, 4),
        node_id(3, 4),
    ];
    eid += 1;
    m.elements.insert(
        eid,
        Element {
            id: eid,
            kind: ElementKind::Rigid,
            pid: 0,
            nodes: spider,
            extra: ElementExtra::Rigid {
                dependent_dofs: Dofs::ALL,
                alpha: 0.0,
            },
        },
    );
    eid += 1;
    m.elements.insert(
        eid,
        Element {
            id: eid,
            kind: ElementKind::Mass,
            pid: 0,
            nodes: vec![hub],
            extra: ElementExtra::Mass {
                cs: 0,
                mass: 2.5e-3,
                offset: [0.0; 3],
                inertia: [0.0; 6],
            },
        },
    );

    let mut loads: Vec<Load> = (0..NY)
        .map(|j| Load::Force {
            node: node_id(NX - 1, j),
            cs: 0,
            vector: [250.0, 0.0, 0.0],
        })
        .collect();
    loads.extend(skin_elements.iter().map(|e| Load::Pressure {
        element: *e,
        pressure: 0.02,
        face: None,
        direction: None,
    }));
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: "Tension and pressure".into(),
            loads,
        },
    );

    let mut spcs = Vec::new();
    for j in 0..NY {
        for i in 0..NX {
            if i == 0 {
                spcs.push(Spc {
                    node: node_id(i, j),
                    dofs: Dofs::ALL,
                    value: 0.0,
                });
            } else if j == 0 || j == NY - 1 || i == NX - 1 {
                spcs.push(Spc {
                    node: node_id(i, j),
                    dofs: Dofs::NONE.with(3),
                    value: 0.0,
                });
            }
        }
    }
    m.constraint_sets.insert(
        1,
        ConstraintSet {
            id: 1,
            title: "Clamped edge, simple supports".into(),
            spcs,
            equations: Vec::new(),
        },
    );

    m.groups.insert(
        1,
        Group {
            id: 1,
            title: "Skin".into(),
            elements: skin_elements,
            ..Group::default()
        },
    );
    m.groups.insert(
        2,
        Group {
            id: 2,
            title: "Stiffeners".into(),
            elements: stiffeners,
            ..Group::default()
        },
    );

    let case = |title: &str, load_set| Subcase {
        id: 1,
        title: title.into(),
        load_set,
        constraint_set: Some(1),
        ..Subcase::default()
    };
    m.analyses.insert(
        1,
        Analysis {
            id: 1,
            title: "Linear static".into(),
            solver: "mystran".into(),
            kind: AnalysisKind::Static,
            subcases: vec![case("Tension and pressure", Some(1))],
            outputs: OutputRequests::default(),
            params: Default::default(),
            extra_lines: Vec::new(),
            solution: Default::default(),
            settings: Default::default(),
        },
    );
    m.analyses.insert(
        2,
        Analysis {
            id: 2,
            title: "Normal modes".into(),
            solver: "calculix".into(),
            kind: AnalysisKind::Modes {
                count: 10,
                f_min: None,
                f_max: None,
                method: String::new(),
            },
            subcases: vec![case("Modes", None)],
            outputs: OutputRequests::default(),
            params: Default::default(),
            extra_lines: Vec::new(),
            solution: Default::default(),
            settings: Default::default(),
        },
    );
    m
}

/// A made-up output set so the Results branch has something to show. Its title
/// says plainly that no solver produced it.
pub fn sample_results(m: &Model) -> Results {
    let ids: Vec<Id> = m.nodes.keys().copied().collect();
    let values: Vec<f64> = m
        .nodes
        .values()
        .map(|n| 1.0e-6 * n.xyz[0] * n.xyz[0])
        .collect();
    let vector = |name: &str| OutputVector {
        name: name.into(),
        quantity: Quantity::Displacement,
        location: Location::Node,
        ids: ids.clone(),
        values: values.clone(),
    };
    Results {
        sets: vec![ResultSet {
            title: "Sample data (not solver output)".into(),
            subcase: 1,
            kind: ResultKind::Static,
            vectors: vec![vector(names::T3), vector(names::T_TOTAL)],
            provenance: None,
            grid_forces: Vec::new(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_has_no_dangling_references_and_fills_every_branch() {
        let m = model();
        assert_eq!(crate::model_ops::dangling(&m), Vec::<String>::new());
        assert!(!m.coord_systems.is_empty() && !m.materials.is_empty() && !m.groups.is_empty());
        assert_eq!(
            (m.materials.len(), m.properties.len(), m.analyses.len()),
            (2, 3, 2)
        );
        for kind in [
            ElementKind::Quad4,
            ElementKind::Bar,
            ElementKind::Rigid,
            ElementKind::Mass,
        ] {
            assert!(m.elements.values().any(|e| e.kind == kind), "{kind:?}");
        }
        assert!(!sample_results(&m).sets[0].vectors.is_empty());
    }
}
