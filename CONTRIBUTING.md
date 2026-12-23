# Contributing

Read `docs/ARCHITECTURE.md` (ground rules and crate conventions) and
`docs/QUALITY.md` (what a change must pass) first.

## Build

You need Windows and [rustup](https://rustup.rs). The toolchain is pinned in
`rust-toolchain.toml` and links with its own linker, so no Visual Studio or
MinGW is needed. After cloning, create the Windows import libraries once:

```powershell
powershell -File tools\make-importlibs.ps1
cargo build --workspace
cargo run --release -p stressfield
```

## Test

```powershell
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

Tests that run a solver skip when it is not installed. To include them, put the
solvers under `solvers\` as described in `docs/SOLVERS.md`. They are separate
programs with their own licences and are never committed.

## Picture mode

The program can open in a given state, save a picture of its window and exit,
which is how interface changes are checked:

```powershell
cargo run -p stressfield -- --demo --show prefs:solvers --shot shot.png
```

The options and `--show` specs are listed in `app/README.md`.
`tools/shots.sh` (Git Bash) regenerates the reference pictures. Include a
before and after picture with any change to the interface.

## Changes

- Keep a change to one subject, with tests. A new number needs a closed-form or
  cross-solver check.
- Do not rename or remove anything in `sf-model`'s `types.rs` or `results.rs`.
- Do not copy code from other projects.
- A new dependency goes in the crate's own `Cargo.toml` and must pass
  `deny.toml`.
- Add a line under "Unreleased" in `CHANGELOG.md` for anything a user notices.

## Commit style

A short subject in sentence case that says what changed, without a type prefix
or a final full stop, for example `Nastran bulk data reader and writer` or
`Roadmap: metallic and panels verified, limits recorded`. Add a body when the
reason is not obvious.
