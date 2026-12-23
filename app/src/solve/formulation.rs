//! The "Element formulation" choice, shared by the Analysis Manager and
//! Preferences. The choices and defaults are those of `sf_solve`.

use crate::theme::space;
use eframe::egui;
use sf_model::ElementKind;
use std::collections::BTreeMap;

fn label(solver: &str, kind: ElementKind) -> String {
    match (solver, kind) {
        ("mystran", ElementKind::Hexa8) => "Hexa8 and Penta6".into(),
        _ => kind.name().into(),
    }
}

/// One row per element kind the solver offers a choice for and `wanted` keeps.
/// Choosing "Default" removes the entry, so the analysis follows the default.
/// Returns false when there was no row to show.
pub fn choices(
    ui: &mut egui::Ui,
    solver: &str,
    chosen: &mut BTreeMap<String, String>,
    wanted: impl Fn(ElementKind) -> bool,
) -> bool {
    let rows: Vec<_> = sf_solve::formulations(solver)
        .filter(|f| f.choices.len() > 1 && wanted(f.kind))
        .collect();
    if rows.is_empty() {
        return false;
    }
    egui::Grid::new(("formulations", solver))
        .num_columns(2)
        .spacing([space::L, 4.0])
        .show(ui, |ui| {
            for f in rows {
                let key = f.key();
                let current = chosen.get(&key).cloned();
                let default = format!("Default ({})", f.default);
                let shown = current.clone().unwrap_or_else(|| default.clone());
                ui.label(label(solver, f.kind));
                egui::ComboBox::from_id_salt(&key)
                    .width(150.0)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(current.is_none(), default).clicked() {
                            chosen.remove(&key);
                        }
                        for &(choice, about) in f.choices {
                            let on = current.as_deref() == Some(choice);
                            let text = format!("{choice}: {about}");
                            if ui.selectable_label(on, text).clicked() {
                                chosen.insert(key.clone(), choice.to_string());
                            }
                        }
                    });
                ui.end_row();
                let written = current.as_deref().unwrap_or(f.default);
                if let Some(&(_, about)) = f.choices.iter().find(|c| c.0 == written) {
                    ui.label("");
                    ui.add(egui::Label::new(egui::RichText::new(about).weak().small()).wrap());
                    ui.end_row();
                }
            }
        });
    true
}
