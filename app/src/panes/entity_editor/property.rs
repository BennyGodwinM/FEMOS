//! Editor for every property type, including the laminate ply table.

use super::fields::*;
use super::Ids;
use crate::entity::{num, property_type_name};
use crate::model_ops::PropKind;
use crate::theme::space;
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use sf_model::{BarSection, Ply, Property, PropertyData, SectionShape};

/// Section constants as grid rows. `salt` is added to labels to tell beam ends apart.
fn section(ui: &mut egui::Ui, salt: &str, s: &mut BarSection) {
    number(ui, &format!("Area{salt}"), &mut s.area);
    number(ui, &format!("I1{salt}"), &mut s.i1);
    number(ui, &format!("I2{salt}"), &mut s.i2);
    number(ui, &format!("I12{salt}"), &mut s.i12);
    number(ui, &format!("Torsion J{salt}"), &mut s.j);
    number(ui, &format!("Nonstructural mass{salt}"), &mut s.nsm);
    for (name, p) in ["C", "D", "E", "F"].iter().zip(s.stress_points.iter_mut()) {
        row(ui, &format!("Stress point {name}{salt} (y, z)"), |ui| {
            value(ui, &mut p[0], 72.0);
            value(ui, &mut p[1], 72.0);
        });
    }
}

fn shape(ui: &mut egui::Ui, s: &mut Option<SectionShape>) {
    row(ui, "Library shape", |ui| {
        let mut has = s.is_some();
        if crate::theme::checkbox(ui, &mut has, "").changed() {
            *s = has.then(|| SectionShape {
                kind: "BAR".into(),
                dims: vec![0.0, 0.0],
            });
        }
        match s {
            Some(x) => {
                ui.add(egui::TextEdit::singleline(&mut x.kind).desired_width(70.0));
                if ui.small_button("+ dim").clicked() {
                    x.dims.push(0.0);
                }
                if ui.small_button("- dim").clicked() {
                    x.dims.pop();
                }
            }
            None => {
                ui.weak("none");
            }
        }
    });
    if let Some(x) = s {
        for (i, d) in x.dims.iter_mut().enumerate() {
            number(ui, &format!("Dimension {}", i + 1), d);
        }
    }
}

/// The plies of a laminate, first ply at the bottom (z0).
fn ply_table(ui: &mut egui::Ui, plies: &mut Vec<Ply>, ids: &Ids) {
    category(ui, "Plies");
    ui.horizontal(|ui| {
        ui.add_space(space::XS);
        let total: f64 = plies.iter().map(|p| p.thickness).sum();
        ui.weak(format!(
            "{} plies, total thickness {}",
            plies.len(),
            num(total)
        ));
    });
    enum Act {
        Up(usize),
        Down(usize),
        Remove(usize),
    }
    let mut act = None;
    let h = ui.spacing().interact_size.y;
    let count = plies.len();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().button_padding.x = 3.0;
        TableBuilder::new(ui)
            .id_salt("plies")
            .striped(true)
            .vscroll(false)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(16.0))
            .column(Column::remainder().at_least(90.0).clip(true))
            .column(Column::exact(46.0))
            .column(Column::exact(36.0))
            .column(Column::exact(28.0))
            .column(Column::exact(50.0))
            .header(h, |mut r| {
                for title in ["#", "Material", "Thick.", "Angle", "Out", ""] {
                    r.col(|ui| {
                        ui.strong(title);
                    });
                }
            })
            .body(|mut body| {
                for (i, p) in plies.iter_mut().enumerate() {
                    body.row(h + 2.0, |mut r| {
                        r.col(|ui| {
                            ui.label((i + 1).to_string());
                        });
                        r.col(|ui| {
                            let shown = match ids.materials.iter().find(|(m, _)| *m == p.mid) {
                                Some((m, t)) => format!("{m}..{t}"),
                                None => format!("{} (missing)", p.mid),
                            };
                            let full = shown.clone();
                            egui::ComboBox::from_id_salt(("ply-mat", i))
                                .width(ui.available_width() - 4.0)
                                .truncate()
                                .selected_text(shown)
                                .show_ui(ui, |ui| {
                                    for (m, t) in &ids.materials {
                                        ui.selectable_value(&mut p.mid, *m, format!("{m}..{t}"));
                                    }
                                })
                                .response
                                .on_hover_text(full);
                        });
                        r.col(|ui| {
                            value(ui, &mut p.thickness, ui.available_width());
                        });
                        r.col(|ui| {
                            value(ui, &mut p.angle, ui.available_width());
                        });
                        r.col(|ui| {
                            crate::theme::checkbox(ui, &mut p.output, "");
                        });
                        r.col(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            if ui
                                .add_enabled(i > 0, egui::Button::new("▲").frame(false))
                                .on_hover_text("Move ply up")
                                .clicked()
                            {
                                act = Some(Act::Up(i));
                            }
                            if ui
                                .add_enabled(i + 1 < count, egui::Button::new("▼").frame(false))
                                .on_hover_text("Move ply down")
                                .clicked()
                            {
                                act = Some(Act::Down(i));
                            }
                            if ui
                                .add_enabled(count > 1, egui::Button::new("×").frame(false))
                                .on_hover_text("Remove ply")
                                .clicked()
                            {
                                act = Some(Act::Remove(i));
                            }
                        });
                    });
                }
            });
    });
    ui.horizontal(|ui| {
        ui.add_space(space::XS);
        if ui.button("Add ply").clicked() {
            let next = plies.last().cloned().unwrap_or(Ply {
                mid: ids.materials.first().map_or(0, |m| m.0),
                thickness: 0.0,
                angle: 0.0,
                output: true,
            });
            plies.push(next);
        }
        if ui.button("Mirror (make symmetric)").clicked() {
            let mirrored: Vec<Ply> = plies.iter().rev().cloned().collect();
            plies.extend(mirrored);
        }
    });
    match act {
        Some(Act::Up(i)) => plies.swap(i - 1, i),
        Some(Act::Down(i)) => plies.swap(i, i + 1),
        Some(Act::Remove(i)) => {
            plies.remove(i);
        }
        None => {}
    }
}

fn material_of(d: &PropertyData) -> u32 {
    match d {
        PropertyData::Rod { mid, .. }
        | PropertyData::Bar { mid, .. }
        | PropertyData::Beam { mid, .. }
        | PropertyData::Shell { mid, .. }
        | PropertyData::Solid { mid, .. }
        | PropertyData::Shear { mid, .. } => *mid,
        PropertyData::Laminate { plies, .. } => plies.first().map_or(0, |p| p.mid),
        PropertyData::Spring { .. } | PropertyData::Bush { .. } => 0,
    }
}

pub fn show(ui: &mut egui::Ui, x: &mut Property, ids: &Ids) {
    let mats = &ids.materials;
    let current = property_type_name(&x.data);
    grid(ui, "property", |ui| {
        category(ui, "General");
        fixed(ui, "ID", x.id.to_string());
        text(ui, "Title", &mut x.title);
        row(ui, "Type", |ui| {
            combo(ui, "type", current.to_string(), |ui| {
                for k in PropKind::ALL {
                    let name = property_type_name(&k.blank(0));
                    if ui.selectable_label(name == current, name).clicked()
                        && k != PropKind::of(&x.data)
                    {
                        let mid = match material_of(&x.data) {
                            0 => mats.first().map_or(0, |m| m.0),
                            m => m,
                        };
                        x.data = k.blank(mid);
                    }
                }
            });
        });
        category(ui, "Property values");
        match &mut x.data {
            PropertyData::Rod {
                mid,
                area,
                j,
                c,
                nsm,
            } => {
                row(ui, "Material", |ui| material_picker(ui, "mid", mid, mats));
                number(ui, "Area", area);
                number(ui, "Torsion J", j);
                number(ui, "Torsion stress C", c);
                number(ui, "Nonstructural mass", nsm);
            }
            PropertyData::Bar {
                mid,
                section: s,
                k1,
                k2,
                shape: sh,
            } => {
                row(ui, "Material", |ui| material_picker(ui, "mid", mid, mats));
                section(ui, "", s);
                optional(ui, "Shear factor K1", k1, 1.0, "infinite stiffness");
                optional(ui, "Shear factor K2", k2, 1.0, "infinite stiffness");
                shape(ui, sh);
            }
            PropertyData::Beam {
                mid,
                a,
                b,
                k1,
                k2,
                shape: sh,
            } => {
                row(ui, "Material", |ui| material_picker(ui, "mid", mid, mats));
                section(ui, "", a);
                row(ui, "Taper", |ui| {
                    let mut tapered = b.is_some();
                    if ui
                        .add(crate::theme::Check::new(
                            &mut tapered,
                            "Separate end B section",
                        ))
                        .changed()
                    {
                        *b = tapered.then(|| a.clone());
                    }
                });
                if let Some(b) = b {
                    section(ui, " (end B)", b);
                }
                optional(ui, "Shear factor K1", k1, 1.0, "infinite stiffness");
                optional(ui, "Shear factor K2", k2, 1.0, "infinite stiffness");
                shape(ui, sh);
            }
            PropertyData::Shell {
                mid,
                thickness,
                mid_bend,
                bend_ratio,
                mid_shear,
                shear_ratio,
                nsm,
                z1,
                z2,
                mid_coupling,
            } => {
                row(ui, "Membrane material", |ui| {
                    material_picker(ui, "mid", mid, mats)
                });
                number(ui, "Thickness", thickness);
                optional_material(ui, "Bending material", "mid2", mid_bend, mats);
                number(ui, "12I / T^3", bend_ratio);
                optional_material(ui, "Shear material", "mid3", mid_shear, mats);
                number(ui, "Ts / T", shear_ratio);
                number(ui, "Nonstructural mass", nsm);
                optional(ui, "Fibre distance Z1", z1, 0.0, "-T/2");
                optional(ui, "Fibre distance Z2", z2, 0.0, "+T/2");
                optional_material(ui, "Coupling material", "mid4", mid_coupling, mats);
            }
            PropertyData::Laminate {
                z0,
                nsm,
                allowable_shear,
                failure_theory,
                tref,
                ge,
                layup,
                ..
            } => {
                optional(ui, "Bottom offset Z0", z0, 0.0, "-T/2");
                number(ui, "Nonstructural mass", nsm);
                number(ui, "Bond shear allowable", allowable_shear);
                row(ui, "Failure theory", |ui| {
                    let shown = if failure_theory.is_empty() {
                        "None".to_string()
                    } else {
                        failure_theory.clone()
                    };
                    combo(ui, "failure", shown, |ui| {
                        for t in ["", "HILL", "HOFF", "TSAI", "STRN"] {
                            ui.selectable_value(
                                failure_theory,
                                t.to_string(),
                                if t.is_empty() { "None" } else { t },
                            );
                        }
                    });
                });
                number(ui, "Reference temp.", tref);
                number(ui, "Damping GE", ge);
                row(ui, "Layup option", |ui| {
                    let shown = if layup.is_empty() {
                        "All plies".to_string()
                    } else {
                        layup.clone()
                    };
                    combo(ui, "layup", shown, |ui| {
                        for t in ["", "SYM", "MEM", "BEND", "SMEAR", "SMCORE"] {
                            ui.selectable_value(
                                layup,
                                t.to_string(),
                                if t.is_empty() { "All plies" } else { t },
                            );
                        }
                    });
                });
            }
            PropertyData::Solid { mid, material_cs } => {
                row(ui, "Material", |ui| material_picker(ui, "mid", mid, mats));
                row(ui, "Material axes", |ui| {
                    // -1 entries: "element axes" is the absence of a system, 0 is basic.
                    let shown = match material_cs {
                        None => "Element axes".to_string(),
                        Some(c) => format!("CS {c}"),
                    };
                    combo(ui, "mcs", shown, |ui| {
                        ui.selectable_value(material_cs, None, "Element axes");
                        ui.selectable_value(material_cs, Some(0), "CS 0 (basic)");
                        for (i, t) in &ids.coords {
                            ui.selectable_value(material_cs, Some(*i), format!("CS {i}..{t}"));
                        }
                    });
                });
            }
            PropertyData::Shear {
                mid,
                thickness,
                nsm,
            } => {
                row(ui, "Material", |ui| material_picker(ui, "mid", mid, mats));
                number(ui, "Thickness", thickness);
                number(ui, "Nonstructural mass", nsm);
            }
            PropertyData::Spring { k, ge, s } => {
                number(ui, "Stiffness K", k);
                number(ui, "Damping GE", ge);
                number(ui, "Stress coefficient", s);
            }
            PropertyData::Bush { k, b, ge } => {
                several(ui, &["K1", "K2", "K3", "K4", "K5", "K6"], k);
                several(ui, &["B1", "B2", "B3", "B4", "B5", "B6"], b);
                number(ui, "Damping GE", ge);
            }
        }
    });
    if let PropertyData::Laminate { plies, .. } = &mut x.data {
        ply_table(ui, plies, ids);
    }
}
