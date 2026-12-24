//! File > Export. Shows every choice the deck writer has; the choices are
//! remembered in the settings.

use crate::interop::{self, CalculixExport, ExportSettings, Format, NastranExport};
use crate::state::AppState;
use crate::theme::space;
use eframe::egui;
use sf_calculix::{BarType, Hexa20Type, Hexa8Type, Quad4Type, Quad8Type, RigidStyle, Tetra10Type};
use sf_model::Id;
use sf_nastran::{FieldFormat, Flavor};

pub struct ExportDialog {
    pub format: Format,
    draft: ExportSettings,
    analysis: Option<Id>,
}

impl ExportDialog {
    pub fn new(format: Format, s: &AppState) -> Self {
        let draft = s.settings.export.clone();
        // Prefer an analysis meant for a solver that reads this format.
        let calculix = format == Format::CalculiX;
        let all = &s.doc.model.analyses;
        let analysis = draft
            .include_analysis
            .then(|| {
                all.values()
                    .find(|a| (a.solver == "calculix") == calculix)
                    .or_else(|| all.values().next())
            })
            .flatten()
            .map(|a| a.id);
        ExportDialog {
            format,
            draft,
            analysis,
        }
    }
}

fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, label: &str, value: &mut T, all: &[(T, &str)]) {
    ui.label(label);
    ui.horizontal(|ui| {
        for &(v, name) in all {
            crate::theme::radio_value(ui, value, v, name);
        }
    });
    ui.end_row();
}

fn nastran(ui: &mut egui::Ui, o: &mut NastranExport, from_analysis: bool) {
    choice(
        ui,
        "Solver flavour",
        &mut o.flavor,
        &[
            (Flavor::Mystran, "MYSTRAN"),
            (Flavor::Nastran95, "NASTRAN-95"),
            (Flavor::Msc, "MSC"),
        ],
    );
    choice(
        ui,
        "Field format",
        &mut o.field,
        &[
            (FieldFormat::Small, "Small (8)"),
            (FieldFormat::Large, "Large (16)"),
            (FieldFormat::Free, "Free (commas)"),
        ],
    );
    ui.label("Precision");
    crate::theme::checkbox(
        ui,
        &mut o.auto_large,
        "Use large field where 8 characters would lose digits",
    );
    ui.end_row();
    ui.label("Output request options");
    ui.add(
        egui::TextEdit::singleline(&mut o.output_options)
            .hint_text("empty: NAME = ALL")
            .desired_width(220.0),
    );
    ui.end_row();
    ui.label("Comments");
    crate::theme::checkbox(
        ui,
        &mut o.comments,
        "Write $ comments (titles, units, groups)",
    );
    ui.end_row();
    ui.label("NASTRAN-95 TIME (minutes)");
    ui.add(crate::numbers::drag(ui, &mut o.nastran95_time).range(1..=100_000));
    ui.end_row();
    if from_analysis {
        analysis_decides(ui);
        return;
    }
    ui.label("MYSTRAN solid IN");
    ui.horizontal(|ui| {
        let mut on = o.mystran_solid_in.is_some();
        if crate::theme::checkbox(ui, &mut on, "Write on PSOLID").changed() {
            o.mystran_solid_in = on.then(|| NastranExport::default().mystran_solid_in.unwrap_or(2));
        }
        if let Some(n) = &mut o.mystran_solid_in {
            ui.add(crate::numbers::drag(ui, n).range(1..=9));
        }
    });
    ui.end_row();
}

fn calculix(ui: &mut egui::Ui, o: &mut CalculixExport, from_analysis: bool) {
    choice(
        ui,
        "4-node shell",
        &mut o.quad4,
        &[(Quad4Type::S4, "S4"), (Quad4Type::S4R, "S4R")],
    );
    choice(
        ui,
        "8-node shell",
        &mut o.quad8,
        &[(Quad8Type::S8, "S8"), (Quad8Type::S8R, "S8R")],
    );
    if from_analysis {
        analysis_decides(ui);
    } else {
        solids(ui, o);
    }
    choice(
        ui,
        "Bar and beam",
        &mut o.bar,
        &[
            (BarType::B31, "B31"),
            (BarType::B31R, "B31R"),
            (BarType::B32, "B32"),
            (BarType::B32R, "B32R"),
        ],
    );
    choice(
        ui,
        "Rigid elements",
        &mut o.rigid,
        &[
            (RigidStyle::RigidBody, "*RIGID BODY"),
            (RigidStyle::Kinematic, "*COUPLING"),
        ],
    );
    ui.label("Significant digits");
    ui.horizontal(|ui| {
        let mut exact = o.precision.is_none();
        if crate::theme::checkbox(ui, &mut exact, "Shortest exact").changed() {
            o.precision = (!exact).then_some(10);
        }
        if let Some(n) = &mut o.precision {
            ui.add(crate::numbers::drag(ui, n).range(1..=17));
        }
    });
    ui.end_row();
    ui.label("Groups");
    crate::theme::checkbox(ui, &mut o.write_groups, "Write groups as *NSET / *ELSET");
    ui.end_row();
    ui.label("DAT file");
    crate::theme::checkbox(ui, &mut o.print_dat, "Request *NODE PRINT / *EL PRINT");
    ui.end_row();
}

fn analysis_decides(ui: &mut egui::Ui) {
    ui.label("Solid elements");
    ui.weak("As the analysis says (Analysis Manager, Element formulation)");
    ui.end_row();
}

fn solids(ui: &mut egui::Ui, o: &mut CalculixExport) {
    choice(
        ui,
        "8-node solid",
        &mut o.hexa8,
        &[
            (Hexa8Type::C3D8, "C3D8"),
            (Hexa8Type::C3D8R, "C3D8R"),
            (Hexa8Type::C3D8I, "C3D8I"),
        ],
    );
    choice(
        ui,
        "20-node solid",
        &mut o.hexa20,
        &[(Hexa20Type::C3D20, "C3D20"), (Hexa20Type::C3D20R, "C3D20R")],
    );
    choice(
        ui,
        "10-node tetrahedron",
        &mut o.tetra10,
        &[
            (Tetra10Type::C3D10, "C3D10"),
            (Tetra10Type::C3D10T, "C3D10T"),
        ],
    );
}

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    let Some(mut dialog) = s.export.take() else {
        return;
    };
    let (mut go, mut close) = (false, false);
    let format = dialog.format;
    let modal = crate::theme::modal(ctx, egui::Id::unique("export")).show(ctx, |ui| {
        ui.set_width(560.0);
        ui.heading(format!("Export {}", format.label()));
        ui.separator();
        egui::Grid::new("export")
            .num_columns(2)
            .spacing([space::XL, 7.0])
            .show(ui, |ui| {
                ui.label("Analysis to write");
                let name = |id: Option<Id>| match id.and_then(|i| s.doc.model.analyses.get(&i)) {
                    Some(a) => format!(
                        "{} ({})",
                        crate::entity::id_title(&s.doc.model, crate::entity::Kind::Analysis, a.id),
                        a.solver
                    ),
                    None => "None: model data only".into(),
                };
                egui::ComboBox::from_id_salt("export-analysis")
                    .width(300.0)
                    .selected_text(name(dialog.analysis))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut dialog.analysis, None, name(None));
                        for &id in s.doc.model.analyses.keys() {
                            ui.selectable_value(&mut dialog.analysis, Some(id), name(Some(id)));
                        }
                    });
                ui.end_row();
                // A deck of an analysis for the same solver is written as that
                // analysis says, solid formulations included.
                let from_analysis = dialog
                    .analysis
                    .and_then(|id| s.doc.model.analyses.get(&id))
                    .is_some_and(|a| match format {
                        Format::Nastran => {
                            a.solver == "mystran"
                                && dialog.draft.nastran.flavor == sf_nastran::Flavor::Mystran
                        }
                        Format::CalculiX => a.solver == "calculix",
                    });
                match format {
                    Format::Nastran => nastran(ui, &mut dialog.draft.nastran, from_analysis),
                    Format::CalculiX => calculix(ui, &mut dialog.draft.calculix, from_analysis),
                }
            });
        ui.add_space(space::S);
        let (same, other) = interop::passthrough_split(&s.doc.model, format);
        if same > 0 {
            ui.label(format!(
                "{same} block(s) of kept deck text will be written unchanged."
            ));
        }
        if other > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{other} block(s) of kept text from the other format will not be written."),
            );
        }
        ui.weak("These choices are remembered when you export.");
        ui.separator();
        egui::Sides::new().show(
            ui,
            |ui| {
                if ui.button("Restore defaults").clicked() {
                    dialog.draft = ExportSettings::default();
                }
            },
            |ui| {
                if ui.button("Cancel").clicked() {
                    close = true;
                }
                if crate::theme::primary(ui, "Export...").clicked() {
                    go = true;
                }
            },
        );
    });
    if go {
        dialog.draft.include_analysis =
            dialog.analysis.is_some() || s.doc.model.analyses.is_empty();
        let before = std::mem::replace(&mut s.settings.export, dialog.draft.clone());
        s.save_settings();
        let stem = s
            .doc
            .path
            .as_ref()
            .or(s.doc.source.as_ref())
            .and_then(|p| p.file_stem())
            .map_or_else(|| "model".into(), |n| n.to_string_lossy().into_owned());
        let first = format.extensions().first().copied().unwrap_or("txt");
        let chosen = crate::filedialog::FileDialog::new()
            .add_filter(format.label(), format.extensions())
            .set_file_name(format!("{stem}.{first}"))
            .save_file();
        // Cancelling the file dialog leaves this one open.
        if let Some(path) = chosen {
            // An analysis that leaves the shell elements open follows the preference.
            let mut model = std::borrow::Cow::Borrowed(&s.doc.model);
            if let Some(id) = dialog.analysis {
                let open = model
                    .analyses
                    .get(&id)
                    .is_some_and(|a| a.solution.quadratic_shells.is_none());
                if open {
                    if let Some(a) = model.to_mut().analyses.get_mut(&id) {
                        a.solution.quadratic_shells = Some(s.settings.analysis.quadratic_shells);
                    }
                }
            }
            match interop::export(&path, &model, dialog.analysis, format, &dialog.draft) {
                Ok(log) => {
                    let now = s.settings.export.clone();
                    crate::script::record::preferences(s, "export", &before, &now);
                    crate::script::record::exported(s, &path, dialog.analysis);
                    interop::log_all(s, log);
                    close = true;
                }
                Err(e) => s
                    .log
                    .error(format!("Cannot export {}: {e}", path.display())),
            }
            s.settings.layout.activate(crate::settings::Pane::Messages);
        }
    }
    if !(close || modal.should_close()) {
        s.export = Some(dialog);
    }
}
