//! The OpenGL side: two small programs (lit triangles; screen-space wide lines
//! and points), vertex buffers and the colour-map texture, run inside an egui
//! paint callback.

use super::geometry::{Built, FaceVertex, Highlight, QuadVertex};
use eframe::egui_glow::ShaderVersion;
use eframe::glow::{self, HasContext};
use glam::Mat4;
use std::sync::{Arc, Mutex};

/// What one frame is drawn with.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub view: Mat4,
    pub proj: Mat4,
    /// Physical pixels per point, for line widths given in points.
    pub ppp: f32,
    /// World units per physical pixel at the screen centre.
    pub world_per_pixel: f32,
    pub faces: bool,
    /// Faces write depth only (hidden-line).
    pub depth_only: bool,
    pub edges: bool,
    pub contour: bool,
    pub contour_levels: u32,
    pub contour_lighting: f32,
    pub no_data: [u8; 3],
    pub ambient: f32,
    pub diffuse: f32,
    pub hidden_opacity: f32,
    /// How solid geometry surfaces are drawn.
    pub surface_opacity: f32,
    pub highlight_fill: f32,
    pub widths: Widths,
    /// Added to every vertex: its deflection times this. Zero draws the
    /// buffers as built; -1 draws the undeformed shape.
    pub morph: f32,
    /// Which uploaded scene to draw.
    pub scene: usize,
}

/// Line widths and point sizes in points.
#[derive(Clone, Copy, Debug)]
pub struct Widths {
    pub edge: f32,
    pub line: f32,
    pub connector: f32,
    pub symbol: f32,
    pub highlight: f32,
    pub node: f32,
    pub selected_node: f32,
    pub mass: f32,
    pub geo_curve: f32,
    pub geo_point: f32,
}

const FACE_VS: &str = r"
uniform mat4 u_view;
uniform mat4 u_proj;
IN vec3 a_pos;
IN vec3 a_normal;
IN vec4 a_color;
IN float a_scalar;
IN vec3 a_delta;
uniform float u_morph;
OUT vec3 v_normal;
OUT vec4 v_color;
OUT float v_scalar;
void main() {
    v_normal = mat3(u_view[0].xyz, u_view[1].xyz, u_view[2].xyz) * a_normal;
    v_color = a_color;
    v_scalar = a_scalar;
    gl_Position = u_proj * (u_view * vec4(a_pos + a_delta * u_morph, 1.0));
}
";

const FACE_FS: &str = r"
uniform sampler2D u_map;
uniform bool u_contour;
uniform bool u_banded;
uniform vec3 u_no_data;
uniform float u_ambient;
uniform float u_diffuse;
uniform float u_lighting;
uniform float u_alpha;
IN vec3 v_normal;
IN vec4 v_color;
IN float v_scalar;
void main() {
    float len = length(v_normal);
    // Two-sided, lit from a little above and left of the eye.
    float facing = len > 0.0 ? abs(dot(v_normal / len, normalize(vec3(-0.25, 0.35, 0.9)))) : 1.0;
    float light = u_ambient + u_diffuse * facing;
    vec3 rgb = v_color.rgb;
    if (u_contour) {
        if (v_scalar < -0.5) {
            rgb = u_no_data;
        } else {
            float s = clamp(v_scalar, 0.0, 1.0);
            float w = float(textureSize(u_map, 0).x);
            float u = u_banded ? clamp(s, 0.5 / w, 1.0 - 0.5 / w) : (s * (w - 1.0) + 0.5) / w;
            rgb = TEX(u_map, vec2(u, 0.5)).rgb;
        }
        light = mix(1.0, light, u_lighting);
    }
    FRAG = vec4(min(rgb * light, vec3(1.0)) * u_alpha, u_alpha);
}
";

const QUAD_VS: &str = r"
uniform mat4 u_view;
uniform mat4 u_proj;
uniform vec2 u_viewport;
uniform float u_size;
uniform float u_bias;
uniform bool u_point;
IN vec3 a_pos;
IN vec3 a_other;
IN vec2 a_side;
IN vec4 a_color;
IN float a_scalar;
IN vec3 a_delta;
IN vec3 a_other_delta;
uniform float u_morph;
OUT vec4 v_color;
OUT vec2 v_side;
OUT float v_scalar;
void main() {
    vec4 eye = u_view * vec4(a_pos + a_delta * u_morph, 1.0);
    vec4 clip = u_proj * eye;
    // Depth is taken a little nearer the eye, so lines win over their faces.
    vec4 near = u_proj * (eye + vec4(0.0, 0.0, u_bias, 0.0));
    clip.z = near.z / near.w * clip.w;
    vec2 offset;
    if (u_point) {
        offset = a_side * (0.5 * u_size + 0.5);
        v_side = a_side * (1.0 + 1.0 / u_size);
    } else {
        vec4 end = u_proj * (u_view * vec4(a_other + a_other_delta * u_morph, 1.0));
        vec2 d = (end.xy / end.w - clip.xy / clip.w) * u_viewport;
        float l = length(d);
        d = l > 1e-4 ? d / l : vec2(1.0, 0.0);
        // Half a width beyond each end closes the joints.
        offset = vec2(-d.y, d.x) * a_side.x * 0.5 * u_size - d * 0.5 * min(u_size, 2.0);
        v_side = vec2(0.0);
    }
    clip.xy += offset * 2.0 / u_viewport * clip.w;
    v_color = a_color;
    v_scalar = a_scalar;
    gl_Position = clip;
}
";

const QUAD_FS: &str = r"
uniform sampler2D u_map;
uniform bool u_contour;
uniform bool u_banded;
uniform vec3 u_no_data;
uniform bool u_point;
uniform float u_alpha;
IN vec4 v_color;
IN vec2 v_side;
IN float v_scalar;
void main() {
    float alpha = u_alpha;
    if (u_point) {
        float r = length(v_side);
        alpha *= clamp((1.0 - r) / max(fwidth(r), 1e-4) + 0.5, 0.0, 1.0);
        if (alpha <= 0.01) discard;
    }
    vec3 rgb = v_color.rgb;
    if (u_contour) {
        if (v_scalar < -0.5) {
            rgb = u_no_data;
        } else {
            float s = clamp(v_scalar, 0.0, 1.0);
            float w = float(textureSize(u_map, 0).x);
            float u = u_banded ? clamp(s, 0.5 / w, 1.0 - 0.5 / w) : (s * (w - 1.0) + 0.5) / w;
            rgb = TEX(u_map, vec2(u, 0.5)).rgb;
        }
    }
    FRAG = vec4(rgb * alpha, alpha);
}
";

/// The buffers, in the order they are stored.
#[derive(Clone, Copy)]
enum Slot {
    Faces,
    Edges,
    Lines,
    Connectors,
    Undeformed,
    Symbols,
    Nodes,
    Masses,
    GeoFaces,
    GeoLines,
    GeoPoints,
    SolidFaces,
    PickFaces,
    PickLines,
    PickPoints,
}
const SLOTS: usize = 15;

struct Mesh {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    count: i32,
}

struct Program {
    id: glow::Program,
}

impl Program {
    unsafe fn new(
        gl: &glow::Context,
        vs: &str,
        fs: &str,
        attributes: &[&str],
    ) -> Result<Program, String> {
        let version = ShaderVersion::get(gl);
        if matches!(version, ShaderVersion::Gl120 | ShaderVersion::Es100) {
            return Err("the graphics driver is too old (GLSL 1.40 or later is needed)".into());
        }
        let head = version.version_declaration();
        let vs_head = "#define IN in\n#define OUT out\n";
        let fs_head = "precision highp float;\n#define IN in\n#define TEX texture\nout vec4 frag_out;\n#define FRAG frag_out\n";
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        for (kind, extra, body) in [
            (glow::VERTEX_SHADER, vs_head, vs),
            (glow::FRAGMENT_SHADER, fs_head, fs),
        ] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{head}{extra}{body}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                let log = gl.get_shader_info_log(shader);
                gl.delete_shader(shader);
                gl.delete_program(program);
                return Err(format!("shader did not compile: {log}"));
            }
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        for (i, name) in attributes.iter().enumerate() {
            gl.bind_attrib_location(program, i as u32, name);
        }
        gl.link_program(program);
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(format!("shader did not link: {log}"));
        }
        Ok(Program { id: program })
    }

    unsafe fn mat(&self, gl: &glow::Context, name: &str, m: Mat4) {
        let loc = gl.get_uniform_location(self.id, name);
        gl.uniform_matrix_4_f32_slice(loc.as_ref(), false, &m.to_cols_array());
    }
    unsafe fn float(&self, gl: &glow::Context, name: &str, v: f32) {
        gl.uniform_1_f32(gl.get_uniform_location(self.id, name).as_ref(), v);
    }
    unsafe fn int(&self, gl: &glow::Context, name: &str, v: i32) {
        gl.uniform_1_i32(gl.get_uniform_location(self.id, name).as_ref(), v);
    }
    unsafe fn vec2(&self, gl: &glow::Context, name: &str, x: f32, y: f32) {
        gl.uniform_2_f32(gl.get_uniform_location(self.id, name).as_ref(), x, y);
    }
    unsafe fn color(&self, gl: &glow::Context, name: &str, c: [u8; 3]) {
        let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
        gl.uniform_3_f32(gl.get_uniform_location(self.id, name).as_ref(), r, g, b);
    }
}

/// The buffers and colour map of one built scene.
struct SceneBuffers {
    meshes: Vec<Mesh>,
    map: glow::Texture,
}

/// Slots of a scene; the rest of `Slot` holds the selection.
const SCENE_SLOTS: usize = Slot::PickFaces as usize;

struct Resources {
    face: Program,
    quad: Program,
    scenes: Vec<Option<SceneBuffers>>,
    /// The selection, drawn over whichever scene shows.
    picks: Vec<Mesh>,
}

/// One vertex array and buffer laid out for faces or for quads.
unsafe fn new_mesh(gl: &glow::Context, is_face: bool) -> Result<Mesh, String> {
    let vao = gl.create_vertex_array()?;
    let vbo = gl.create_buffer()?;
    gl.bind_vertex_array(Some(vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
    // (components, type, normalised, offset)
    let layout: &[(i32, u32, bool, i32)] = if is_face {
        &[
            (3, glow::FLOAT, false, 0),
            (3, glow::FLOAT, false, 12),
            (4, glow::UNSIGNED_BYTE, true, 24),
            (1, glow::FLOAT, false, 28),
            (3, glow::FLOAT, false, 32),
        ]
    } else {
        &[
            (3, glow::FLOAT, false, 0),
            (3, glow::FLOAT, false, 12),
            (2, glow::FLOAT, false, 24),
            (4, glow::UNSIGNED_BYTE, true, 32),
            (1, glow::FLOAT, false, 36),
            (3, glow::FLOAT, false, 40),
            (3, glow::FLOAT, false, 52),
        ]
    };
    let stride = if is_face {
        std::mem::size_of::<FaceVertex>()
    } else {
        std::mem::size_of::<QuadVertex>()
    };
    for (i, &(n, ty, normalised, offset)) in layout.iter().enumerate() {
        gl.enable_vertex_attrib_array(i as u32);
        gl.vertex_attrib_pointer_f32(i as u32, n, ty, normalised, stride as i32, offset);
    }
    gl.bind_vertex_array(None);
    gl.bind_buffer(glow::ARRAY_BUFFER, None);
    Ok(Mesh { vao, vbo, count: 0 })
}

unsafe fn fill<T: Copy>(gl: &glow::Context, mesh: &mut Mesh, data: &[T]) {
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(mesh.vbo));
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(data), glow::STATIC_DRAW);
    mesh.count = i32::try_from(data.len()).unwrap_or(0);
    gl.bind_buffer(glow::ARRAY_BUFFER, None);
}

unsafe fn draw(gl: &glow::Context, mesh: &Mesh) {
    if mesh.count > 0 {
        gl.bind_vertex_array(Some(mesh.vao));
        gl.draw_arrays(glow::TRIANGLES, 0, mesh.count);
    }
}

impl SceneBuffers {
    unsafe fn new(gl: &glow::Context, b: &Built) -> Result<SceneBuffers, String> {
        let mut meshes = Vec::with_capacity(SCENE_SLOTS);
        for slot in 0..SCENE_SLOTS {
            let face = [Slot::Faces, Slot::GeoFaces, Slot::SolidFaces]
                .iter()
                .any(|&f| f as usize == slot);
            meshes.push(new_mesh(gl, face)?);
        }
        let map = gl.create_texture()?;
        let mut s = SceneBuffers { meshes, map };
        s.upload(gl, b);
        Ok(s)
    }

    unsafe fn upload(&mut self, gl: &glow::Context, b: &Built) {
        fill(gl, &mut self.meshes[Slot::Faces as usize], &b.faces);
        fill(gl, &mut self.meshes[Slot::GeoFaces as usize], &b.geo_faces);
        fill(
            gl,
            &mut self.meshes[Slot::SolidFaces as usize],
            &b.solid_faces,
        );
        let quads = [
            (Slot::Edges, &b.edges),
            (Slot::Lines, &b.lines),
            (Slot::Connectors, &b.connectors),
            (Slot::Undeformed, &b.undeformed),
            (Slot::Symbols, &b.symbols),
            (Slot::Nodes, &b.nodes),
            (Slot::Masses, &b.masses),
            (Slot::GeoLines, &b.geo_lines),
            (Slot::GeoPoints, &b.geo_points),
        ];
        for (slot, data) in quads {
            fill(gl, &mut self.meshes[slot as usize], data);
        }
        if !b.map.is_empty() {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.map));
            for (p, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, p, v as i32);
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                b.map.len() as i32,
                1,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(bytes(&b.map))),
            );
        }
    }

    unsafe fn destroy(self, gl: &glow::Context) {
        for m in self.meshes {
            gl.delete_vertex_array(m.vao);
            gl.delete_buffer(m.vbo);
        }
        gl.delete_texture(self.map);
    }
}

/// GPU objects of views that have been closed, freed at the next paint.
static TRASH: Mutex<Vec<Resources>> = Mutex::new(Vec::new());

/// Views a plain-old-data slice as bytes.
///
/// # Safety
/// `T` must be `#[repr(C)]` with no padding (both vertex types and `[u8; 4]` are).
unsafe fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v))
}

impl Resources {
    unsafe fn new(gl: &glow::Context) -> Result<Resources, String> {
        let face = Program::new(
            gl,
            FACE_VS,
            FACE_FS,
            &["a_pos", "a_normal", "a_color", "a_scalar", "a_delta"],
        )?;
        let quad = Program::new(
            gl,
            QUAD_VS,
            QUAD_FS,
            &[
                "a_pos",
                "a_other",
                "a_side",
                "a_color",
                "a_scalar",
                "a_delta",
                "a_other_delta",
            ],
        )?;
        let mut picks = Vec::with_capacity(SLOTS - SCENE_SLOTS);
        for slot in SCENE_SLOTS..SLOTS {
            picks.push(new_mesh(gl, slot == Slot::PickFaces as usize)?);
        }
        Ok(Resources {
            face,
            quad,
            scenes: Vec::new(),
            picks,
        })
    }

    unsafe fn upload_scene(
        &mut self,
        gl: &glow::Context,
        index: usize,
        b: &Built,
    ) -> Result<(), String> {
        if self.scenes.len() <= index {
            self.scenes.resize_with(index + 1, || None);
        }
        match &mut self.scenes[index] {
            Some(s) => s.upload(gl, b),
            empty => *empty = Some(SceneBuffers::new(gl, b)?),
        }
        Ok(())
    }

    /// Frees every scene but the first, whose buffers are used again.
    unsafe fn forget_scenes(&mut self, gl: &glow::Context) {
        for s in self.scenes.drain(1.min(self.scenes.len())..).flatten() {
            s.destroy(gl);
        }
    }

    /// Draws a wide-line or point buffer, optionally first showing what faces
    /// hide at reduced opacity.
    #[allow(clippy::too_many_arguments)]
    unsafe fn quads(
        &self,
        gl: &glow::Context,
        f: &Frame,
        mesh: &Mesh,
        size: f32,
        point: bool,
        show_hidden: bool,
    ) {
        let size = size * f.ppp;
        let q = &self.quad;
        q.float(gl, "u_size", size);
        q.int(gl, "u_point", i32::from(point));
        q.float(gl, "u_bias", f.world_per_pixel * (0.5 * size + 1.0));
        if show_hidden && f.hidden_opacity > 0.0 {
            gl.depth_func(glow::GREATER);
            gl.depth_mask(false);
            q.float(gl, "u_alpha", f.hidden_opacity);
            draw(gl, mesh);
            gl.depth_mask(true);
            gl.depth_func(glow::LEQUAL);
        }
        q.float(gl, "u_alpha", 1.0);
        draw(gl, mesh);
    }

    unsafe fn paint(&self, gl: &glow::Context, f: &Frame, size: (f32, f32)) {
        let Some(Some(scene)) = self.scenes.get(f.scene) else {
            return;
        };
        let mesh = |slot: Slot| &scene.meshes[slot as usize];
        let pick = |slot: Slot| &self.picks[slot as usize - SCENE_SLOTS];
        gl.enable(glow::DEPTH_TEST);
        gl.depth_func(glow::LEQUAL);
        gl.depth_mask(true);
        gl.clear_depth_f32(1.0);
        gl.clear(glow::DEPTH_BUFFER_BIT);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(scene.map));

        let set_up = |p: &Program| {
            gl.use_program(Some(p.id));
            p.mat(gl, "u_view", f.view);
            p.mat(gl, "u_proj", f.proj);
            p.float(gl, "u_morph", f.morph);
            p.int(gl, "u_map", 0);
            p.int(gl, "u_banded", i32::from(f.contour_levels > 0));
            p.color(gl, "u_no_data", f.no_data);
        };

        // Faces sit slightly back, by more than half an edge width of slope.
        set_up(&self.face);
        let face = &self.face;
        face.float(gl, "u_ambient", f.ambient);
        face.float(gl, "u_diffuse", f.diffuse);
        face.float(gl, "u_lighting", f.contour_lighting);
        face.float(gl, "u_alpha", 1.0);
        face.int(gl, "u_contour", i32::from(f.contour));
        gl.enable(glow::POLYGON_OFFSET_FILL);
        gl.polygon_offset(1.0 + 0.5 * f.widths.edge * f.ppp, 2.0);
        if f.faces {
            if f.depth_only {
                gl.color_mask(false, false, false, false);
            }
            draw(gl, mesh(Slot::Faces));
            gl.color_mask(true, true, true, true);
            // Solids not yet meshed, in their own colour.
            face.int(gl, "u_contour", 0);
            draw(gl, mesh(Slot::SolidFaces));
        }
        // The selection tint uses the same vertices and offset, so depths match.
        face.int(gl, "u_contour", 0);
        face.float(gl, "u_alpha", f.highlight_fill);
        if f.faces && !f.depth_only {
            gl.depth_mask(false);
            draw(gl, pick(Slot::PickFaces));
            gl.depth_mask(true);
        }
        gl.disable(glow::POLYGON_OFFSET_FILL);

        // Geometry surfaces let what is behind them show, and hide nothing.
        if f.surface_opacity > 0.0 {
            set_up(&self.face);
            face.int(gl, "u_contour", 0);
            face.float(gl, "u_alpha", f.surface_opacity);
            gl.depth_mask(false);
            draw(gl, mesh(Slot::GeoFaces));
            gl.depth_mask(true);
        }

        set_up(&self.quad);
        let q = &self.quad;
        q.vec2(gl, "u_viewport", size.0, size.1);
        q.int(gl, "u_contour", 0);
        let w = f.widths;
        // The undeformed outline has no deflection, so it stays put.
        self.quads(gl, f, mesh(Slot::Undeformed), w.edge, false, false);
        if f.edges {
            self.quads(gl, f, mesh(Slot::Edges), w.edge, false, false);
        }
        self.quads(gl, f, mesh(Slot::Connectors), w.connector, false, true);
        q.int(gl, "u_contour", i32::from(f.contour));
        self.quads(gl, f, mesh(Slot::Lines), w.line, false, false);
        q.int(gl, "u_contour", 0);
        self.quads(gl, f, mesh(Slot::Symbols), w.symbol, false, true);
        self.quads(gl, f, mesh(Slot::GeoLines), w.geo_curve, false, false);
        self.quads(gl, f, mesh(Slot::GeoPoints), w.geo_point, true, false);
        self.quads(gl, f, mesh(Slot::Nodes), w.node, true, false);
        q.int(gl, "u_contour", i32::from(f.contour));
        self.quads(gl, f, mesh(Slot::Masses), w.mass, true, true);
        q.int(gl, "u_contour", 0);
        self.quads(gl, f, pick(Slot::PickLines), w.highlight, false, true);
        self.quads(gl, f, pick(Slot::PickPoints), w.selected_node, true, true);

        gl.bind_vertex_array(None);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.use_program(None);
        gl.depth_func(glow::LESS);
        gl.disable(glow::DEPTH_TEST);
    }

    unsafe fn destroy(self, gl: &glow::Context) {
        gl.delete_program(self.face.id);
        gl.delete_program(self.quad.id);
        for s in self.scenes.into_iter().flatten() {
            s.destroy(gl);
        }
        for m in self.picks {
            gl.delete_vertex_array(m.vao);
            gl.delete_buffer(m.vbo);
        }
    }
}

#[derive(Default)]
struct State {
    /// Scenes waiting to be uploaded, by index.
    pending: Vec<(usize, Arc<Built>)>,
    /// Scenes uploaded earlier are out of date.
    stale: bool,
    highlight: Option<Highlight>,
    resources: Option<Resources>,
    /// Why nothing can be drawn.
    failed: Option<String>,
}

impl Drop for State {
    fn drop(&mut self) {
        if let (Some(r), Ok(mut trash)) = (self.resources.take(), TRASH.lock()) {
            trash.push(r);
        }
    }
}

/// One view's GPU state, shared with the paint callback.
#[derive(Clone, Default)]
pub struct Renderer {
    state: Arc<Mutex<State>>,
}

impl Renderer {
    /// Hands over new buffers, uploaded at the next paint as scene `index`.
    /// Scenes uploaded before are dropped.
    pub fn set_scene(&self, index: usize, built: Arc<Built>) {
        if let Ok(mut s) = self.state.lock() {
            s.stale = true;
            s.pending = vec![(index, built)];
        }
    }

    /// Another scene to keep beside those already there (an animation frame).
    pub fn add_scene(&self, index: usize, built: Arc<Built>) {
        if let Ok(mut s) = self.state.lock() {
            s.pending.push((index, built));
        }
    }

    pub fn set_highlight(&self, h: Highlight) {
        if let Ok(mut s) = self.state.lock() {
            s.highlight = Some(h);
        }
    }

    /// The GL failure, if there has been one.
    pub fn error(&self) -> Option<String> {
        self.state.lock().ok().and_then(|s| s.failed.clone())
    }

    /// The paint callback drawing this view into `rect`.
    pub fn callback(
        &self,
        ctx: eframe::egui::Context,
        rect: eframe::egui::Rect,
        frame: Frame,
    ) -> eframe::egui::PaintCallback {
        let state = self.state.clone();
        let paint = move |info: eframe::egui::PaintCallbackInfo,
                          painter: &eframe::egui_glow::Painter| {
            let gl = painter.gl();
            let Ok(mut s) = state.lock() else { return };
            if s.failed.is_some() {
                return;
            }
            // A panic here is outside the window's guard: caught, so that it
            // costs the 3D view and not the program. The lock is held outside
            // the catch, so it is not poisoned and the message can be read.
            let drawn = crate::crash::contain(|| {
                // SAFETY: called by egui with its GL context current; only objects
                // made here are used, and the state egui relies on is put back.
                unsafe {
                    if let Ok(mut trash) = TRASH.lock() {
                        for r in trash.drain(..) {
                            r.destroy(gl);
                        }
                    }
                    // Errors left by others are not ours to report.
                    for _ in 0..16 {
                        if gl.get_error() == glow::NO_ERROR {
                            break;
                        }
                    }
                    if s.resources.is_none() {
                        match Resources::new(gl) {
                            Ok(r) => s.resources = Some(r),
                            Err(e) => {
                                s.failed = Some(e);
                                ctx.request_repaint();
                                return;
                            }
                        }
                    }
                    let State {
                        pending,
                        stale,
                        highlight,
                        resources,
                        failed,
                    } = &mut *s;
                    let Some(r) = resources.as_mut() else { return };
                    if std::mem::take(stale) {
                        r.forget_scenes(gl);
                    }
                    for (index, b) in pending.drain(..) {
                        if let Err(e) = r.upload_scene(gl, index, &b) {
                            *failed = Some(e);
                            ctx.request_repaint();
                            return;
                        }
                    }
                    if let Some(h) = highlight.take() {
                        fill(gl, &mut r.picks[0], &h.faces);
                        fill(gl, &mut r.picks[1], &h.lines);
                        fill(gl, &mut r.picks[2], &h.points);
                    }
                    let px = info.viewport_in_pixels();
                    let clip = info.clip_rect_in_pixels();
                    gl.enable(glow::SCISSOR_TEST);
                    gl.scissor(
                        clip.left_px,
                        clip.from_bottom_px,
                        clip.width_px,
                        clip.height_px,
                    );
                    r.paint(gl, &frame, (px.width_px as f32, px.height_px as f32));
                    let code = gl.get_error();
                    if code != glow::NO_ERROR {
                        *failed = Some(format!("OpenGL error 0x{code:04X} while drawing"));
                        ctx.request_repaint();
                    }
                }
            });
            if let Err(why) = drawn {
                s.failed = Some(format!("internal error while drawing: {why}"));
                ctx.request_repaint();
            }
        };
        eframe::egui::PaintCallback {
            rect,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(paint)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_layouts_have_no_padding() {
        assert_eq!(
            (
                std::mem::size_of::<FaceVertex>(),
                std::mem::size_of::<QuadVertex>()
            ),
            (44, 64)
        );
    }
}
