//! Rows of the property grid.

use crate::entity::num;
use eframe::egui;
use sf_model::Dofs;

const FIELD: f32 = 150.0;

pub fn grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).striped(true).spacing([10.0, 3.0]).min_col_width(100.0).show(ui, add);
}

pub fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(label);
    });
    ui.horizontal(add);
    ui.end_row();
}

pub fn fixed(ui: &mut egui::Ui, label: &str, value: String) {
    row(ui, label, |ui| {
        ui.add(egui::Label::new(value).selectable(true));
    });
}

pub fn text(ui: &mut egui::Ui, label: &str, value: &mut String) {
    row(ui, label, |ui| {
        ui.add(egui::TextEdit::singleline(value).desired_width(FIELD));
    });
}

/// A number box. Typing is applied on Enter or when focus leaves.
pub fn value(ui: &mut egui::Ui, v: &mut f64, width: f32) -> egui::Response {
    let speed = (v.abs() * 0.005).max(0.001);
    let drag = egui::DragValue::new(v)
        .speed(speed)
        .update_while_editing(false)
        .custom_formatter(|x, _| num(x))
        .custom_parser(|s| s.trim().parse::<f64>().ok().filter(|x| x.is_finite()));
    ui.add_sized([width, ui.spacing().interact_size.y], drag)
}

pub fn number(ui: &mut egui::Ui, label: &str, v: &mut f64) {
    row(ui, label, |ui| {
        value(ui, v, FIELD);
    });
}

/// A value that may be left out: a tick box gives it.
pub fn optional(ui: &mut egui::Ui, label: &str, v: &mut Option<f64>, start: f64, absent: &str) {
    row(ui, label, |ui| {
        let mut given = v.is_some();
        let box_response = ui.checkbox(&mut given, "");
        box_response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, given, format!("{label} given")));
        if box_response.changed() {
            *v = given.then_some(start);
        }
        match v {
            Some(x) => {
                value(ui, x, FIELD - 26.0);
            }
            None => {
                ui.weak(absent);
            }
        }
    });
}

pub fn vector(ui: &mut egui::Ui, label: &str, v: &mut [f64; 3]) {
    for (axis, x) in ["X", "Y", "Z"].iter().zip(v.iter_mut()) {
        number(ui, &format!("{label} {axis}"), x);
    }
}

pub fn several(ui: &mut egui::Ui, names: &[&str], values: &mut [f64]) {
    for (name, v) in names.iter().zip(values.iter_mut()) {
        number(ui, name, v);
    }
}

pub fn combo(ui: &mut egui::Ui, id: &str, shown: String, add: impl FnOnce(&mut egui::Ui)) {
    egui::ComboBox::from_id_salt(id).width(FIELD - 8.0).truncate().selected_text(shown).show_ui(ui, add);
}

fn name_of(list: &[(u32, String)], id: u32, zero: &str) -> String {
    if id == 0 {
        return zero.to_string();
    }
    match list.iter().find(|(i, _)| *i == id) {
        Some((_, t)) => format!("{id}..{t}"),
        None => format!("{id}  (missing)"),
    }
}

/// Picks an id from `list`; 0 is offered under the name `zero`.
pub fn id_picker(ui: &mut egui::Ui, salt: &str, v: &mut u32, list: &[(u32, String)], zero: &str) {
    combo(ui, salt, name_of(list, *v, zero), |ui| {
        ui.selectable_value(v, 0, zero);
        for (i, t) in list {
            ui.selectable_value(v, *i, format!("{i}..{t}"));
        }
    });
}

pub fn cs_picker(ui: &mut egui::Ui, salt: &str, v: &mut u32, list: &[(u32, String)]) {
    id_picker(ui, salt, v, list, "0..Basic rectangular");
}

pub fn material_picker(ui: &mut egui::Ui, salt: &str, v: &mut u32, list: &[(u32, String)]) {
    id_picker(ui, salt, v, list, "0..None");
}

/// A material that may be left out.
pub fn optional_material(ui: &mut egui::Ui, label: &str, salt: &str, v: &mut Option<u32>, list: &[(u32, String)]) {
    row(ui, label, |ui| {
        let mut id = v.unwrap_or(0);
        material_picker(ui, salt, &mut id, list);
        *v = (id != 0).then_some(id);
    });
}

pub fn dofs(ui: &mut egui::Ui, d: &mut Dofs) {
    ui.spacing_mut().item_spacing.x = 3.0;
    for n in 1..=6u8 {
        let mut on = d.has(n);
        if ui.checkbox(&mut on, n.to_string()).changed() {
            d.0 ^= 1 << (n - 1);
        }
    }
}
