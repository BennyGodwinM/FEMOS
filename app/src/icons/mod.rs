//! Coloured pictorial icons drawn as vectors with the egui painter, one per
//! entity type and per command, plus the program's logo.

mod art;
mod canvas;
mod sheet;

use crate::entity::Kind;
use crate::theme::{rgb, Palette};
use eframe::egui::{self, Color32, Painter, Rect, Sense};
use sf_model::{ElementKind, Load};

pub use sheet::sheet;

macro_rules! icons {
    ($($name:ident),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        pub enum Icon { $($name,)* }

        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$name,)*];
        }
    };
}

icons! {
    // Entities.
    Coord, Node, Element, ElementBar, ElementTri, ElementQuad, ElementSolid, ElementTet, ElementWedge,
    Mass, Rigid, Interp, Spring, Material, Property, LoadSet, LoadCombination, Load, Moment, Pressure, Gravity, Temperature,
    ConstraintSet, Constraint, Group, Analysis, OutputSet, OutputVector, GeoPoint, GeoCurve, GeoSurface,
    GeoSolid, Connection, Model, Mesh,
    // Files and editing.
    New, Open, Save, SaveAs, Import, Export, Undo, Redo, Copy, Delete, Preferences, Help, About,
    // Views.
    Redraw, Autoscale, Rotate, Pan, Zoom, ZoomWindow, ViewSelect, ViewOptions, ViewTop, ViewBottom,
    ViewFront, ViewBack, ViewRight, ViewLeft, ViewIso, ViewDimetric, ViewTrimetric, Wireframe, HiddenLine,
    Shaded, ShadedEdges, Labels,
    // Selecting, listing, post-processing.
    Select, SelectAll, ClearSelection, Visibility, ShowAll, List, Measure, Activate, Deform, Contour,
    Animate, Analyze, Vector,
    // Meshing, loads and constraints.
    MeshControl, MeshRegion, Extrude, Revolve, Reflect, MergeNodes, MeshQuality, NodalLoad, ElementLoad,
    NodalConstraint, Equation, PickNode, PickElement,
    // Window.
    TreePane, EditorPane, ToolboxPane, MessagesPane, TablePane, Theme, ResetLayout, ExpandAll, CollapseAll,
    NewView, View, Close, Pin, Unpin, ChevronRight, ChevronDown,
    // Post-processing.
    PostPane, PreviousSet, NextSet, Play, Pause, StepBack, StepForward, Summary, Markers,
    // Scripts.
    Script, Stop, Record,
}

/// The icon standing for an entity kind everywhere it appears.
pub fn for_kind(kind: Kind) -> Icon {
    match kind {
        Kind::CoordSys => Icon::Coord,
        Kind::Node => Icon::Node,
        Kind::Element => Icon::Element,
        Kind::Material => Icon::Material,
        Kind::Property => Icon::Property,
        Kind::LoadSet => Icon::LoadSet,
        Kind::LoadCombination => Icon::LoadCombination,
        Kind::Load => Icon::Load,
        Kind::ConstraintSet => Icon::ConstraintSet,
        Kind::Group => Icon::Group,
        Kind::Connection => Icon::Connection,
        Kind::Analysis => Icon::Analysis,
        Kind::OutputSet => Icon::OutputSet,
        Kind::OutputVector => Icon::OutputVector,
        Kind::Point => Icon::GeoPoint,
        Kind::Curve => Icon::GeoCurve,
        Kind::Surface => Icon::GeoSurface,
        Kind::Solid => Icon::GeoSolid,
    }
}

/// Elements are drawn by shape.
pub fn for_element(kind: ElementKind) -> Icon {
    use ElementKind as E;
    match kind {
        E::Rod | E::Bar | E::Beam => Icon::ElementBar,
        E::Spring | E::Bush => Icon::Spring,
        E::Mass => Icon::Mass,
        E::Tria3 | E::Tria6 => Icon::ElementTri,
        E::Quad4 | E::Quad8 | E::Shear => Icon::ElementQuad,
        E::Tetra4 | E::Tetra10 => Icon::ElementTet,
        E::Penta6 | E::Penta15 => Icon::ElementWedge,
        E::Hexa8 | E::Hexa20 => Icon::ElementSolid,
        E::Rigid => Icon::Rigid,
        E::Interp => Icon::Interp,
    }
}

pub fn for_load(load: &Load) -> Icon {
    match load {
        Load::Force { .. } => Icon::Load,
        Load::Moment { .. } | Load::RotationalVelocity { .. } => Icon::Moment,
        Load::Pressure { .. } => Icon::Pressure,
        Load::Gravity { .. } => Icon::Gravity,
        Load::NodalTemperature { .. }
        | Load::DefaultTemperature { .. }
        | Load::HeatSource { .. }
        | Load::HeatFlux { .. }
        | Load::Convection { .. } => Icon::Temperature,
        Load::EnforcedDisplacement { .. } => Icon::NodalConstraint,
    }
}

/// What the icons are drawn with, kept in the egui context so any pane can
/// draw one without being handed the settings.
#[derive(Clone, Copy)]
struct Look {
    palette: Palette,
    disabled_strength: f32,
}

fn look_id() -> egui::Id {
    egui::Id::unique("icon-look")
}

pub fn set_look(ctx: &egui::Context, palette: &Palette, disabled_strength: f32) {
    ctx.data_mut(|d| {
        d.insert_temp(
            look_id(),
            Look {
                palette: *palette,
                disabled_strength,
            },
        )
    });
}

fn look(ctx: &egui::Context) -> Look {
    ctx.data(|d| d.get_temp(look_id())).unwrap_or(Look {
        palette: Palette::dark(),
        disabled_strength: 0.45,
    })
}

/// The colours of the theme in use.
pub fn palette(ctx: &egui::Context) -> Palette {
    look(ctx).palette
}

/// Draws an icon into a square. Disabled icons are washed out.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, enabled: bool) {
    let look = look(painter.ctx());
    let side = rect.width().min(rect.height());
    let ppp = painter.pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let min = rect.center() - egui::Vec2::splat(side / 2.0);
    let ground: Color32 = rgb(look.palette.toolbar);
    let canvas = canvas::Canvas {
        painter,
        min: egui::pos2(snap(min.x), snap(min.y)),
        unit: side / 16.0,
        ppp,
        strength: if enabled { 1.0 } else { look.disabled_strength },
        ground,
    };
    art::draw(&canvas, &look.palette, icon);
}

/// An icon placed in the layout, `size` points square.
pub fn image(ui: &mut egui::Ui, icon: Icon, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), rect, icon, true);
    }
    response
}

/// A toolbar button: flat until hovered, pressed look while `on`. Named `label`
/// for UI automation.
pub fn tool_button(
    ui: &mut egui::Ui,
    icon: Icon,
    size: f32,
    label: &str,
    enabled: bool,
    on: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(size + 6.0), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        if enabled && (response.hovered() || response.has_focus()) {
            let w = if response.is_pointer_button_down_on() {
                visuals.widgets.active
            } else {
                visuals.widgets.hovered
            };
            ui.painter().rect(
                rect,
                2.0,
                w.weak_bg_fill,
                w.bg_stroke,
                egui::StrokeKind::Inside,
            );
        } else if on {
            let w = visuals.widgets.active;
            ui.painter().rect(
                rect,
                2.0,
                w.weak_bg_fill,
                w.bg_stroke,
                egui::StrokeKind::Inside,
            );
        }
        paint(ui.painter(), rect.shrink(3.0), icon, enabled);
    }
    response
}

/// A small button sized to the text line, for captions and tabs.
pub fn small_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let side = ui.spacing().interact_size.y - 2.0;
    tool_button(ui, icon, (side - 6.0).max(12.0), label, true, false)
}

/// A decoded picture of the logo tile: width, height, RGBA.
pub fn logo(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    data.truncate(info.buffer_size());
    Some((info.width, info.height, data))
}

pub const LOGO_256: &[u8] = include_bytes!("../../../assets/icon-256.png");

#[cfg(test)]
mod tests {
    use super::*;

    /// How many shapes an icon puts on the screen.
    pub(crate) fn shapes(icon: Icon) -> usize {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint(
                ui.painter(),
                Rect::from_min_size(egui::pos2(10.0, 10.0), egui::Vec2::splat(16.0)),
                icon,
                true,
            );
        });
        // Nothing is uploaded here, so the font texture is discarded on purpose.
        out.textures_delta.clear();
        out.shapes.len()
    }

    #[test]
    fn every_icon_draws_something() {
        for &icon in Icon::ALL {
            assert!(shapes(icon) > 0, "{icon:?}");
        }
    }

    #[test]
    fn every_entity_kind_has_its_own_icon() {
        let mut seen = std::collections::HashSet::new();
        for k in Kind::ALL {
            assert!(seen.insert(for_kind(k)), "{k:?} shares an icon");
            assert!(shapes(for_kind(k)) > 0);
        }
    }

    #[test]
    fn the_logo_decodes() {
        assert!(logo(LOGO_256)
            .is_some_and(|(w, h, d)| w == 256 && h == 256 && d.len() == 256 * 256 * 4));
    }
}
