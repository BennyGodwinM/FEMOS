//! Model files written before `Analysis::solution` existed still load.

use sf_model::{Analysis, Model, SolutionOptions};

#[test]
fn a_file_without_solution_choices_loads_with_the_defaults() {
    let mut model = Model::default();
    let mut analysis = Analysis {
        id: 1,
        solver: "calculix".into(),
        ..Analysis::default()
    };
    analysis.solution.threads = Some(4);
    model.analyses.insert(1, analysis);
    let path = std::env::temp_dir().join(format!(
        "stressfield-solution-compat-{}.sfm",
        std::process::id()
    ));
    sf_model::io::save(&model, &path).unwrap();
    assert_eq!(sf_model::io::load(&path).unwrap(), model);

    // The same file as an earlier version wrote it.
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text.find(",\"solution\":{").expect("the choices are saved");
    let mut depth = 0;
    let end = start
        + text[start..]
            .char_indices()
            .find(|&(_, c)| {
                depth += i32::from(c == '{') - i32::from(c == '}');
                c == '}' && depth == 0
            })
            .map(|(i, _)| i + 1)
            .unwrap();
    std::fs::write(&path, format!("{}{}", &text[..start], &text[end..])).unwrap();
    let old = sf_model::io::load(&path).unwrap();
    assert_eq!(old.analyses[&1].solution, SolutionOptions::default());
    assert_eq!(old.analyses[&1].solver, "calculix");
    std::fs::remove_file(&path).ok();
}
