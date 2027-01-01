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
         TENSORS 3DELEM_Stress float\n1 4 6\n4 2 5\n6 5 3\n\
         SCALARS 3DELEM_Plastic_Strain float 1\nLOOKUP_TABLE default\n0.25\n\
         TENSORS 3DELEM_Strain float\n.1 .4 .6\n.4 .2 .5\n.6 .5 .3\n"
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
    assert_eq!(at(&names::solid(names::PLASTIC_STRAIN), 9), 0.25);
    for (name, value) in [
        ("X Normal Strain", 0.1),
        ("Y Normal Strain", 0.2),
        ("Z Normal Strain", 0.3),
        ("XY Tensor Shear Strain", 0.4),
        ("YZ Tensor Shear Strain", 0.5),
        ("ZX Tensor Shear Strain", 0.6),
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

/// A triangle whose own x axis (along its first side) is not the solver's:
/// the stress of a surface is turned into the element's axes.
#[test]
fn shell_results_come_in_the_axes_of_the_element() {
    let (mut m, a) = model();
    m.elements.clear();
    for (id, xyz) in [(3, [0.0; 3]), (7, [10.0, 0.0, 0.0]), (8, [10.0, 5.0, 0.0])] {
        m.nodes.insert(
            id,
            Node {
                id,
                xyz,
                ..Node::default()
            },
        );
    }
    m.elements.insert(
        9,
        Element {
            id: 9,
            kind: ElementKind::Tria3,
            pid: 1,
            nodes: vec![3, 7, 8],
            extra: ElementExtra::None,
        },
    );
    // Tension of 10 along x, in axes turned by -31.717 degrees (the solver's
    // for this triangle).
    let angle = 0.5 * 0.5f64.atan() - std::f64::consts::FRAC_PI_4;
    let (s, c) = angle.sin_cos();
    let (xx, yy, xy) = (10.0 * c * c, 10.0 * s * s, -10.0 * s * c);
    let text = format!(
        "# vtk DataFile Version 3.0\nvtk output\nASCII\nDATASET UNSTRUCTURED_GRID\n\
         FIELD FieldData 1\nTIME 1 1 double\n0\n\
         POINTS 3 float\n0 0 0\n10 0 0\n10 5 0\nCELLS 1 4\n3 0 1 2\nCELL_TYPES 1\n5\n\
         POINT_DATA 3\nSCALARS NODE_ID int 1\nLOOKUP_TABLE default\n3\n7\n8\n\
         VECTORS Displacement float\n0 0 0\n0 0 0\n0 0 0\n\
         VECTORS Rotational_DOF float\n0 0 0\n0 3 4\n0 0 0\n\
         VECTORS Reaction_Moments float\n0 -2 0\n0 0 0\n0 0 0\n\
         CELL_DATA 1\nSCALARS ELEMENT_ID int 1\nLOOKUP_TABLE default\n9\n\
         TENSORS 2DELEM_Stress_(upper) float\n{xx} {xy} 0\n{xy} {yy} 0\n0 0 0\n\
         TENSORS 2DELEM_Stress_(lower) float\n-{xx} -{xy} 0\n-{xy} -{yy} 0\n0 0 0\n\
         TENSORS 2DELEM_Strain_(upper) float\n{xx} {xy} 0\n{xy} {yy} 0\n0 0 0\n\
         SCALARS 2DELEM_Plastic_Strain_Upper float 1\nLOOKUP_TABLE default\n0.5\n"
    );
    let (results, _) = sf_radioss::read_results(&[&text], &m, &a).unwrap();
    let set = &results.sets[0];
    let at = |name: &str, id: Id| set.vector(name).unwrap().get(id).unwrap();
    assert_eq!(at(names::R2, 7), 3.0);
    assert_eq!(at(names::R_TOTAL, 7), 5.0);
    assert_eq!(at(names::CM2, 3), -2.0);
    assert_eq!(at(&names::plate("Top", names::PLASTIC_STRAIN), 9), 0.5);
    for (what, reference) in [
        ("X Normal Strain", 10.0),
        ("Y Normal Strain", 0.0),
        ("XY Tensor Shear Strain", 0.0),
        ("MajorPrn Strain", 10.0),
        ("MinorPrn Strain", 0.0),
    ] {
        let value = at(&names::plate("Top", what), 9);
        assert!((value - reference).abs() < 1e-12, "{what}: {value}");
    }
    assert!(set.vector("Plate Top VonMises Strain").is_none());
    for (face, sign) in [("Top", 1.0), ("Bot", -1.0)] {
        for (what, reference) in [
            (names::X_NORMAL_STRESS, 10.0 * sign),
            (names::Y_NORMAL_STRESS, 0.0),
            (names::XY_SHEAR_STRESS, 0.0),
            (names::MAJOR_PRINCIPAL_STRESS, 10.0 * f64::max(sign, 0.0)),
            (names::MINOR_PRINCIPAL_STRESS, 10.0 * f64::min(sign, 0.0)),
            (names::VON_MISES_STRESS, 10.0),
        ] {
            let value = at(&names::plate(face, what), 9);
            assert!((value - reference).abs() < 1e-12, "{face} {what}: {value}");
        }
    }
}
