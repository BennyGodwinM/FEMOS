# FEMOS architecture

FEMOS is a finite element pre- and post-processor for Windows, laid out
like FEMAP, that drives open-source solvers (MYSTRAN, CalculiX, NASA
NASTRAN-95, and more later). Written from scratch in Rust with egui.

FEMOS ("Finite Element Modelling for Open Solvers") was called Stressfield.
The program and its package are `femos`; the library crates keep their `sf-*`
names, which no user sees. `.sfm` stays the extension of model files. Names
written under the old product name are still read (the guide's installation
page lists them).

## Ground rules

1. **Nothing hard-wired.** Every default the program picks (tolerances, solver
   paths, colours, output requests, deck options) is a visible, editable
   setting. Text the user adds to a deck is written verbatim and never altered.
2. **Nothing silently lost.** Deck content an importer does not understand is
   kept in `Model::passthrough` and reported in the import log by card name and
   count. Importers return warnings; they do not drop data quietly.
3. **Unit-agnostic.** No unit conversions anywhere. `Model::units` is a label.
4. **Verified.** Every crate has tests. Numbers are checked against closed-form
   answers and across solvers (see `fixtures/README.md`).
5. **From scratch.** No code is copied from other projects.

## Workspace

| Crate | Owns | Depends on |
|---|---|---|
| `crates/sf-model` | Neutral model (`types.rs`), results (`results.rs`), model logic | serde |
| `crates/sf-nastran` | BDF reader/writer | sf-model |
| `crates/sf-f06` | Nastran-family result readers: MYSTRAN F06 (later OP2, NASTRAN-95 print) | sf-model |
| `crates/sf-calculix` | INP reader/writer | sf-model |
| `crates/sf-frd` | CalculiX result readers: FRD and DAT | sf-model |
| `crates/sf-scene` | Model to drawable buffers, camera, picking, contour mapping. No GPU, no egui | sf-model, glam |
| `crates/sf-laminate` | Lamination theory, ply failure criteria, interlaminar shear (ILS) and tension (ILT) | sf-model |
| `crates/sf-joints` | Fastener flexibility and checks, bolt groups, bearing/bypass, bonded joints | serde |
| `crates/sf-metallic` | Material curves, static margins, plastic bending, column/plate/shell stability, crippling | serde |
| `crates/sf-fatigue` | Cycle counting, S-N and strain-life fatigue, stress intensity, crack growth, residual strength | serde |
| `crates/sf-panels` | Orthotropic plate buckling, sandwich failure modes, notched laminate strength | serde |
| `crates/sf-solve` | Solver registry, solution-method options, job runner (deck out, process, results in), benchmark suite | model, nastran, calculix, f06, frd, n95 |
| `crates/sf-n95` | NASA NASTRAN-95 deck writer and listing reader | sf-model, sf-nastran |
| `crates/sf-elmer` | Elmer translator (optional solver): mesh and `.sif` writer, VTU reader | sf-model |
| `crates/sf-mesh` | Hand-built mesh operations, element quality and model checks | sf-model |
| `crates/sf-geom` | Geometry: points, curves, surfaces, solids (`docs/GEOMETRY.md`) | serde, spade |
| `crates/sf-automesh` | Built-in mesher: curves, surfaces and solids into the model | sf-geom, sf-model, sf-mesh, robust |
| `crates/sf-gmsh` | Meshing and CAD import through Gmsh run as a separate program | sf-geom, sf-model, sf-automesh, sf-mesh |
| `crates/sf-step` | Built-in STEP reader | sf-geom, sf-model, sf-automesh |
| `crates/sf-script` | Scripting API (Rhai) and its sandbox | model, deck and result crates, strength crates |
| `app` (binary `femos`) | Window, panes, GPU viewport, solver runner, settings | all of the above |

Shared dependency versions live in the root `Cargo.toml` under
`[workspace.dependencies]`. A crate that needs a new dependency adds it to its
own `Cargo.toml` only.

`crates/sf-model/src/types.rs` and `results.rs` are a **frozen contract**: add
fields (with `#[serde(default)]`), variants and methods if you must, never
rename or remove. If the contract blocks you, say so in your report instead of
changing it.

## Conventions every crate follows

- Ids are user-visible `u32`; 0 means none / basic coordinate system.
- Element node order is Nastran's. The CalculiX translator converts to and from
  Abaqus order where they differ (C3D20, C3D15, ...).
- Angles in degrees. Nodal results are delivered in the **basic** system.
- Output vector names come from `sf_model::results::names`, so a quantity has
  one name whichever solver produced it.
- Errors: library crates return `Result<T, E>` with a crate error type that
  carries file line numbers where there is one. No `unwrap`/`expect`/`panic!`
  on input-dependent paths. No printing to stdout/stderr from library crates.
- Reader API shape: `read_x(text: &str) -> Result<Imported, Error>` plus a
  `read_x_file(path)` wrapper that also resolves includes, where
  `Imported { model: Model, warnings: Vec<String> }`. Result readers return
  `(Results, Vec<String>)`.
- Writer API shape: `write_x(model: &Model, analysis: Option<&Analysis>, opts:
  &Options) -> Result<String, Error>`. `Options` holds every formatting choice
  with a `Default`.
- Floating point output must round-trip: reading back what was written gives
  values equal to at least 1e-6 relative (use the widest field format the
  options allow).

## Build

Toolchain `x86_64-pc-windows-gnullvm`, one exact version pinned in `rust-toolchain.toml`,
linked with the bundled `rust-lld`. The PC has no Visual Studio and no MinGW.
Run `cargo` with `%USERPROFILE%\.cargo\bin` on PATH, from the workspace root.
Several people build at once: use `cargo test -p <your crate>` and
`cargo check -p <your crate>`, never workspace-wide commands, and expect to
wait on the build lock.

## Solvers

Each solver is described by a translator pair (deck writer, result reader) and
a runner entry (executable path, command line, success test). `docs/SOLVERS.md`
records how each is invoked. `fixtures/` holds benchmark decks and the real
output files each solver produced for them.

## sf-model logic API (fixed signatures)

Other crates are written against these at the same time as they are being
implemented. The owner of `sf-model` lands `coords`, `topology` and `io` first.
Everyone else: use them exactly as written; if a module is not there yet when
you compile, wait and retry, do not write your own copy.

```rust
// sf_model::coords
pub struct Frame { pub origin: V3, pub axes: [V3; 3], pub kind: CoordKind } // unit x, y, z axes in basic
pub enum CoordError { Missing(Id), Cycle(Id), Degenerate(Id) }
pub struct Frames { /* every coordinate system resolved to basic */ }
impl Frames {
    pub fn new(model: &Model) -> (Frames, Vec<CoordError>); // unresolvable systems are left out and reported
    pub fn get(&self, cs: Id) -> Option<&Frame>;            // 0 = basic, always present
    /// `p` is in the system's own coordinates: (x,y,z), (r,theta,z) or (r,theta,phi), degrees.
    pub fn point_to_basic(&self, cs: Id, p: V3) -> Option<V3>;
    pub fn point_from_basic(&self, cs: Id, p: V3) -> Option<V3>;
    /// `v` holds components along the system's local directions at the basic point `at`
    /// (for cylindrical: radial, tangential, axial).
    pub fn vector_to_basic(&self, cs: Id, at: V3, v: V3) -> Option<V3>;
    pub fn vector_from_basic(&self, cs: Id, at: V3, v: V3) -> Option<V3>;
}
impl Model {
    /// Basic-system position of every node whose coordinate system resolves.
    pub fn node_positions(&self) -> BTreeMap<Id, V3>;
}

// sf_model::topology
pub enum Shape { Point, Line, Surface, Solid, Constraint }
impl ElementKind {
    pub fn shape(self) -> Shape;
    pub fn name(self) -> &'static str;            // "Quad4", "Hexa20", ...
    pub fn node_count(self) -> Option<usize>;     // None when variable (Rigid, Interp, Spring, Bush)
    pub fn corner_count(self) -> usize;           // 0 when variable
    /// Corner-node indices of each face. Solids: outward normal by the right-hand rule.
    /// Shells: one face. Others: empty.
    pub fn faces(self) -> &'static [&'static [usize]];
    /// Every node index of each face in ring order (corner, midside, corner, ...); same order as `faces`.
    pub fn face_rings(self) -> &'static [&'static [usize]];
    pub fn edges(self) -> &'static [[usize; 2]];  // corner-node index pairs
}

// sf_model::io  (native model file, JSON with a format version)
pub fn save(model: &Model, path: &std::path::Path) -> Result<(), IoError>;
pub fn load(path: &std::path::Path) -> Result<Model, IoError>;
```
