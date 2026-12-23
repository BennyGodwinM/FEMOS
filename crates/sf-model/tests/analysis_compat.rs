//! Model files written before the analysis types were added still load, and
//! the new fields survive a save.

use sf_model::{Analysis, AnalysisSettings, Function, Material, Model};

#[test]
fn a_file_without_the_new_fields_loads_with_the_defaults() {
    // An analysis as an earlier version wrote it: no settings, no functions.
    let mut old = serde_json::to_value(Analysis::default()).unwrap();
    old.as_object_mut().unwrap().remove("settings");
    let read: Analysis = serde_json::from_value(old).unwrap();
    assert_eq!(read.settings, AnalysisSettings::default());
    let empty = serde_json::to_value(Model::default()).unwrap();
    assert!(
        empty.get("functions").is_none(),
        "an empty table is not written"
    );

    let mut model = Model::default();
    let mut a = Analysis {
        id: 1,
        ..Analysis::default()
    };
    a.settings.rayleigh = Some([1.0, 2.0]);
    a.settings.load_functions.insert(3, 4);
    model.analyses.insert(1, a);
    model.functions.insert(
        4,
        Function {
            id: 4,
            points: vec![[0.0, 1.0]],
            ..Function::default()
        },
    );
    model.materials.insert(
        1,
        Material {
            id: 1,
            title: String::new(),
            data: sf_model::MaterialData::Isotropic {
                e: Some(1.0),
                g: None,
                nu: Some(0.3),
                rho: 0.0,
                alpha: 0.0,
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            },
            plastic: vec![[1.0, 0.0]],
            thermal: None,
        },
    );
    let text = serde_json::to_string(&model).unwrap();
    assert_eq!(serde_json::from_str::<Model>(&text).unwrap(), model);
}
