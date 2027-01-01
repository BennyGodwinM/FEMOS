//! The result reader on small hand-made states, in the converter's layout.

#![allow(clippy::unwrap_used)]

use sf_model::results::names;
use sf_model::*;

fn state(time: f64, shift: f64) -> String {
    format!(
        "# vtk DataFile Version 3.0\nvtk output\nASCII\nDATASET UNSTRUCTURED_GRID\n\
         FIELD FieldData 2\nTIME 1 1 double\n{time}\nCYCLE 1 1 int\n0\n\
         POINTS 2 float\n0 0 0\n1 0 0\nCELLS 1 3\n2 0 1\nCELL_TYPES 1\n3\n\
         POINT_DATA 2\nSCALARS NODE_ID int 1\nLOOKUP_TABLE default\n7\n3\n\
         VECTORS Velocity float\n0 0 0\n3 4 0\n\
         VECTORS Displacement float\n0 0 0\n{shift} 0 2\n\
         VECTORS Reaction_Forces float\n-5 0 0\n0 0 0\n\
         CELL_DATA 1\nSCALARS ELEMENT_ID int 1\nLOOKUP_TABLE default\n9\n\
         SCALARS 3DELEM_Von_Mises float 1\nLOOKUP_TABLE default\n11\n\
         SCALARS 2DELEM_Von_Mises float 1\nLOOKUP_TABLE default\n99\n\
         TENSORS 3DELEM_Stress float\n1 4 6\n4 2 5\n6 5 3\n"
    )
}

fn model() -> (Model, Analysis) {
    let mut m = Model::default();
    for id in [3, 7] {
        m.nodes.insert(
            id,
            Node {
                id,
                ..Node::default()
            },
        );
    }
    m.elements.insert(
        9,
        Element {
            id: 9,
            kind: ElementKind::Hexa8,
            pid: 1,
            nodes: Vec::new(),
            extra: ElementExtra::None,
        },
    );
    let a = Analysis {
        kind: AnalysisKind::Transient {
            time_step: 1.0,
            steps: 1,
            damping: 0.0,
        },
        subcases: vec![Subcase {
            id: 4,
            ..Subcase::default()
        }],
        ..Analysis::default()
    };
    (m, a)
}

#[test]
fn states_become_result_sets_on_the_ids_of_the_model() {
    let (m, a) = model();
    // The third state is the one the Engine adds where the run ends.
    let texts = [state(0.0, 0.0), state(1.02, 0.5), state(1.5, 0.75)];
    let states: Vec<&str> = texts.iter().map(String::as_str).collect();
    let (results, warnings) = sf_radioss::read_results(&states, &m, &a).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(results.sets.len(), 2);
    let set = &results.sets[1];
    assert_eq!(set.subcase, 4);
    assert_eq!(set.kind, ResultKind::Step { time: 1.02 });
    let at = |name: &str, id: Id| set.vector(name).unwrap().get(id).unwrap();
    // Point 0 is node 7, point 1 is node 3.
    assert_eq!(at(names::T1, 3), 0.5);
    assert_eq!(at(names::T3, 3), 2.0);
    assert_eq!(at(names::T1, 7), 0.0);
    assert_eq!(at(names::VELOCITY[3], 3), 5.0);
    assert_eq!(at(names::CF1, 7), -5.0);
    for (name, value) in [
        (names::VON_MISES_STRESS, 11.0),
        (names::X_NORMAL_STRESS, 1.0),
        (names::Y_NORMAL_STRESS, 2.0),
        (names::Z_NORMAL_STRESS, 3.0),
        (names::XY_SHEAR_STRESS, 4.0),
        (names::YZ_SHEAR_STRESS, 5.0),
        (names::ZX_SHEAR_STRESS, 6.0),
    ] {
        assert_eq!(at(&names::solid(name), 9), value, "{name}");
    }
}

#[test]
fn what_cannot_be_read_says_why() {
    let (m, a) = model();
    assert!(sf_radioss::read_results(&[], &m, &a)
        .unwrap_err()
        .contains("no animation state"));
    let broken = state(0.0, 0.0).replace("VECTORS Displacement", "VECTORS Other");
    assert!(sf_radioss::read_results(&[&broken], &m, &a)
        .unwrap_err()
        .contains("no displacement"));
    let untimed = state(0.0, 0.0).replace("TIME 1 1", "MOMENT 1 1");
    assert!(sf_radioss::read_results(&[&untimed], &m, &a)
        .unwrap_err()
        .contains("no time"));
    assert!(sf_radioss::read_results(&["nothing"], &m, &a).is_err());
    // A state short of what was asked for is a warning, not an error.
    let one = state(0.0, 0.0);
    let (results, warnings) = sf_radioss::read_results(&[&one], &m, &a).unwrap();
    assert_eq!(results.sets.len(), 1);
    assert_eq!(warnings.len(), 1);
}
