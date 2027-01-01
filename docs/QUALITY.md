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

`FEMOS_SOLVERS` names another `solvers` folder for all of them. The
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

## Lint, format and CI state (2026-12-23)

CI runs both jobs on every push to `main`. The runs recorded with `gh run list`
on 2026-12-23 passed up to and including "User guide with theory manual, and its
Pages workflow"; see the repository's Actions tab for later ones. The tree is
kept clean under `cargo fmt --all --check` and
`cargo clippy --workspace --all-targets -- -D warnings`. Default `rustfmt`
options; there is no `rustfmt.toml`. `allow` attributes are used on negated
comparisons that reject NaN (`neg_cmp_op_on_partial_ord`) and on
`Document::revision` (`misnamed_getters`), each with its reason.

`rust-toolchain.toml` names one exact version, which CI and every PC use, so
lints do not differ between them (`docs/RELEASING.md`, "Moving the Rust
toolchain").

`tools\docs-check\check-docs.ps1` checks the documents against the code (see
`tools/docs-check/README.md`). CI runs it.

## Panic-site scan (2026-12-22, history)

Non-test code of the eleven crates that existed then (`#[cfg(test)]` blocks,
`tests.rs` and `testutil.rs` left out; strings and line comments ignored): no
`unwrap`, `expect`, `panic!`, `unreachable!`, `todo!` or `unimplemented!` in any
of them. `sf-solve`, `app` and the crates added since (geometry, meshing, Gmsh,
STEP, scripting, NASTRAN-95) were not covered, and the scan has not been re-run.
Indexing by literal position was common (about 620 sites), mostly into
fixed-size arrays; the guards on the riskiest reader sites were checked by hand.

## Risks found, and what happened to them

Fixed (the commit subject that fixed each):

| Risk found on 2026-12-22 | Fixed in |
|---|---|
| `GENERATE` / `THRU` ranges limited one at a time, not in total, so repeated lines could exhaust memory; `PLOAD4 ... THRU` in a deck with no elements created a load per id | "Stage 1 complete: Analysis Manager; mesh tools, scripting API, deck reader hardening" |
| Includes followed any path, including network shares (reader crates) | same commit; the app's own check in "App: post-processing, entity editors, strength checks, crash safety; indexed picking" and "App follow-ups: indexed picking in the view, crate-sourced check defaults, checks under autosave, import save guard, include rule, load combinations" |
| A solver planted in a `solvers` folder above the current directory, or on `PATH`, would be run | "Geometry and automatic 2D meshing; quadratic-shell solve for CalculiX; solve-path hardening" |
| Result readers not tested against damaged files | "Result readers hardened against damaged files; source audit of strength constants" |
| No autosave, crash recovery, panic report, log file; settings written directly | "App: post-processing, entity editors, strength checks, crash safety; indexed picking" |
| Slow validation and free-face extraction on large models | "Model validation and free-face extraction sped up for million-node models; E-only isotropic material is a warning" |
| Format and lint warnings; no CI | "Format and lint sweep; add CI workflow" |
| Huth exponent for bolted metallic joints wrong (0.4 for 2/3) | "Fix Huth exponent for bolted metallic joints (2/3), edge-crack polynomial; source status in theory notes" |

Remaining:

* CI has no solvers, so agreement with a solver is checked only on a developer's
  PC.
* The real-mouse click-through of the whole interface has not been done.
* Windows log-off or shutdown gives no save prompt and no final recovery copy
  (winit passes on neither).
* CalculiX multithreaded SPOOLES returns wrong results in the bundled build; the
  runner forces one thread unless the user overrides it by name.
* MYSTRAN solid buckling uses an incomplete geometric stiffness; only a warning
  is possible.
* One unexplained MYSTRAN failure (60x12x12 solid model, passed on reruns) and a
  rare stall with the CalculiX iterative solver and several threads.
* The NASTRAN-95 translator has never run a deck: no executable exists.
* Many strength constants are unchecked
  (`docs/guide/theory/audit.md` lists them).
* GitHub Actions are pinned by tag, not commit; no release has been made, so no version tags or
  signing; no independent security review of the script sandbox or the readers.
* Owner decisions open: the empty stand-in for `smartstring`, the CC0 exception
  for `tiny-keccak`, the Gmsh GPL position, and 338 files of build output under
  `tools/bigmodel/target/` still tracked in git.

## Workspace lint policy (proposed, not applied)

A `[workspace.lints]` table has no effect until each crate adds
`[lints] workspace = true`, so it has not been added. Proposed for the root `Cargo.toml`:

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

As of 2026-12-23. "Partial" means some of the item exists.

| Item | State | Missing |
|---|---|---|
| Never lose work | mostly | Windows session end (above) |
| Never crash on input | partial | the panic-site scan of the newer crates; no proof beyond the mutation tests |
| Traceable numbers | partial | solver cross-checks do not run in CI; printed-source checks of constants |
| Scale | partial | see the open items in `docs/PERFORMANCE.md` |
| Diagnosable | done | |
| Engineering process | partial | a first release, version tags, signing; actions pinned by tag |
| Usable in a company | partial | installer written but not released or tried on a clean PC; accessibility: names and actions checked from outside by `tools/uia-smoke.ps1`, no review with a screen reader |
| Scriptable | mostly | solver runs, meshing, geometry and all pane calculators (`calc.run`) are in the API but need the application (`femos --run` will do); `calc.run` refuses an unknown input name, choice or kind of value and lists what is allowed, and `calc.fields` describes every input with its unit and choices (API 1.3); commands left out are listed with reasons in `docs/SCRIPTING.md` |
