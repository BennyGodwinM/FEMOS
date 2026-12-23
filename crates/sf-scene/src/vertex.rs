//! Plain-data vertex types handed to the GPU. All fields are in native byte
//! order, there is no padding, and every type has 4-byte alignment.

/// A triangle corner. `#[repr(C)]`, 32 bytes:
///
/// | offset | size | field    | GPU attribute            |
/// |--------|------|----------|--------------------------|
/// | 0      | 12   | `pos`    | 3 x f32                  |
/// | 12     | 12   | `normal` | 3 x f32                  |
/// | 24     | 4    | `color`  | 4 x u8, normalised, RGBA |
/// | 28     | 4    | `scalar` | 1 x f32                  |
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Vertex {
    /// Position in the basic coordinate system.
    pub pos: [f32; 3],
    /// Unit normal of the flat triangle (zero for a degenerate one).
    pub normal: [f32; 3],
    /// Base colour (by property, material, kind or single).
    pub color: [u8; 4],
    /// Contour value normalised to 0..1, or NaN for "no data".
    pub scalar: f32,
}

/// One end of a line segment (two consecutive entries make a segment).
/// `#[repr(C)]`, 20 bytes:
///
/// | offset | size | field    | GPU attribute            |
/// |--------|------|----------|--------------------------|
/// | 0      | 12   | `pos`    | 3 x f32                  |
/// | 12     | 4    | `color`  | 4 x u8, normalised, RGBA |
/// | 16     | 4    | `scalar` | 1 x f32                  |
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LineVertex {
    /// Position in the basic coordinate system.
    pub pos: [f32; 3],
    /// Colour.
    pub color: [u8; 4],
    /// Contour value normalised to 0..1, or NaN for "no data".
    pub scalar: f32,
}

/// A point (node or mass). `#[repr(C)]`, 20 bytes, same layout as
/// [`LineVertex`]: `pos` at 0, `color` at 12, `scalar` at 16.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PointVertex {
    /// Position in the basic coordinate system.
    pub pos: [f32; 3],
    /// Colour.
    pub color: [u8; 4],
    /// Contour value normalised to 0..1, or NaN for "no data".
    pub scalar: f32,
}

/// What a line segment of a [`crate::Scene`] stands for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineKind {
    /// A line element itself (rod, bar, beam, bush, spring).
    Element,
    /// An outline of a shell or solid element. Not pickable.
    Edge,
    /// A spoke of a rigid or interpolation element.
    Connector,
}
