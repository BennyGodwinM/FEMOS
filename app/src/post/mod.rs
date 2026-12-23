//! Post-processing logic: everything about looking at results that can be
//! worked out without a window. The pane and the graphics window draw it.

pub mod anim;
pub mod averaging;
pub mod calc;
pub mod criteria;
pub mod format;
pub mod freebody;
pub mod query;
pub mod report;
pub mod settings;
pub mod summary;
pub mod table;
pub mod vectorplot;
pub mod vectors;

/// A post-processing command, from the menus, the Post toolbar, the status bar
/// or the PostProcessing pane.
#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    OpenPane,
    ToggleDeform,
    ToggleContour,
    ToggleMarkers,
    ToggleCriteria,
    ToggleVectors,
    ToggleFreebody,
    /// Start or stop animating.
    ToggleAnimate,
    /// Move the paused animation by so many frames.
    StepFrame(i32),
    NextSet,
    PreviousSet,
    ShowSet(u32),
    /// Contour the named vector.
    ShowVector(String),
    Summary,
    CopyResults,
    SaveResultsCsv,
    SaveResultsCsvPath(std::path::PathBuf),
}

impl Action {
    pub fn label(&self) -> String {
        match self {
            Action::OpenPane => "PostProcessing...".into(),
            Action::ToggleDeform => "Deformed Style".into(),
            Action::ToggleContour => "Contour Style".into(),
            Action::ToggleMarkers => "Min / Max Markers".into(),
            Action::ToggleCriteria => "Criteria Plot".into(),
            Action::ToggleVectors => "Vector Plot".into(),
            Action::ToggleFreebody => "Freebody Display".into(),
            Action::ToggleAnimate => "Animate".into(),
            Action::StepFrame(d) if *d < 0 => "Previous Animation Frame".into(),
            Action::StepFrame(_) => "Next Animation Frame".into(),
            Action::NextSet => "Next Output Set".into(),
            Action::PreviousSet => "Previous Output Set".into(),
            Action::ShowSet(id) => format!("Show Output Set {id}"),
            Action::ShowVector(name) => format!("Contour {name}"),
            Action::Summary => "Output Summary".into(),
            Action::CopyResults => "Copy Results Table".into(),
            Action::SaveResultsCsv => "Save Results as CSV...".into(),
            Action::SaveResultsCsvPath(p) => format!("Save results as {}", p.display()),
        }
    }
}
