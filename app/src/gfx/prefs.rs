//! Preferences > Graphics: every setting of the graphics window.

use super::config::*;
use crate::settings::Graphics;
use crate::theme::space;
use crate::theme::tokens::data;
use eframe::egui;

fn swatch(ui: &mut egui::Ui, label: &str, c: &mut [u8; 3]) {
    ui.horizontal(|ui| {
        ui.color_edit_button_srgb(c);
        ui.label(label);
    });
}

fn combo<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut T,
    all: &[T],
    label: fn(T) -> &'static str,
) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for v in all {
                ui.selectable_value(value, *v, label(*v));
            }
        });
}

fn number(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
) {
    ui.label(label);
    ui.add(crate::numbers::drag(ui, v).range(range).speed(speed));
    ui.end_row();
}

fn choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    all: &[T],
    name: fn(T) -> &'static str,
) {
    ui.label(label);
    combo(ui, label, value, all, name);
    ui.end_row();
}

fn grid(ui: &mut egui::Ui, id: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([space::L, 4.0])
        .show(ui, body);
}

fn display(ui: &mut egui::Ui, v: &mut ViewConfig) {
    ui.strong("Display");
    grid(ui, "display", |ui| {
        choose(
            ui,
            "Model style",
            &mut v.display_mode,
            DisplayMode::ALL,
            DisplayMode::label,
        );
        choose(
            ui,
            "Colour elements by",
            &mut v.color_by,
            ColorBy::ALL,
            ColorBy::label,
        );
        choose(
            ui,
            "Load / constraint sets",
            &mut v.symbol_sets,
            SymbolSets::ALL,
            SymbolSets::label,
        );
    });
    for (on, label) in [
        (&mut v.show_elements, "Elements"),
        (&mut v.show_nodes, "Nodes"),
        (&mut v.show_node_labels, "Node labels"),
        (&mut v.show_element_labels, "Element labels"),
        (&mut v.show_loads, "Loads"),
        (&mut v.load_values, "Load values"),
        (&mut v.show_constraints, "Constraints"),
        (&mut v.constraint_labels, "Constraint degrees of freedom"),
        (&mut v.show_coord_systems, "Coordinate system triads"),
        (&mut v.show_basic_triad, "Triad at the basic origin"),
        (&mut v.show_view_axes, "View axes in the corner"),
        (&mut v.show_title, "Model title"),
        (&mut v.free_edges_only, "Free edges only"),
        (&mut v.scale_arrows, "Scale load arrows by size"),
        (&mut v.labels_visible_only, "Label only what is visible"),
    ] {
        crate::theme::checkbox(ui, on, label);
    }
    grid(ui, "display-numbers", |ui| {
        number(ui, "Element shrink", &mut v.shrink, 0.0..=0.9, 0.01);
        number(ui, "Symbol size", &mut v.symbol_size, 0.005..=0.5, 0.002);
        number(ui, "Arrow head", &mut v.arrow_head, 0.05..=0.6, 0.01);
        number(
            ui,
            "Opacity of hidden symbols",
            &mut v.hidden_opacity,
            0.0..=1.0,
            0.01,
        );
        ui.label("Most labels on screen");
        ui.add(
            crate::numbers::drag(ui, &mut v.label_limit)
                .range(0..=100_000)
                .speed(10),
        );
        ui.end_row();
        number(ui, "Label size", &mut v.label_size, 6.0..=30.0, 0.1);
        number(ui, "View axes size", &mut v.axes_size, 10.0..=120.0, 0.5);
    });
}

fn sizes(ui: &mut egui::Ui, v: &mut ViewConfig) {
    ui.strong("Widths and sizes");
    grid(ui, "sizes", |ui| {
        number(ui, "Element edges", &mut v.edge_width, 0.5..=12.0, 0.05);
        number(ui, "Line elements", &mut v.line_width, 0.5..=12.0, 0.05);
        number(
            ui,
            "Rigid / interpolation",
            &mut v.connector_width,
            0.5..=12.0,
            0.05,
        );
        number(
            ui,
            "Load and constraint symbols",
            &mut v.symbol_width,
            0.5..=12.0,
            0.05,
        );
        number(
            ui,
            "Highlight outline",
            &mut v.highlight_width,
            0.5..=12.0,
            0.05,
        );
        number(ui, "Nodes", &mut v.node_size, 1.0..=30.0, 0.1);
        number(
            ui,
            "Selected nodes",
            &mut v.selected_node_size,
            1.0..=40.0,
            0.1,
        );
        number(ui, "Mass points", &mut v.mass_size, 1.0..=40.0, 0.1);
        number(
            ui,
            "Selected face tint",
            &mut v.highlight_fill,
            0.0..=1.0,
            0.01,
        );
    });
    ui.add_space(space::S);
    ui.strong("Lighting");
    grid(ui, "light", |ui| {
        number(ui, "Ambient", &mut v.ambient, 0.0..=1.0, 0.01);
        number(ui, "Directional", &mut v.diffuse, 0.0..=1.0, 0.01);
        number(
            ui,
            "On contour colours",
            &mut v.contour_lighting,
            0.0..=1.0,
            0.01,
        );
    });
    ui.add_space(space::S);
    ui.strong("Contour and deformation");
    grid(ui, "contour", |ui| {
        choose(
            ui,
            "Colour map",
            &mut v.contour_map,
            MapChoice::ALL,
            MapChoice::label,
        );
        ui.label("Colour bands (0 = smooth)");
        ui.add(crate::numbers::drag(ui, &mut v.contour_levels).range(0..=64));
        ui.end_row();
        number(ui, "Legend width", &mut v.legend_width, 6.0..=60.0, 0.2);
        number(ui, "Legend height", &mut v.legend_height, 0.2..=0.9, 0.01);
        number(
            ui,
            "Auto deflection",
            &mut v.deform_fraction,
            0.0..=1.0,
            0.002,
        );
    });
    crate::theme::checkbox(ui, &mut v.contour_reversed, "Reverse the colour map");
    crate::theme::checkbox(
        ui,
        &mut v.contour_average,
        "Average element values at nodes",
    );
    crate::theme::checkbox(ui, &mut v.show_legend, "Show the legend");
    crate::theme::checkbox(ui, &mut v.show_undeformed, "Outline the undeformed shape");
}

fn camera_and_selection(ui: &mut egui::Ui, v: &mut ViewConfig) {
    ui.strong("Camera");
    grid(ui, "camera", |ui| {
        choose(
            ui,
            "View of a new window",
            &mut v.default_view,
            View::ALL,
            View::label,
        );
        number(ui, "Perspective angle", &mut v.fov_deg, 5.0..=120.0, 0.2);
        number(
            ui,
            "Rotation speed",
            &mut v.rotate_speed,
            0.0005..=0.1,
            0.0002,
        );
        number(ui, "Wheel zoom step", &mut v.zoom_step, 1.01..=3.0, 0.005);
        number(
            ui,
            "Drag zoom speed",
            &mut v.drag_zoom_speed,
            0.0005..=0.1,
            0.0002,
        );
        number(ui, "Autoscale margin", &mut v.fit_margin, 1.0..=2.0, 0.005);
        number(
            ui,
            "Rotate window step",
            &mut v.rotate_step_deg,
            1.0..=180.0,
            1.0,
        );
    });
    crate::theme::checkbox(ui, &mut v.perspective, "Perspective projection");
    crate::theme::checkbox(
        ui,
        &mut v.rotate_about_center,
        "Rotate about the model centre",
    );
    ui.add_space(space::S);
    ui.strong("Selection");
    grid(ui, "selection", |ui| {
        choose(
            ui,
            "Pick",
            &mut v.select_mode,
            SelectMode::ALL,
            SelectMode::label,
        );
        number(
            ui,
            "Pick tolerance, points",
            &mut v.pick_tolerance,
            1.0..=50.0,
            0.1,
        );
    });
    crate::theme::checkbox(ui, &mut v.box_touching, "Box takes what it touches");
    crate::theme::checkbox(
        ui,
        &mut v.box_visible_only,
        "Box takes only what is visible",
    );
}

fn mouse(ui: &mut egui::Ui, m: &mut Mouse) {
    ui.strong("Mouse (drag)");
    egui::Grid::new("mouse")
        .num_columns(6)
        .spacing([space::M, 4.0])
        .striped(true)
        .show(ui, |ui| {
            for (label, chord) in m.slots() {
                ui.label(label);
                combo(ui, label, &mut chord.button, Button::ALL, Button::label);
                crate::theme::checkbox(ui, &mut chord.ctrl, "Ctrl");
                crate::theme::checkbox(ui, &mut chord.shift, "Shift");
                crate::theme::checkbox(ui, &mut chord.alt, "Alt");
                ui.weak(chord.text());
                ui.end_row();
            }
        });
    ui.weak("The wheel zooms about the pointer. Ctrl with a pick or a box adds or removes.");
    crate::theme::checkbox(ui, &mut m.wheel_reverse, "Reverse the wheel");
}

fn theme_colors(ui: &mut egui::Ui, title: &str, e: &mut Extra) {
    ui.strong(title);
    ui.push_id(title, |ui| {
        swatch(ui, "Element edges", &mut e.edge);
        swatch(ui, "Highlight", &mut e.highlight);
        swatch(ui, "Node labels", &mut e.label);
        swatch(ui, "Element labels", &mut e.element_label);
        swatch(ui, "Label shadow", &mut e.label_halo);
        swatch(ui, "Undeformed outline", &mut e.undeformed);
    });
}

fn all_colors(ui: &mut egui::Ui, g: &mut Graphics) {
    ui.columns(3, |cols| {
        let [dark, light, shared] = cols else { return };
        dark.strong("Dark theme");
        dark.push_id("dark-elements", |ui| {
            for (label, c) in g.colors_mut() {
                // The background rows carry their theme in the name already.
                if !label.starts_with("Light") {
                    swatch(ui, label, c);
                }
            }
        });
        theme_colors(dark, "Dark theme, more", &mut g.view.dark);

        light.strong("Light theme");
        light.push_id("light-elements", |ui| {
            swatch(ui, "Background, top", &mut g.light_top);
            swatch(ui, "Background, bottom", &mut g.light_bottom);
            let e = &mut g.view.light_elements;
            swatch(ui, "Nodes", &mut e.node);
            swatch(ui, "Line elements", &mut e.line_element);
            swatch(ui, "Shell elements", &mut e.shell_element);
            swatch(ui, "Solid elements", &mut e.solid_element);
            swatch(ui, "Rigid / interpolation", &mut e.connection);
            swatch(ui, "Mass elements", &mut e.mass);
            swatch(ui, "Loads (forces)", &mut e.load);
            swatch(ui, "Constraints", &mut e.constraint);
        });
        theme_colors(light, "Light theme, more", &mut g.view.light);

        let v = &mut g.view;
        shared.strong("Both themes");
        swatch(shared, "Moments", &mut v.moment_color);
        swatch(shared, "Pressures", &mut v.pressure_color);
        swatch(shared, "Gravity", &mut v.gravity_color);
        swatch(shared, "Interpolation spokes", &mut v.interp_color);
        swatch(shared, "One-colour elements", &mut v.single_color);
        swatch(shared, "Contour, no data", &mut v.no_data);
        for (c, name) in v.axis_colors.iter_mut().zip(["X axis", "Y axis", "Z axis"]) {
            swatch(shared, name, c);
        }
        shared.label("Property / material palette");
        let mut remove = None;
        shared.horizontal_wrapped(|ui| {
            for (i, c) in v.palette.iter_mut().enumerate() {
                if ui.color_edit_button_srgb(c).secondary_clicked() {
                    remove = Some(i);
                }
            }
            if ui.button("+").clicked() {
                v.palette.push(data::NEW_PALETTE_ENTRY);
            }
            if ui.button("-").clicked() {
                remove = v.palette.len().checked_sub(1);
            }
        });
        if let Some(i) = remove.filter(|i| *i < v.palette.len()) {
            v.palette.remove(i);
        }
    });
}

pub fn show(ui: &mut egui::Ui, g: &mut Graphics) {
    if ui.button("Restore graphics defaults").clicked() {
        *g = Graphics::default();
    }
    ui.add_space(space::XS);
    mouse(ui, &mut g.view.mouse);
    ui.separator();
    ui.columns(2, |cols| {
        let [a, b] = cols else { return };
        display(a, &mut g.view);
        a.add_space(space::M);
        camera_and_selection(a, &mut g.view);
        sizes(b, &mut g.view);
    });
    ui.separator();
    all_colors(ui, g);
}
