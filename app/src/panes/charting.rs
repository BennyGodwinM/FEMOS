//! The Charting window: values at nodes or elements against time, load factor,
//! frequency or mode, their CSV form, and output sets of a complex result at
//! phase angles.

use crate::charting::{self, plot, Axis};
use crate::state::AppState;
use eframe::egui;
use sf_model::results::names;
use sf_model::{Id, ResultKind};

/// How the two parts of a complex result are drawn.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Complex {
    #[default]
    MagnitudePhase,
    RealImaginary,
}

pub struct State {
    pub open: bool,
    pub vector: String,
    /// Node or element ids, separated by commas or spaces.
    pub ids: String,
    pub complex: Complex,
    /// Sets made by one turn of the phase angle.
    pub phases: u32,
}

impl Default for State {
    fn default() -> Self {
        State {
            open: false,
            vector: String::new(),
            ids: String::new(),
            complex: Complex::default(),
            phases: 16,
        }
    }
}

fn ids_of(text: &str) -> Vec<Id> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|p| p.parse().ok())
        .collect()
}

/// The node with the largest value of a vector, to start a chart with.
fn busiest(s: &AppState, axis: Axis, vector: &str) -> Option<Id> {
    s.doc
        .results
        .sets
        .iter()
        .filter(|set| axis.of(set).is_some())
        .filter_map(|set| {
            let v = set.vector(vector)?;
            v.ids
                .iter()
                .zip(&v.values)
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .map(|(&id, &x)| (id, x.abs()))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|a| a.0)
}

/// The plots of the choice: title and series each.
fn charts(s: &AppState, axis: Axis) -> Vec<(String, Vec<plot::Series>)> {
    let c = &s.solve.chart;
    let results = &s.doc.results;
    let complex = axis == Axis::Frequency
        && results.sets.iter().any(|set| {
            set.vector(&format!("{}{}", c.vector, names::IMAGINARY))
                .is_some()
        });
    let parts: &[(&str, &str)] = match (complex, c.complex) {
        (false, _) => &[("", "")],
        (true, Complex::MagnitudePhase) => &[
            (names::MAGNITUDE, "magnitude"),
            (names::PHASE, "phase, degrees"),
        ],
        (true, Complex::RealImaginary) => &[("", "real"), (names::IMAGINARY, "imaginary")],
    };
    parts
        .iter()
        .map(|(suffix, word)| {
            let vector = format!("{}{suffix}", c.vector);
            let series = ids_of(&c.ids)
                .into_iter()
                .take(6)
                .map(|id| plot::Series {
                    name: format!("{vector} at {id}"),
                    points: charting::history(results, axis, &vector, id),
                })
                .collect();
            let title = if word.is_empty() {
                c.vector.clone()
            } else {
                format!("{}, {word}", c.vector)
            };
            (title, series)
        })
        .collect()
}

fn save_csv(s: &mut AppState, axis: Axis) {
    let series: Vec<plot::Series> = charts(s, axis).into_iter().flat_map(|c| c.1).collect();
    let Some(path) = crate::filedialog::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_file_name("history.csv")
        .save_file()
    else {
        return;
    };
    match crate::safeio::write_atomic(&path, charting::csv(axis, &series).as_bytes()) {
        Ok(()) => s
            .log
            .info(format!("Chart data written to {}.", path.display())),
        Err(e) => s.log.error(format!("Cannot write {}: {e}", path.display())),
    }
}

/// Adds the shown complex set at `phases` angles of one turn, for the
/// "Across output sets" animation or for contouring one angle.
pub fn expand_phases(s: &mut AppState) {
    let shown = crate::panes::postprocessing::current_set(s).map(|(_, set)| set);
    let complex = shown.filter(|set| matches!(set.kind, ResultKind::Frequency { .. }));
    let Some(set) = complex.cloned() else {
        s.log
            .warn("Show an output set of a frequency response first.");
        return;
    };
    let n = s.solve.chart.phases.clamp(4, 360);
    let sets = (0..n)
        .map(|i| set.at_phase(f64::from(i) * 360.0 / f64::from(n)))
        .collect();
    let first = s.doc.results.sets.len() + 1;
    s.doc.add_results(sf_model::Results { sets });
    s.doc.active.output_set = u32::try_from(first).ok();
    let i = s.active_view.min(s.views.len().saturating_sub(1));
    if let Some(v) = s.views.get_mut(i) {
        v.viewport.display.output_set = None;
        v.viewport.animate_sets_from(first - 1);
    }
    s.log.info(format!(
        "{n} output sets of \"{}\" at phase angles added from set {first}.",
        set.title
    ));
}

fn body(ui: &mut egui::Ui, s: &mut AppState) {
    let Some(axis) = charting::axis_of(&s.doc.results) else {
        ui.weak("No results to chart: run or import a transient, nonlinear or frequency analysis.");
        return;
    };
    let names = charting::vector_names(&s.doc.results, axis);
    if !names.contains(&s.solve.chart.vector) {
        let first = [names::T3, names::TEMPERATURE]
            .iter()
            .find(|n| names.iter().any(|v| v == *n))
            .map(|n| n.to_string());
        s.solve.chart.vector = first.or_else(|| names.first().cloned()).unwrap_or_default();
    }
    if ids_of(&s.solve.chart.ids).is_empty() {
        if let Some(id) = busiest(s, axis, &s.solve.chart.vector) {
            s.solve.chart.ids = id.to_string();
        }
    }
    let mut save = false;
    let mut expand = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("Vector");
        egui::ComboBox::from_id_salt("chart-vector")
            .width(220.0)
            .selected_text(s.solve.chart.vector.clone())
            .show_ui(ui, |ui| {
                for name in &names {
                    ui.selectable_value(&mut s.solve.chart.vector, name.clone(), name);
                }
            });
        ui.label("Nodes or elements");
        ui.add(egui::TextEdit::singleline(&mut s.solve.chart.ids).desired_width(110.0));
        ui.label(format!("against {}", axis.label()));
        if axis == Axis::Frequency {
            let c = &mut s.solve.chart.complex;
            ui.selectable_value(c, Complex::MagnitudePhase, "Magnitude and phase");
            ui.selectable_value(c, Complex::RealImaginary, "Real and imaginary");
        }
        save = ui.button("Save CSV...").clicked();
    });
    if axis == Axis::Frequency {
        ui.horizontal(|ui| {
            expand = ui.button("Make phase-angle output sets").clicked();
            ui.add(
                crate::numbers::drag(ui, &mut s.solve.chart.phases)
                    .range(4..=360)
                    .suffix(" angles"),
            );
            ui.weak("of the output set shown");
        });
    }
    let drawn = charts(s, axis);
    let count = drawn.len().max(1) as f32;
    let height = ((ui.available_height() - 6.0 * count) / count).max(140.0);
    for (title, series) in &drawn {
        let size = egui::vec2(ui.available_width(), height);
        plot::show(ui, series, axis.label(), title, size);
    }
    if save {
        save_csv(s, axis);
    }
    if expand {
        expand_phases(s);
    }
}

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    if !s.solve.chart.open {
        return;
    }
    let mut open = true;
    let screen = ctx.content_rect();
    let size = egui::vec2(
        (screen.width() * 0.55).clamp(520.0, 900.0),
        (screen.height() * 0.62).clamp(360.0, 640.0),
    );
    egui::Window::new("Charting")
        .open(&mut open)
        .default_size(size)
        .default_pos(screen.center() - size / 2.0)
        .min_size([480.0, 320.0])
        .collapsible(false)
        .show(ctx, |ui| {
            ui.set_min_size(ui.available_size());
            body(ui, s);
        });
    s.solve.chart.open = open;
}
