# Stressfield architecture

Stressfield is a finite element pre- and post-processor for Windows, laid out
like FEMAP, that drives open-source solvers (MYSTRAN, CalculiX, NASA
NASTRAN-95, and more later). Written from scratch in Rust with egui.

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
| `crates/sf-nastran` | BDF reader/writer; F06 (and later OP2, NASTRAN-95 print) result readers | sf-model |
| `crates/sf-calculix` | INP reader/writer; FRD and DAT result readers | sf-model |
| `crates/sf-scene` | Model to drawable buffers, camera, picking, contour mapping. No GPU, no egui | sf-model, glam |
| `app` (binary `stressfield`) | Window, panes, GPU viewport, solver runner, settings | all of the above |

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

Toolchain `stable-x86_64-pc-windows-gnullvm` (pinned in `rust-toolchain.toml`),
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
