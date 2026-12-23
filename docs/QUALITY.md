# Quality policy

What "enterprise grade" (see `ROADMAP.md`) means for day-to-day work, what is
checked automatically, and where the code stands.

## What CI checks

`.github/workflows/ci.yml` runs on every push and pull request.

| Job | Checks |
|---|---|
| Build, test, lint (Windows) | import libraries, workspace build, tests of every crate, `cargo fmt --check`, clippy with warnings as errors |
| Licences and advisories | `cargo deny check` against `deny.toml`: security advisories, yanked and unmaintained crates, licences, crate sources |

CI holds no secrets and publishes nothing.

**CI has no solvers.** `solvers\` is not committed, so tests that run MYSTRAN
or CalculiX do not run there. A green run therefore says nothing about
agreement with a solver.

| Tests | Without the solver |
|---|---|
| `crates/sf-solve/tests/*.rs`, `crates/sf-calculix/tests/solver.rs`, `crates/sf-mesh/tests/solve.rs`, `app/src/solve/tests.rs` | pass, print `SKIPPED: ...` to the test log |

`STRESSFIELD_SOLVERS` names another `solvers` folder for all of them. The
workflow also prints a `skipped: solver not installed` notice for each missing
solver.

## Rules

**No panic on input.** A deck, result file, model file or setting must never
crash the program. Library crates return `Result` with the file line where there
is one. No `unwrap`, `expect` or `panic!` on a path that depends on input, and
no printing from library crates. Tests may use all of these.

**Frozen contract.** `crates/sf-model/src/types.rs` and `results.rs` are shared
by every crate. Add fields (with `#[serde(default)]`), variants and methods if
needed; never rename or remove.

**Verified numbers.** A number is verified when a test compares it with a
closed-form answer or with a second solver. Solver fixtures in `fixtures/` are
real, unedited outputs, and the differences from closed form are recorded in
`fixtures/README.md`, including the ones that miss their target. Formulas
entered from memory stay marked unverified until checked against a printed
source.

## Running everything locally

From the workspace root, in PowerShell:

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
powershell -File tools\make-importlibs.ps1      # once after cloning
cargo build --workspace --all-targets --locked
cargo test --workspace --locked --no-fail-fast
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo deny --locked check                       # needs cargo-deny
```

While other people are building in the same folder, use `-p <crate>` instead of
`--workspace`. Solver skip messages show without `--nocapture`.

`cargo install cargo-deny` does not work with this toolchain on a PC without a
C compiler (its `ring` and `zstd-sys` dependencies need one). Use a prebuilt
cargo-deny, or rely on CI.

## Lint and format state (2026-12-23)

The tree is clean under `cargo fmt --all --check` and
`cargo clippy --workspace --all-targets -- -D warnings` (rustc 1.100.1).
Default `rustfmt` options; there is no `rustfmt.toml`. The only new `allow`
attributes are on the negated comparisons that reject NaN
(`neg_cmp_op_on_partial_ord`) and on `Document::revision`
(`misnamed_getters`), each with its reason.

`rust-toolchain.toml` says `stable`, so CI may run a newer clippy than a
developer's PC and report lints that do not show locally.

## Panic-site scan (2026-12-22)

Non-test code of the eleven crates above (`#[cfg(test)]` blocks, `tests.rs` and
`testutil.rs` left out; strings and line comments ignored). `sf-solve` and `app`
were being edited and are not included.

| Crate | `unwrap` | `expect` | `panic!` | `unreachable!` | `todo!` | `unimplemented!` | index by literal |
|---|---|---|---|---|---|---|---|
| sf-model | 0 | 0 | 0 | 0 | 0 | 0 | 124 |
| sf-nastran | 0 | 0 | 0 | 0 | 0 | 0 | 75 |
| sf-calculix | 0 | 0 | 0 | 0 | 0 | 0 | 67 |
| sf-f06 | 0 | 0 | 0 | 0 | 0 | 0 | 32 |
| sf-frd | 0 | 0 | 0 | 0 | 0 | 0 | 65 |
| sf-scene | 0 | 0 | 0 | 0 | 0 | 0 | 23 |
| sf-laminate | 0 | 0 | 0 | 0 | 0 | 0 | 81 |
| sf-joints | 0 | 0 | 0 | 0 | 0 | 0 | 51 |
| sf-metallic | 0 | 0 | 0 | 0 | 0 | 0 | 20 |
| sf-fatigue | 0 | 0 | 0 | 0 | 0 | 0 | 66 |
| sf-panels | 0 | 0 | 0 | 0 | 0 | 0 | 15 |

Most literal indexes are into fixed-size arrays such as `[f64; 3]`. The count
does not cover indexing by a variable or string slicing.

The five literal-index sites that lean hardest on input. All are guarded today;
a change to the guard would turn them into crashes.

| Site | Indexes | Guard |
|---|---|---|
| `crates/sf-f06/src/parse.rs:421` | `v[4]` to `v[6]` of a parsed row | row has 8 tokens (line 416) |
| `crates/sf-calculix/src/reader.rs:405` | `nodes[0]` of a `DCOUP3D` | node count checked at line 400 |
| `crates/sf-calculix/src/reader.rs:413` | `nodes[2]` of a 3-node beam | same check |
| `crates/sf-calculix/src/reader/steps.rs:54` | `d.fields[0]` | the line splitter always yields one field |
| `crates/sf-nastran/src/bulk.rs:209` | `cards[k].lines[0]` | every card is built from at least one line |

Found while reading, outside the scan. These are not panics, but a small or
hostile deck can use them:

* `crates/sf-calculix/src/reader.rs:453` (`GENERATE`) and
  `crates/sf-nastran/src/control.rs:109` (`THRU`) limit one range to about
  10 million ids but not the total, so repeated lines can exhaust memory.
* `crates/sf-nastran/src/bulk.rs:1162`: `PLOAD4 ... THRU` in a deck with no
  elements creates one load per id in the range, up to 10 million per card.
* `crates/sf-nastran/src/deck.rs:103` and `crates/sf-calculix/src/deck.rs:208`:
  includes follow any path, including a network share (see `SECURITY.md`).
* `crates/sf-solve/src/config.rs:68`: by default a solver is also looked for in
  `solvers` folders above the current directory and on `PATH`, so a program
  planted there would be run.

## Workspace lint policy (proposed, not applied)

A `[workspace.lints]` table has no effect until each crate adds
`[lints] workspace = true`, so it was not added while the crates were being
edited. Proposed for the root `Cargo.toml` once the warnings above are cleared:

```toml
[workspace.lints.rust]
unsafe_code = "deny"

[workspace.lints.clippy]
dbg_macro = "deny"
todo = "deny"
unimplemented = "deny"
unwrap_used = "warn"
expect_used = "warn"
panic = "warn"
```

With `unwrap_used`, add a `clippy.toml` containing `allow-unwrap-in-tests = true`,
`allow-expect-in-tests = true` and `allow-panic-in-tests = true`. Helpers in
integration tests are not covered by those and need an `allow`. Check
`unsafe_code` against the app's GPU code first; it may need a local `allow`.

## Gaps against the enterprise-grade list

As of 2026-12-22. "Partial" means some of the item exists.

| Item | State | Missing |
|---|---|---|
| Never lose work | partial | autosave, crash recovery, backup of the previous file; settings are written directly, not atomically (`app/src/settings.rs`); format migration |
| Never crash on input | partial | panic hook and crash report; truncated and corrupted input tests; total size limits (above) |
| Traceable numbers | partial | `docs/BENCHMARKS.md`; run identity on every result; solver cross-checks do not run in CI |
| Scale | open | large-model generator, time budgets, cancel and progress for long operations |
| Diagnosable | open | log file with levels, "collect diagnostics" |
| Engineering process | partial | CI is new; no release build, version tags or signing; actions are pinned by tag, not commit |
| Usable in a company | partial | machine-wide settings, silent install, user guide, accessibility review |
