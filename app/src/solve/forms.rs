//! The forms of the analysis types: the type list, steps and increments,
//! damping, frequencies, functions and initial conditions. Every number that
//! reaches a deck is shown here or left to the solver.

use crate::charting::{plot, table};
use crate::theme::space;
use eframe::egui::{self, RichText};
use sf_model::{
    Analysis, AnalysisKind, DampingForm, FrequencyDamping, Function, FunctionDomain, Id,
    ModalDamping, Model,
};
use sf_solve::{AnalysisType, Availability, SolverDef};
use std::collections::BTreeSet;

/// Why a type cannot be chosen for a solver.
pub fn refusal(t: AnalysisType, def: Option<&SolverDef>) -> Option<&'static str> {
    match t.availability(def?) {
        Availability::Available => None,
        Availability::NeedsOtherBuild(why) | Availability::NotOffered(why) => Some(why),
    }
}

/// Every analysis type: what the solver cannot run is greyed, with the reason.
pub fn type_list(ui: &mut egui::Ui, def: Option<&SolverDef>, a: &mut Analysis, reasons: bool) {
    let current = AnalysisType::of(a);
    for t in AnalysisType::ALL {
        let why = refusal(t, def);
        let on = t == current;
        let entry = egui::Button::selectable(on, t.label());
        let r = ui.add_enabled(why.is_none() || on, entry);
        if let Some(why) = why {
            if reasons {
                ui.indent(t.label(), |ui| {
                    ui.add(egui::Label::new(RichText::new(why).weak().small()).wrap());
                });
            }
            r.on_disabled_hover_text(why);
        } else if r.clicked() {
            t.apply(a);
        }
    }
}

fn number(ui: &mut egui::Ui, label: &str, v: &mut f64) {
    ui.label(label);
    let speed = v.abs().max(1e-3) * 0.01;
    ui.add(
        crate::numbers::drag(ui, v)
            .speed(speed)
            .max_decimals(9)
            .update_while_editing(false),
    );
    ui.end_row();
}

fn whole(ui: &mut egui::Ui, label: &str, v: &mut u32) {
    ui.label(label);
    ui.add(
        crate::numbers::drag(ui, v)
            .speed(0.1)
            .update_while_editing(false),
    );
    ui.end_row();
}

/// A value that is the solver's own unless ticked.
fn optional(ui: &mut egui::Ui, label: &str, v: &mut Option<f64>, start: f64, absent: &str) {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut on = v.is_some();
        if crate::theme::checkbox(ui, &mut on, "").changed() {
            *v = on.then_some(start);
        }
        match v {
            Some(x) => {
                let speed = x.abs().max(1e-3) * 0.01;
                ui.add(
                    crate::numbers::drag(ui, x)
                        .speed(speed)
                        .max_decimals(9)
                        .update_while_editing(false),
                );
            }
            None => {
                ui.weak(absent);
            }
        }
    });
    ui.end_row();
}

fn optional_whole(ui: &mut egui::Ui, label: &str, v: &mut Option<u32>, start: u32, absent: &str) {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut on = v.is_some();
        if crate::theme::checkbox(ui, &mut on, "").changed() {
            *v = on.then_some(start);
        }
        match v {
            Some(x) => {
                ui.add(crate::numbers::drag(ui, x).update_while_editing(false));
            }
            None => {
                ui.weak(absent);
            }
        }
    });
    ui.end_row();
}

fn grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([space::M, 4.0])
        .show(ui, add);
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(space::S);
    ui.strong(text);
}

/// The load sets the subcases name, combinations taken apart.
fn used_load_sets(model: &Model, a: &Analysis) -> BTreeSet<Id> {
    let mut out = BTreeSet::new();
    for s in &a.subcases {
        for id in [s.load_set, s.temperature_set].into_iter().flatten() {
            if model.load_sets.contains_key(&id) {
                out.insert(id);
            } else if let Some(c) = model.load_combinations.get(&id) {
                out.extend(c.terms.iter().map(|t| t.1));
            }
        }
    }
    out
}

fn load_functions(ui: &mut egui::Ui, model: &Model, a: &mut Analysis, domain: FunctionDomain) {
    let word = match domain {
        FunctionDomain::Time => "time",
        FunctionDomain::Frequency => "frequency",
        FunctionDomain::Temperature => "temperature",
    };
    title(ui, &format!("Loads against {word}"));
    let name = |id: Option<Id>| match id.and_then(|id| model.functions.get(&id)) {
        Some(f) => format!("{}..{}", f.id, f.title),
        None => match domain {
            FunctionDomain::Time => "constant (applied at once)".to_string(),
            FunctionDomain::Frequency | FunctionDomain::Temperature => "constant".to_string(),
        },
    };
    let sets = used_load_sets(model, a);
    if sets.is_empty() {
        ui.weak("The subcases name no load set.");
    }
    grid(ui, "am-functions-of-loads", |ui| {
        for set in sets {
            let title = crate::entity::shown_title(model, crate::entity::Kind::LoadSet, set);
            ui.label(format!("Load set {set} {title}"));
            let before = a.settings.load_functions.get(&set).copied();
            let mut chosen = before;
            egui::ComboBox::from_id_salt(("am-load-function", set))
                .width(200.0)
                .selected_text(name(chosen))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, name(None));
                    for f in model.functions.values().filter(|f| f.domain == domain) {
                        ui.selectable_value(&mut chosen, Some(f.id), name(Some(f.id)));
                    }
                });
            if chosen != before {
                match chosen {
                    Some(f) => a.settings.load_functions.insert(set, f),
                    None => a.settings.load_functions.remove(&set),
                };
            }
            ui.end_row();
        }
    });
    if !model.functions.values().any(|f| f.domain == domain) {
        ui.weak(format!("Make a function of {word} on the Functions tab."));
    }
}

/// Modal damping from a function of frequency, and how its values are given.
fn frequency_damping(ui: &mut egui::Ui, model: &Model, a: &mut Analysis) {
    let name = |id: Option<Id>| match id.and_then(|id| model.functions.get(&id)) {
        Some(f) => format!("{}..{}", f.id, f.title),
        None => "none".to_string(),
    };
    let before = a.settings.frequency_damping;
    let mut chosen = before.map(|d| d.function);
    let mut form = before.map(|d| d.form).unwrap_or_default();
    ui.label("Damping against frequency");
    egui::ComboBox::from_id_salt("am-frequency-damping")
        .width(200.0)
        .selected_text(name(chosen))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut chosen, None, name(None));
            for f in model
                .functions
                .values()
                .filter(|f| f.domain == FunctionDomain::Frequency)
            {
                ui.selectable_value(&mut chosen, Some(f.id), name(Some(f.id)));
            }
        });
    ui.end_row();
    if chosen.is_some() {
        let forms = [
            (DampingForm::Critical, "critical damping ratio"),
            (DampingForm::Q, "quality factor Q"),
            (DampingForm::Structural, "structural damping G"),
        ];
        ui.label("Its values are");
        egui::ComboBox::from_id_salt("am-damping-form")
            .width(200.0)
            .selected_text(forms.iter().find(|f| f.0 == form).map_or("", |f| f.1))
            .show_ui(ui, |ui| {
                for (value, text) in forms {
                    ui.selectable_value(&mut form, value, text);
                }
            });
        ui.end_row();
    }
    a.settings.frequency_damping = chosen.map(|function| FrequencyDamping { function, form });
}

/// The constants of radiation and the repeated solutions of a film
/// coefficient against temperature.
fn heat(ui: &mut egui::Ui, model: &Model, a: &mut Analysis, steady: bool) {
    title(ui, "Radiation");
    let units = model.units.clone();
    grid(ui, "am-radiation", |ui| {
        let s = &mut a.settings;
        optional(
            ui,
            "Absolute zero",
            &mut s.absolute_zero,
            -273.15,
            "not set",
        );
        let zero = s.absolute_zero.unwrap_or(-273.15);
        let fits = sf_solve::stefan_boltzmann_for(&units, zero);
        optional(
            ui,
            "Stefan-Boltzmann constant",
            &mut s.stefan_boltzmann,
            fits.unwrap_or(sf_solve::STEFAN_BOLTZMANN_SI),
            "not set",
        );
        if let Some(value) = fits {
            ui.label("");
            if ui.button("Use the values of the model units").clicked() {
                s.absolute_zero = Some(zero);
                s.stefan_boltzmann = Some(value);
            }
            ui.end_row();
        }
    });
    if sf_solve::stefan_boltzmann_for(&units, -273.15).is_none() {
        ui.weak("The model's units do not say which constant fits: give both values.");
    }
    if !steady {
        return;
    }
    title(ui, "Film coefficient against temperature");
    grid(ui, "am-film", |ui| {
        let s = &mut a.settings;
        optional_whole(
            ui,
            "Most solutions",
            &mut s.film_passes,
            sf_solve::DEFAULT_FILM_PASSES,
            &sf_solve::DEFAULT_FILM_PASSES.to_string(),
        );
        optional(
            ui,
            "Relative change to stop at",
            &mut s.film_tolerance,
            sf_solve::DEFAULT_FILM_TOLERANCE,
            &format!("{}", sf_solve::DEFAULT_FILM_TOLERANCE),
        );
    });
}

fn damping(ui: &mut egui::Ui, model: &Model, a: &mut Analysis, modal: bool) {
    title(ui, "Damping");
    grid(ui, "am-damping", |ui| {
        if modal {
            if let AnalysisKind::FrequencyResponse { damping, .. }
            | AnalysisKind::Transient { damping, .. } = &mut a.kind
            {
                number(ui, "Damping ratio of every mode", damping);
            }
            optional(
                ui,
                "Structural damping G",
                &mut a.settings.structural_damping,
                0.02,
                "none",
            );
            frequency_damping(ui, model, a);
        }
        ui.label("Rayleigh, C = alpha M + beta K");
        let mut on = a.settings.rayleigh.is_some();
        if crate::theme::checkbox(ui, &mut on, "use instead").changed() {
            a.settings.rayleigh = on.then_some([0.0, 0.0]);
        }
        ui.end_row();
        if let Some([alpha, beta]) = &mut a.settings.rayleigh {
            number(ui, "alpha (mass)", alpha);
            number(ui, "beta (stiffness)", beta);
        }
    });
    if !modal {
        ui.weak("A direct solution takes material damping: Rayleigh only.");
        return;
    }
    if a.settings.structural_damping.is_some() {
        ui.weak("G is solved as the ratio G/2 of every mode: exact at each resonance.");
    }
    let mut remove = None;
    for (i, d) in a.settings.damping_table.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label("Modes");
            ui.add(crate::numbers::drag(ui, &mut d.first_mode).range(1..=100_000));
            ui.label("to");
            ui.add(crate::numbers::drag(ui, &mut d.last_mode).range(1..=100_000));
            ui.label("ratio");
            ui.add(
                crate::numbers::drag(ui, &mut d.ratio)
                    .speed(0.001)
                    .max_decimals(6),
            );
            if ui.small_button("Remove").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        a.settings.damping_table.remove(i);
    }
    if ui.button("Add damping by mode range").clicked() {
        let first = a
            .settings
            .damping_table
            .last()
            .map_or(1, |d| d.last_mode.saturating_add(1));
        a.settings.damping_table.push(ModalDamping {
            first_mode: first,
            last_mode: first,
            ratio: 0.0,
        });
    }
}

/// What an analysis type takes beyond the numbers of its kind.
pub fn settings(ui: &mut egui::Ui, model: &Model, a: &mut Analysis) {
    use AnalysisType as T;
    let t = AnalysisType::of(a);
    let modal = matches!(t, T::FrequencyModal | T::TransientModal);
    match t {
        T::Static | T::ResponseSpectrum | T::ComplexModes => {}
        T::Modes | T::Buckling | T::PrestressedModes => {
            grid(ui, "am-eigen", |ui| match &mut a.kind {
                AnalysisKind::Modes {
                    count,
                    f_min,
                    f_max,
                    ..
                } => {
                    whole(ui, "Number of modes", count);
                    optional(ui, "Lowest frequency", f_min, 0.0, "not limited");
                    optional(ui, "Highest frequency", f_max, 1000.0, "not limited");
                }
                AnalysisKind::Buckling { count } => whole(ui, "Number of modes", count),
                _ => {}
            });
            if t == T::PrestressedModes {
                ui.weak(
                    "The loads of the subcase are solved first; their stress stiffens the modes.",
                );
            }
        }
        T::NonlinearStatic => {
            title(ui, "Steps and increments");
            grid(ui, "am-nonlinear", |ui| {
                if let AnalysisKind::NonlinearStatic {
                    large_displacement,
                    initial_increment,
                    max_increments,
                } = &mut a.kind
                {
                    ui.label("Large displacement");
                    crate::theme::checkbox(ui, large_displacement, "geometric nonlinearity");
                    ui.end_row();
                    number(ui, "First increment", initial_increment);
                    whole(ui, "Most increments", max_increments);
                }
                let s = &mut a.settings;
                optional(
                    ui,
                    "Step period (each subcase)",
                    &mut s.step_time,
                    1.0,
                    "1 (load factor)",
                );
                ui.label("Increment size");
                crate::theme::checkbox(
                    ui,
                    &mut s.fixed_increment,
                    "keep fixed (no automatic control)",
                );
                ui.end_row();
                optional(
                    ui,
                    "Smallest increment",
                    &mut s.min_increment,
                    1e-5,
                    "solver default",
                );
                optional(
                    ui,
                    "Largest increment",
                    &mut s.max_increment,
                    0.1,
                    "solver default",
                );
                optional_whole(
                    ui,
                    "Keep results every n-th",
                    &mut s.output_every,
                    1,
                    "every one",
                );
            });
            title(ui, "Convergence");
            grid(ui, "am-convergence", |ui| {
                let s = &mut a.settings;
                optional(
                    ui,
                    "Residual force tolerance",
                    &mut s.residual_tolerance,
                    0.005,
                    "solver default",
                );
                optional(
                    ui,
                    "Correction tolerance",
                    &mut s.correction_tolerance,
                    0.01,
                    "solver default",
                );
            });
            ui.weak(
                "Plasticity comes from the stress against plastic strain table of the material.",
            );
        }
        T::SteadyHeat => {
            ui.weak("Fixed temperatures are nodal temperatures of the load set, or constraints on degree of freedom 1.");
            heat(ui, model, a, true);
        }
        T::TransientHeat => {
            title(ui, "Time");
            grid(ui, "am-heat-time", |ui| {
                if let AnalysisKind::TransientHeat { time_step, steps } = &mut a.kind {
                    number(ui, "Time step", time_step);
                    whole(ui, "Steps", steps);
                }
                let s = &mut a.settings;
                optional(
                    ui,
                    "Largest increment",
                    &mut s.max_increment,
                    1.0,
                    "fixed step",
                );
                optional_whole(
                    ui,
                    "Keep results every n-th",
                    &mut s.output_every,
                    1,
                    "every one",
                );
                optional(
                    ui,
                    "Initial temperature",
                    &mut s.initial_temperature,
                    0.0,
                    "material reference / 0",
                );
            });
            load_functions(ui, model, a, FunctionDomain::Time);
            heat(ui, model, a, false);
        }
        T::FrequencyModal | T::FrequencyDirect => {
            title(ui, "Frequencies");
            grid(ui, "am-frequency", |ui| {
                if let AnalysisKind::FrequencyResponse {
                    f_start,
                    f_end,
                    steps,
                    ..
                } = &mut a.kind
                {
                    number(ui, "Start frequency", f_start);
                    number(ui, "End frequency", f_end);
                    whole(ui, "Points per interval between modes", steps);
                }
                let s = &mut a.settings;
                optional_whole(
                    ui,
                    "Modes retained",
                    &mut s.modes,
                    sf_solve::DEFAULT_RETAINED_MODES,
                    "20",
                );
                optional(
                    ui,
                    "Clustering at the modes",
                    &mut s.frequency_bias,
                    3.0,
                    "solver default",
                );
            });
            if !a.settings.frequencies.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "Solved at {} listed frequencies instead.",
                        a.settings.frequencies.len()
                    ));
                    if ui.small_button("Clear the list").clicked() {
                        a.settings.frequencies.clear();
                    }
                });
            }
            damping(ui, model, a, modal);
            load_functions(ui, model, a, FunctionDomain::Frequency);
        }
        T::TransientModal | T::TransientDirect => {
            title(ui, "Time");
            grid(ui, "am-time", |ui| {
                if let AnalysisKind::Transient {
                    time_step, steps, ..
                } = &mut a.kind
                {
                    number(ui, "Time step", time_step);
                    whole(ui, "Steps", steps);
                }
                let s = &mut a.settings;
                optional_whole(
                    ui,
                    "Keep results every n-th",
                    &mut s.output_every,
                    1,
                    "every one",
                );
                if modal {
                    optional_whole(
                        ui,
                        "Modes retained",
                        &mut s.modes,
                        sf_solve::DEFAULT_RETAINED_MODES,
                        "20",
                    );
                } else {
                    optional(
                        ui,
                        "Largest increment",
                        &mut s.max_increment,
                        1e-3,
                        "fixed step",
                    );
                }
                ui.label("Plasticity");
                crate::theme::checkbox(ui, &mut s.plasticity, "follow the yield curves")
                    .on_hover_text(
                        "Off, a transient analysis is linear. On, the materials yield along \
                         their curves: OpenRadioss only.",
                    );
                ui.end_row();
                ui.label("Initial velocity");
                ui.horizontal(|ui| {
                    let mut on = s.initial_velocity.is_some();
                    if crate::theme::checkbox(ui, &mut on, "").changed() {
                        s.initial_velocity = on.then_some([0.0; 3]);
                    }
                    match &mut s.initial_velocity {
                        Some(v) => {
                            for x in v {
                                ui.add(crate::numbers::drag(ui, x).max_decimals(9));
                            }
                        }
                        None => {
                            ui.weak("at rest");
                        }
                    }
                });
                ui.end_row();
            });
            damping(ui, model, a, modal);
            load_functions(ui, model, a, FunctionDomain::Time);
        }
    }
    if matches!(t, T::SteadyHeat | T::TransientHeat) {
        ui.add_space(space::XS);
        ui.add(egui::Label::new(RichText::new("Units: no conversion is made. With N, mm, t, s give conductivity in mW/(mm K), specific heat in mm²/(s² K), film coefficient in mW/(mm² K), heat flux in mW/mm², power in mW (steel: k 45, cp 4.6e8).").weak().small()).wrap());
    }
}

/// The button that fills a function from a file of value pairs, and what went
/// wrong with the last file.
fn read_csv(ui: &mut egui::Ui, f: &mut Function) {
    let id = ui.make_persistent_id(("function-file", f.id));
    if ui.button("Read a CSV file...").clicked() {
        let chosen = crate::filedialog::FileDialog::new()
            .add_filter("Value pairs", &["csv", "txt"])
            .pick_file();
        if let Some(path) = chosen {
            let read = std::fs::read_to_string(&path)
                .map_err(|e| format!("{}: {e}", path.display()))
                .and_then(|text| table::parse_file(&text));
            let why = match read {
                Ok(points) => {
                    f.points = points;
                    String::new()
                }
                Err(why) => why,
            };
            ui.data_mut(|d| d.insert_temp(id, why));
        }
    }
    let why = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    if !why.is_empty() {
        ui.colored_label(ui.visuals().warn_fg_color, why);
    }
}

/// The function editor: list, points and a plot.
pub fn functions(
    ui: &mut egui::Ui,
    functions: &mut std::collections::BTreeMap<Id, Function>,
    selected: &mut Option<Id>,
) {
    ui.horizontal(|ui| {
        let mut new = None;
        if ui.button("New function of time").clicked() {
            new = Some(FunctionDomain::Time);
        }
        if ui.button("New function of frequency").clicked() {
            new = Some(FunctionDomain::Frequency);
        }
        if ui.button("New function of temperature").clicked() {
            new = Some(FunctionDomain::Temperature);
        }
        if let Some(domain) = new {
            let id = functions
                .keys()
                .next_back()
                .map_or(1, |i| i.saturating_add(1));
            functions.entry(id).or_insert_with(|| Function {
                id,
                title: format!("Function {id}"),
                domain,
                points: vec![[0.0, 0.0], [1.0, 1.0]],
                ..Function::default()
            });
            *selected = Some(id);
        }
    });
    if selected.is_none_or(|id| !functions.contains_key(&id)) {
        *selected = functions.keys().next().copied();
    }
    ui.horizontal_wrapped(|ui| {
        for f in functions.values() {
            ui.selectable_value(selected, Some(f.id), format!("{}..{}", f.id, f.title));
        }
    });
    let Some(id) = *selected else {
        ui.weak("No functions. A load follows a function once it is chosen on the Setup tab.");
        return;
    };
    let mut remove = false;
    if let Some(f) = functions.get_mut(&id) {
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Title");
            ui.text_edit_singleline(&mut f.title);
            ui.label("Against");
            ui.selectable_value(&mut f.domain, FunctionDomain::Time, "time");
            ui.selectable_value(&mut f.domain, FunctionDomain::Frequency, "frequency");
            ui.selectable_value(&mut f.domain, FunctionDomain::Temperature, "temperature");
            remove = ui.button("Delete").clicked();
        });
        let against = match f.domain {
            FunctionDomain::Time => "Time",
            FunctionDomain::Frequency => "Frequency",
            FunctionDomain::Temperature => "Temperature",
        };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(format!("{against}, factor (one pair to a line)"));
                table::editor(ui, ("function", id), &mut f.points);
                ui.horizontal(|ui| {
                    ui.label("Logarithmic");
                    crate::theme::checkbox(ui, &mut f.x_log, against);
                    crate::theme::checkbox(ui, &mut f.y_log, "factor");
                });
                read_csv(ui, f);
                if f.points.windows(2).any(|w| w[1][0] < w[0][0]) {
                    ui.colored_label(ui.visuals().warn_fg_color, "The first column must rise.");
                }
                ui.weak("Straight between points on the axes chosen, held constant outside.");
            });
            let series = [plot::Series {
                name: f.title.clone(),
                points: f.linearised(16),
            }];
            let size = egui::vec2(ui.available_width().max(260.0), 260.0);
            plot::show(ui, &series, against, "Factor", size);
        });
    }
    if remove {
        functions.remove(&id);
    }
}
