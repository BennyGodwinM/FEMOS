//! The graphics window: camera, mouse, picking and the frame around the
//! OpenGL drawing in [`crate::gfx`]. All viewport state stays in [`Viewport`].

use crate::document::{Active, Document};
use crate::entity::{EntityRef, Kind};
use crate::gfx::config::{colors, Action, Button, Chord, DisplayMode, MouseTool, SelectMode, View};
use crate::gfx::geometry::{self, Built, Inputs};
use crate::gfx::{overlay, panels, renderer};
use crate::log::MessageLog;
use crate::settings::Graphics;
use crate::theme::{rgb, Palette, ThemeChoice};
use eframe::egui::{self, Align2, FontId, Mesh, PointerButton, Pos2, Rect, Sense, Shape, Vec2};
use glam::{Quat, Vec3};
use sf_model::{Id, Model, Results};
use sf_scene::{Camera, PickMode, PickWhat, Picker, Projection};
use std::collections::BTreeSet;
use std::sync::Arc;

#[allow(unused_imports)] // For the post-processing panes.
pub use crate::gfx::geometry::{DeformScale, Range, ResultDisplay};

/// A pick asked for without a mouse (`--show`), in fractions of the window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scripted {
    Click([f32; 2]),
    Box([f32; 4]),
}

/// Height the title lines take, left clear by autoscale.
const TITLE_ROOM: f32 = 44.0;

/// Frames drawn before a scripted pick, so the window has its final size.
const SCRIPT_AFTER: u32 = 4;

/// Everything the buffers were built from.
struct Key {
    model: Model,
    results: Results,
    hidden: BTreeSet<EntityRef>,
    graphics: Graphics,
    theme: ThemeChoice,
    display: ResultDisplay,
    sets: [Option<u32>; 3],
}

fn active_sets(a: Active) -> [Option<u32>; 3] {
    [a.load_set, a.constraint_set, a.output_set]
}

impl Key {
    fn matches(&self, doc: &Document, graphics: &Graphics, theme: ThemeChoice, display: &ResultDisplay) -> bool {
        self.theme == theme
            && self.sets == active_sets(doc.active)
            && self.display == *display
            && self.hidden == doc.hidden
            && self.graphics == *graphics
            && self.results == doc.results
            && self.model == doc.model
    }
}

#[derive(Default)]
pub struct Viewport {
    /// Result display, for panes to drive.
    pub display: ResultDisplay,
    pub camera: Camera,
    pub view_select_open: bool,
    pub rotate_open: bool,
    /// A toolbar tool holding the left button.
    pub tool: Option<MouseTool>,
    renderer: renderer::Renderer,
    built: Option<Arc<Built>>,
    key: Option<Box<Key>>,
    /// Counts rebuilds, so cached labels know when they are stale.
    version: u64,
    highlighted: BTreeSet<EntityRef>,
    /// Size of the drawing area in points at the last frame.
    size: Vec2,
    /// The camera was placed by the user, so it is not refitted on resize.
    moved: bool,
    fit_wanted: bool,
    started: bool,
    pending_view: Option<View>,
    /// The drag in progress and where it began.
    drag: Option<(Action, Pos2)>,
    scripted: Vec<Scripted>,
    frames: u32,
    labels: overlay::LabelCache,
    /// Width the legend took when last drawn.
    legend_width: f32,
    reported_error: bool,
}

fn gv(v: Vec2) -> glam::Vec2 {
    glam::Vec2::new(v.x, v.y)
}

impl Viewport {
    /// A different model was opened: forget its results and fit again.
    pub fn document_replaced(&mut self) {
        self.display = ResultDisplay::default();
        self.key = None;
        self.built = None;
        self.moved = false;
        self.fit_wanted = true;
    }

    /// Builds the buffers again at the next frame.
    pub fn redraw(&mut self) {
        self.key = None;
    }

    /// Autoscale at the next frame.
    pub fn fit(&mut self) {
        self.fit_wanted = true;
    }

    /// Turns to a named view, keeping target and zoom unless still auto-fitted.
    pub fn set_view(&mut self, view: View) {
        self.camera.set_view(view.standard());
        self.pending_view = Some(view);
        if !self.moved {
            self.fit_wanted = true;
        }
    }

    /// Turns the model about a screen axis (0 = right, 1 = up, 2 = out).
    pub fn rotate_screen(&mut self, axis: usize, degrees: f32) {
        let unit = [Vec3::X, Vec3::Y, Vec3::Z][axis.min(2)];
        let old = self.camera.orientation;
        // The model turns by +degrees, so the camera turns the other way.
        let new = (old * Quat::from_axis_angle(unit, -degrees.to_radians())).normalize();
        self.camera.orientation = new;
        if let Some(pivot) = self.camera.rotation_center {
            self.camera.target = pivot + new * old.inverse() * (self.camera.target - pivot);
        }
        self.moved = true;
    }

    pub fn script(&mut self, s: Scripted) {
        self.scripted.push(s);
    }

    /// Draws the window and handles the mouse. Returns an entity picked this
    /// frame, so the tree can show it.
    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        doc: &mut Document,
        graphics: &mut Graphics,
        theme: ThemeChoice,
        palette: &Palette,
        log: &mut MessageLog,
    ) -> Option<EntityRef> {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if rect.width() < 2.0 || rect.height() < 2.0 {
            return None;
        }
        self.frames = self.frames.saturating_add(1);
        let c = colors(graphics, theme);
        let mut mesh = Mesh::default();
        mesh.colored_vertex(rect.left_top(), rgb(c.top));
        mesh.colored_vertex(rect.right_top(), rgb(c.top));
        mesh.colored_vertex(rect.right_bottom(), rgb(c.bottom));
        mesh.colored_vertex(rect.left_bottom(), rgb(c.bottom));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        let painter = ui.painter_at(rect);
        painter.add(Shape::mesh(mesh));

        self.apply_camera_settings(graphics);
        let resized = self.size != rect.size();
        self.size = rect.size();

        // Comparing the whole model costs time, so not while the camera moves.
        let moving = self.drag.is_some_and(|d| d.0 != Action::Select);
        let rebuilt = !(moving && self.built.is_some()) && self.rebuild(doc, graphics, theme);
        self.place_camera(graphics, resized);

        let mut picked = None;
        self.mouse(ui, &response, rect, doc, graphics, &mut picked);
        if self.frames >= SCRIPT_AFTER {
            for s in std::mem::take(&mut self.scripted) {
                let at = |x: f32, y: f32| glam::Vec2::new(x * rect.width(), y * rect.height());
                match s {
                    Scripted::Click([x, y]) => picked = self.click(at(x, y), false, doc, graphics).or(picked),
                    Scripted::Box([x0, y0, x1, y1]) => {
                        picked = self.box_select(at(x0, y0), at(x1, y1), false, doc, graphics).or(picked)
                    }
                }
            }
        } else if !self.scripted.is_empty() {
            ui.ctx().request_repaint();
        }

        let Some(built) = self.built.clone() else { return picked };
        if rebuilt || self.highlighted != doc.selection.items {
            self.highlighted = doc.selection.items.clone();
            let i = Inputs {
                model: &doc.model,
                results: &doc.results,
                hidden: &doc.hidden,
                active: doc.active,
                graphics,
                theme,
                display: &self.display,
            };
            self.renderer.set_highlight(geometry::highlight(&i, &built, &self.highlighted));
        }

        match self.renderer.error() {
            None => {
                let frame = self.frame(ui.ctx().pixels_per_point(), graphics, &built);
                painter.add(self.renderer.callback(ui.ctx().clone(), rect, frame));
            }
            Some(e) => {
                if !self.reported_error {
                    self.reported_error = true;
                    log.error(format!("The 3D view cannot be drawn: {e}."));
                }
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    format!("The 3D view cannot be drawn.\n{e}"),
                    FontId::proportional(egui::TextStyle::Body.resolve(ui.style()).size),
                    rgb(palette.error),
                );
            }
        }

        self.overlays(ui, &painter, rect, doc, graphics, theme, palette, &built);
        if let Some((Action::Select, from)) = self.drag {
            if let Some(to) = response.interact_pointer_pos() {
                let r = Rect::from_two_pos(from, to);
                painter.rect_filled(r, 0.0, rgb(palette.accent).gamma_multiply(0.12));
                painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, rgb(palette.accent)), egui::StrokeKind::Inside);
            }
        }
        panels::show(ui, rect, self, doc, graphics);
        picked
    }

    fn apply_camera_settings(&mut self, graphics: &Graphics) {
        let v = &graphics.view;
        if !self.started {
            self.started = true;
            self.camera.set_view(self.pending_view.unwrap_or(v.default_view).standard());
            self.fit_wanted = true;
        }
        self.camera.projection = if v.perspective { Projection::Perspective } else { Projection::Orthographic };
        self.camera.fov_y_deg = v.fov_deg;
        self.camera.rotate_speed = v.rotate_speed;
        self.camera.fit_margin = v.fit_margin;
        self.camera.rotation_center = v.rotate_about_center.then_some(self.camera.scene_center);
    }

    /// Rebuilds the buffers if anything they came from changed.
    fn rebuild(&mut self, doc: &Document, graphics: &Graphics, theme: ThemeChoice) -> bool {
        if self.key.as_ref().is_some_and(|k| k.matches(doc, graphics, theme, &self.display)) {
            return false;
        }
        let built = geometry::build(&Inputs {
            model: &doc.model,
            results: &doc.results,
            hidden: &doc.hidden,
            active: doc.active,
            graphics,
            theme,
            display: &self.display,
        });
        // The first geometry to appear in an empty view is brought into sight.
        if self.built.as_ref().is_none_or(|b| b.bounds.is_none()) && built.bounds.is_some() {
            self.fit_wanted = true;
        }
        self.camera.set_scene_bounds(built.bounds.unwrap_or((Vec3::NEG_ONE, Vec3::ONE)));
        let built = Arc::new(built);
        self.renderer.set_scene(built.clone());
        self.built = Some(built);
        self.version += 1;
        self.key = Some(Box::new(Key {
            model: doc.model.clone(),
            results: doc.results.clone(),
            hidden: doc.hidden.clone(),
            graphics: graphics.clone(),
            theme,
            display: self.display.clone(),
            sets: active_sets(doc.active),
        }));
        true
    }

    fn place_camera(&mut self, graphics: &Graphics, resized: bool) {
        if !(self.fit_wanted || (resized && !self.moved)) {
            return;
        }
        let Some(built) = &self.built else { return };
        self.fit_wanted = false;
        self.moved = false;
        // Room kept clear for the legend.
        let inset = if built.contour.is_some() && graphics.view.show_legend {
            self.legend_width.max(overlay::legend_room(graphics)).min(self.size.x * 0.4)
        } else {
            0.0
        };
        // And for the title lines at the top left.
        let title = if graphics.view.show_title { TITLE_ROOM.min(self.size.y * 0.15) } else { 0.0 };
        fit_points(&mut self.camera, &built.fit_points, built.bounds, gv(self.size), [inset, title]);
        if graphics.view.rotate_about_center {
            self.camera.rotation_center = Some(self.camera.scene_center);
        }
    }

    fn mouse(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: Rect,
        doc: &mut Document,
        graphics: &Graphics,
        picked: &mut Option<EntityRef>,
    ) {
        let v = &graphics.view;
        let modifiers = ui.input(|i| i.modifiers);
        let chord = |b: Button| Chord { button: b, shift: modifiers.shift, ctrl: modifiers.command, alt: modifiers.alt };
        let buttons = [
            (PointerButton::Primary, Button::Left),
            (PointerButton::Middle, Button::Middle),
            (PointerButton::Secondary, Button::Right),
        ];
        let local = |p: Pos2| gv(p - rect.min);

        for (pointer, button) in buttons {
            if response.drag_started_by(pointer) && self.drag.is_none() {
                let from = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
                let tool = self.tool.filter(|_| button == Button::Left).map(|t| match t {
                    MouseTool::Pan => Action::Pan,
                    MouseTool::Zoom => Action::Zoom,
                    MouseTool::ZoomWindow => Action::Select,
                });
                self.drag = tool.or_else(|| v.mouse.action(chord(button))).zip(from);
            }
        }
        if let Some((action, from)) = self.drag {
            let delta = response.drag_delta();
            if delta != Vec2::ZERO && action != Action::Select {
                match action {
                    Action::Rotate => self.camera.rotate(delta.x, delta.y),
                    Action::Pan => self.camera.pan(delta.x, delta.y, rect.height()),
                    Action::Zoom => {
                        let factor = (-delta.y * v.drag_zoom_speed).exp();
                        self.camera.zoom(factor, local(from), gv(rect.size()));
                    }
                    Action::Select => {}
                }
                self.moved = true;
            }
            if response.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
                if action == Action::Select {
                    let to = response.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos()));
                    if let Some(to) = to {
                        let toggle = modifiers.command;
                        if self.tool == Some(MouseTool::ZoomWindow) {
                            self.tool = None;
                            self.zoom_window(local(from), local(to));
                        } else {
                            *picked = self.box_select(local(from), local(to), toggle, doc, graphics);
                        }
                    }
                }
                self.drag = None;
                ui.ctx().request_repaint();
            }
        }

        for (pointer, button) in buttons {
            if response.clicked_by(pointer) && v.mouse.action(chord(button)) == Some(Action::Select) {
                if let Some(p) = response.interact_pointer_pos() {
                    *picked = self.click(local(p), modifiers.command, doc, graphics);
                }
            }
        }

        if response.hovered() {
            let notches: f32 = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                            egui::MouseWheelUnit::Line => delta.y,
                            egui::MouseWheelUnit::Point => delta.y / 50.0,
                            egui::MouseWheelUnit::Page => delta.y * 3.0,
                        }),
                        _ => None,
                    })
                    .sum()
            });
            if notches != 0.0 && notches.is_finite() {
                if let Some(p) = response.hover_pos() {
                    let sign = if v.mouse.wheel_reverse { -1.0 } else { 1.0 };
                    let factor = v.zoom_step.powf((sign * notches).clamp(-10.0, 10.0));
                    // Stops before the numbers stop meaning anything.
                    let next = self.camera.half_height / factor;
                    let size = self.camera.scene_radius;
                    if next > size * 1e-5 && next < size * 1e4 {
                        self.camera.zoom(factor, local(p), gv(rect.size()));
                        self.moved = true;
                    }
                }
            }
        }
    }

    /// Makes a dragged box fill the window.
    fn zoom_window(&mut self, a: glam::Vec2, b: glam::Vec2) {
        let size = gv(self.size);
        let dragged = (a - b).abs();
        if dragged.x < 4.0 || dragged.y < 4.0 {
            return;
        }
        let factor = (size.x / dragged.x).min(size.y / dragged.y);
        // Bring the box centre to the middle, then magnify about the middle.
        let off = (a + b) * 0.5 - size * 0.5;
        self.camera.pan(-off.x, -off.y, size.y);
        self.camera.zoom(factor, size * 0.5, size);
        self.moved = true;
    }

    /// Picks under a point given in points from the window's corner.
    fn click(
        &mut self,
        at: glam::Vec2,
        toggle: bool,
        doc: &mut Document,
        graphics: &Graphics,
    ) -> Option<EntityRef> {
        let built = self.built.as_ref()?;
        let v = &graphics.view;
        let picker = Picker::new(&built.scene, &self.camera, gv(self.size));
        let found = match v.select_mode {
            SelectMode::Node => picker.pick_node(at, v.pick_tolerance).map(|id| EntityRef::new(Kind::Node, id)),
            SelectMode::Element => {
                picker.pick_element(at, v.pick_tolerance).map(|id| EntityRef::new(Kind::Element, id))
            }
        };
        match found {
            Some(r) if toggle => doc.selection.toggle(r),
            Some(r) => doc.selection.set(r),
            None if !toggle => doc.selection.clear(),
            None => {}
        }
        found.filter(|r| doc.selection.contains(*r))
    }

    /// Selects what a box holds. With `toggle`, adds it, or removes it when
    /// all of it is already selected.
    fn box_select(
        &mut self,
        a: glam::Vec2,
        b: glam::Vec2,
        toggle: bool,
        doc: &mut Document,
        graphics: &Graphics,
    ) -> Option<EntityRef> {
        let built = self.built.as_ref()?;
        let v = &graphics.view;
        let picker = Picker::new(&built.scene, &self.camera, gv(self.size));
        let (what, kind) = match v.select_mode {
            SelectMode::Node => (PickWhat::Nodes, Kind::Node),
            SelectMode::Element => (PickWhat::Elements, Kind::Element),
        };
        let mode = if v.box_touching { PickMode::Touching } else { PickMode::Inside };
        let ids: Vec<Id> = picker.pick_box(sf_scene::Rect::from_corners(a, b), mode, what, v.box_visible_only);
        let found: Vec<EntityRef> = ids.into_iter().map(|id| EntityRef::new(kind, id)).collect();
        if !toggle {
            doc.selection.set_many(found.iter().copied());
        } else if found.iter().all(|r| doc.selection.contains(*r)) {
            for r in &found {
                if doc.selection.contains(*r) {
                    doc.selection.toggle(*r);
                }
            }
        } else {
            doc.selection.items.extend(found.iter().copied());
            doc.selection.primary = found.first().copied().or(doc.selection.primary);
        }
        found.first().copied().filter(|r| doc.selection.contains(*r))
    }

    fn frame(&self, ppp: f32, graphics: &Graphics, built: &Built) -> renderer::Frame {
        let v = &graphics.view;
        let aspect = self.size.x / self.size.y;
        renderer::Frame {
            view: self.camera.view(),
            proj: self.camera.proj(aspect),
            ppp,
            world_per_pixel: 2.0 * self.camera.half_height / (self.size.y * ppp).max(1.0),
            faces: v.display_mode != DisplayMode::Wireframe,
            depth_only: v.display_mode == DisplayMode::HiddenLine,
            edges: v.display_mode != DisplayMode::Shaded || v.free_edges_only,
            contour: built.contour.is_some(),
            contour_levels: v.contour_levels,
            contour_lighting: v.contour_lighting,
            no_data: v.no_data,
            ambient: v.ambient,
            diffuse: v.diffuse,
            hidden_opacity: v.hidden_opacity,
            highlight_fill: v.highlight_fill,
            widths: renderer::Widths {
                edge: v.edge_width,
                line: v.line_width,
                connector: v.connector_width,
                symbol: v.symbol_width,
                highlight: v.highlight_width,
                node: v.node_size,
                selected_node: v.selected_node_size,
                mass: v.mass_size,
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn overlays(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        doc: &Document,
        graphics: &Graphics,
        theme: ThemeChoice,
        palette: &Palette,
        built: &Built,
    ) {
        let v = &graphics.view;
        let c = colors(graphics, theme);
        let size = egui::TextStyle::Body.resolve(ui.style()).size;
        let note = self.labels.draw(
            painter,
            rect,
            &self.camera,
            built,
            self.version,
            graphics,
            &c.extra,
        );
        if v.show_title {
            let m = &doc.model;
            let mut text = if m.title.is_empty() { doc.file_name() } else { m.title.clone() };
            if !m.units.is_empty() {
                text.push_str(&format!("\nUnits: {}", m.units));
            }
            if let Some(scale) = built.deformed {
                text.push_str(&format!("\nDeformed shape, scale {}", overlay::format_scale(scale)));
            }
            painter.text(
                rect.left_top() + egui::vec2(8.0, 6.0),
                Align2::LEFT_TOP,
                text,
                FontId::proportional(size),
                rgb(palette.weak),
            );
        }
        if let Some(info) = built.contour.as_ref().filter(|_| v.show_legend) {
            let width = overlay::legend(painter, rect, info, graphics, palette, size);
            if (width - self.legend_width).abs() > 1.0 {
                self.legend_width = width;
                if !self.moved {
                    self.fit_wanted = true;
                    ui.ctx().request_repaint();
                }
            }
        }
        if v.show_view_axes {
            overlay::axes(painter, rect, &self.camera, graphics, size);
        }
        if let Some(note) = note {
            painter.text(
                rect.center_bottom() - egui::vec2(0.0, 6.0),
                Align2::CENTER_BOTTOM,
                note,
                FontId::proportional(size),
                rgb(palette.weak),
            );
        }
    }
}

/// Centres and zooms so every point is on screen, leaving `inset` = [right, top]
/// points clear. Orthographic views are fitted to the points themselves,
/// perspective ones to their box.
pub fn fit_points(
    camera: &mut Camera,
    points: &[Vec3],
    bounds: Option<(Vec3, Vec3)>,
    size: glam::Vec2,
    [inset, top]: [f32; 2],
) {
    let size = size.max(glam::Vec2::ONE);
    let width = (size.x - inset).max(1.0);
    let height = (size.y - top).max(1.0);
    let bounds = bounds.unwrap_or((Vec3::NEG_ONE, Vec3::ONE));
    camera.fit(bounds, width / height);
    // Fitted for the clear part, then shown in the whole window.
    let widen = size.y / height;
    if camera.projection == Projection::Orthographic {
        let (right, up) = (camera.right(), camera.up());
        let mut lo = glam::Vec2::MAX;
        let mut hi = glam::Vec2::MIN;
        for p in points {
            let q = glam::Vec2::new(p.dot(right), p.dot(up));
            lo = lo.min(q);
            hi = hi.max(q);
        }
        let extent = (hi - lo) * 0.5;
        let h = extent.y.max(extent.x * height / width);
        if h > 0.0 && h.is_finite() {
            let mid = (lo + hi) * 0.5;
            let t = camera.target;
            camera.target = t + right * (mid.x - t.dot(right)) + up * (mid.y - t.dot(up));
            camera.half_height = h * camera.fit_margin;
        }
    }
    camera.half_height *= widen;
    camera.pan(-inset * 0.5, top * 0.5, size.y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sf_scene::StandardView;

    #[test]
    fn fitting_survives_empty_and_single_point_models() {
        for (points, bounds) in [(vec![], None), (vec![Vec3::ONE], Some((Vec3::ONE, Vec3::ONE)))] {
            let mut c = Camera::default();
            fit_points(&mut c, &points, bounds, glam::Vec2::new(800.0, 600.0), [100.0, 40.0]);
            assert!(c.half_height > 0.0 && c.half_height.is_finite() && c.target.is_finite());
            assert!(c.view_proj(1.3).is_finite());
        }
    }

    #[test]
    fn a_fitted_box_is_inside_the_window_left_of_the_inset() {
        let mut c = Camera::default();
        c.set_view(StandardView::Top);
        let corners = [Vec3::ZERO, Vec3::new(400.0, 300.0, 0.0)];
        let size = glam::Vec2::new(800.0, 600.0);
        fit_points(&mut c, &corners, Some((corners[0], corners[1])), size, [160.0, 40.0]);
        for p in corners {
            let s = c.project(p, size).map(|s| s.truncate()).unwrap_or(glam::Vec2::NAN);
            assert!(s.x > 0.0 && s.x < 640.0 && s.y > 40.0 && s.y < 600.0, "{s}");
        }
    }

    #[test]
    fn clicking_picks_and_ctrl_toggles() {
        let mut doc = Document::new(crate::demo::model(), 1);
        let graphics = Graphics::default();
        let mut v = Viewport { size: Vec2::new(800.0, 600.0), ..Viewport::default() };
        v.apply_camera_settings(&graphics);
        v.set_view(View::Top);
        v.rebuild(&doc, &graphics, ThemeChoice::Dark);
        v.place_camera(&graphics, true);
        let centre_of_node_1 = v.camera.project(Vec3::ZERO, gv(v.size)).map(|s| s.truncate()).unwrap_or_default();
        let inside = centre_of_node_1 + glam::Vec2::new(20.0, -20.0);
        let e = EntityRef::new(Kind::Element, 1);
        assert_eq!(v.click(inside, false, &mut doc, &graphics), Some(e));
        assert!(doc.selection.contains(e));
        v.click(inside, true, &mut doc, &graphics);
        assert!(doc.selection.items.is_empty());
        v.box_select(glam::Vec2::ZERO, gv(v.size), false, &mut doc, &graphics);
        assert_eq!(doc.selection.items.len(), doc.model.elements.len());
    }
}
