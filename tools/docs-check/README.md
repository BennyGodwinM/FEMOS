# Document checker

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\docs-check\check-docs.ps1
```

Exit code 0 when the documents agree with the code, 1 with a `FAIL` line for each
problem. It reads files only and needs Windows PowerShell 5.1. Run it after any
change to menus, `--show`, command line options, settings, theory notes or
benchmarks.

| Checked | Against |
|---|---|
| Relative links and images in the root documents, `app/README.md` and `docs/`; guide links stay inside `docs/guide` | the files (web links and `#anchors` are not checked) |
| Guide menu rows, both ways, and the "Not yet available" marks | `app/src/menus.rs` and the command labels |
| `--show` spec words and command line options in `app/README.md` | the parsers in `app/src` |
| Every settings key in the guide's Preferences page (`settings-keys.ps1` lists them) | the Rust struct definitions |
| Numbers on guide lines marked `<!-- bench: ... -->` | `docs/BENCHMARKS.md` |
| Theory pages in the guide | `docs/theory/` |
| Audit list row counts | `docs/theory/SOURCES.md` |

It reads the Rust source as text, not with a compiler. A new way of building a
menu, parsing a spec or declaring a setting may need a change here.

## Benchmark markers

`<!-- bench: a; b -->` names the line of `BENCHMARKS.md` that contains both `a`
and `b`; `=a` must be a whole table cell; `x + y` takes the numbers of several
lines. In a table row the marker goes in the first cell, which is not compared,
and must not contain `|`. A marker alone on a line covers the paragraph under it.

## In CI

Add one step to the Windows job, after checkout:

```yaml
- name: Documents agree with the code
  run: powershell -NoProfile -ExecutionPolicy Bypass -File tools\docs-check\check-docs.ps1
```
