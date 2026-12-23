//! Everything a 3D viewport needs short of GPU calls: drawable vertex buffers
//! built from a finite element model (and optional results), annotation
//! glyphs, colour maps, an orbit camera and picking.
//!
//! Screen coordinates are pixels with the origin at the top-left corner and y
//! pointing down. Clip space is OpenGL's (depth -1..1). No unit conversions are
//! made anywhere.

mod annotate;
mod camera;
mod colormap;
mod convert;
mod pick;
mod scene;
mod vertex;

#[cfg(test)]
mod tests;

pub use annotate::{build_annotations, AnnotationOptions, Annotations, Label};
pub use camera::{Camera, Projection, StandardView};
pub use colormap::{ColorMap, ColorScale};
pub use convert::{extremes, ContourValues, Conversion, Split, ValueAt};
pub use pick::{PickIndex, PickMode, PickWhat, Picker, Rect};
pub use scene::{
    auto_deform_scale, build_scene, BeamDisplay, ColorMode, Contour, Deform, Post, Scene,
    SceneOptions,
};
pub use vertex::{LineKind, LineVertex, PointVertex, Vertex};
