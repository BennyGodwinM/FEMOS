//! Orbit camera with a free (quaternion) trackball.

use glam::camera::rh::proj::opengl::{orthographic, perspective};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};

/// Projection type.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Projection {
    /// Parallel projection, the FEA default.
    #[default]
    Orthographic,
    /// Perspective with [`Camera::fov_y_deg`].
    Perspective,
}

/// Named view directions, with the basic Z axis as "up".
///
/// [`StandardView::look_and_up`] gives the exact axes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StandardView {
    /// Looking down -Z, +Y up (the XY plane).
    Top,
    /// Looking down +Z, -Y up.
    Bottom,
    /// Looking down +Y, +Z up (the XZ plane).
    Front,
    /// Looking down -Y, +Z up.
    Back,
    /// Looking down +X, +Z up.
    Left,
    /// Looking down -X, +Z up.
    Right,
    /// Eye towards +X, -Y, +Z; all axes equally foreshortened.
    Isometric,
    /// Eye 20.7 degrees from the front towards +X, 19.47 degrees up.
    Dimetric,
    /// Eye 30 degrees from the front towards +X, 25 degrees up.
    Trimetric,
}

impl StandardView {
    /// Unit viewing direction (from the eye into the screen) and screen-up
    /// vector (not necessarily perpendicular to the direction).
    pub fn look_and_up(self) -> (Vec3, Vec3) {
        // `azimuth` from the front view towards +X, `elevation` above XY.
        let oblique = |azimuth: f32, elevation: f32| {
            let (sa, ca) = azimuth.to_radians().sin_cos();
            let (se, ce) = elevation.to_radians().sin_cos();
            (-Vec3::new(sa * ce, -ca * ce, se), Vec3::Z)
        };
        match self {
            StandardView::Top => (Vec3::NEG_Z, Vec3::Y),
            StandardView::Bottom => (Vec3::Z, Vec3::NEG_Y),
            StandardView::Front => (Vec3::Y, Vec3::Z),
            StandardView::Back => (Vec3::NEG_Y, Vec3::Z),
            StandardView::Left => (Vec3::X, Vec3::Z),
            StandardView::Right => (Vec3::NEG_X, Vec3::Z),
            StandardView::Isometric => oblique(45.0, 35.264_39),
            StandardView::Dimetric => oblique(20.7, 19.47),
            StandardView::Trimetric => oblique(30.0, 25.0),
        }
    }

    fn orientation(self) -> Quat {
        let (look, up) = self.look_and_up();
        let right = look.cross(up).normalize();
        let up = right.cross(look);
        Quat::from_mat3(&Mat3::from_cols(right, up, -look)).normalize()
    }
}

/// The viewport camera. Screen coordinates are pixels from the top-left corner;
/// `viewport` arguments are its size in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera {
    /// Rotation from camera axes (right, up, towards the eye) to world axes.
    pub orientation: Quat,
    /// World point at the centre of the screen.
    pub target: Vec3,
    /// Half the world height visible in the plane through `target`.
    pub half_height: f32,
    /// Projection type.
    pub projection: Projection,
    /// Vertical field of view used in perspective, degrees.
    pub fov_y_deg: f32,
    /// Point [`Camera::rotate`] orbits; `None` means the screen centre.
    pub rotation_center: Option<Vec3>,
    /// Centre of the content, used to place the clip planes.
    pub scene_center: Vec3,
    /// Radius of the content, used to place the clip planes.
    pub scene_radius: f32,
    /// Trackball speed in radians per pixel dragged.
    pub rotate_speed: f32,
    /// Factor by which [`Camera::fit`] leaves room around the content.
    pub fit_margin: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            orientation: StandardView::Isometric.orientation(),
            target: Vec3::ZERO,
            half_height: 1.0,
            projection: Projection::default(),
            fov_y_deg: 30.0,
            rotation_center: None,
            scene_center: Vec3::ZERO,
            scene_radius: 1.0,
            rotate_speed: 0.008,
            fit_margin: 1.05,
        }
    }
}

impl Camera {
    /// Screen-right axis in world space.
    pub fn right(&self) -> Vec3 {
        self.orientation * Vec3::X
    }

    /// Screen-up axis in world space.
    pub fn up(&self) -> Vec3 {
        self.orientation * Vec3::Y
    }

    /// Viewing direction in world space.
    pub fn forward(&self) -> Vec3 {
        self.orientation * Vec3::NEG_Z
    }

    fn tan_half_fov(&self) -> f32 {
        (self.fov_y_deg.clamp(1.0, 170.0).to_radians() * 0.5).tan()
    }

    fn distance(&self) -> f32 {
        self.half_height / self.tan_half_fov()
    }

    /// Eye position (in orthographic projection, only a depth reference).
    pub fn eye(&self) -> Vec3 {
        self.target - self.forward() * self.distance()
    }

    /// Near and far clip distances along the viewing direction from the eye.
    pub fn clip_planes(&self) -> (f32, f32) {
        let depth = (self.scene_center - self.eye()).dot(self.forward());
        let pad = (1.5 * self.scene_radius).max(self.half_height);
        match self.projection {
            Projection::Orthographic => (depth - pad, depth + pad),
            Projection::Perspective => {
                let far = (depth + pad).max(2.0 * self.distance());
                ((depth - pad).max(far * 1e-4), far)
            }
        }
    }

    /// World to view matrix.
    pub fn view(&self) -> Mat4 {
        Mat4::from_quat(self.orientation.inverse()) * Mat4::from_translation(-self.eye())
    }

    /// View to OpenGL clip space matrix for a width/height `aspect`.
    pub fn proj(&self, aspect: f32) -> Mat4 {
        let aspect = sane_aspect(aspect);
        let (near, far) = self.clip_planes();
        match self.projection {
            Projection::Orthographic => {
                let h = self.half_height;
                orthographic(-h * aspect, h * aspect, -h, h, near, far)
            }
            Projection::Perspective => {
                perspective(2.0 * self.tan_half_fov().atan(), aspect, near, far)
            }
        }
    }

    /// `proj * view`.
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.proj(aspect) * self.view()
    }

    /// Records the content's extent for the clip planes without moving.
    pub fn set_scene_bounds(&mut self, bounds: (Vec3, Vec3)) {
        self.scene_center = (bounds.0 + bounds.1) * 0.5;
        let radius = (bounds.1 - bounds.0).length() * 0.5;
        self.scene_radius = if radius > 0.0 { radius } else { 1.0 };
    }

    /// Centres and zooms so that the whole box is on screen, keeping the orientation.
    pub fn fit(&mut self, bounds: (Vec3, Vec3), aspect: f32) {
        let aspect = sane_aspect(aspect);
        self.set_scene_bounds(bounds);
        self.target = self.scene_center;
        let slope = match self.projection {
            Projection::Orthographic => 0.0,
            Projection::Perspective => self.tan_half_fov(),
        };
        let (right, up, forward) = (self.right(), self.up(), self.forward());
        let mut h = 0.0_f32;
        for k in 0..8 {
            let pick = |bit: u32, axis: usize| {
                if k & bit == 0 {
                    bounds.0[axis]
                } else {
                    bounds.1[axis]
                }
            };
            let d = Vec3::new(pick(1, 0), pick(2, 1), pick(4, 2)) - self.target;
            // A nearer corner (negative depth) needs more room in perspective.
            let extent = d.dot(up).abs().max(d.dot(right).abs() / aspect);
            h = h.max(extent - d.dot(forward) * slope);
        }
        self.half_height = if h > 0.0 { h * self.fit_margin } else { 1.0 };
    }

    /// Turns to a named view, keeping target and zoom.
    pub fn set_view(&mut self, view: StandardView) {
        self.orientation = view.orientation();
    }

    /// Sets the point [`Camera::rotate`] orbits.
    pub fn set_rotation_center(&mut self, point: Vec3) {
        self.rotation_center = Some(point);
    }

    /// Trackball drag by `dx`, `dy` pixels (right and down positive): the
    /// model follows the pointer.
    pub fn rotate(&mut self, dx: f32, dy: f32) {
        let drag = Vec2::new(dx, dy);
        let length = drag.length();
        if length <= 0.0 || !length.is_finite() {
            return;
        }
        let axis = Vec3::new(dy, dx, 0.0) / length;
        let old = self.orientation;
        self.orientation =
            (old * Quat::from_axis_angle(axis, -length * self.rotate_speed)).normalize();
        if let Some(pivot) = self.rotation_center {
            let turn = self.orientation * old.inverse();
            self.target = pivot + turn * (self.target - pivot);
        }
    }

    /// Drags the content by `dx`, `dy` pixels.
    pub fn pan(&mut self, dx: f32, dy: f32, viewport_height_px: f32) {
        if viewport_height_px > 0.0 {
            let per_pixel = 2.0 * self.half_height / viewport_height_px;
            self.target += (self.up() * dy - self.right() * dx) * per_pixel;
        }
    }

    /// Zooms by `factor` (greater than 1 magnifies) keeping the content under
    /// `about` (a screen point) where it is.
    pub fn zoom(&mut self, factor: f32, about: Vec2, viewport: Vec2) {
        if !(factor > 0.0 && factor.is_finite()) || viewport.x <= 0.0 || viewport.y <= 0.0 {
            return;
        }
        let ndc = to_ndc(about, viewport);
        let fixed = self.target
            + self.right() * (ndc.x * self.half_height * viewport.x / viewport.y)
            + self.up() * (ndc.y * self.half_height);
        self.target = fixed + (self.target - fixed) / factor;
        self.half_height /= factor;
    }

    /// Screen position of a world point as (x px, y px, depth), where depth is
    /// the distance along the viewing direction from [`Camera::eye`]. `None`
    /// for a point behind a perspective eye.
    pub fn project(&self, world: Vec3, viewport: Vec2) -> Option<Vec3> {
        self.projector(viewport).project(world)
    }

    /// [`Camera::project`] with everything that does not depend on the point
    /// worked out once, for projecting many points.
    pub(crate) fn projector(&self, viewport: Vec2) -> Projector {
        Projector {
            eye: self.eye(),
            right: self.right(),
            up: self.up(),
            forward: self.forward(),
            projection: self.projection,
            half_height: self.half_height,
            tan_half_fov: self.tan_half_fov(),
            aspect: sane_aspect(viewport.x / viewport.y),
            viewport,
        }
    }

    /// World point seen at a screen position at the given depth (as returned by
    /// [`Camera::project`]).
    pub fn unproject(&self, px: Vec2, depth: f32, viewport: Vec2) -> Vec3 {
        let ndc = to_ndc(px, viewport);
        let h = match self.projection {
            Projection::Orthographic => self.half_height,
            Projection::Perspective => depth * self.tan_half_fov(),
        };
        let aspect = sane_aspect(viewport.x / viewport.y);
        self.eye()
            + self.forward() * depth
            + self.right() * (ndc.x * h * aspect)
            + self.up() * (ndc.y * h)
    }

    /// Ray under a screen point: origin on the near plane and unit direction.
    pub fn ray(&self, px: Vec2, viewport: Vec2) -> (Vec3, Vec3) {
        let (near, far) = self.clip_planes();
        let a = self.unproject(px, near, viewport);
        let dir = match self.projection {
            Projection::Orthographic => self.forward(),
            Projection::Perspective => (self.unproject(px, far, viewport) - a).normalize_or_zero(),
        };
        (a, dir)
    }
}

/// A camera and viewport frozen for one batch of projections.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Projector {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub projection: Projection,
    pub half_height: f32,
    pub tan_half_fov: f32,
    pub aspect: f32,
    pub viewport: Vec2,
}

impl Projector {
    pub fn project(&self, world: Vec3) -> Option<Vec3> {
        let rel = world - self.eye;
        let depth = rel.dot(self.forward);
        let h = match self.projection {
            Projection::Orthographic => self.half_height,
            Projection::Perspective if depth > 0.0 => depth * self.tan_half_fov,
            Projection::Perspective => return None,
        };
        let ndc = Vec2::new(
            rel.dot(self.right) / (h * self.aspect),
            rel.dot(self.up) / h,
        );
        Some(Vec3::new(
            (ndc.x + 1.0) * 0.5 * self.viewport.x,
            (1.0 - ndc.y) * 0.5 * self.viewport.y,
            depth,
        ))
    }
}

fn sane_aspect(aspect: f32) -> f32 {
    if aspect > 0.0 && aspect.is_finite() {
        aspect
    } else {
        1.0
    }
}

fn to_ndc(px: Vec2, viewport: Vec2) -> Vec2 {
    let size = viewport.max(Vec2::ONE);
    Vec2::new(2.0 * px.x / size.x - 1.0, 1.0 - 2.0 * px.y / size.y)
}
