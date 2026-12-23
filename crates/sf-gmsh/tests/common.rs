//! Helpers shared by the tests that need the real Gmsh. Each test binary uses
//! its own part of them.
#![allow(dead_code)]

use std::path::PathBuf;

/// The bundled Gmsh, or `None` with a visible note so that a test can skip.
pub fn gmsh() -> Option<PathBuf> {
    let root = workspace().join("solvers");
    let config = sf_gmsh::FindConfig {
        search_dirs: vec![root],
        ..sf_gmsh::FindConfig::default()
    };
    match sf_gmsh::find(&config) {
        Ok(found) => Some(found.path),
        Err(why) => {
            eprintln!("SKIPPED: {why}");
            None
        }
    }
}

pub fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A fresh job folder whose name has a space and an accent.
pub fn job(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("test folder é {}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).ok();
    d
}
