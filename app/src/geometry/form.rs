//! The geometry forms, drawn as FEMAP-like property grids in a floating window
//! or docked in the Meshing Toolbox.

use super::{Action, On, Op};
use crate::commands::Command;
use crate::meshing::{form::picked, select};
use crate::panes::entity_editor::{category, fields};
use crate::state::AppState;
use crate::theme::space;
use eframe::egui;
use sf_automesh::{LineElement, Method};
use sf_model::sf_geom::transform::Transform;
use sf_model::sf_geom::{GeoLoadKind, Sizing};
use sf_model::{Dofs, Id};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FormKind {
    Point,
    Line,
    Arc,
    ArcCenter,
    Circle,
    Spline,
    Rectangle,
    Fillet,
    Split,
    Intersect,
    Surface,
    Ruled,
    Extrude,
    Revolve,
    Transform,
    Delete,
    SizeCurve,
    SizeSurface,
    MeshCurve,
    MeshSurface,
    Load,
    Constraint,
    Options,
    Box,
    Cylinder,
    ExtrudeSolid,
    RevolveSolid,
    Solid,
    MeshSolid,
}

impl FormKind {
    pub const ALL: [FormKind; 29] = [
        FormKind::Point,
        FormKind::Line,
        FormKind::Arc,
        FormKind::ArcCenter,
        FormKind::Circle,
        FormKind::Spline,
        FormKind::Rectangle,
        FormKind::Fillet,
        FormKind::Split,
        FormKind::Intersect,
        FormKind::Surface,
        FormKind::Ruled,
        FormKind::Extrude,
        FormKind::Revolve,
        FormKind::Transform,
        FormKind::Delete,
        FormKind::SizeCurve,
        FormKind::SizeSurface,
        FormKind::MeshCurve,
        FormKind::MeshSurface,
        FormKind::Load,
        FormKind::Constraint,
        FormKind::Options,
        FormKind::Box,
        FormKind::Cylinder,
        FormKind::ExtrudeSolid,
        FormKind::RevolveSolid,
        FormKind::Solid,
        FormKind::MeshSolid,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FormKind::Point => "Point",
            FormKind::Line => "Line",
            FormKind::Arc => "Arc by 3 Points",
            FormKind::ArcCenter => "Arc by Center",
            FormKind::Circle => "Circle",
            FormKind::Spline => "Spline",
            FormKind::Rectangle => "Rectangle",
            FormKind::Fillet => "Fillet",
            FormKind::Split => "Split Curve",
            FormKind::Intersect => "Intersect Curves",
            FormKind::Surface => "Boundary Surface",
            FormKind::Ruled => "Ruled Surface",
            FormKind::Extrude => "Extrude Curve",
            FormKind::Revolve => "Revolve Curve",
            FormKind::Transform => "Copy / Move Geometry",
            FormKind::Delete => "Delete Geometry",
            FormKind::SizeCurve => "Size on Curve",
            FormKind::SizeSurface => "Size on Surface",
            FormKind::MeshCurve => "Mesh Curve",
            FormKind::MeshSurface => "Mesh Surface",
            FormKind::Load => "Load on Geometry",
            FormKind::Constraint => "Constraint on Geometry",
            FormKind::Options => "Geometry Options",
            FormKind::Box => "Solid Box",
            FormKind::Cylinder => "Solid Cylinder",
            FormKind::ExtrudeSolid => "Extrude Solid",
            FormKind::RevolveSolid => "Revolve Solid",
            FormKind::Solid => "Solid from Surfaces",
            FormKind::MeshSolid => "Mesh Solid",
        }
    }

    /// The word used in `--show geom:form:<key>`.
    pub fn key(self) -> String {
        self.label()
            .to_lowercase()
            .replace(" / ", "-")
            .replace(' ', "-")
    }

    /// What the graphics window should pick while the form is open.
    pub fn picks(self) -> Option<On> {
        match self {
            FormKind::Line | FormKind::Arc | FormKind::ArcCenter | FormKind::Spline => {
                Some(On::Point)
            }
            FormKind::Fillet
            | FormKind::Split
            | FormKind::Intersect
            | FormKind::Surface
            | FormKind::Ruled
            | FormKind::Extrude
            | FormKind::Revolve
            | FormKind::SizeCurve
            | FormKind::MeshCurve => Some(On::Curve),
            FormKind::SizeSurface
            | FormKind::MeshSurface
            | FormKind::ExtrudeSolid
            | FormKind::RevolveSolid
            | FormKind::Solid => Some(On::Surface),
            FormKind::MeshSolid => Some(On::Solid),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Motion {
    #[default]
    Move,
    Rotate,
    Reflect,
    Scale,
}

impl Motion {
    const ALL: [Motion; 4] = [Motion::Move, Motion::Rotate, Motion::Reflect, Motion::Scale];
    fn label(self) -> &'static str {
        match self {
            Motion::Move => "Translate",
            Motion::Rotate => "Rotate",
            Motion::Reflect => "Reflect",
            Motion::Scale => "Scale",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LoadType {
    #[default]
    ForceTotal,
    ForcePerLength,
    ForcePerNode,
    Moment,
    Pressure,
    Temperature,
}

impl LoadType {
    const ALL: [LoadType; 6] = [
        LoadType::ForceTotal,
        LoadType::ForcePerLength,
        LoadType::ForcePerNode,
        LoadType::Moment,
        LoadType::Pressure,
        LoadType::Temperature,
    ];
    fn label(self) -> &'static str {
        match self {
            LoadType::ForceTotal => "Total force",
            LoadType::ForcePerLength => "Force per length",
            LoadType::ForcePerNode => "Force per node",
            LoadType::Moment => "Moment per node",
            LoadType::Pressure => "Pressure",
            LoadType::Temperature => "Temperature",
        }
    }
    fn kind(self, v: [f64; 3], scalar: f64) -> GeoLoadKind {
        match self {
            LoadType::ForceTotal => GeoLoadKind::ForceTotal(v),
            LoadType::ForcePerLength => GeoLoadKind::ForcePerLength(v),
            LoadType::ForcePerNode => GeoLoadKind::ForcePerNode(v),
            LoadType::Moment => GeoLoadKind::MomentPerNode(v),
            LoadType::Pressure => GeoLoadKind::Pressure(scalar),
            LoadType::Temperature => GeoLoadKind::Temperature(scalar),
        }
    }
}

/// Every input of every form, kept between uses.
#[derive(Clone, Debug)]
pub struct Form {
    pub cs: Id,
    pub xyz: [f64; 3],
    /// Pick boxes: ids, or empty to take the selection.
    pub a: String,
    pub b: String,
    pub c: String,
    pub normal: [f64; 3],
    pub radius: f64,
    pub width: f64,
    pub height: f64,
    /// The lengths of a box.
    pub extent: [f64; 3],
    pub surface: bool,
    pub vector: [f64; 3],
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub angle: f64,
    pub factor: f64,
    pub motion: Motion,
    pub copy: bool,
    pub on: On,
    pub use_divisions: bool,
    pub divisions: u32,
    pub size: f64,
    pub bias: f64,
    pub symmetric: bool,
    pub element: LineElement,
    pub load: LoadType,
    pub value: f64,
    pub dofs: Dofs,
    pub set: Id,
    /// The last element count preview.
    pub preview: Option<String>,
}

impl Default for Form {
    fn default() -> Self {
        Form {
            cs: 0,
            xyz: [0.0; 3],
            a: String::new(),
            b: String::new(),
            c: String::new(),
            normal: [0.0, 0.0, 1.0],
            radius: 1.0,
            width: 10.0,
            height: 5.0,
            extent: [10.0, 10.0, 10.0],
            surface: true,
            vector: [0.0, 0.0, 1.0],
            origin: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            angle: 90.0,
            factor: 2.0,
            motion: Motion::Move,
            copy: false,
            on: On::Surface,
            use_divisions: true,
            divisions: 10,
            size: 1.0,
            bias: 1.0,
            symmetric: false,
            element: LineElement::Bar,
            load: LoadType::ForceTotal,
            value: 0.0,
            dofs: Dofs(0b11_1111),
            set: 0,
            preview: None,
        }
    }
}

/// Prepares the form being opened.
pub fn opened(s: &mut AppState, kind: FormKind) {
    let f = &mut s.geometry.form;
    f.a.clear();
    f.b.clear();
    f.c.clear();
    f.preview = None;
    match kind {
        FormKind::Load | FormKind::Constraint => {
            let active = if kind == FormKind::Load {
                s.doc.active.load_set
            } else {
                s.doc.active.constraint_set
            };
            f.set = active.unwrap_or(0);
            if !matches!(f.on, On::Curve | On::Surface | On::Point) {
                f.on = On::Curve;
            }
        }
        _ => {}
    }
}

fn pick(ui: &mut egui::Ui, s: &AppState, label: &str, text: &mut String, on: On) {
    let chosen = s
        .doc
        .selection
        .items
        .iter()
        .filter(|r| r.kind == on.kind())
        .map(|r| r.id)
        .collect::<Vec<_>>();
    fields::row(ui, label, |ui| {
        let width = (ui.available_width() - 46.0).clamp(60.0, 200.0);
        let hint = if chosen.is_empty() {
            format!("pick or type {} ids", on.label().to_lowercase())
        } else {
            format!("selection ({})", chosen.len())
        };
        let r = ui.add(
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(width),
        );
        r.widget_info(|| {
            let mut info = egui::WidgetInfo::new(egui::Role::TextInput);
            info.label = Some(label.to_string());
            info
        });
        if ui
            .add_enabled(!chosen.is_empty(), egui::Button::new("Sel"))
            .on_hover_text("Copy the selected ids here")
            .clicked()
        {
            *text = select::format(&chosen);
        }
    });
}

fn choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut T,
    list: &[T],
    name: impl Fn(T) -> String,
) {
    fields::row(ui, label, |ui| {
        fields::combo(ui, label, name(*v), |ui| {
            for &item in list {
                ui.selectable_value(v, item, name(item));
            }
        });
    });
}

fn tick(ui: &mut egui::Ui, label: &str, v: &mut bool) {
    fields::row(ui, label, |ui| {
        let r = crate::theme::checkbox(ui, v, "");
        let on = *v;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    });
}

fn whole(ui: &mut egui::Ui, label: &str, v: &mut u32, lo: u32) {
    fields::row(ui, label, |ui| {
        let drag = crate::numbers::drag(ui, v)
            .speed(0.1)
            .range(lo..=1_000_000)
            .update_while_editing(false);
        ui.add_sized([90.0, ui.spacing().interact_size.y], drag);
    });
}

fn color(ui: &mut egui::Ui, label: &str, v: &mut [u8; 3]) {
    fields::row(ui, label, |ui| {
        ui.color_edit_button_srgb(v);
    });
}

fn slider(ui: &mut egui::Ui, label: &str, v: &mut f32, lo: f32, hi: f32) {
    fields::row(ui, label, |ui| {
        ui.add(crate::numbers::slider(ui, v, lo..=hi));
    });
}

fn ids(s: &AppState, text: &str, on: On) -> Result<Vec<Id>, String> {
    let ids = picked(s, text, on.kind())?;
    if ids.is_empty() {
        return Err(format!(
            "Pick a {}: select it in the model or type its id.",
            on.label().to_lowercase()
        ));
    }
    Ok(ids)
}

fn exactly<const N: usize>(ids: Vec<Id>, on: On) -> Result<[Id; N], String> {
    let n = ids.len();
    ids.try_into().map_err(|_| {
        format!(
            "Exactly {N} {}(s) are needed here; {n} given.",
            on.label().to_lowercase()
        )
    })
}

fn one(s: &AppState, text: &str, on: On) -> Result<Id, String> {
    exactly::<1>(ids(s, text, on)?, on).map(|[i]| i)
}

/// The two ids of a form with two boxes; with both empty, the two selected.
fn two(s: &AppState, a: &str, b: &str, on: On) -> Result<[Id; 2], String> {
    if a.trim().is_empty() && b.trim().is_empty() {
        exactly::<2>(ids(s, a, on)?, on)
    } else {
        Ok([one(s, a, on)?, one(s, b, on)?])
    }
}

/// The rows of a form; returns the operation its OK button asks for.
fn rows(
    ui: &mut egui::Ui,
    s: &mut AppState,
    kind: FormKind,
    f: &mut Form,
) -> Option<Result<Op, String>> {
    let coordinate_systems: Vec<(Id, String)> = s
        .doc
        .model
        .coord_systems
        .values()
        .map(|c| {
            (
                c.id,
                crate::entity::shown_title(&s.doc.model, crate::entity::Kind::CoordSys, c.id),
            )
        })
        .collect();
    let mut go = false;
    let ok = |ui: &mut egui::Ui, text: &str| fields::button(ui, "", text);
    let mut extra: Option<Op> = None;
    match kind {
        FormKind::Point => {
            fields::row(ui, "Coordinate system", |ui| {
                fields::cs_picker(ui, "point-cs", &mut f.cs, &coordinate_systems)
            });
            fields::vector(ui, "Location", &mut f.xyz);
            go = ok(ui, "Create Point");
        }
        FormKind::Line => {
            pick(ui, s, "Start point", &mut f.a, On::Point);
            pick(ui, s, "End point", &mut f.b, On::Point);
            go = ok(ui, "Create Line");
        }
        FormKind::Arc => {
            pick(ui, s, "Start point", &mut f.a, On::Point);
            pick(ui, s, "Point on arc", &mut f.b, On::Point);
            pick(ui, s, "End point", &mut f.c, On::Point);
            go = ok(ui, "Create Arc");
        }
        FormKind::ArcCenter => {
            pick(ui, s, "Center point", &mut f.a, On::Point);
            pick(ui, s, "Start point", &mut f.b, On::Point);
            pick(ui, s, "End point", &mut f.c, On::Point);
            fields::vector(ui, "Turn about", &mut f.normal);
            go = ok(ui, "Create Arc");
        }
        FormKind::Circle => {
            fields::vector(ui, "Center", &mut f.xyz);
            fields::vector(ui, "Normal", &mut f.normal);
            fields::number(ui, "Radius", &mut f.radius);
            go = ok(ui, "Create Circle");
        }
        FormKind::Spline => {
            pick(ui, s, "Through points", &mut f.a, On::Point);
            go = ok(ui, "Create Spline");
        }
        FormKind::Rectangle => {
            fields::vector(ui, "Corner", &mut f.xyz);
            fields::number(ui, "Width (X)", &mut f.width);
            fields::number(ui, "Height (Y)", &mut f.height);
            tick(ui, "Make surface", &mut f.surface);
            go = ok(ui, "Create Rectangle");
        }
        FormKind::Fillet => {
            pick(ui, s, "First line", &mut f.a, On::Curve);
            pick(ui, s, "Second line", &mut f.b, On::Curve);
            fields::number(ui, "Radius", &mut f.radius);
            go = ok(ui, "Fillet");
        }
        FormKind::Split => {
            pick(ui, s, "Curve", &mut f.a, On::Curve);
            fields::vector(ui, "Split near", &mut f.xyz);
            go = ok(ui, "Split");
        }
        FormKind::Intersect => {
            pick(ui, s, "First curve", &mut f.a, On::Curve);
            pick(ui, s, "Second curve", &mut f.b, On::Curve);
            go = ok(ui, "Make Points");
        }
        FormKind::Surface => {
            pick(ui, s, "Boundary curves", &mut f.a, On::Curve);
            go = ok(ui, "Create Surface");
        }
        FormKind::Ruled => {
            pick(ui, s, "First curve", &mut f.a, On::Curve);
            pick(ui, s, "Second curve", &mut f.b, On::Curve);
            go = ok(ui, "Create Surface");
        }
        FormKind::Extrude => {
            pick(ui, s, "Curve", &mut f.a, On::Curve);
            fields::vector(ui, "Vector", &mut f.vector);
            go = ok(ui, "Extrude");
        }
        FormKind::Revolve => {
            pick(ui, s, "Curve", &mut f.a, On::Curve);
            fields::vector(ui, "Axis origin", &mut f.origin);
            fields::vector(ui, "Axis direction", &mut f.axis);
            fields::number(ui, "Angle (deg)", &mut f.angle);
            go = ok(ui, "Revolve");
        }
        FormKind::Transform => {
            choose(
                ui,
                "Geometry",
                &mut f.on,
                &[On::Point, On::Curve, On::Surface, On::Solid],
                |o| format!("{}s", o.label()),
            );
            pick(ui, s, "Entities", &mut f.a, f.on);
            choose(ui, "Motion", &mut f.motion, &Motion::ALL, |m| {
                m.label().into()
            });
            match f.motion {
                Motion::Move => fields::vector(ui, "Vector", &mut f.vector),
                Motion::Rotate => {
                    fields::vector(ui, "Axis origin", &mut f.origin);
                    fields::vector(ui, "Axis direction", &mut f.axis);
                    fields::number(ui, "Angle (deg)", &mut f.angle);
                }
                Motion::Reflect => {
                    fields::vector(ui, "Plane origin", &mut f.origin);
                    fields::vector(ui, "Plane normal", &mut f.normal);
                }
                Motion::Scale => {
                    fields::vector(ui, "About", &mut f.origin);
                    fields::number(ui, "Factor", &mut f.factor);
                }
            }
            tick(ui, "Make a copy", &mut f.copy);
            go = ok(ui, "OK");
        }
        FormKind::Delete => {
            choose(
                ui,
                "Geometry",
                &mut f.on,
                &[On::Point, On::Curve, On::Surface, On::Solid],
                |o| format!("{}s", o.label()),
            );
            pick(ui, s, "Entities", &mut f.a, f.on);
            go = ok(ui, "Delete");
            let clear = f.on != On::Point && ok(ui, "Delete Mesh Only");
            let unload = ok(ui, "Remove Loads On");
            if clear || unload {
                match ids(s, &f.a, f.on) {
                    Ok(ids) if clear => extra = Some(Op::ClearMesh { on: f.on, ids }),
                    Ok(ids) => extra = Some(Op::Unload { on: f.on, ids }),
                    Err(e) => return Some(Err(e)),
                }
            }
        }
        FormKind::SizeCurve => {
            pick(ui, s, "Curves", &mut f.a, On::Curve);
            choose(ui, "Size by", &mut f.use_divisions, &[true, false], |d| {
                if d {
                    "Number of elements".into()
                } else {
                    "Element size".into()
                }
            });
            if f.use_divisions {
                whole(ui, "Elements", &mut f.divisions, 1);
            } else {
                fields::number(ui, "Element size", &mut f.size);
            }
            fields::number(ui, "Bias", &mut f.bias);
            tick(ui, "Bias both ends", &mut f.symmetric);
            go = ok(ui, "Set Size");
            if ok(ui, "Use Default Size") {
                match ids(s, &f.a, On::Curve) {
                    Ok(curves) => {
                        extra = Some(Op::SizeCurve {
                            curves,
                            sizing: Sizing::default(),
                        })
                    }
                    Err(e) => return Some(Err(e)),
                }
            }
        }
        FormKind::SizeSurface => {
            pick(ui, s, "Surfaces", &mut f.a, On::Surface);
            fields::number(ui, "Element size", &mut f.size);
            go = ok(ui, "Set Size");
            if ok(ui, "Use Default Size") {
                match ids(s, &f.a, On::Surface) {
                    Ok(surfaces) => {
                        extra = Some(Op::SizeSurface {
                            surfaces,
                            size: None,
                        })
                    }
                    Err(e) => return Some(Err(e)),
                }
            }
        }
        FormKind::MeshCurve => {
            pick(ui, s, "Curves", &mut f.a, On::Curve);
            let name = |e: LineElement| {
                match e {
                    LineElement::None => "Nodes only",
                    LineElement::Rod => "Rod",
                    LineElement::Bar => "Bar",
                    LineElement::Beam => "Beam",
                }
                .to_string()
            };
            let all = [
                LineElement::Bar,
                LineElement::Beam,
                LineElement::Rod,
                LineElement::None,
            ];
            choose(ui, "Element", &mut f.element, &all, name);
            property_row(ui, s);
            fields::number(ui, "Default size", &mut s.settings.geometry.mesh.size);
            go = ok(ui, "Mesh Curve");
        }
        FormKind::MeshSurface => {
            pick(ui, s, "Surfaces", &mut f.a, On::Surface);
            property_row(ui, s);
            let m = &mut s.settings.geometry.mesh;
            fields::number(ui, "Default size", &mut m.size);
            choose(ui, "Mesher", &mut m.method, &Method::ALL, |x| {
                x.label().into()
            });
            choose(ui, "Elements", &mut m.quads, &[true, false], |q| {
                if q {
                    "Quadrilaterals".into()
                } else {
                    "Triangles".into()
                }
            });
            if m.quads {
                fields::number(ui, "Min quad quality", &mut m.quad_quality);
            }
            fields::number(ui, "Size growth", &mut m.growth);
            whole(ui, "Smoothing passes", &mut m.smoothing, 0);
            go = ok(ui, "Mesh Surface");
        }
        FormKind::Load => {
            let sets: Vec<(Id, String)> = s
                .doc
                .model
                .load_sets
                .values()
                .map(|l| {
                    (
                        l.id,
                        crate::entity::shown_title(
                            &s.doc.model,
                            crate::entity::Kind::LoadSet,
                            l.id,
                        ),
                    )
                })
                .collect();
            fields::row(ui, "Load set", |ui| {
                fields::id_picker(ui, "geo-load-set", &mut f.set, &sets, "New set")
            });
            choose(
                ui,
                "Apply on",
                &mut f.on,
                &[On::Curve, On::Surface, On::Point],
                |o| o.label().into(),
            );
            pick(ui, s, "Entities", &mut f.a, f.on);
            choose(ui, "Type", &mut f.load, &LoadType::ALL, |l| {
                l.label().into()
            });
            match f.load {
                LoadType::Pressure | LoadType::Temperature => {
                    fields::number(ui, "Value", &mut f.value)
                }
                _ => fields::vector(ui, "Vector", &mut f.vector),
            }
            go = ok(ui, "Apply Load");
        }
        FormKind::Constraint => {
            let sets: Vec<(Id, String)> = s
                .doc
                .model
                .constraint_sets
                .values()
                .map(|l| {
                    (
                        l.id,
                        crate::entity::shown_title(
                            &s.doc.model,
                            crate::entity::Kind::ConstraintSet,
                            l.id,
                        ),
                    )
                })
                .collect();
            fields::row(ui, "Constraint set", |ui| {
                fields::id_picker(ui, "geo-spc-set", &mut f.set, &sets, "New set")
            });
            choose(
                ui,
                "Apply on",
                &mut f.on,
                &[On::Curve, On::Surface, On::Point],
                |o| o.label().into(),
            );
            pick(ui, s, "Entities", &mut f.a, f.on);
            fields::row(ui, "DOF", |ui| fields::dofs(ui, &mut f.dofs));
            fields::number(ui, "Enforced value", &mut f.value);
            go = ok(ui, "Apply Constraint");
        }
        FormKind::Box => {
            fields::vector(ui, "Corner", &mut f.xyz);
            fields::vector(ui, "Size (X, Y, Z)", &mut f.extent);
            go = ok(ui, "Create Box");
        }
        FormKind::Cylinder => {
            fields::vector(ui, "Base centre", &mut f.xyz);
            fields::vector(ui, "Axis", &mut f.axis);
            fields::number(ui, "Radius", &mut f.radius);
            fields::number(ui, "Height", &mut f.height);
            go = ok(ui, "Create Cylinder");
        }
        FormKind::ExtrudeSolid => {
            pick(ui, s, "Surface", &mut f.a, On::Surface);
            fields::vector(ui, "Vector", &mut f.vector);
            go = ok(ui, "Extrude");
        }
        FormKind::RevolveSolid => {
            pick(ui, s, "Surface", &mut f.a, On::Surface);
            fields::vector(ui, "Axis origin", &mut f.origin);
            fields::vector(ui, "Axis direction", &mut f.axis);
            fields::number(ui, "Angle (deg)", &mut f.angle);
            go = ok(ui, "Revolve");
        }
        FormKind::Solid => {
            pick(ui, s, "Surfaces", &mut f.a, On::Surface);
            go = ok(ui, "Create Solid");
        }
        FormKind::MeshSolid => {
            pick(ui, s, "Solids", &mut f.a, On::Solid);
            solid_property_row(ui, s);
            let o = &mut s.settings.geometry.tet;
            fields::number(ui, "Element size", &mut o.size);
            choose(ui, "Elements", &mut o.quadratic, &[true, false], |q| {
                if q {
                    "10-node tetrahedra".into()
                } else {
                    "4-node tetrahedra".into()
                }
            });
            fields::number(ui, "Size growth", &mut o.growth);
            whole(ui, "Min circle divisions", &mut o.min_circle_divisions, 3);
            whole(ui, "Quality passes", &mut o.optimize_passes, 0);
            fields::number(ui, "Target dihedral (deg)", &mut o.target_dihedral);
            fields::number(ui, "Boundary clearance", &mut o.boundary_clearance);
            whole(ui, "Node limit", &mut o.max_nodes, 1000);
            if ok(ui, "Preview Count") {
                f.preview = Some(preview(s, &f.a));
            }
            if let Some(text) = &f.preview {
                fields::row(ui, "Estimate", |ui| {
                    ui.add(egui::Label::new(text).wrap());
                });
            }
            go = ok(ui, "Mesh Solid");
        }
        FormKind::Options => {
            let m = &mut s.settings.geometry.mesh;
            category(ui, "Meshing");
            fields::number(ui, "Default size", &mut m.size);
            whole(ui, "Min circle divisions", &mut m.min_circle_divisions, 3);
            fields::number(ui, "Corner angle (deg)", &mut m.corner_angle);
            whole(ui, "Node limit", &mut m.max_nodes, 1000);
            fields::number(ui, "Point tolerance", &mut s.settings.geometry.tolerance);
            category(ui, "Display");
            let dark = s.theme() == crate::theme::ThemeChoice::Dark;
            let look = &mut s.settings.graphics.view.geometry;
            let colors = if dark {
                &mut look.dark
            } else {
                &mut look.light
            };
            color(ui, "Point color", &mut colors.point);
            color(ui, "Curve color", &mut colors.curve);
            color(ui, "Surface color", &mut colors.surface);
            color(ui, "Solid color", &mut colors.solid);
            slider(ui, "Point size", &mut look.point_size, 1.0, 20.0);
            slider(ui, "Curve width", &mut look.curve_width, 0.5, 8.0);
            slider(ui, "Surface opacity", &mut look.surface_opacity, 0.0, 1.0);
            slider(
                ui,
                "Chord tolerance",
                &mut look.chord_tolerance,
                0.00005,
                0.01,
            );
            if ok(ui, "Restore defaults") {
                return Some(Err(String::new()));
            }
            if ok(ui, "Save as my defaults") {
                s.settings.geometry.sanitise();
                s.settings.graphics.view.geometry.sanitise();
                s.save_settings();
            }
        }
    }
    if let Some(op) = extra {
        return Some(Ok(op));
    }
    go.then(|| operation(s, kind, f))
}

/// How many elements the solids of a pick box would get.
fn preview(s: &AppState, text: &str) -> String {
    let mut options = s.settings.geometry.tet;
    options.sanitise();
    let total = ids(s, text, On::Solid).and_then(|list| {
        list.iter().try_fold(0usize, |sum, &id| {
            sf_automesh::estimate(&s.doc.model, id, &options)
                .map(|n| sum.saturating_add(n))
                .map_err(|e| e.to_string())
        })
    });
    match total {
        Ok(n) => format!("about {n} tetrahedra"),
        Err(why) => why,
    }
}

fn solid_property_row(ui: &mut egui::Ui, s: &mut AppState) {
    let properties: Vec<(Id, String)> = s
        .doc
        .model
        .properties
        .values()
        .filter(|p| matches!(p.data, sf_model::PropertyData::Solid { .. }))
        .map(|p| {
            (
                p.id,
                crate::entity::shown_title(&s.doc.model, crate::entity::Kind::Property, p.id),
            )
        })
        .collect();
    let pid = &mut s.settings.geometry.tet.pid;
    fields::row(ui, "Property", |ui| {
        fields::id_picker(ui, "geo-solid-pid", pid, &properties, "0..None")
    });
}

fn property_row(ui: &mut egui::Ui, s: &mut AppState) {
    let properties: Vec<(Id, String)> = s
        .doc
        .model
        .properties
        .values()
        .map(|p| {
            (
                p.id,
                crate::entity::shown_title(&s.doc.model, crate::entity::Kind::Property, p.id),
            )
        })
        .collect();
    let pid = &mut s.settings.geometry.mesh.pid;
    fields::row(ui, "Property", |ui| {
        fields::id_picker(ui, "geo-pid", pid, &properties, "0..None")
    });
}

/// The operation a form stands for.
pub fn operation(s: &AppState, kind: FormKind, f: &Form) -> Result<Op, String> {
    let options = s.settings.geometry.mesh;
    Ok(match kind {
        FormKind::Point => Op::Point {
            xyz: f.xyz,
            cs: f.cs,
        },
        FormKind::Line => {
            let [a, b] = two(s, &f.a, &f.b, On::Point)?;
            Op::Line { a, b }
        }
        FormKind::Arc | FormKind::ArcCenter => {
            let [a, b, c] = if f.a.trim().is_empty() && f.b.trim().is_empty() {
                exactly::<3>(ids(s, &f.a, On::Point)?, On::Point)?
            } else {
                [
                    one(s, &f.a, On::Point)?,
                    one(s, &f.b, On::Point)?,
                    one(s, &f.c, On::Point)?,
                ]
            };
            if kind == FormKind::Arc {
                Op::Arc { a, mid: b, b: c }
            } else {
                Op::ArcCenter {
                    center: a,
                    a: b,
                    b: c,
                    normal: Some(f.normal),
                }
            }
        }
        FormKind::Circle => Op::Circle {
            center: f.xyz,
            normal: f.normal,
            radius: f.radius,
        },
        FormKind::Spline => Op::Spline(ids(s, &f.a, On::Point)?),
        FormKind::Rectangle => Op::Rectangle {
            corner: f.xyz,
            width: f.width,
            height: f.height,
            surface: f.surface,
        },
        FormKind::Fillet => {
            let [a, b] = two(s, &f.a, &f.b, On::Curve)?;
            Op::Fillet {
                a,
                b,
                radius: f.radius,
            }
        }
        FormKind::Split => Op::Split {
            curve: one(s, &f.a, On::Curve)?,
            at: f.xyz,
        },
        FormKind::Intersect => {
            let [a, b] = two(s, &f.a, &f.b, On::Curve)?;
            Op::Intersect { a, b }
        }
        FormKind::Surface => Op::Surface(ids(s, &f.a, On::Curve)?),
        FormKind::Ruled => {
            let [a, b] = two(s, &f.a, &f.b, On::Curve)?;
            Op::Ruled { a, b }
        }
        FormKind::Extrude => Op::Extrude {
            curve: one(s, &f.a, On::Curve)?,
            vector: f.vector,
        },
        FormKind::Revolve => Op::Revolve {
            curve: one(s, &f.a, On::Curve)?,
            origin: f.origin,
            axis: f.axis,
            degrees: f.angle,
        },
        FormKind::Transform => Op::Transform {
            on: f.on,
            ids: ids(s, &f.a, f.on)?,
            transform: match f.motion {
                Motion::Move => Transform::Move(f.vector),
                Motion::Rotate => Transform::Rotate {
                    origin: f.origin,
                    axis: f.axis,
                    degrees: f.angle,
                },
                Motion::Reflect => Transform::Reflect {
                    origin: f.origin,
                    normal: f.normal,
                },
                Motion::Scale => Transform::Scale {
                    origin: f.origin,
                    factor: f.factor,
                },
            },
            copy: f.copy,
        },
        FormKind::Delete => Op::Delete {
            on: f.on,
            ids: ids(s, &f.a, f.on)?,
        },
        FormKind::SizeCurve => Op::SizeCurve {
            curves: ids(s, &f.a, On::Curve)?,
            sizing: Sizing {
                divisions: f.use_divisions.then_some(f.divisions),
                size: (!f.use_divisions).then_some(f.size),
                bias: f.bias,
                symmetric: f.symmetric,
            },
        },
        FormKind::SizeSurface => Op::SizeSurface {
            surfaces: ids(s, &f.a, On::Surface)?,
            size: Some(f.size),
        },
        FormKind::MeshCurve => Op::MeshCurve {
            curves: ids(s, &f.a, On::Curve)?,
            element: f.element,
            options,
        },
        FormKind::MeshSurface => Op::MeshSurface {
            surfaces: ids(s, &f.a, On::Surface)?,
            options,
        },
        FormKind::Load => Op::Load {
            set: f.set,
            on: f.on,
            ids: ids(s, &f.a, f.on)?,
            kind: f.load.kind(f.vector, f.value),
        },
        FormKind::Constraint => Op::Constraint {
            set: f.set,
            on: f.on,
            ids: ids(s, &f.a, f.on)?,
            dofs: f.dofs.0,
            value: f.value,
        },
        FormKind::Options => return Err("there is nothing to run".into()),
        FormKind::Box => Op::SolidBox {
            corner: f.xyz,
            size: f.extent,
        },
        FormKind::Cylinder => Op::SolidCylinder {
            base: f.xyz,
            axis: f.axis,
            radius: f.radius,
            height: f.height,
        },
        FormKind::ExtrudeSolid => Op::ExtrudeSolid {
            surface: one(s, &f.a, On::Surface)?,
            vector: f.vector,
        },
        FormKind::RevolveSolid => Op::RevolveSolid {
            surface: one(s, &f.a, On::Surface)?,
            origin: f.origin,
            axis: f.axis,
            degrees: f.angle,
        },
        FormKind::Solid => Op::SolidFromSurfaces(ids(s, &f.a, On::Surface)?),
        FormKind::MeshSolid => {
            let mut tet = s.settings.geometry.tet;
            tet.sanitise();
            Op::MeshSolid {
                solids: ids(s, &f.a, On::Solid)?,
                options: tet,
                smoothing: options.smoothing,
            }
        }
    })
}

/// The open form's grid.
pub fn show(ui: &mut egui::Ui, s: &mut AppState, kind: FormKind) -> Vec<Command> {
    let mut out = Vec::new();
    let mut form = std::mem::take(&mut s.geometry.form);
    fields::grid(ui, "geometry-form", |ui| {
        match rows(ui, s, kind, &mut form) {
            Some(Ok(op)) => out.push(Command::Geometry(Action::Run(Box::new(op)))),
            Some(Err(why)) if kind == FormKind::Options && why.is_empty() => {
                out.push(Command::Geometry(Action::RestoreDefaults))
            }
            Some(Err(why)) => out.push(Command::Geometry(Action::Problem(why))),
            None => {}
        }
        if let Some(why) = &s.geometry.message {
            let error = crate::theme::rgb(crate::icons::palette(ui.ctx()).error);
            ui.add_space(space::XS);
            ui.add(egui::Label::new(egui::RichText::new(why).color(error)).wrap());
        }
    });
    s.geometry.form = form;
    out
}

/// The floating form, when one is open.
pub fn window(ctx: &egui::Context, s: &mut AppState) {
    super::import::window(ctx, s);
    let Some(kind) = s.geometry.open.filter(|_| !s.geometry.docked) else {
        return;
    };
    let mut open = true;
    let mut queued = Vec::new();
    egui::Window::new(kind.label())
        .id(egui::Id::unique("geometry-window"))
        .open(&mut open)
        .collapsible(true)
        .resizable(false)
        .default_pos(ctx.content_rect().left_top() + egui::vec2(330.0, 130.0))
        .default_width(320.0)
        .show(ctx, |ui| {
            ui.set_width(320.0);
            fields::configure(ui, 128.0, s.settings.chrome.row_tint);
            queued = show(ui, s, kind);
        });
    if !open {
        queued.push(Command::Geometry(Action::Close));
    }
    for c in queued {
        crate::commands::dispatch(s, c);
    }
}
