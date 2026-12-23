//! The Gmsh settings an engineer expects. `None` (or an empty string) leaves
//! the choice to Gmsh: nothing is written to the script for it.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Algorithm2d {
    MeshAdapt,
    Delaunay,
    FrontalDelaunay,
    FrontalQuads,
    Parallelograms,
}

pub const ALGORITHMS_2D: [(Algorithm2d, &str); 5] = [
    (Algorithm2d::MeshAdapt, "MeshAdapt"),
    (Algorithm2d::Delaunay, "Delaunay"),
    (Algorithm2d::FrontalDelaunay, "Frontal-Delaunay"),
    (Algorithm2d::FrontalQuads, "Frontal-Delaunay for quads"),
    (Algorithm2d::Parallelograms, "Packing of parallelograms"),
];

impl Algorithm2d {
    pub fn code(self) -> u32 {
        match self {
            Algorithm2d::MeshAdapt => 1,
            Algorithm2d::Delaunay => 5,
            Algorithm2d::FrontalDelaunay => 6,
            Algorithm2d::FrontalQuads => 8,
            Algorithm2d::Parallelograms => 9,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Algorithm3d {
    Delaunay,
    Frontal,
    Hxt,
    Mmg3d,
    ParallelDelaunay,
}

pub const ALGORITHMS_3D: [(Algorithm3d, &str); 5] = [
    (Algorithm3d::Delaunay, "Delaunay"),
    (Algorithm3d::Frontal, "Frontal"),
    (Algorithm3d::Hxt, "HXT"),
    (Algorithm3d::Mmg3d, "MMG3D"),
    (Algorithm3d::ParallelDelaunay, "Parallel Delaunay"),
];

impl Algorithm3d {
    pub fn code(self) -> u32 {
        match self {
            Algorithm3d::Delaunay => 1,
            Algorithm3d::Frontal => 4,
            Algorithm3d::Hxt => 10,
            Algorithm3d::Mmg3d => 7,
            Algorithm3d::ParallelDelaunay => 11,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Recombination {
    Simple,
    Blossom,
    SimpleFullQuad,
    BlossomFullQuad,
}

pub const RECOMBINATIONS: [(Recombination, &str); 4] = [
    (Recombination::Simple, "Simple"),
    (Recombination::Blossom, "Blossom"),
    (Recombination::SimpleFullQuad, "Simple full-quad"),
    (Recombination::BlossomFullQuad, "Blossom full-quad"),
];

impl Recombination {
    pub fn code(self) -> u32 {
        match self {
            Recombination::Simple => 0,
            Recombination::Blossom => 1,
            Recombination::SimpleFullQuad => 2,
            Recombination::BlossomFullQuad => 3,
        }
    }
}

/// What Stressfield writes into the script. The defaults are Stressfield's;
/// every one can be set back to Gmsh's own.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// 2D algorithm when triangles are asked for.
    pub algorithm_tri: Option<Algorithm2d>,
    /// 2D algorithm when quadrilaterals are asked for.
    pub algorithm_quad: Option<Algorithm2d>,
    pub algorithm_3d: Option<Algorithm3d>,
    pub recombination: Option<Recombination>,
    /// Parabolic elements (order 2) instead of linear ones.
    pub parabolic: bool,
    /// 8-node quadrilaterals and 20-node bricks rather than the complete ones.
    pub serendipity: Option<bool>,
    pub size_min: Option<f64>,
    pub size_max: Option<f64>,
    /// Elements per full turn of curvature.
    pub from_curvature: Option<u32>,
    /// Element size growth ratio from the boundary inwards.
    pub growth: Option<f64>,
    pub optimize: Option<bool>,
    pub optimize_netgen: Option<bool>,
    pub smoothing: Option<u32>,
    pub threads: Option<u32>,
    /// `.geo` lines added at the end of the script, untouched.
    pub extra_lines: String,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            algorithm_tri: None,
            algorithm_quad: Some(Algorithm2d::FrontalQuads),
            algorithm_3d: None,
            recombination: None,
            parabolic: false,
            serendipity: Some(true),
            size_min: None,
            size_max: None,
            from_curvature: Some(16),
            growth: None,
            optimize: None,
            optimize_netgen: None,
            smoothing: None,
            threads: None,
            extra_lines: String::new(),
        }
    }
}

impl Options {
    /// Every choice left to Gmsh.
    pub fn gmsh_defaults() -> Self {
        Options {
            algorithm_quad: None,
            serendipity: None,
            from_curvature: None,
            ..Options::default()
        }
    }

    /// Drops values that no script can carry.
    pub fn sanitise(&mut self) {
        let positive = |v: &mut Option<f64>| {
            if v.is_some_and(|x| !(x > 0.0 && x.is_finite())) {
                *v = None;
            }
        };
        positive(&mut self.size_min);
        positive(&mut self.size_max);
        if self.growth.is_some_and(|g| !(g >= 1.0 && g.is_finite())) {
            self.growth = None;
        }
        self.from_curvature = self.from_curvature.map(|n| n.min(3600)).filter(|n| *n > 0);
        self.smoothing = self.smoothing.map(|n| n.min(100));
        self.threads = self.threads.map(|n| n.min(256));
    }

    /// The `Mesh.*` lines of a meshing script.
    pub(crate) fn script(&self, out: &mut String, quads: bool) {
        let mut set = |name: &str, value: String| {
            out.push_str(&format!("Mesh.{name} = {value};\n"));
        };
        let algorithm = if quads {
            self.algorithm_quad
        } else {
            self.algorithm_tri
        };
        if let Some(a) = algorithm {
            set("Algorithm", a.code().to_string());
        }
        if let Some(a) = self.algorithm_3d {
            set("Algorithm3D", a.code().to_string());
        }
        if quads {
            set("RecombineAll", "1".into());
            if let Some(r) = self.recombination {
                set("RecombinationAlgorithm", r.code().to_string());
            }
        }
        set(
            "ElementOrder",
            if self.parabolic { "2" } else { "1" }.into(),
        );
        if let Some(s) = self.serendipity {
            set("SecondOrderIncomplete", u8::from(s).to_string());
        }
        if let Some(v) = self.size_min {
            set("MeshSizeMin", v.to_string());
        }
        if let Some(v) = self.size_max {
            set("MeshSizeMax", v.to_string());
        }
        if let Some(n) = self.from_curvature {
            set("MeshSizeFromCurvature", n.to_string());
        }
        if let Some(v) = self.optimize {
            set("Optimize", u8::from(v).to_string());
        }
        if let Some(v) = self.optimize_netgen {
            set("OptimizeNetgen", u8::from(v).to_string());
        }
        if let Some(n) = self.smoothing {
            set("Smoothing", n.to_string());
        }
    }

    /// The growth field over the surfaces or volumes `tags`.
    pub(crate) fn growth_field(&self, out: &mut String, dim: u8, tags: &[i64], size: f64) {
        let (Some(ratio), false) = (self.growth, tags.is_empty()) else {
            return;
        };
        let list = if dim == 3 {
            "VolumesList"
        } else {
            "SurfacesList"
        };
        let tags: Vec<String> = tags.iter().map(i64::to_string).collect();
        out.push_str(&format!(
            "Field[1] = Extend;\nField[1].{list} = {{{}}};\nField[1].Ratio = {ratio};\n\
             Field[1].SizeMax = {size};\nBackground Field = 1;\nMesh.MeshSizeExtendFromBoundary = 0;\n",
            tags.join(", ")
        ));
    }

    /// The user's own lines, unchanged.
    pub(crate) fn extra(&self, out: &mut String) {
        if !self.extra_lines.is_empty() {
            out.push_str(&self.extra_lines);
            if !self.extra_lines.ends_with('\n') {
                out.push('\n');
            }
        }
    }

    /// One line for the record of a mesh.
    pub fn summary(&self) -> String {
        let name2d = |a: Option<Algorithm2d>| {
            a.and_then(|a| ALGORITHMS_2D.iter().find(|x| x.0 == a))
                .map_or("default", |x| x.1)
        };
        let name3d = self
            .algorithm_3d
            .and_then(|a| ALGORITHMS_3D.iter().find(|x| x.0 == a))
            .map_or("default", |x| x.1);
        let mut s = format!(
            "2D tri {}, quad {}, 3D {name3d}, order {}",
            name2d(self.algorithm_tri),
            name2d(self.algorithm_quad),
            if self.parabolic { 2 } else { 1 }
        );
        if let Some(n) = self.from_curvature {
            s.push_str(&format!(", curvature {n}"));
        }
        if let Some(g) = self.growth {
            s.push_str(&format!(", growth {g}"));
        }
        if !self.extra_lines.is_empty() {
            s.push_str(", extra .geo lines");
        }
        s
    }
}

/// OpenCASCADE healing applied while a CAD file is read.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HealOptions {
    pub fix_degenerated: bool,
    pub fix_small_edges: bool,
    pub fix_small_faces: bool,
    pub sew_faces: bool,
    pub make_solids: bool,
    /// Geometrical tolerance; `None` is Gmsh's.
    pub tolerance: Option<f64>,
    pub scaling: f64,
    /// Length unit STEP and IGES coordinates are converted to ("MM", "M",
    /// "INCH"); empty is OpenCASCADE's behaviour (millimetres).
    pub target_unit: String,
}

impl Default for HealOptions {
    fn default() -> Self {
        HealOptions {
            fix_degenerated: false,
            fix_small_edges: false,
            fix_small_faces: false,
            sew_faces: false,
            make_solids: false,
            tolerance: None,
            scaling: 1.0,
            target_unit: String::new(),
        }
    }
}

impl HealOptions {
    pub(crate) fn script(&self, out: &mut String) {
        let flags = [
            (self.fix_degenerated, "OCCFixDegenerated"),
            (self.fix_small_edges, "OCCFixSmallEdges"),
            (self.fix_small_faces, "OCCFixSmallFaces"),
            (self.sew_faces, "OCCSewFaces"),
            (self.make_solids, "OCCMakeSolids"),
        ];
        for (on, name) in flags {
            if on {
                out.push_str(&format!("Geometry.{name} = 1;\n"));
            }
        }
        if let Some(t) = self.tolerance.filter(|t| *t > 0.0 && t.is_finite()) {
            out.push_str(&format!("Geometry.Tolerance = {t};\n"));
        }
        if self.scaling > 0.0 && self.scaling.is_finite() && self.scaling != 1.0 {
            out.push_str(&format!("Geometry.OCCScaling = {};\n", self.scaling));
        }
        // Only a plain unit name may be written into the script.
        let unit = self.target_unit.trim();
        if !unit.is_empty() && unit.chars().all(|c| c.is_ascii_alphabetic()) {
            out.push_str(&format!("Geometry.OCCTargetUnit = \"{unit}\";\n"));
        }
    }
}
