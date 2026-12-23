//! STEP files written by another CAD kernel (OpenCASCADE, through Gmsh).

use sf_automesh::{mesh_solids, TetOptions};
use sf_model::Model;
use sf_step::{import_step, Options};

fn folder() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/step-gmsh")
}

#[test]
fn files_from_opencascade_import_and_mesh() {
    for name in ["bar.step", "box-with-hole.step", "filleted-bracket.step"] {
        let Ok(bytes) = std::fs::read(folder().join(name)) else {
            println!("SKIPPED: {name} is not present");
            continue;
        };
        let import = import_step(&bytes, &Options::default(), &|_, _| true)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        println!("{name}: {}", import.report.summary());
        println!("  warnings: {:?}", import.report.warnings);
        println!("  not translated: {:?}", import.report.not_translated);
        assert_eq!(import.solids.len(), 1, "{name}");
        let mut model = Model {
            geometry: import.geometry,
            ..Model::default()
        };
        let solid = import.solids[0];
        let p = model.geometry.solid_properties(solid).unwrap();
        println!("  volume {} area {}", p.volume, p.area);
        let o = TetOptions {
            size: 3.0,
            ..TetOptions::default()
        };
        let r = mesh_solids(&mut model, &[solid], &o, 4, &|_, _| true)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        println!("  {}", r.summary());
        println!("  warnings: {:?}", r.base.warnings);
        assert!(r.quality.min_dihedral > 5.0, "{name}");
    }
}
