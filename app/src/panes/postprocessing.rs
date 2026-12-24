//! The PostProcessing pane: deformation, contour and animation settings for the
//! active graphics window, and the post-processing commands.

use super::entity_editor::fields::*;
use crate::gfx::config::{ConversionChoice, MapChoice, SplitChoice, ViewConfig};
use crate::gfx::geometry;
use crate::icons::Icon;
use crate::log::Level;
use crate::post::anim::{Mode, Swing};
use crate::post::criteria::Condition;
use crate::post::format::{NumberFormat, Style, MOST_DIGITS};
use crate::post::settings::{PostSettings, Separator};
use crate::post::vectorplot::{ShellFace, VectorKind};
use crate::post::{averaging, summary, vectors, Action};
use crate::settings::Pane;
use crate::state::AppState;
use crate::theme::space;
use crate::viewport::{DeformScale, Range, Viewport};
use eframe::egui;
use sf_model::ResultSet;

fn view(s: &mut AppState) -> Option<&mut Viewport> {
    let i = s.active_view.min(s.views.len().saturating_sub(1));
    s.views.get_mut(i).map(|v| &mut v.viewport)
}

/// The output set the active window shows, as (1-based id, set).
pub fn current_set(s: &AppState) -> Option<(u32, &ResultSet)> {
    let v = s
        .views
        .get(s.active_view.min(s.views.len().saturating_sub(1)))?;
    // A multi-set animation shows its own set, whatever is chosen.
    let id = v
        .viewport
        .animated_set()
        .or(v.viewport.display.output_set)
        .or(s.doc.active.output_set)
        .unwrap_or(1);
    s.doc
        .results
        .sets
        .get((id as usize).checked_sub(1)?)
        .map(|set| (id, set))
}

fn show_set(s: &mut AppState, id: u32) {
    if id >= 1 && id as usize <= s.doc.results.sets.len() {
        s.doc.active.output_set = Some(id);
        if let Some(v) = view(s) {
            v.display.output_set = None;
            // Picking a set during a multi-set animation goes to its frame.
            if v.player.mode == Mode::Sets {
                v.player.frame = id as usize - 1;
            }
        }
    }
}

/// Gives the active view a contour vector when it has none that the shown set
/// holds, and says which is drawn.
fn choose_contour(s: &mut AppState) {
    let preferred = s.settings.post.default_contour_vector.clone();
    let chosen = view(s).and_then(|v| v.display.vector.clone());
    let kept =
        chosen.filter(|name| current_set(s).is_some_and(|(_, set)| set.vector(name).is_some()));
    let by_default = kept.is_none();
    let name = kept.or_else(|| {
        let (_, set) = current_set(s)?;
        set.vector(&preferred)
            .or_else(|| set.vectors.first())
            .map(|v| v.name.clone())
    });
    let Some((id, _)) = current_set(s) else {
        return;
    };
    match name {
        Some(name) => {
            let how = if by_default { " (default)" } else { "" };
            s.log
                .info(format!("Contour of {name}{how}, output set {id}."));
            if let Some(v) = view(s) {
                v.display.vector = Some(name);
            }
        }
        None => s
            .log
            .warn(format!("Output set {id} holds no vector to contour.")),
    }
}

/// Gives a criteria plot a vector to judge when none has been chosen.
fn choose_vector(s: &mut AppState) {
    let preferred = s.settings.post.default_contour_vector.clone();
    let chosen = view(s).and_then(|v| v.display.vector.clone());
    let name = chosen
        .filter(|name| current_set(s).is_some_and(|(_, set)| set.vector(name).is_some()))
        .or_else(|| {
            let (_, set) = current_set(s)?;
            set.vector(&preferred)
                .or_else(|| set.vectors.first())
                .map(|v| v.name.clone())
        });
    if let Some(v) = view(s) {
        v.display.vector = name;
    }
}

/// The same for the displacement the model deforms by.
fn choose_deform(s: &mut AppState) {
    let preferred = s.settings.post.default_deform_vector.clone();
    let chosen = view(s).and_then(|v| v.display.deform_vector.clone());
    let Some((id, set)) = current_set(s) else {
        return;
    };
    let translation = vectors::translation_names();
    let names = chosen.clone().or_else(|| {
        vectors::triples(set)
            .into_iter()
            .find(|t| t.label == preferred && t.names != translation)
            .map(|t| t.names)
    });
    let used = names.clone().unwrap_or(translation);
    let found = used.iter().any(|n| set.vector(n).is_some());
    let label = vectors::triples(set)
        .into_iter()
        .find(|t| t.names == used)
        .map_or_else(|| used.join(", "), |t| t.label);
    if found {
        let how = if chosen.is_none() { " (default)" } else { "" };
        s.log
            .info(format!("Deformed by {label}{how}, output set {id}."));
        if let Some(v) = view(s) {
            v.display.deform_vector = names;
        }
    } else {
        s.log.warn(format!(
            "Output set {id} has no displacements: the model is drawn undeformed."
        ));
    }
}

/// Shows the active output set deformed and contoured, as after a solve.
pub fn show_results(s: &mut AppState) {
    if let Some(v) = view(s) {
        v.stop_animation();
        v.display.deform = true;
        v.display.contour = true;
        v.display.criteria = false;
        v.display.range = Range::Auto;
    }
    choose_deform(s);
    choose_contour(s);
}

/// Whether a command can run now.
pub fn enabled(s: &AppState, action: &Action) -> bool {
    match action {
        Action::OpenPane | Action::ToggleMarkers => true,
        Action::StepFrame(_) => s
            .views
            .get(s.active_view)
            .is_some_and(|v| v.viewport.player.active()),
        Action::NextSet | Action::PreviousSet => s.doc.results.sets.len() > 1,
        _ => !s.doc.results.sets.is_empty(),
    }
}

/// Runs a post-processing command.
pub fn run(s: &mut AppState, action: Action) {
    let count = s.doc.results.sets.len() as u32;
    let current = current_set(s).map_or(1, |c| c.0);
    match action {
        Action::OpenPane => s.settings.layout.activate(Pane::PostProcessing),
        Action::ToggleDeform => {
            if let Some(v) = view(s) {
                if v.player.active() {
                    v.stop_animation();
                }
                v.display.deform = !v.display.deform;
            }
            if view(s).is_some_and(|v| v.display.deform) {
                choose_deform(s);
            }
        }
        Action::ToggleContour => {
            if let Some(v) = view(s) {
                v.display.contour = !v.display.contour;
                v.display.criteria &= !v.display.contour;
            }
            if view(s).is_some_and(|v| v.display.contour) {
                choose_contour(s);
            }
        }
        Action::ToggleCriteria => {
            let on = view(s).is_some_and(|v| {
                v.display.criteria = !v.display.criteria;
                v.display.contour &= !v.display.criteria;
                v.display.criteria
            });
            if on {
                choose_vector(s);
                crate::post::report::log(s, true, false, false);
            }
        }
        Action::ToggleVectors => {
            if let Some(v) = view(s) {
                v.display.vectors = !v.display.vectors;
            }
            crate::post::report::log(s, false, true, false);
        }
        Action::ToggleFreebody => {
            if view(s).is_some_and(|v| v.display.freebody.is_some()) {
                if let Some(v) = view(s) {
                    v.display.freebody = None;
                }
            } else {
                match crate::post::report::chosen(s) {
                    Ok(fb) => {
                        if let Some(v) = view(s) {
                            v.display.freebody = Some(fb);
                        }
                        crate::post::report::log(s, false, false, true);
                    }
                    Err(why) => s.log.warn(why),
                }
            }
        }
        Action::ToggleMarkers => {
            s.settings.post.show_markers = !s.settings.post.show_markers;
            s.save_settings();
        }
        Action::ToggleAnimate => {
            if let Some(v) = view(s) {
                if v.player.active() {
                    v.stop_animation();
                } else {
                    v.animate(Mode::Single);
                }
            }
            if view(s).is_some_and(|v| v.player.active()) {
                choose_deform(s);
                if view(s).is_some_and(|v| v.display.contour) {
                    choose_contour(s);
                }
            }
        }
        Action::StepFrame(by) => {
            let post = s.settings.post.clone();
            let i = s.active_view.min(s.views.len().saturating_sub(1));
            if let Some(v) = s.views.get_mut(i) {
                let len = v.viewport.frame_count(&s.doc.results, &post);
                v.viewport.player.step(by, len);
            }
        }
        Action::NextSet if count > 0 => show_set(s, current % count + 1),
        Action::PreviousSet if count > 0 => show_set(s, (current + count - 2) % count + 1),
        Action::NextSet | Action::PreviousSet => {}
        Action::ShowSet(id) => show_set(s, id),
        Action::ShowVector(name) => {
            if let Some(v) = view(s) {
                if v.display.vector.as_ref() != Some(&name) {
                    v.display.range = Range::Auto;
                }
                v.display.vector = Some(name);
                v.display.contour = true;
                v.display.criteria = false;
            }
        }
        Action::Summary => {
            let format = s.settings.post.value_format;
            match current_set(s).map(|(id, set)| summary::text(id, set, format)) {
                Some(lines) => {
                    for line in lines {
                        s.log.push(Level::Info, line);
                    }
                    s.settings.layout.activate(Pane::Messages);
                }
                None => s.log.warn("There are no results to summarise."),
            }
        }
        Action::CopyResults => {
            let text = super::data_table::results_text(s, '\t');
            match text {
                Some(t) => s.clipboard = Some(t),
                None => s.log.warn("There are no results to copy."),
            }
        }
        Action::SaveResultsCsv => {
            let dialog = crate::filedialog::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_file_name("results.csv");
            if let Some(path) = dialog.save_file() {
                run(s, Action::SaveResultsCsvPath(path));
            }
        }
        Action::SaveResultsCsvPath(path) => {
            let separator = s.settings.post.csv_separator.char();
            match super::data_table::results_text(s, separator) {
                Some(text) => match crate::safeio::write_atomic(&path, text.as_bytes()) {
                    Ok(()) => {
                        crate::script::record::table_saved(s, &path);
                        s.log.info(format!("Results saved to {}", path.display()));
                    }
                    Err(e) => s
                        .log
                        .error(format!("Cannot save results to {}: {e}", path.display())),
                },
                None => s.log.warn("There are no results to save."),
            }
        }
    }
}

/// Every contoured vector, under its group heading.
pub fn vector_menu(ui: &mut egui::Ui, set: &ResultSet, chosen: &mut Option<String>) {
    for (group, list) in vectors::grouped(set) {
        ui.weak(group);
        for i in list {
            if let Some(v) = set.vectors.get(i) {
                let on = chosen.as_deref() == Some(v.name.as_str());
                if ui.selectable_label(on, &v.name).clicked() {
                    *chosen = Some(v.name.clone());
                }
            }
        }
    }
}

fn choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    all: &[T],
    name: impl Fn(T) -> &'static str,
) {
    row(ui, label, |ui| {
        combo(ui, label, name(*value).into(), |ui| {
            for &x in all {
                ui.selectable_value(value, x, name(x));
            }
        });
    });
}

fn tick(ui: &mut egui::Ui, label: &str, value: &mut bool) {
    row(ui, label, |ui| {
        let r = crate::theme::checkbox(ui, value, "");
        let on = *value;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    });
}

/// A number held in single precision.
fn single(ui: &mut egui::Ui, label: &str, value: &mut f32) {
    row(ui, label, |ui| {
        let speed = (value.abs() * 0.005).max(0.001);
        let drag = crate::numbers::drag(ui, value)
            .speed(speed)
            .update_while_editing(false);
        ui.add_sized(
            [
                ui.available_width().min(240.0),
                ui.spacing().interact_size.y,
            ],
            drag,
        );
    });
}

fn whole(ui: &mut egui::Ui, label: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>) {
    row(ui, label, |ui| {
        ui.add(crate::numbers::drag(ui, value).speed(0.1).range(range));
    });
}

fn format_rows(ui: &mut egui::Ui, label: &str, f: &mut NumberFormat) {
    choose(ui, label, &mut f.style, &Style::ALL, Style::label);
    row(ui, "Digits", |ui| {
        ui.push_id(label, |ui| {
            ui.add(
                crate::numbers::drag(ui, &mut f.digits)
                    .speed(0.05)
                    .range(0..=MOST_DIGITS),
            )
        });
    });
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, hint: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), hint));
    if r.hovered() {
        ui.painter().rect_filled(
            rect,
            crate::theme::radii(ui.ctx()).md,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    crate::icons::paint(ui.painter(), rect.shrink(3.0), icon, ui.is_enabled());
    r.on_hover_text(hint).clicked()
}

struct Shown<'a> {
    set: &'a ResultSet,
    /// Output sets as (id, title).
    sets: &'a [(u32, String)],
}

fn deform_section(ui: &mut egui::Ui, v: &mut Viewport, view: &mut ViewConfig, shown: &Shown<'_>) {
    category(ui, "Deform");
    let mut deform = v.display.deform;
    tick(ui, "Deformed shape", &mut deform);
    if deform != v.display.deform {
        if v.player.active() {
            v.stop_animation();
        }
        v.display.deform = deform;
    }
    let triples = vectors::triples(shown.set);
    let chosen = v.display.deform_vector.clone();
    let now = match &chosen {
        None => "Total Translation".to_string(),
        Some(c) => triples
            .iter()
            .find(|t| &t.names == c)
            .map_or_else(|| c.join(", "), |t| t.label.clone()),
    };
    row(ui, "Vector", |ui| {
        combo(ui, "deform-vector", now, |ui| {
            if ui
                .selectable_label(chosen.is_none(), "Total Translation")
                .clicked()
            {
                v.display.deform_vector = None;
            }
            for t in &triples {
                if t.names != vectors::translation_names()
                    && ui
                        .selectable_label(chosen.as_ref() == Some(&t.names), &t.label)
                        .clicked()
                {
                    v.display.deform_vector = Some(t.names.clone());
                }
            }
        });
    });
    if geometry::deforming_set(shown.set, &v.display).is_none() {
        row(ui, "", |ui| {
            ui.weak("Not in this output set.");
        });
    }
    let auto = v.display.deform_scale == DeformScale::Auto;
    row(ui, "Scale", |ui| {
        combo(
            ui,
            "deform-scale",
            if auto {
                "Percent of model"
            } else {
                "Actual factor"
            }
            .into(),
            |ui| {
                if ui.selectable_label(auto, "Percent of model").clicked() {
                    v.display.deform_scale = DeformScale::Auto;
                }
                if ui.selectable_label(!auto, "Actual factor").clicked() && auto {
                    v.display.deform_scale = DeformScale::Factor(1.0);
                }
            },
        );
    });
    match &mut v.display.deform_scale {
        DeformScale::Auto => {
            row(ui, "Percent", |ui| {
                let speed = (view.deform_fraction.abs() * 0.005).max(0.000_01);
                let drag = crate::numbers::percent(ui, &mut view.deform_fraction)
                    .speed(speed)
                    .range(0.0..=10.0)
                    .clamp_existing_to_range(false)
                    .update_while_editing(false);
                ui.add_sized(
                    [
                        ui.available_width().min(240.0),
                        ui.spacing().interact_size.y,
                    ],
                    drag,
                );
            });
        }
        DeformScale::Factor(f) => single(ui, "Factor", f),
    }
    tick(ui, "Undeformed outline", &mut view.show_undeformed);
}

fn decimal(ui: &mut egui::Ui, label: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>) {
    row(ui, label, |ui| {
        ui.add(crate::numbers::drag(ui, value).speed(0.005).range(range));
    });
}

fn count(ui: &mut egui::Ui, label: &str, value: &mut usize) {
    row(ui, label, |ui| {
        ui.add(crate::numbers::drag(ui, value).speed(5.0));
    });
}

fn swatch(ui: &mut egui::Ui, label: &str, color: &mut [u8; 3]) {
    row(ui, label, |ui| {
        ui.color_edit_button_srgb(color)
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    });
}

fn criteria_section(
    ui: &mut egui::Ui,
    v: &Viewport,
    post: &mut PostSettings,
    action: &mut Option<Action>,
) {
    category(ui, "Criteria");
    let mut on = v.display.criteria;
    tick(ui, "Criteria plot", &mut on);
    if on != v.display.criteria {
        *action = Some(Action::ToggleCriteria);
    }
    choose(
        ui,
        "Fails",
        &mut post.criteria_condition,
        &Condition::ALL,
        Condition::label,
    );
    if post.criteria_condition != Condition::Above {
        number(ui, "Lower limit", &mut post.criteria_lower);
    }
    if post.criteria_condition != Condition::Below {
        number(ui, "Upper limit", &mut post.criteria_upper);
    }
    tick(ui, "Show failing only", &mut post.criteria_failing_only);
    tick(ui, "Value labels", &mut post.criteria_labels);
    count(ui, "Most labels", &mut post.criteria_max_labels);
    swatch(ui, "Fail colour", &mut post.criteria_fail_color);
    swatch(ui, "Pass colour", &mut post.criteria_pass_color);
}

fn vector_section(
    ui: &mut egui::Ui,
    v: &Viewport,
    post: &mut PostSettings,
    action: &mut Option<Action>,
) {
    category(ui, "Vector Plot");
    let mut on = v.display.vectors;
    tick(ui, "Vector arrows", &mut on);
    if on != v.display.vectors {
        *action = Some(Action::ToggleVectors);
    }
    choose(
        ui,
        "Quantity",
        &mut post.vector_quantity,
        &VectorKind::ALL,
        VectorKind::label,
    );
    if post.vector_quantity == VectorKind::Principal {
        choose(
            ui,
            "Face",
            &mut post.vector_face,
            &ShellFace::ALL,
            ShellFace::label,
        );
        swatch(ui, "Tension", &mut post.tension_color);
        swatch(ui, "Compression", &mut post.compression_color);
    }
    decimal(ui, "Arrow scale", &mut post.vector_scale, 0.001..=2.0);
    decimal(ui, "Arrow width", &mut post.vector_width, 0.5..=12.0);
    tick(ui, "Size labels", &mut post.vector_labels);
    count(ui, "Most arrows", &mut post.vector_max_arrows);
}

fn freebody_section(
    ui: &mut egui::Ui,
    v: &Viewport,
    post: &mut PostSettings,
    action: &mut Option<Action>,
) {
    category(ui, "Freebody");
    let mut on = v.display.freebody.is_some();
    tick(ui, "Freebody display", &mut on);
    if on != v.display.freebody.is_some() {
        *action = Some(Action::ToggleFreebody);
    }
    row(ui, "Of", |ui| {
        let text = match &v.display.freebody {
            Some(fb) if fb.nodes.is_empty() => {
                format!("{} elements, summed at the cut", fb.elements.len())
            }
            Some(fb) => format!(
                "{} elements, summed at {} chosen grid(s)",
                fb.elements.len(),
                fb.nodes.len()
            ),
            None => "the selected elements or group".to_string(),
        };
        ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
    });
    tick(ui, "Moment about the cut", &mut post.freebody_auto_point);
    if !post.freebody_auto_point {
        vector(ui, "Point", &mut post.freebody_point);
    }
    tick(ui, "Moment arrows", &mut post.freebody_moments);
    tick(ui, "Force labels", &mut post.freebody_labels);
    swatch(ui, "Force colour", &mut post.freebody_force_color);
    swatch(ui, "Moment colour", &mut post.freebody_moment_color);
}

fn contour_section(
    ui: &mut egui::Ui,
    v: &mut Viewport,
    view: &mut ViewConfig,
    post: &mut PostSettings,
    shown: &Shown<'_>,
    range_now: Option<(f64, f64)>,
) {
    category(ui, "Contour");
    tick(ui, "Contour", &mut v.display.contour);
    let mut vector = v
        .display
        .vector
        .clone()
        .or_else(|| shown.set.vectors.first().map(|x| x.name.clone()));
    let before = vector.clone();
    row(ui, "Vector", |ui| {
        let now = vector.clone().unwrap_or_else(|| "None".into());
        combo(ui, "contour-vector", now, |ui| {
            vector_menu(ui, shown.set, &mut vector)
        });
    });
    if vector != before {
        v.display.vector.clone_from(&vector);
        v.display.range = Range::Auto;
    }
    let element = vector
        .as_deref()
        .and_then(|n| shown.set.vector(n))
        .map(|x| x.location);
    if element == Some(sf_model::Location::Element) {
        tick(ui, "Convert to nodes", &mut view.contour_average);
        if view.contour_average {
            let all = ConversionChoice::ALL;
            choose(
                ui,
                "Conversion",
                &mut view.contour_conversion,
                all,
                ConversionChoice::label,
            );
            choose(
                ui,
                "Keep apart at",
                &mut view.contour_split,
                SplitChoice::ALL,
                SplitChoice::label,
            );
        }
        if view.contour_average {
            tick(ui, "Common direction", &mut view.contour_common_axes);
        }
        let corners = vector
            .as_deref()
            .is_some_and(|n| !averaging::corners_of(shown.set, n).is_empty());
        if corners {
            tick(ui, "Corner values", &mut view.contour_corners);
        } else {
            row(ui, "", |ui| {
                let text = egui::RichText::new("Centre values: this set has no corner values.");
                ui.add(egui::Label::new(text.weak()).wrap());
            });
        }
    } else if vector
        .as_deref()
        .is_some_and(|n| shown.set.vector(n).is_none())
    {
        row(ui, "", |ui| {
            ui.weak("Not in this output set.");
        });
    }
    let mut banded = view.contour_levels > 0;
    row(ui, "Levels", |ui| {
        combo(
            ui,
            "level-mode",
            if banded { "Bands" } else { "Continuous" }.into(),
            |ui| {
                ui.selectable_value(&mut banded, false, "Continuous");
                ui.selectable_value(&mut banded, true, "Bands");
            },
        );
    });
    if banded != (view.contour_levels > 0) {
        view.contour_levels = if banded {
            ViewConfig::default().contour_levels.max(2)
        } else {
            0
        };
    }
    if view.contour_levels > 0 {
        whole(ui, "Number of bands", &mut view.contour_levels, 2..=64);
    }
    let auto = v.display.range == Range::Auto;
    row(ui, "Range", |ui| {
        combo(
            ui,
            "range",
            if auto { "Automatic" } else { "Manual" }.into(),
            |ui| {
                if ui.selectable_label(auto, "Automatic").clicked() {
                    v.display.range = Range::Auto;
                }
                if ui.selectable_label(!auto, "Manual").clicked() && auto {
                    let (lo, hi) = range_now.unwrap_or((0.0, 1.0));
                    v.display.range = Range::Manual(lo, hi);
                }
            },
        );
    });
    if let Range::Manual(lo, hi) = &mut v.display.range {
        number(ui, "Minimum", lo);
        number(ui, "Maximum", hi);
    }
    choose(
        ui,
        "Colour map",
        &mut view.contour_map,
        MapChoice::ALL,
        MapChoice::label,
    );
    tick(ui, "Reverse colours", &mut view.contour_reversed);
    tick(ui, "Legend", &mut view.show_legend);
    single(ui, "Legend bar width", &mut view.legend_width);
    single(ui, "Legend height", &mut view.legend_height);
    format_rows(ui, "Legend numbers", &mut post.legend_format);
    tick(ui, "Min / max markers", &mut post.show_markers);
    text(ui, "Marker label", &mut post.marker_label);
    tick(ui, "Query on click", &mut post.query_on_click);
}

fn animation_section(
    ui: &mut egui::Ui,
    v: &mut Viewport,
    post: &mut PostSettings,
    shown: &Shown<'_>,
    results: &sf_model::Results,
    action: &mut Option<Action>,
) {
    category(ui, "Animate");
    let len = v.frame_count(results, post);
    let mut mode = v.player.mode;
    row(ui, "", |ui| {
        let playing = v.player.active() && v.player.playing;
        if playing {
            if icon_button(ui, Icon::Pause, "Pause") {
                v.player.playing = false;
            }
        } else if icon_button(ui, Icon::Play, "Play") {
            if v.player.active() {
                v.player.playing = true;
            } else {
                v.animate(Mode::Single);
                mode = Mode::Single;
            }
        }
        ui.add_enabled_ui(v.player.active(), |ui| {
            if icon_button(ui, Icon::StepBack, "Previous frame") {
                *action = Some(Action::StepFrame(-1));
            }
            if icon_button(ui, Icon::StepForward, "Next frame") {
                *action = Some(Action::StepFrame(1));
            }
            if ui.button("Stop").clicked() {
                v.stop_animation();
                mode = Mode::Off;
            }
        });
    });
    let name = |m: Mode| match m {
        Mode::Off => "Off",
        Mode::Single => "One set, oscillating",
        Mode::Sets => "Across output sets",
    };
    let before = mode;
    let modes: &[Mode] = if shown.sets.len() > 1 {
        &[Mode::Off, Mode::Single, Mode::Sets]
    } else {
        &[Mode::Off, Mode::Single]
    };
    choose(ui, "Animation", &mut mode, modes, name);
    if mode != before {
        v.animate(mode);
    }
    if v.player.active() {
        fixed(ui, "Frame", format!("{} of {len}", v.player.frame + 1));
    }
    whole(ui, "Frames per cycle", &mut post.animation_frames, 2..=360);
    single(ui, "Frames per second", &mut post.animation_fps);
    choose(
        ui,
        "Static sets swing",
        &mut post.static_swing,
        &Swing::ALL,
        Swing::label,
    );
    choose(
        ui,
        "Mode shapes swing",
        &mut post.mode_swing,
        &Swing::ALL,
        Swing::label,
    );
    tick(ui, "One scale for all sets", &mut post.common_scale);
    tick(ui, "One range for all sets", &mut post.common_range);
}

/// Puts the post-processing settings back to their defaults.
pub fn restore_defaults(s: &mut AppState) {
    s.settings.post = PostSettings::default();
    let d = ViewConfig::default();
    let v = &mut s.settings.graphics.view;
    v.contour_map = d.contour_map;
    v.contour_levels = d.contour_levels;
    v.contour_reversed = d.contour_reversed;
    v.contour_average = d.contour_average;
    v.contour_conversion = d.contour_conversion;
    v.contour_split = d.contour_split;
    v.contour_corners = d.contour_corners;
    v.contour_common_axes = d.contour_common_axes;
    v.deform_fraction = d.deform_fraction;
    v.show_undeformed = d.show_undeformed;
    v.show_legend = d.show_legend;
    v.legend_width = d.legend_width;
    v.legend_height = d.legend_height;
    if let Some(view) = view(s) {
        view.display.range = Range::Auto;
        view.display.deform_scale = DeformScale::Auto;
        view.display.deform_vector = None;
    }
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState) {
    if s.doc.results.sets.is_empty() {
        ui.add_space(space::M);
        ui.vertical_centered(|ui| {
            ui.weak("No results loaded.");
            ui.weak("Use File > Import > Analysis Results.");
        });
        return;
    }
    let chrome = s.settings.chrome.clone();
    configure(ui, chrome.property_label_width, chrome.row_tint);
    let sets: Vec<(u32, String)> = (1..)
        .zip(&s.doc.results.sets)
        .map(|(i, x)| (i, crate::entity::set_title(x, s.settings.post.value_format)))
        .collect();
    let Some((id, _)) = current_set(s) else {
        ui.weak("The chosen output set no longer exists.");
        if ui.button("Show the first set").clicked() {
            show_set(s, 1);
        }
        return;
    };
    let view_before = s.settings.graphics.view.clone();
    let post_before = s.settings.post.clone();
    let display_before = s
        .viewport_mut()
        .map(|v| crate::script::record::display_of(v));
    let mut action = None;
    egui::ScrollArea::vertical()
        .id_salt("post")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let i = s.active_view.min(s.views.len().saturating_sub(1));
            let range_now = s.views.get(i).and_then(|v| v.viewport.contour_range());
            let Some(viewport) = s.views.get_mut(i).map(|v| &mut v.viewport) else {
                return;
            };
            let Some(set) = s.doc.results.sets.get(id as usize - 1) else {
                return;
            };
            let shown = Shown { set, sets: &sets };
            let mut picked = id;
            grid(ui, "post-set", |ui| {
                category(ui, "Output Set");
                row(ui, "Set", |ui| {
                    id_picker(ui, "post-set-pick", &mut picked, shown.sets, "none")
                });
                row(ui, "", |ui| {
                    ui.add_enabled_ui(shown.sets.len() > 1, |ui| {
                        if icon_button(ui, Icon::PreviousSet, "Previous output set") {
                            action = Some(Action::PreviousSet);
                        }
                        if icon_button(ui, Icon::NextSet, "Next output set") {
                            action = Some(Action::NextSet);
                        }
                    });
                    if icon_button(ui, Icon::Summary, "Output summary") {
                        action = Some(Action::Summary);
                    }
                });
                // Sets of a time, load or frequency history: drag through them.
                let axis = crate::charting::axis_of(&s.doc.results);
                let here = axis.and_then(|a| Some((a, a.of(set)?)));
                if let Some((axis, value)) = here.filter(|_| shown.sets.len() > 1) {
                    row(ui, axis.label(), |ui| {
                        let last = shown.sets.len() as u32;
                        ui.add(crate::numbers::slider(ui, &mut picked, 1..=last).show_value(false));
                        ui.label(crate::entity::num(value));
                    });
                    row(ui, "", |ui| {
                        if ui.button("Chart...").clicked() {
                            s.solve.chart.open = true;
                        }
                    });
                }
            });
            if picked != id && picked != 0 {
                action = Some(Action::ShowSet(picked));
            }
            if let Some(p) = &set.provenance {
                grid(ui, "post-computed", |ui| {
                    category(ui, "Computed by");
                    for (label, value) in p.rows() {
                        row(ui, label, |ui| {
                            ui.add(egui::Label::new(&value).truncate())
                                .on_hover_text(&value);
                        });
                    }
                });
            }
            let view = &mut s.settings.graphics.view;
            let post = &mut s.settings.post;
            grid(ui, "post-deform", |ui| {
                deform_section(ui, viewport, view, &shown)
            });
            grid(ui, "post-contour", |ui| {
                contour_section(ui, viewport, view, post, &shown, range_now)
            });
            grid(ui, "post-criteria", |ui| {
                criteria_section(ui, viewport, post, &mut action)
            });
            grid(ui, "post-vectors", |ui| {
                vector_section(ui, viewport, post, &mut action)
            });
            grid(ui, "post-freebody", |ui| {
                freebody_section(ui, viewport, post, &mut action)
            });
            grid(ui, "post-animate", |ui| {
                animation_section(ui, viewport, post, &shown, &s.doc.results, &mut action)
            });
            grid(ui, "post-numbers", |ui| {
                category(ui, "Values and Tables");
                format_rows(ui, "Value numbers", &mut post.value_format);
                choose(
                    ui,
                    "CSV separator",
                    &mut post.csv_separator,
                    &Separator::ALL,
                    Separator::label,
                );
            });
            ui.add_space(space::S);
            if ui.button("Restore defaults").clicked() {
                restore_defaults(s);
            }
        });
    if s.settings.graphics.view != view_before || s.settings.post != post_before {
        s.settings.graphics.view.sanitise();
        s.settings.post.sanitise();
        let view = s.settings.graphics.view.clone();
        crate::script::record::preferences(s, "graphics.view", &view_before, &view);
        let post = s.settings.post.clone();
        crate::script::record::preferences(s, "post", &post_before, &post);
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("post-unsaved"), true));
    }
    // What the widgets set on the view itself; the buttons' actions are
    // recorded as commands, after it.
    let display_now = s
        .viewport_mut()
        .map(|v| crate::script::record::display_of(v));
    if let (Some(before), Some(now)) = (display_before, display_now) {
        let keys = crate::script::record::DISPLAY_KEYS;
        crate::script::record::options(s, "post.display", &keys, &before, &now);
    }
    if let Some(a) = action {
        crate::commands::dispatch(s, crate::commands::Command::Post(a));
    }
    // Written once the drag ends.
    let unsaved: bool = ui
        .data(|d| d.get_temp(egui::Id::unique("post-unsaved")))
        .unwrap_or(false);
    if unsaved && !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.remove::<bool>(egui::Id::unique("post-unsaved")));
        s.save_settings();
        crate::post::report::log(s, true, false, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn state() -> AppState {
        let mut s = AppState::new(Settings::default(), None);
        let model = crate::demo::model();
        let mut results = crate::demo::sample_results(&model);
        results.sets.push(results.sets[0].clone());
        let mut doc = crate::document::Document::new(model, 5);
        doc.results = results;
        doc.activate_defaults();
        s.set_document(doc);
        s
    }

    #[test]
    fn commands_step_through_sets_and_report() {
        let mut s = state();
        assert!(enabled(&s, &Action::NextSet));
        run(&mut s, Action::NextSet);
        assert_eq!(current_set(&s).map(|c| c.0), Some(2));
        run(&mut s, Action::NextSet);
        assert_eq!(current_set(&s).map(|c| c.0), Some(1));
        run(&mut s, Action::PreviousSet);
        assert_eq!(current_set(&s).map(|c| c.0), Some(2));
        run(&mut s, Action::ShowSet(99));
        assert_eq!(current_set(&s).map(|c| c.0), Some(2));
        run(&mut s, Action::Summary);
        assert!(s.log.entries.iter().any(|e| e.text.contains("max")));
        s.set_document(Default::default());
        for a in [
            Action::NextSet,
            Action::ToggleContour,
            Action::Summary,
            Action::CopyResults,
        ] {
            assert!(!enabled(&s, &a), "{a:?}");
            run(&mut s, a);
        }
    }
}
