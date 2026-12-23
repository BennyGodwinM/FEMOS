# Stressfield

A finite element pre- and post-processor for Windows that drives open-source
solvers. Build or import a model, set up materials, properties, loads and
constraints, run it on the solver you choose, and look at the results.

**Status: early development.** Nothing here is ready for engineering use yet.

## Aim

- A familiar docked layout: model tree, entity editor, meshing tools, message
  log and a 3D graphics window.
- One neutral model, many solvers: MYSTRAN, CalculiX and NASA NASTRAN-95 first,
  with Code_Aster, OpenRadioss and Elmer to follow. Each solver is one
  translator module.
- Nothing hard-wired: every default is a setting you can see and change, and
  any text you add to a solver deck is passed through untouched.
- Checked against closed-form answers and across solvers.

## Layout of this repository

| Path | What it is |
|---|---|
| `app/` | The `stressfield` program (Rust, egui) |
| `crates/sf-model` | Neutral model and results data |
| `crates/sf-nastran` | Nastran bulk data reader and writer |
| `crates/sf-calculix` | CalculiX input deck reader and writer |
| `crates/sf-scene` | Drawable buffers, camera and picking |
| `docs/` | Architecture and roadmap |

## Building

Needs only [rustup](https://rustup.rs); the pinned toolchain brings its own
linker, so no Visual Studio or MinGW is required.

```powershell
cargo run --release -p stressfield
```

## Licence

MIT. The solvers Stressfield runs are separate programs under their own
licences.
