//! An imported CAD shape: its entities by Gmsh tag, sizes, loads and
//! constraints on them, and meshing. The shape itself is not stored in the
//! model file; the mesh, its groups, loads and constraints are.

use super::{say, Action, Task};
use crate::log::Level;
use crate::state::AppState;
use eframe::egui;
use sf_gmsh::{CadMade, CadMesh, CadShape, FaceLoad};
use sf_model::{Id, Model};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

/// An entity of the shape: dimension (1 curve, 2 surface, 3 solid) and tag.
pub type Pick = (u8, i64);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    /// Degrees of freedom held, as a bit set.
    Fixed(u8),
    /// A total force on each entity.
    Force([f64; 3]),
    Pressure(f64),
}

/// A load or constraint on an entity of the shape, applied to its mesh.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Attach {
    pub on: Pick,
    pub what: What,
}

impl Attach {
    pub fn text(&self) -> String {
        let on = format!("{} {}", noun(self.on.0), self.on.1);
        match self.what {
            What::Fixed(dofs) => {
                let held: String = (1..=6)
                    .filter(|k| dofs & (1 << (k - 1)) != 0)
                    .map(|k| k.to_string())
                    .collect();
                format!("{on}: fixed {held}")
            }
            What::Force([x, y, z]) => format!("{on}: force ({x}, {y}, {z})"),
            What::Pressure(p) => format!("{on}: pressure {p}"),
        }
    }
}

fn noun(dim: u8) -> &'static str {
    match dim {
        1 => "curve",
        2 => "surface",
        _ => "solid",
    }
}

pub struct Session {
    pub shape: Arc<CadShape>,
    pub sizes: BTreeMap<Pick, f64>,
    pub attached: Vec<Attach>,
    pub made: Option<CadMade>,
    pub selected: BTreeSet<Pick>,
    /// Draw the CAD faces (they are hidden once meshed).
    pub show: bool,
    size_text: f64,
    force: [f64; 3],
    pressure: f64,
    dofs: sf_model::Dofs,
}

impl Session {
    pub fn new(shape: CadShape) -> Session {
        Session {
            shape: Arc::new(shape),
            sizes: BTreeMap::new(),
            attached: Vec::new(),
            made: None,
            selected: BTreeSet::new(),
            show: true,
            size_text: 0.0,
            force: [0.0; 3],
            pressure: 0.0,
            dofs: sf_model::Dofs(0b111),
        }
    }

    /// The element size where an entity has none.
    pub fn size(&self, setting: f64) -> f64 {
        if setting > 0.0 {
            setting
        } else {
            (self.shape.extent() / 20.0).max(f64::MIN_POSITIVE)
        }
    }
}

/// Starts meshing the shape.
pub fn mesh(s: &mut AppState) {
    s.settings.gmsh.sanitise();
    let g = s.settings.gmsh.clone();
    let Some(c) = &s.gmsh.cad else {
        return say(s, Level::Error, "No CAD shape is open.".into());
    };
    let solid = g.cad_solid && !c.shape.volumes.is_empty();
    let property = if s.doc.model.properties.contains_key(&g.cad_property) {
        g.cad_property
    } else {
        0
    };
    let request = CadMesh {
        size: c.size(g.cad_size),
        sizes: c.sizes.clone(),
        dimension: if solid { 3 } else { 2 },
        quads: g.cad_quads && !solid,
        pid: property,
    };
    let mut options = g.options;
    options.parabolic = g.cad_parabolic;
    let shape = c.shape.clone();
    super::start(
        s,
        Task::MeshCad {
            shape,
            request,
            options,
        },
    );
}

/// Whether the mesh recorded is still in the model as it was made: after an
/// undo, its ids may belong to something else.
fn still_there(model: &Model, made: &CadMade) -> bool {
    made.record
        .and_then(|id| model.groups.get(&id))
        .is_some_and(|g| {
            g.title.starts_with("Mesh by ")
                && g.elements.iter().copied().eq(made.elements.iter().copied())
        })
}

/// Applies one attachment to the mesh; returns how many loads or constraints.
fn apply_one(
    model: &mut Model,
    made: &CadMade,
    a: &Attach,
    sets: (Id, Id),
) -> Result<usize, String> {
    let group = match a.on.0 {
        1 => made.curves.get(&a.on.1),
        2 => made.surfaces.get(&a.on.1),
        _ => made.volumes.get(&a.on.1),
    };
    let Some(&group) = group else {
        return Err(format!("{} {} has no mesh", noun(a.on.0), a.on.1));
    };
    let load = |model: &mut Model, l| {
        sf_gmsh::load_group(model, group, sets.0, l).map_err(|e| e.to_string())
    };
    match a.what {
        What::Fixed(dofs) => {
            sf_gmsh::constrain_group(model, group, sets.1, dofs, 0.0).map_err(|e| e.to_string())
        }
        What::Force(v) => load(model, FaceLoad::TotalForce(v)),
        What::Pressure(p) => load(model, FaceLoad::Pressure(p)),
    }
}

/// The load set and constraint set attachments go into.
fn sets(s: &AppState) -> (Id, Id) {
    (
        s.doc.active.load_set.unwrap_or(1),
        s.doc.active.constraint_set.unwrap_or(1),
    )
}

/// Puts a finished CAD mesh into the model, replacing the earlier one, with
/// every attachment applied again, as one undo step.
pub fn meshed(
    s: &mut AppState,
    shape: &Arc<CadShape>,
    request: &CadMesh,
    options: &sf_gmsh::Options,
    msh: &sf_gmsh::Msh,
    warnings: Vec<String>,
    mesher: &str,
) {
    let sets = sets(s);
    let Some(c) = s.gmsh.cad.as_ref().filter(|c| Arc::ptr_eq(&c.shape, shape)) else {
        return say(
            s,
            Level::Error,
            "The CAD shape was closed while Gmsh ran; mesh again.".into(),
        );
    };
    let mut model = s.doc.model.clone();
    if let Some(old) = c.made.as_ref().filter(|m| still_there(&model, m)) {
        sf_gmsh::remove_mesh(&mut model, old);
    }
    let applied = sf_gmsh::apply_cad(&mut model, shape, msh, request, options, mesher);
    let (made, report) = match applied {
        Ok(x) => x,
        Err(e) => return say(s, Level::Error, format!("Mesh CAD: {e}.")),
    };
    let mut problems = Vec::new();
    for a in &c.attached {
        if let Err(e) = apply_one(&mut model, &made, a, sets) {
            problems.push(format!("{}: {e}", a.text()));
        }
    }
    s.doc.edit("Mesh CAD", None, |m| *m = model);
    s.doc.activate_defaults();
    say(
        s,
        Level::Info,
        format!("Mesh CAD: Meshed with {mesher}: {}.", report.summary()),
    );
    s.log.info(format!("    Worst: {}.", report.quality_text()));
    s.log.info(format!("    Options: {}.", options.summary()));
    for w in warnings.iter().chain(&report.warnings).chain(&problems) {
        s.log.warn(format!("Mesh CAD: {w}"));
    }
    if let Some(c) = s.gmsh.cad.as_mut() {
        c.made = Some(made);
        c.show = false;
    }
}

pub fn delete_mesh(s: &mut AppState) {
    let Some(made) = s.gmsh.cad.as_mut().and_then(|c| c.made.take()) else {
        return;
    };
    if !still_there(&s.doc.model, &made) {
        return say(
            s,
            Level::Warning,
            "That mesh has been changed or undone; nothing was deleted.".into(),
        );
    }
    let mut model = s.doc.model.clone();
    sf_gmsh::remove_mesh(&mut model, &made);
    s.doc.edit("Delete CAD Mesh", None, |m| *m = model);
    if let Some(c) = s.gmsh.cad.as_mut() {
        c.show = true;
    }
}

/// Attaches to every selected entity, applying at once when there is a mesh.
pub fn attach(s: &mut AppState, what: What) {
    let sets = sets(s);
    let Some(c) = s.gmsh.cad.as_mut() else { return };
    if c.selected.is_empty() {
        return say(s, Level::Error, "Pick a surface or curve first.".into());
    }
    let new: Vec<Attach> = c.selected.iter().map(|&on| Attach { on, what }).collect();
    c.attached.extend(&new);
    let Some(made) = c.made.clone() else {
        return;
    };
    if !still_there(&s.doc.model, &made) {
        return;
    }
    let mut model = s.doc.model.clone();
    let mut total = 0;
    let mut problems = Vec::new();
    for a in &new {
        match apply_one(&mut model, &made, a, sets) {
            Ok(n) => total += n,
            Err(e) => problems.push(format!("{}: {e}.", a.text())),
        }
    }
    s.doc.edit("Load on CAD", None, |m| *m = model);
    s.doc.activate_defaults();
    say(
        s,
        Level::Info,
        format!("{total} load(s) or constraint(s) added to the mesh."),
    );
    for p in problems {
        s.log.error(p);
    }
}

fn entry(ui: &mut egui::Ui, c: &mut Session, on: Pick, text: String) {
    let mut chosen = c.selected.contains(&on);
    let size = c
        .sizes
        .get(&on)
        .map(|v| format!("  size {v}"))
        .unwrap_or_default();
    if ui
        .toggle_value(&mut chosen, format!("{text}{size}"))
        .changed()
    {
        // Ctrl adds; a plain click picks only this one.
        if !ui.input(|i| i.modifiers.command) {
            c.selected.clear();
            chosen = true;
        }
        if chosen {
            c.selected.insert(on);
        } else {
            c.selected.remove(&on);
        }
    }
}

fn flat(bbox: [[f64; 3]; 2]) -> String {
    let [a, b] = bbox;
    let span = |k: usize| {
        if (b[k] - a[k]).abs() < 1e-6 {
            format!("{:.4}", a[k])
        } else {
            format!("{:.4} to {:.4}", a[k], b[k])
        }
    };
    format!("x {}, y {}, z {}", span(0), span(1), span(2))
}

fn property_row(ui: &mut egui::Ui, s: &mut AppState) {
    let chosen = &mut s.settings.gmsh.cad_property;
    let title = |id: Id| {
        s.doc.model.properties.get(&id).map_or_else(
            || "none".to_string(),
            |_| {
                format!(
                    "{id} {}",
                    crate::entity::shown_title(&s.doc.model, crate::entity::Kind::Property, id)
                )
            },
        )
    };
    ui.horizontal(|ui| {
        ui.label("Property");
        egui::ComboBox::from_id_salt("gmsh-cad-property")
            .selected_text(title(*chosen))
            .show_ui(ui, |ui| {
                ui.selectable_value(chosen, 0, "none");
                for &id in s.doc.model.properties.keys() {
                    ui.selectable_value(chosen, id, title(id));
                }
            });
    });
}

/// The CAD shape window.
pub fn window(ctx: &egui::Context, s: &mut AppState, queued: &mut Vec<Action>) {
    let Some(mut c) = s.gmsh.cad.take() else {
        return;
    };
    let mut open = true;
    let mut attach_now = None;
    let file = c
        .shape
        .source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| PathBuf::from(&c.shape.source).display().to_string());
    let height = (ctx.content_rect().height() - 520.0).clamp(90.0, 260.0);
    egui::Window::new("CAD Shape (Gmsh)")
        .id(egui::Id::unique("gmsh-cad"))
        .open(&mut open)
        .resizable(false)
        .default_pos(ctx.content_rect().left_top() + egui::vec2(330.0, 130.0))
        .show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(format!("{file}: {}", c.shape.summary()));
            egui::ScrollArea::vertical()
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let shape = c.shape.clone();
                    for (&t, v) in &shape.volumes {
                        entry(ui, &mut c, (3, t), format!("Solid {t}: {}", flat(v.bbox)));
                    }
                    for (&t, f) in &shape.surfaces {
                        entry(ui, &mut c, (2, t), format!("Surface {t}: {}", flat(f.bbox)));
                    }
                    ui.collapsing(format!("Curves ({})", shape.curves.len()), |ui| {
                        for (&t, e) in &shape.curves {
                            entry(ui, &mut c, (1, t), format!("Curve {t}: {}", flat(e.bbox)));
                        }
                    });
                });
            crate::theme::checkbox(ui, &mut c.show, "Show CAD faces");
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Size on picked");
                ui.add(
                    crate::numbers::drag(ui, &mut c.size_text)
                        .speed(0.1)
                        .range(0.0..=1e12),
                );
                if ui.button("Set").clicked() {
                    for &on in &c.selected {
                        if c.size_text > 0.0 {
                            c.sizes.insert(on, c.size_text);
                        } else {
                            c.sizes.remove(&on);
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Force");
                for v in &mut c.force {
                    ui.add(crate::numbers::drag(ui, v).speed(10.0));
                }
                if ui.button("Apply force").clicked() {
                    attach_now = Some(What::Force(c.force));
                }
            });
            ui.horizontal(|ui| {
                ui.label("Pressure");
                ui.add(crate::numbers::drag(ui, &mut c.pressure).speed(0.1));
                if ui.button("Apply pressure").clicked() {
                    attach_now = Some(What::Pressure(c.pressure));
                }
                if ui.button("Fix").clicked() {
                    attach_now = Some(What::Fixed(c.dofs.0));
                }
            });
            ui.horizontal(|ui| {
                ui.label("DOF held");
                crate::panes::entity_editor::fields::dofs(ui, &mut c.dofs);
            });
            for a in &c.attached {
                ui.weak(a.text());
            }
            if !c.attached.is_empty() && ui.small_button("Forget these").clicked() {
                c.attached.clear();
            }
            ui.separator();
            let g = &mut s.settings.gmsh;
            ui.horizontal(|ui| {
                ui.label("Element size");
                ui.add(
                    crate::numbers::drag(ui, &mut g.cad_size)
                        .speed(0.1)
                        .range(0.0..=1e12)
                        .custom_formatter(|v, _| {
                            if v == 0.0 {
                                "automatic".into()
                            } else {
                                crate::numbers::shortest(v)
                            }
                        }),
                );
                crate::theme::checkbox(ui, &mut g.cad_parabolic, "Parabolic");
            });
            ui.horizontal(|ui| {
                ui.add_enabled(
                    !c.shape.volumes.is_empty(),
                    crate::theme::Check::new(&mut g.cad_solid, "Solid elements"),
                );
                let shells = !g.cad_solid || c.shape.volumes.is_empty();
                ui.add_enabled(
                    shells,
                    crate::theme::Check::new(&mut g.cad_quads, "Quadrilaterals"),
                );
            });
            property_row(ui, s);
            ui.horizontal(|ui| {
                if ui.button("Mesh").clicked() {
                    queued.push(Action::MeshCad);
                }
                if ui
                    .add_enabled(c.made.is_some(), egui::Button::new("Delete mesh"))
                    .clicked()
                {
                    queued.push(Action::DeleteCadMesh);
                }
                if ui.button("Options...").clicked() {
                    let mut p = crate::dialogs::preferences::Preferences::new(&s.settings);
                    p.tab = crate::dialogs::preferences::Tab::Meshing;
                    s.prefs = Some(p);
                }
            });
        });
    s.gmsh.cad = Some(c);
    if let Some(what) = attach_now {
        attach(s, what);
    }
    if !open {
        queued.push(Action::CloseCad);
    }
}
