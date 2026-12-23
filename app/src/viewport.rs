//! The graphics window: camera, mouse, picking and the frame around the
//! OpenGL drawing in [`crate::gfx`]. All viewport state stays in [`Viewport`].

use crate::document::{Active, Document};
use crate::entity::{EntityRef, Kind};
use crate::gfx::config::{colors, Action, Button, Chord, DisplayMode, MouseTool, SelectMode, View};
use crate::gfx::geometry::{self, Built, Inputs};
use crate::gfx::{overlay, panels, renderer};
use crate::log::MessageLog;
use crate::post::anim::{self, Mode, Player, Swing};
use crate::post::format::NumberFormat;
use crate::post::query;
use crate::post::settings::PostSettings;
use crate::settings::Graphics;
use crate::theme::stroke;
use crate::theme::{rgb, Palette, ThemeChoice};
use eframe::egui::{self, Align2, FontId, Mesh, PointerButton, Pos2, Rect, Sense, Shape, Vec2};
use glam::{Quat, Vec3};
use sf_model::{Id, ResultKind, Results};
use sf_scene::{
    auto_deform_scale, extremes, Camera, ContourValues, PickIndex, PickMode, PickWhat, Picker,
    Projection,
};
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
    /// The document's revision, in place of a copy of its model and results.
    revision: u64,
    /// Output sets and vectors, in case results were added without a revision.
    results: (usize, usize),
    hidden: BTreeSet<EntityRef>,
    graphics: Graphics,
    theme: ThemeChoice,
    display: ResultDisplay,
    sets: [Option<u32>; 3],
    animation: AnimationKey,
    /// The legend's set title carries numbers in this format.
    value_format: NumberFormat,
    /// Criteria, vector and freebody settings shape the buffers.
    post: PostSettings,
}

/// What of the animation the buffers depend on.
#[derive(Clone, Copy, PartialEq, Debug)]
struct AnimationKey {
    mode: Mode,
    common_scale: bool,
    common_range: bool,
    most_sets: usize,
}

impl AnimationKey {
    fn of(player: &Player, post: &PostSettings) -> AnimationKey {
        AnimationKey {
            mode: player.mode,
            common_scale: post.common_scale,
            common_range: post.common_range,
            most_sets: post.animation_sets,
        }
    }
}

/// The scale and colour range every frame of a multi-set animation uses.
#[derive(Clone, Default)]
struct Shared {
    scale: Option<f32>,
    range: Option<(f64, f64)>,
    vector: Option<String>,
}

fn active_sets(a: Active) -> [Option<u32>; 3] {
    [a.load_set, a.constraint_set, a.output_set]
}

impl Key {
    fn matches(
        &self,
        doc: &Document,
        graphics: &Graphics,
        theme: ThemeChoice,
        display: &ResultDisplay,
        post: &PostSettings,
    ) -> bool {
        self.theme == theme
            && self.post == *post
            && self.sets == active_sets(doc.active)
            && self.display == *display
            && self.hidden == doc.hidden
            && self.graphics == *graphics
            && self.results == results_shape(&doc.results)
            && self.revision == doc.revision()
    }
}

fn results_shape(r: &Results) -> (usize, usize) {
    (r.sets.len(), r.sets.iter().map(|s| s.vectors.len()).sum())
}

#[derive(Default)]
pub struct Viewport {
    /// Result display, for panes to drive.
    pub display: ResultDisplay,
    /// Animation state. Start and stop it with [`Viewport::animate`] and
    /// [`Viewport::stop_animation`].
    pub player: Player,
    /// Whether the shape was deformed before animating.
    deformed_before: bool,
    /// Built buffers of each output set in a multi-set animation.
    frames_built: Vec<Option<Arc<Built>>>,
    shared: Shared,
    /// Which uploaded scene shows.
    scene_index: usize,
    /// The first output set of a multi-set animation, from 0.
    first_set: usize,
    last_time: Option<f64>,
    /// The value under the last click: where, and what to say.
    query: Option<(glam::Vec2, String)>,
    clicked: Option<(glam::Vec2, EntityRef)>,
    pub camera: Camera,
    pub view_select_open: bool,
    pub rotate_open: bool,
    /// A toolbar tool holding the left button.
    pub tool: Option<MouseTool>,
    renderer: renderer::Renderer,
    built: Option<Arc<Built>>,
    /// Spatial index of `built.scene`, cleared whenever that is replaced.
    pick: PickIndex,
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
    /// The imported CAD shape drawn over the model, and a click on it.
    pub cad: Option<crate::gmsh::CadDisplay>,
    pub cad_clicked: Option<i64>,
}

fn gv(v: Vec2) -> glam::Vec2 {
    glam::Vec2::new(v.x, v.y)
}

impl Viewport {
    /// A different model was opened: forget its results and fit again.
    pub fn document_replaced(&mut self) {
        self.display = ResultDisplay::default();
        self.player.stop();
        self.frames_built.clear();
        self.query = None;
        self.key = None;
        self.built = None;
        self.pick.clear();
        self.moved = false;
        self.fit_wanted = true;
    }

    /// The contour's range as last drawn.
    pub fn contour_range(&self) -> Option<(f64, f64)> {
        self.built
            .as_ref()
            .and_then(|b| b.contour.as_ref())
            .map(|c| (c.min, c.max))
    }

    /// Starts (or restarts) an animation.
    pub fn animate(&mut self, mode: Mode) {
        if mode == Mode::Off {
            return self.stop_animation();
        }
        if !self.player.active() {
            self.deformed_before = self.display.deform;
        }
        self.first_set = 0;
        self.player.start(mode);
        self.display.animate = true;
        self.display.deform = true;
        self.query = None;
        self.last_time = None;
    }

    pub fn stop_animation(&mut self) {
        if self.player.active() {
            self.display.deform = self.deformed_before;
        }
        self.player.stop();
        self.display.animate = false;
        self.frames_built.clear();
    }

    /// Animates the output sets from `first` (from 0) to the last one.
    pub fn animate_sets_from(&mut self, first: usize) {
        self.animate(Mode::Sets);
        self.first_set = first;
        self.frames_built.clear();
    }

    /// Number of frames of the animation running.
    pub fn frame_count(&self, results: &Results, post: &PostSettings) -> usize {
        match self.player.mode {
            Mode::Off => 0,
            Mode::Single => post.animation_frames.max(2) as usize,
            Mode::Sets => results
                .sets
                .len()
                .saturating_sub(self.first_set)
                .min(post.animation_sets),
        }
    }

    /// The output set a multi-set animation is showing, numbered from 1.
    pub fn animated_set(&self) -> Option<u32> {
        (self.player.mode == Mode::Sets)
            .then(|| u32::try_from(self.scene_index + 1).ok())
            .flatten()
    }

    /// The vertex shift of the frame showing: deflection times this.
    fn morph(&self, doc: &Document, post: &PostSettings) -> f32 {
        if self.player.mode != Mode::Single {
            return 0.0;
        }
        let kind = geometry::shown_set(&doc.results, &self.display, doc.active).map(|s| &s.kind);
        let swing = match kind {
            Some(ResultKind::Mode { .. } | ResultKind::Buckling { .. }) => post.mode_swing,
            Some(_) => post.static_swing,
            None => Swing::Full,
        };
        let factors = anim::factors(post.animation_frames, swing);
        factors[self.player.frame % factors.len()] - 1.0
    }

    /// Moves the animation on with the clock and asks for the next repaint.
    fn tick(&mut self, ctx: &egui::Context, doc: &Document, post: &PostSettings) {
        if !(self.player.active() && self.player.playing) {
            self.last_time = None;
            return;
        }
        if doc.results.sets.is_empty() {
            self.stop_animation();
            return;
        }
        let now = ctx.input(|i| i.time);
        let dt = self.last_time.map_or(0.0, |t| (now - t) as f32);
        self.last_time = Some(now);
        let len = self.frame_count(&doc.results, post);
        self.player.advance(dt, post.animation_fps, len);
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(
            1.0 / post.animation_fps.clamp(0.5, 60.0),
        ));
    }

    /// Turns the camera to a stored orientation, fitted at the next frame.
    pub fn restore_orientation(&mut self, q: Quat) {
        self.camera.orientation = q;
        self.started = true;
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
        post: &PostSettings,
        palette: &Palette,
        log: &mut MessageLog,
    ) -> Option<EntityRef> {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Graphics view"));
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

        // Rebuilding costs time, so not while the camera moves.
        let moving = self.drag.is_some_and(|d| d.0 != Action::Select);
        self.tick(ui.ctx(), doc, post);
        let rebuilt = !(moving && self.built.is_some()) && self.rebuild(doc, graphics, theme, post);
        self.place_camera(graphics, resized);

        let mut picked = None;
        self.mouse(ui, &response, rect, doc, graphics, &mut picked);
        if let (Some(cad), Some(at), true) = (
            &self.cad,
            response.interact_pointer_pos(),
            response.clicked(),
        ) {
            let at = gv(at - rect.min);
            self.cad_clicked = crate::gmsh::view::pick(&cad.shape, &self.camera, gv(self.size), at);
        }
        if self.frames >= SCRIPT_AFTER {
            for s in std::mem::take(&mut self.scripted) {
                let at = |x: f32, y: f32| glam::Vec2::new(x * rect.width(), y * rect.height());
                match s {
                    Scripted::Click([x, y]) => {
                        picked = self.click(at(x, y), false, doc, graphics).or(picked)
                    }
                    Scripted::Box([x0, y0, x1, y1]) => {
                        picked = self
                            .box_select(at(x0, y0), at(x1, y1), false, doc, graphics)
                            .or(picked)
                    }
                }
            }
        } else if !self.scripted.is_empty() {
            ui.ctx().request_repaint();
        }

        let Some(built) = self.built.clone() else {
            return picked;
        };
        self.answer_click(doc, graphics, post, log);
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
                post,
            };
            self.renderer
                .set_highlight(geometry::highlight(&i, &built, &self.highlighted));
        }

        match self.renderer.error() {
            None => {
                let frame = self.frame(
                    ui.ctx().pixels_per_point(),
                    graphics,
                    &built,
                    self.morph(doc, post),
                );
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

        self.overlays(
            ui, &painter, rect, doc, graphics, theme, post, palette, &built,
        );
        if let Some((Action::Select, from)) = self.drag {
            if let Some(to) = response.interact_pointer_pos() {
                let r = Rect::from_two_pos(from, to);
                painter.rect_filled(
                    r,
                    crate::theme::tokens::SQUARE,
                    rgb(palette.accent).gamma_multiply(0.12),
                );
                painter.rect_stroke(
                    r,
                    0.0,
                    egui::Stroke::new(stroke::THIN, rgb(palette.accent)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        panels::show(ui, rect, self, doc, graphics);
        picked
    }

    fn apply_camera_settings(&mut self, graphics: &Graphics) {
        let v = &graphics.view;
        if !self.started {
            self.started = true;
            self.camera
                .set_view(self.pending_view.unwrap_or(v.default_view).standard());
            self.fit_wanted = true;
        }
        self.camera.projection = if v.perspective {
            Projection::Perspective
        } else {
            Projection::Orthographic
        };
        self.camera.fov_y_deg = v.fov_deg;
        self.camera.rotate_speed = v.rotate_speed;
        self.camera.fit_margin = v.fit_margin;
        self.camera.rotation_center = v.rotate_about_center.then_some(self.camera.scene_center);
    }

    /// Rebuilds the buffers if anything they came from changed.
    fn rebuild(
        &mut self,
        doc: &Document,
        graphics: &Graphics,
        theme: ThemeChoice,
        post: &PostSettings,
    ) -> bool {
        let animation = AnimationKey::of(&self.player, post);
        let fresh = !self.key.as_ref().is_some_and(|k| {
            k.animation == animation
                && k.value_format == post.value_format
                && k.matches(doc, graphics, theme, &self.display, post)
        });
        let sets = if self.player.mode == Mode::Sets {
            self.frame_count(&doc.results, post)
        } else {
            0
        };
        let index = if sets > 0 {
            self.first_set + self.player.frame % sets
        } else {
            0
        };
        if !fresh && index == self.scene_index {
            return false;
        }
        if fresh {
            self.query = None;
            self.frames_built.clear();
            self.frames_built.resize(self.first_set + sets, None);
            self.shared = if sets > 0 {
                self.common(doc, graphics, post, sets)
            } else {
                Shared::default()
            };
        }
        self.scene_index = index;
        // A set already built and uploaded only needs showing.
        if let Some(Some(built)) = self.frames_built.get(index) {
            self.built = Some(built.clone());
            self.reindex();
            self.version += 1;
            return true;
        }
        let mut display = self.display.clone();
        if sets > 0 {
            display.output_set = u32::try_from(index + 1).ok();
            display.vector = self.shared.vector.clone();
            if let Some(f) = self.shared.scale {
                display.deform_scale = DeformScale::Factor(f);
            }
            if let Some((lo, hi)) = self.shared.range {
                display.range = Range::Manual(lo, hi);
            }
        }
        let mut built = geometry::build(&Inputs {
            model: &doc.model,
            results: &doc.results,
            hidden: &doc.hidden,
            active: doc.active,
            graphics,
            theme,
            display: &display,
            post,
        });
        if let Some(cad) = &self.cad {
            crate::gmsh::view::add(&mut built, cad, graphics, theme);
        }
        let shown = geometry::shown_set(&doc.results, &display, doc.active);
        if let (Some(info), Some(set)) = (built.contour.as_mut(), shown) {
            info.set_title =
                crate::entity::set_title(set, post.value_format).replacen(" [", "\n[", 1);
        }
        // The first geometry to appear in an empty view is brought into sight.
        if self.built.as_ref().is_none_or(|b| b.bounds.is_none()) && built.bounds.is_some() {
            self.fit_wanted = true;
        }
        self.camera
            .set_scene_bounds(built.bounds.unwrap_or((Vec3::NEG_ONE, Vec3::ONE)));
        let built = Arc::new(built);
        if fresh {
            self.renderer.set_scene(index, built.clone());
        } else {
            self.renderer.add_scene(index, built.clone());
        }
        if let Some(slot) = self.frames_built.get_mut(index) {
            *slot = Some(built.clone());
        }
        self.built = Some(built);
        self.reindex();
        self.version += 1;
        if fresh {
            self.key = Some(Box::new(Key {
                revision: doc.revision(),
                results: results_shape(&doc.results),
                hidden: doc.hidden.clone(),
                graphics: graphics.clone(),
                theme,
                display: self.display.clone(),
                sets: active_sets(doc.active),
                animation,
                value_format: post.value_format,
                post: post.clone(),
            }));
        }
        true
    }

    /// Forgets the index of the scene just replaced. A still picture gets the
    /// new one at once, so the first click does not pay for it; an animation,
    /// which changes scene many times a second, builds it only if picked in.
    fn reindex(&mut self) {
        self.pick.clear();
        if let Some(built) = self.built.as_ref().filter(|_| !self.player.active()) {
            self.pick.prepare(&built.scene);
        }
    }

    /// One scale, one colour range and one vector for every set animated.
    fn common(
        &self,
        doc: &Document,
        graphics: &Graphics,
        post: &PostSettings,
        sets: usize,
    ) -> Shared {
        let v = &graphics.view;
        let first = self.first_set.min(doc.results.sets.len());
        let results = &doc.results.sets[first..(first + sets).min(doc.results.sets.len())];
        let vector = self.display.vector.clone().or_else(|| {
            let first = geometry::shown_set(&doc.results, &self.display, doc.active)?;
            first.vectors.first().map(|v| v.name.clone())
        });
        let scale = (post.common_scale && self.display.deform_scale == DeformScale::Auto)
            .then(|| {
                results
                    .iter()
                    .filter_map(|s| geometry::deforming_set(s, &self.display))
                    .map(|s| auto_deform_scale(&doc.model, &s, v.deform_fraction))
                    .filter(|f| *f > 0.0)
                    .reduce(f32::min)
            })
            .flatten();
        let range =
            (post.common_range && self.display.contour && self.display.range == Range::Auto)
                .then(|| {
                    results
                        .iter()
                        .filter_map(|s| s.vector(vector.as_deref()?))
                        .filter_map(|x| {
                            let split = v.contour_split.split();
                            let values = ContourValues::new(
                                &doc.model,
                                x,
                                geometry::converted(v),
                                split,
                                &|_| true,
                            );
                            extremes(&values.shown(&doc.model, &|_| true))
                        })
                        .map(|(lo, hi)| (lo.1, hi.1))
                        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
                })
                .flatten();
        Shared {
            scale,
            range,
            vector,
        }
    }

    /// Reports the contoured value of what was just clicked.
    fn answer_click(
        &mut self,
        doc: &Document,
        graphics: &Graphics,
        post: &PostSettings,
        log: &mut MessageLog,
    ) {
        let Some((at, picked)) = self.clicked.take() else {
            return;
        };
        self.query = None;
        if !(post.query_on_click && self.display.contour) {
            return;
        }
        let set = if self.player.mode == Mode::Sets {
            doc.results.sets.get(self.scene_index)
        } else {
            geometry::shown_set(&doc.results, &self.display, doc.active)
        };
        let Some(set) = set else { return };
        let vector = match &self.display.vector {
            Some(name) => set.vector(name),
            None => set.vectors.first(),
        };
        let Some(vector) = vector else { return };
        let v = &graphics.view;
        let common = v.contour_common_axes && geometry::converted(v) != sf_scene::Conversion::None;
        let drawn =
            crate::post::averaging::shown(&doc.model, set, vector, v.contour_corners, common);
        let said = query::describe(
            &doc.model,
            &drawn.vector,
            &drawn.corner_refs(),
            geometry::converted(v),
            v.contour_split.split(),
            picked,
            post.value_format,
        );
        if let Some(text) = said {
            log.info(format!("{text}  [{}]", set.title));
            self.query = Some((at, text));
        }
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
            self.legend_width
                .max(overlay::legend_room(graphics))
                .min(self.size.x * 0.4)
        } else {
            0.0
        };
        // And for the title lines at the top left.
        let title = if graphics.view.show_title {
            TITLE_ROOM.min(self.size.y * 0.15)
        } else {
            0.0
        };
        fit_points(
            &mut self.camera,
            &built.fit_points,
            built.bounds,
            gv(self.size),
            [inset, title],
        );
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
        let chord = |b: Button| Chord {
            button: b,
            shift: modifiers.shift,
            ctrl: modifiers.command,
            alt: modifiers.alt,
        };
        let buttons = [
            (PointerButton::Primary, Button::Left),
            (PointerButton::Middle, Button::Middle),
            (PointerButton::Secondary, Button::Right),
        ];
        let local = |p: Pos2| gv(p - rect.min);

        for (pointer, button) in buttons {
            if response.drag_started_by(pointer) && self.drag.is_none() {
                let from = ui
                    .input(|i| i.pointer.press_origin())
                    .or(response.interact_pointer_pos());
                let tool = self
                    .tool
                    .filter(|_| button == Button::Left)
                    .map(|t| match t {
                        MouseTool::Pan => Action::Pan,
                        MouseTool::Zoom => Action::Zoom,
                        MouseTool::ZoomWindow => Action::Select,
                    });
                self.drag = tool.or_else(|| v.mouse.action(chord(button))).zip(from);
                self.query = None;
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
                    let to = response
                        .interact_pointer_pos()
                        .or_else(|| ui.input(|i| i.pointer.latest_pos()));
                    if let Some(to) = to {
                        let toggle = modifiers.command;
                        if self.tool == Some(MouseTool::ZoomWindow) {
                            self.tool = None;
                            self.zoom_window(local(from), local(to));
                        } else {
                            *picked =
                                self.box_select(local(from), local(to), toggle, doc, graphics);
                        }
                    }
                }
                self.drag = None;
                ui.ctx().request_repaint();
            }
        }

        for (pointer, button) in buttons {
            if response.clicked_by(pointer) && v.mouse.action(chord(button)) == Some(Action::Select)
            {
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
        use crate::geometry::view::pick;
        let geo = |kind| {
            pick(
                &built.geo,
                &self.camera,
                gv(self.size),
                at,
                v.pick_tolerance,
                kind,
            )
            .map(|id| EntityRef::new(kind, id))
        };
        let found = match v.select_mode {
            SelectMode::Node => self
                .pick
                .pick_node(&picker, at, v.pick_tolerance)
                .map(|id| EntityRef::new(Kind::Node, id)),
            SelectMode::Element => self
                .pick
                .pick_element(&picker, at, v.pick_tolerance)
                .map(|id| EntityRef::new(Kind::Element, id)),
            SelectMode::Point => geo(Kind::Point),
            SelectMode::Curve => geo(Kind::Curve),
            SelectMode::Surface => geo(Kind::Surface),
            SelectMode::Solid => geo(Kind::Solid),
        };
        self.query = None;
        self.clicked = found.map(|r| (at, r));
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
            SelectMode::Node => (Some(PickWhat::Nodes), Kind::Node),
            SelectMode::Element => (Some(PickWhat::Elements), Kind::Element),
            SelectMode::Point => (None, Kind::Point),
            SelectMode::Curve => (None, Kind::Curve),
            SelectMode::Surface => (None, Kind::Surface),
            SelectMode::Solid => (None, Kind::Solid),
        };
        let mode = if v.box_touching {
            PickMode::Touching
        } else {
            PickMode::Inside
        };
        let rect = sf_scene::Rect::from_corners(a, b);
        let ids: Vec<Id> = match what {
            Some(what) => self
                .pick
                .pick_box(&picker, rect, mode, what, v.box_visible_only),
            None => crate::geometry::view::pick_box(
                &built.geo,
                &self.camera,
                gv(self.size),
                [a, b],
                v.box_touching,
                kind,
            ),
        };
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
        found
            .first()
            .copied()
            .filter(|r| doc.selection.contains(*r))
    }

    fn frame(&self, ppp: f32, graphics: &Graphics, built: &Built, morph: f32) -> renderer::Frame {
        let v = &graphics.view;
        let aspect = self.size.x / self.size.y;
        renderer::Frame {
            morph,
            scene: self.scene_index,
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
            surface_opacity: v.geometry.surface_opacity,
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
                geo_curve: v.geometry.curve_width,
                geo_point: v.geometry.point_size,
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
        post: &PostSettings,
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
            let mut text = if m.title.is_empty() {
                doc.file_name()
            } else {
                m.title.clone()
            };
            if !m.units.is_empty() {
                text.push_str(&format!("\nUnits: {}", m.units));
            }
            if let Some(scale) = built.deformed {
                text.push_str(&format!(
                    "\nDeformed shape, scale {}",
                    overlay::format_scale(scale)
                ));
                let set = match &built.contour {
                    // The legend names the set already.
                    Some(_) => None,
                    None if self.player.mode == Mode::Sets => {
                        doc.results.sets.get(self.scene_index)
                    }
                    None => geometry::shown_set(&doc.results, &self.display, doc.active),
                };
                if let Some(set) = set {
                    text.push_str(&format!(
                        "\nOutput set: {}",
                        crate::entity::set_title(set, post.value_format)
                    ));
                }
            }
            if self.player.active() {
                let len = self.frame_count(&doc.results, post);
                let state = if self.player.playing { "" } else { " (paused)" };
                let what = if self.player.mode == Mode::Sets {
                    "set"
                } else {
                    "frame"
                };
                text.push_str(&format!(
                    "\nAnimation: {what} {} of {len}{state}",
                    self.player.frame + 1
                ));
            }
            for note in &built.plots.notes {
                text.push_str(&format!("\n{note}"));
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
            let width = overlay::legend(
                painter,
                rect,
                info,
                graphics,
                post.legend_format,
                palette,
                size,
            );
            if (width - self.legend_width).abs() > 1.0 {
                self.legend_width = width;
                if !self.moved {
                    self.fit_wanted = true;
                    ui.ctx().request_repaint();
                }
            }
        }
        let morph = self.morph(doc, post);
        overlay::plots(
            painter,
            rect,
            &self.camera,
            built,
            morph,
            post,
            palette,
            size,
        );
        if built.contour.is_none() && v.show_legend {
            if let Some((title, rows)) = &built.plots.key {
                overlay::swatches(painter, rect, title, rows, palette, size);
            } else if let Some(info) = &built.plots.bar {
                overlay::legend(
                    painter,
                    rect,
                    info,
                    graphics,
                    post.legend_format,
                    palette,
                    size,
                );
            } else if let Some((title, rows)) = crate::tools::color::legend(&doc.model, v) {
                overlay::swatches(painter, rect, &title, &rows, palette, size);
            }
        }
        if post.show_markers && built.contour.is_some() {
            let morph = self.morph(doc, post);
            let legend = if v.show_legend {
                self.legend_width
            } else {
                0.0
            };
            overlay::markers(
                painter,
                rect,
                &self.camera,
                built,
                morph,
                post,
                palette,
                size,
                legend,
            );
        }
        if let Some((at, text)) = &self.query {
            let at = rect.min + egui::vec2(at.x, at.y);
            let galley =
                painter.layout_no_wrap(text.clone(), FontId::proportional(size), rgb(palette.text));
            let extent = galley.size() + egui::vec2(12.0, 6.0);
            let mut corner = at + egui::vec2(12.0, 12.0);
            corner.x = corner
                .x
                .min(rect.right() - extent.x - 2.0)
                .max(rect.left() + 2.0);
            corner.y = corner
                .y
                .min(rect.bottom() - extent.y - 2.0)
                .max(rect.top() + 2.0);
            let tip = Rect::from_min_size(corner, extent);
            painter.circle_stroke(
                at,
                4.0,
                egui::Stroke::new(stroke::MEDIUM, rgb(palette.accent)),
            );
            painter.rect_filled(
                tip,
                crate::theme::radii(painter.ctx()).sm,
                rgb(palette.elevated),
            );
            painter.rect_stroke(
                tip,
                3.0,
                egui::Stroke::new(stroke::THIN, rgb(palette.accent)),
                egui::StrokeKind::Inside,
            );
            painter.galley(tip.min + egui::vec2(6.0, 3.0), galley, rgb(palette.text));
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
        for (points, bounds) in [
            (vec![], None),
            (vec![Vec3::ONE], Some((Vec3::ONE, Vec3::ONE))),
        ] {
            let mut c = Camera::default();
            fit_points(
                &mut c,
                &points,
                bounds,
                glam::Vec2::new(800.0, 600.0),
                [100.0, 40.0],
            );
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
        fit_points(
            &mut c,
            &corners,
            Some((corners[0], corners[1])),
            size,
            [160.0, 40.0],
        );
        for p in corners {
            let s = c
                .project(p, size)
                .map(|s| s.truncate())
                .unwrap_or(glam::Vec2::NAN);
            assert!(s.x > 0.0 && s.x < 640.0 && s.y > 40.0 && s.y < 600.0, "{s}");
        }
    }

    #[test]
    fn a_multi_set_animation_builds_each_set_once_with_one_range() {
        let mut doc = Document::new(crate::demo::model(), 1);
        let mut results = crate::demo::sample_results(&doc.model);
        let mut twice = results.sets[0].clone();
        twice
            .vectors
            .iter_mut()
            .for_each(|v| v.values.iter_mut().for_each(|x| *x *= 2.0));
        results.sets.push(twice);
        doc.add_results(results);
        let (graphics, post) = (Graphics::default(), PostSettings::default());
        let mut v = Viewport {
            size: Vec2::new(800.0, 600.0),
            ..Viewport::default()
        };
        v.display.contour = true;
        v.animate(Mode::Sets);
        assert_eq!(v.frame_count(&doc.results, &post), 2);
        assert!(v.rebuild(&doc, &graphics, ThemeChoice::Dark, &post));
        let first = v
            .built
            .clone()
            .and_then(|b| b.contour.clone())
            .map(|c| c.max);
        assert_eq!(v.animated_set(), Some(1));
        v.player.step(1, 2);
        assert!(v.rebuild(&doc, &graphics, ThemeChoice::Dark, &post));
        // What the set picker and the status bar name follows the frame.
        assert_eq!(v.animated_set(), Some(2));
        let second = v
            .built
            .clone()
            .and_then(|b| b.contour.clone())
            .map(|c| c.max);
        assert_eq!(first, second);
        let kept = v.built.clone();
        v.player.step(-1, 2);
        v.rebuild(&doc, &graphics, ThemeChoice::Dark, &post);
        v.player.step(1, 2);
        v.rebuild(&doc, &graphics, ThemeChoice::Dark, &post);
        assert!(kept
            .zip(v.built.clone())
            .is_some_and(|(a, b)| Arc::ptr_eq(&a, &b)));
        v.stop_animation();
        assert!(!v.display.deform && !v.display.animate);
    }

    #[test]
    fn clicking_picks_and_ctrl_toggles() {
        let mut doc = Document::new(crate::demo::model(), 1);
        let graphics = Graphics::default();
        let mut v = Viewport {
            size: Vec2::new(800.0, 600.0),
            ..Viewport::default()
        };
        v.apply_camera_settings(&graphics);
        v.set_view(View::Top);
        v.rebuild(&doc, &graphics, ThemeChoice::Dark, &PostSettings::default());
        v.place_camera(&graphics, true);
        let centre_of_node_1 = v
            .camera
            .project(Vec3::ZERO, gv(v.size))
            .map(|s| s.truncate())
            .unwrap_or_default();
        let inside = centre_of_node_1 + glam::Vec2::new(20.0, -20.0);
        let e = EntityRef::new(Kind::Element, 1);
        assert_eq!(v.click(inside, false, &mut doc, &graphics), Some(e));
        assert!(doc.selection.contains(e));
        v.click(inside, true, &mut doc, &graphics);
        assert!(doc.selection.items.is_empty());
        v.box_select(glam::Vec2::ZERO, gv(v.size), false, &mut doc, &graphics);
        assert_eq!(doc.selection.items.len(), doc.model.elements.len());
    }

    #[test]
    fn indexed_picks_match_the_linear_ones() {
        let doc = Document::new(crate::demo::model(), 1);
        let graphics = Graphics::default();
        let mut v = Viewport {
            size: Vec2::new(800.0, 600.0),
            ..Viewport::default()
        };
        v.apply_camera_settings(&graphics);
        v.rebuild(&doc, &graphics, ThemeChoice::Dark, &PostSettings::default());
        v.place_camera(&graphics, true);
        let built = v.built.clone().expect("built");
        let picker = Picker::new(&built.scene, &v.camera, gv(v.size));
        let points: Vec<glam::Vec2> = (0..1000)
            .map(|i| glam::Vec2::new((i % 40) as f32 * 20.0 + 3.0, (i / 40) as f32 * 24.0 + 5.0))
            .collect();
        let t = graphics.view.pick_tolerance;
        let start = std::time::Instant::now();
        let linear: Vec<_> = points
            .iter()
            .map(|&p| (picker.pick_node(p, t), picker.pick_element(p, t)))
            .collect();
        let before = start.elapsed();
        let start = std::time::Instant::now();
        let indexed: Vec<_> = points
            .iter()
            .map(|&p| {
                (
                    v.pick.pick_node(&picker, p, t),
                    v.pick.pick_element(&picker, p, t),
                )
            })
            .collect();
        let after = start.elapsed();
        println!("1000 node + 1000 element picks: linear {before:?}, indexed {after:?}");
        assert_eq!(linear, indexed);
        assert!(linear.iter().any(|x| x.0.is_some()) && linear.iter().any(|x| x.1.is_some()));

        // The same on a plate large enough for the index to matter.
        let doc = Document::new(grid(200), 1);
        v.rebuild(&doc, &graphics, ThemeChoice::Dark, &PostSettings::default());
        v.place_camera(&graphics, true);
        let built = v.built.clone().expect("built");
        let picker = Picker::new(&built.scene, &v.camera, gv(v.size));
        let few: Vec<_> = points.iter().copied().step_by(9).take(100).collect();
        let start = std::time::Instant::now();
        let linear: Vec<_> = few.iter().map(|&p| picker.pick_element(p, t)).collect();
        let before = start.elapsed();
        let start = std::time::Instant::now();
        let indexed: Vec<_> = few
            .iter()
            .map(|&p| v.pick.pick_element(&picker, p, t))
            .collect();
        let after = start.elapsed();
        println!("100 element picks, 40,000 quads: linear {before:?}, indexed {after:?}");
        assert_eq!(linear, indexed);
        assert!(linear.iter().any(Option::is_some));
    }

    /// A flat square plate of `n` by `n` quads.
    fn grid(n: u32) -> sf_model::Model {
        use sf_model::{Element, ElementExtra, ElementKind, Node};
        let mut m = sf_model::Model::default();
        for j in 0..=n {
            for i in 0..=n {
                let id = j * (n + 1) + i + 1;
                m.nodes.insert(
                    id,
                    Node {
                        id,
                        xyz: [f64::from(i), f64::from(j), 0.0],
                        ..Node::default()
                    },
                );
            }
        }
        for j in 0..n {
            for i in 0..n {
                let (id, a) = (j * n + i + 1, j * (n + 1) + i + 1);
                let nodes = vec![a, a + 1, a + n + 2, a + n + 1];
                let kind = ElementKind::Quad4;
                m.elements.insert(
                    id,
                    Element {
                        id,
                        kind,
                        pid: 0,
                        nodes,
                        extra: ElementExtra::None,
                    },
                );
            }
        }
        m
    }

    #[test]
    fn the_drawing_is_rebuilt_after_an_edit_and_after_undo_only() {
        let mut doc = Document::new(crate::demo::model(), 5);
        let graphics = Graphics::default();
        let mut v = Viewport::default();
        let mut rebuilt =
            |doc: &Document| v.rebuild(doc, &graphics, ThemeChoice::Dark, &Default::default());
        assert!(rebuilt(&doc) && !rebuilt(&doc));
        doc.edit("move", None, |m| {
            m.nodes.values_mut().take(1).for_each(|n| n.xyz[2] += 1.0)
        });
        assert!(rebuilt(&doc) && !rebuilt(&doc));
        doc.undo();
        assert!(rebuilt(&doc) && !rebuilt(&doc));
    }
}
