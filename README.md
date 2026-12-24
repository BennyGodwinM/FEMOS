<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-dark.png">
  <img src="assets/wordmark-light.png" alt="FEMOS" width="320">
</picture>

# FEMOS

**Finite Element Modelling for Open Solvers**

A finite element pre- and post-processor for Windows, in the FEMAP style of
working, that drives open-source solvers and adds hand-calculation strength
checks. Written in Rust with egui.

**Status: pre-release, not certified.** No version has been released. Nothing
here is qualified for airworthiness, pressure equipment or any other regulated
use, many strength constants have not been compared with their printed sources,
and you check every result.

**[User guide and theory manual](https://bennygodwinm.github.io/FEMOS/)**

![The main window](docs/guide/assets/img/dark.png)

## What it does

| Area | |
|---|---|
| Models | Nastran bulk data and CalculiX/Abaqus input decks in and out; STEP, IGES and BREP through Gmsh; own file format with undo, autosave and crash recovery |
| Pre-processing | Hand-built meshes, 2D geometry and simple solids, Gmsh or built-in meshing, connections, loads and constraints on nodes, elements or geometry, quality checks |
| Solving | MYSTRAN and CalculiX: static, modes, buckling, thermal stress; on CalculiX also prestressed modes, nonlinear static, heat transfer, frequency and transient response |
| Post-processing | Contours, deformed shapes, animation, charts, tables, result query, CSV |
| Strength | Laminate, metallic, panel, fastener and bonded joint, fatigue and crack growth calculations, with margins and HTML reports |
| Automation | Sandboxed Rhai scripts, command recording, headless runs |

Limits worth knowing before you start are listed in
[Known limitations and solver defects](docs/guide/verification/limitations.md).
NASA NASTRAN-95 runs statics, modes, buckling, frequency and transient response and heat transfer once built from
NASA's source (`tools/build-nastran95.ps1`,
[how](docs/NASTRAN95-BUILD.md)); NASA publishes no Windows program.

| | |
|---|---|
| ![A plate solved on MYSTRAN](docs/guide/assets/img/solved-mystran.png) | ![A meshed and solved STEP bracket](docs/guide/assets/img/gmsh-solved.png) |
| ![The strength checks pane](docs/guide/assets/img/strength-pane.png) | ![Meshing Toolbox](docs/guide/assets/img/mesh-toolbox.png) |

## Quick start

Needs Windows and [rustup](https://rustup.rs). The pinned toolchain brings its
own linker, so no Visual Studio or MinGW is required.

```powershell
git clone https://github.com/BennyGodwinM/FEMOS
cd FEMOS
powershell -File tools\make-importlibs.ps1    # once after cloning
cargo run --release -p femos -- --solvers solvers
```

The program opens without any solver: you can import, mesh, edit and run the
hand calculations. **Help > Open Example** loads a stiffened panel with sample
results.

### The solvers folder

Solvers and Gmsh are separate programs, not part of this repository. Put them
here (or point Preferences > Solvers at them):

```
solvers\
  mystran\    mystran-19.0.0-windows-x86_64.exe
  calculix\   ccx_i4_static.exe
  gmsh\       gmsh.exe
```

Where to get them, with checksums:
[Installation](docs/guide/getting-started/install.md). Then follow
[tutorial 1](docs/guide/tutorials/01-nastran-mystran.md): import a Nastran deck,
solve it on MYSTRAN and check the tip deflection against beam theory.

## Building and testing

```powershell
cargo build --release -p femos      # target\release\femos.exe
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
powershell -File tools\docs-check\check-docs.ps1
```

Tests that need a solver are skipped when it is not installed. See
[docs/QUALITY.md](docs/QUALITY.md).

## Repository

| Path | What it is |
|---|---|
| `app/` | The `femos` program ([notes](app/README.md)) |
| `crates/` | Model, deck readers and writers, result readers, meshing, solver runner, scripting and strength calculations |
| `docs/` | [Guide](docs/guide/index.md), [roadmap](docs/ROADMAP.md), [architecture](docs/ARCHITECTURE.md), [benchmarks](docs/BENCHMARKS.md), [solvers](docs/SOLVERS.md), [scripting](docs/SCRIPTING.md), [theory](docs/theory/SOURCES.md) |
| `examples/`, `fixtures/` | Example scripts; test decks and solver outputs |
| `tools/` | Build helpers, packaging, document checker |

[Security policy](SECURITY.md) · [Contributing](CONTRIBUTING.md) ·
[Changelog](CHANGELOG.md) · [Releasing](docs/RELEASING.md)

## Licence

[MIT](LICENSE). The solvers and Gmsh that FEMOS runs are separate programs
under their own licences (MYSTRAN MIT, CalculiX and Gmsh GPL); see
[Licences](docs/guide/licences.md). FEMAP, Nastran and Abaqus are trademarks of
their owners; FEMOS is not affiliated with them.
