//! Rows of the property grid.

use crate::entity::num;
use crate::theme::rgb;
use crate::theme::space;
use crate::theme::stroke;
use eframe::egui;
use sf_model::Dofs;

/// Where the property grid being drawn has got to.
#[derive(Clone, Copy, Default)]
struct GridState {
    label_width: f32,
    tint: bool,
    row: u32,
    collapsed: bool,
}

fn state_id() -> egui::Id {
    egui::Id::unique("property-grid")
}

fn state(ui: &egui::Ui) -> GridState {
    ui.data(|d| d.get_temp(state_id())).unwrap_or(GridState {
        label_width: 146.0,
        tint: true,
        row: 0,
        collapsed: false,
    })
}

fn set_state(ui: &egui::Ui, g: GridState) {
    ui.data_mut(|d| d.insert_temp(state_id(), g));
}

/// Sets the name column width and row tint for the grids that follow.
pub fn configure(ui: &egui::Ui, label_width: f32, tint: bool) {
    set_state(
        ui,
        GridState {
            label_width,
            tint,
            row: 0,
            collapsed: false,
        },
    );
}

pub fn grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    set_state(
        ui,
        GridState {
            row: 0,
            collapsed: false,
            ..state(ui)
        },
    );
    ui.push_id(id, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
    set_state(
        ui,
        GridState {
            collapsed: false,
            ..state(ui)
        },
    );
}

/// A collapsible header band; the rows after it belong to it.
pub fn category(ui: &mut egui::Ui, title: &str) {
    let p = crate::icons::palette(ui.ctx());
    let id = egui::Id::unique(("category", title));
    let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(true);
    let height = ui.spacing().interact_size.y + 1.0;
    let (rect, r) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    ui.ctx()
        .accesskit_node_builder(r.id, |node| node.set_expanded(open));
    if r.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    ui.painter()
        .rect_filled(rect, crate::theme::tokens::SQUARE, rgb(p.category));
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(stroke::THIN, rgb(p.gridline)),
    );
    let chevron = if open {
        crate::icons::Icon::ChevronDown
    } else {
        crate::icons::Icon::ChevronRight
    };
    let at = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        egui::Vec2::splat(12.0),
    );
    crate::icons::paint(ui.painter(), at, chevron, true);
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(
        egui::pos2(rect.left() + 21.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        font.clone(),
        rgb(p.text),
    );
    set_state(
        ui,
        GridState {
            row: 0,
            collapsed: !open,
            ..state(ui)
        },
    );
}

pub fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let mut g = state(ui);
    if g.collapsed {
        return;
    }
    let p = crate::icons::palette(ui.ctx());
    let ground = ui.painter().add(egui::Shape::Noop);
    let height = ui.spacing().interact_size.y + 4.0;
    let full = ui.available_width();
    let lw = g.label_width.min(full * 0.55);
    let left = ui.cursor().left();
    let done = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.set_min_height(height);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(lw, height), layout, |ui| {
            ui.set_min_width(lw);
            ui.add_space(space::M);
            ui.add(egui::Label::new(label).truncate());
        });
        ui.add_space(space::XXS);
        ui.horizontal(add);
    });
    let rect = done.response.rect;
    let rect = egui::Rect::from_x_y_ranges(left..=left + full, rect.y_range());
    if g.tint && g.row % 2 == 1 {
        ui.painter().set(
            ground,
            egui::Shape::rect_filled(rect, crate::theme::tokens::SQUARE, rgb(p.row_alt)),
        );
    }
    let line = egui::Stroke::new(stroke::THIN, rgb(p.gridline));
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 0.5, line);
    ui.painter().vline(left + lw + 1.5, rect.y_range(), line);
    g.row += 1;
    set_state(ui, g);
}

/// Width of a value box in the space that is left.
fn field(ui: &egui::Ui) -> f32 {
    (ui.available_width() - 8.0).clamp(90.0, 240.0)
}

pub fn fixed(ui: &mut egui::Ui, label: &str, value: String) {
    row(ui, label, |ui| {
        ui.add(egui::Label::new(value).selectable(true).truncate());
    });
}

pub fn text(ui: &mut egui::Ui, label: &str, value: &mut String) {
    row(ui, label, |ui| {
        let width = field(ui) - 8.0;
        ui.add(egui::TextEdit::singleline(value).desired_width(width));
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
        let width = field(ui);
        value(ui, v, width);
    });
}

/// A value that may be left out: a tick box gives it.
pub fn optional(ui: &mut egui::Ui, label: &str, v: &mut Option<f64>, start: f64, absent: &str) {
    row(ui, label, |ui| {
        let mut given = v.is_some();
        let box_response = crate::theme::checkbox(ui, &mut given, "");
        box_response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, given, format!("{label} given"))
        });
        if box_response.changed() {
            *v = given.then_some(start);
        }
        match v {
            Some(x) => {
                let width = field(ui);
                value(ui, x, width);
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
    egui::ComboBox::from_id_salt(id)
        .width(field(ui) - 8.0)
        .truncate()
        .selected_text(shown)
        .show_ui(ui, add);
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
pub fn optional_material(
    ui: &mut egui::Ui,
    label: &str,
    salt: &str,
    v: &mut Option<u32>,
    list: &[(u32, String)],
) {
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
        if crate::theme::checkbox(ui, &mut on, n.to_string()).changed() {
            d.0 ^= 1 << (n - 1);
        }
    }
}

/// An id typed as a number.
pub fn id_field(ui: &mut egui::Ui, v: &mut u32) {
    let drag = egui::DragValue::new(v)
        .speed(0.0)
        .update_while_editing(false);
    ui.add_sized([field(ui).min(120.0), ui.spacing().interact_size.y], drag);
}

/// A list of ids as text; `Some` once a different list has been entered.
pub fn id_list(
    ui: &mut egui::Ui,
    label: &str,
    current: &[u32],
) -> Option<Result<Vec<u32>, String>> {
    let mut out = None;
    row(ui, label, |ui| {
        let store = ui.scope_id().with(("ids", label));
        let written = super::idlist::format(current);
        let mut typed: String = ui
            .data(|d| d.get_temp(store))
            .unwrap_or_else(|| written.clone());
        let width = field(ui) - 8.0;
        let r = ui.add(egui::TextEdit::singleline(&mut typed).desired_width(width));
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(store, typed));
        } else {
            ui.data_mut(|d| d.remove::<String>(store));
            if r.lost_focus() && typed != written {
                out = Some(super::idlist::parse(&typed));
            }
        }
    });
    out
}

/// A button in the value column.
pub fn button(ui: &mut egui::Ui, label: &str, text: &str) -> bool {
    let mut clicked = false;
    row(ui, label, |ui| clicked = ui.button(text).clicked());
    clicked
}
