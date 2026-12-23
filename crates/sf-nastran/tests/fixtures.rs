//! Every deck under `fixtures/` reads, and survives being written again.

use std::path::{Path, PathBuf};

use sf_nastran::{read_bdf, read_bdf_file, write_bdf, FieldFormat, Options};

fn decks(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            decks(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("bdf"))
        {
            out.push(path);
        }
    }
}

#[test]
fn all_fixture_decks_read() {
    let mut found = Vec::new();
    decks(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures"),
        &mut found,
    );
    for path in found {
        let name = path.display();
        let first = read_bdf_file(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            !first.model.nodes.is_empty() && !first.model.elements.is_empty(),
            "{name}: empty"
        );
        assert!(
            first.model.passthrough.is_empty(),
            "{name}: {:?}",
            first.warnings
        );
        for field in [FieldFormat::Small, FieldFormat::Large, FieldFormat::Free] {
            let opts = Options {
                field,
                ..Default::default()
            };
            let text = write_bdf(&first.model, first.model.analyses.get(&1), &opts).unwrap();
            let again = read_bdf(&text).unwrap_or_else(|e| panic!("{name} rewritten: {e}"));
            assert_eq!(again.model, first.model, "{name} {field:?}");
        }
        println!(
            "{name}: {} nodes, {} elements, {:?}",
            first.model.nodes.len(),
            first.model.elements.len(),
            first.warnings
        );
    }
}
