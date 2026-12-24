//! Help: the published user guide in the default browser, and which page
//! explains each pane and dialog.

use super::Dialog;
use crate::settings::Pane;
use crate::state::AppState;

/// A page of the published guide.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Home,
    Window,
    Menus,
    Panes,
    Preferences,
    Results,
    Meshing,
    Joints,
    Licences,
}

impl Page {
    pub fn path(self) -> &'static str {
        match self {
            Page::Home => "",
            Page::Window => "getting-started/window.html",
            Page::Menus => "reference/menus.html",
            Page::Panes => "reference/panes.html",
            Page::Preferences => "reference/preferences.html",
            Page::Results => "theory/results.html",
            Page::Meshing => "theory/mesh-quality.html",
            Page::Joints => "theory/joints.html",
            Page::Licences => "licences.html",
        }
    }
}

/// The page that explains a dialog of this module.
pub fn page_of(dialog: Dialog) -> Page {
    match dialog {
        Dialog::Fastener => Page::Joints,
        Dialog::OutputVector | Dialog::OutputSet | Dialog::Calculate => Page::Results,
        Dialog::HexMesh | Dialog::MidSurface => Page::Meshing,
        _ => Page::Menus,
    }
}

pub fn url(base: &str, page: Page) -> String {
    let base = base.trim().trim_end_matches('/');
    format!("{base}/{}", page.path())
}

/// The page that explains a pane.
pub fn page_of_pane(pane: Pane) -> Page {
    match pane {
        Pane::ModelInfo | Pane::EntityEditor | Pane::Messages | Pane::DataTable | Pane::Script => {
            Page::Panes
        }
        Pane::MeshingToolbox => Page::Meshing,
        Pane::PostProcessing => Page::Results,
        Pane::StrengthChecks => Page::Joints,
    }
}

/// Asks the window to open the page. With none given (F1) it is the page of
/// the open dialog, else of the pane under the pointer.
pub fn open(s: &mut AppState, page: Option<Page>) {
    let page = page.unwrap_or_else(|| {
        if let Some(dialog) = s.tools.open {
            page_of(dialog)
        } else if s.prefs.is_some() {
            Page::Preferences
        } else if s.about_open {
            Page::Licences
        } else {
            s.tools.hovered.map_or(Page::Window, page_of_pane)
        }
    });
    let url = url(&s.settings.tools.guide_url, page);
    s.log.info(format!("Opening the user guide: {url}"));
    s.open_url = Some(url);
}

/// Third-party software, as `docs/guide/licences.md` lists it.
pub const NOTICES: &str = "Run as separate programs, not linked:
  MYSTRAN - MIT
  CalculiX ccx - GPL-2.0
  Gmsh - GPL-2.0 or later, with a linking exception
Built in:
  egui, eframe, glam, serde, spade, rhai - MIT or Apache-2.0
  rfd - MIT
  egui's fonts - OFL-1.1 and Ubuntu Font Licence 1.0
  Public Sans font - OFL-1.1
  tiny-keccak (build only) - CC0-1.0
The licences page of the user guide has the full statement.";

/// One line per solver and for Gmsh: where it is, and the version the last
/// results of this document came from. No program is started.
pub fn solver_lines(s: &AppState) -> Vec<(String, sf_solve::Maturity)> {
    let version = |name: &str| {
        s.doc
            .results
            .sets
            .iter()
            .rev()
            .filter_map(|x| x.provenance.as_ref())
            .find(|p| !p.version.is_empty() && p.solver.eq_ignore_ascii_case(name))
            .map(|p| p.version.clone())
    };
    let mut out: Vec<(String, sf_solve::Maturity)> = s
        .solve
        .registry
        .iter()
        .map(|def| {
            let line = match crate::solve::setup::locate(&s.settings, &s.solve.solver_dirs, def) {
                Ok(found) => {
                    let version = version(def.name).map_or_else(String::new, |v| format!(" {v}"));
                    format!("{}{version}: {}", def.name, found.path.display())
                }
                Err(_) => format!("{}: not found", def.name),
            };
            (line, def.maturity)
        })
        .collect();
    let gmsh = match crate::gmsh::locate(&s.settings, &s.solve.solver_dirs) {
        Ok(found) => format!("Gmsh: {}", found.path.display()),
        Err(_) => "Gmsh: not found".into(),
    };
    out.push((gmsh, sf_solve::Maturity::Established));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_in_the_guide_source() {
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/guide");
        for page in [
            Page::Window,
            Page::Menus,
            Page::Panes,
            Page::Preferences,
            Page::Results,
            Page::Meshing,
            Page::Joints,
            Page::Licences,
        ] {
            let source = docs.join(page.path().replace(".html", ".md"));
            assert!(source.is_file(), "{}", source.display());
        }
        assert_eq!(
            url("https://x.test/a/", Page::Menus),
            "https://x.test/a/reference/menus.html"
        );
    }
}
