//! The `.geo` text written for native geometry.

use sf_gmsh::{write_geo, GeoJob, Options};
use sf_model::Model;

#[test]
fn a_rectangle() {
    let mut m = Model::default();
    let made = m
        .geometry
        .add_rectangle([0.; 3], [2., 0., 0.], [0., 1., 0.], true, 1e-6)
        .unwrap();
    let job = GeoJob {
        surfaces: made.surfaces,
        size: 0.5,
        ..GeoJob::default()
    };
    let text = write_geo(&m, &job, &Options::default()).unwrap().text;
    let expected = include_str!("rectangle.geo").replace("\r\n", "\n");
    if std::env::var_os("SF_GMSH_BLESS").is_some() {
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/rectangle.geo"),
            &text,
        )
        .unwrap();
    }
    assert_eq!(text, expected);
}

#[test]
fn options_and_user_lines() {
    let mut m = Model::default();
    let made = m
        .geometry
        .add_rectangle([0.; 3], [2., 0., 0.], [0., 1., 0.], true, 1e-6)
        .unwrap();
    let job = GeoJob {
        surfaces: made.surfaces,
        size: 0.5,
        quads: false,
        ..GeoJob::default()
    };
    let options = Options {
        parabolic: true,
        size_min: Some(0.1),
        size_max: Some(0.4),
        extra_lines: "// mine  é \n  Mesh.Smoothing = 9;".into(),
        ..Options::default()
    };
    let text = write_geo(&m, &job, &options).unwrap().text;
    for line in [
        "Mesh.ElementOrder = 2;",
        "Mesh.SecondOrderIncomplete = 1;",
        "Mesh.MeshSizeMin = 0.1;",
        "Mesh.MeshSizeMax = 0.4;",
    ] {
        assert!(text.contains(line), "{line} missing from\n{text}");
    }
    assert!(!text.contains("RecombineAll = 1"));
    // Passed through untouched, after everything Stressfield wrote.
    assert!(
        text.ends_with("// mine  é \n  Mesh.Smoothing = 9;\n"),
        "{text}"
    );
}

#[test]
fn defaults_left_to_gmsh_are_not_written() {
    let mut m = Model::default();
    let made = m
        .geometry
        .add_rectangle([0.; 3], [2., 0., 0.], [0., 1., 0.], true, 1e-6)
        .unwrap();
    let job = GeoJob {
        surfaces: made.surfaces,
        size: 0.5,
        ..GeoJob::default()
    };
    let text = write_geo(&m, &job, &Options::gmsh_defaults()).unwrap().text;
    for key in [
        "Mesh.Algorithm",
        "Mesh.Smoothing",
        "Mesh.MeshSizeFromCurvature",
    ] {
        assert!(!text.contains(key), "{key} in\n{text}");
    }
}
