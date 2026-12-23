---
title: Command line
parent: Reference
nav_order: 5
---

# Command line

```
femos [file.sfm|.bdf|.dat|.nas|.inp] [--results <file>] [--demo]
            [--theme dark|light] [--settings <file>] [--data <dir>]
            [--show <spec>[,<spec>...]] [--shot <file.png>]
            [--solvers <dir>]... [--analyze <id|all>]...
            [--run <script> [--arg <name>=<value>]... [--allow <folder>]... [--json]]
            [--trust <program>=<sha256>]...
```

| Option | Meaning |
|---|---|
| `file` | A `.sfm` model (with its saved results), or a deck to import |
| `--results <file>` | MYSTRAN `.f06` or CalculiX `.frd` / `.dat` to load; may be repeated |
| `--demo` | Open the built-in example |
| `--theme dark\|light` | Theme for this run |
| `--settings <file>` | Settings file to use instead of the user's |
| `--data <dir>` | Folder for job scratch, logs, recovery and crash files |
| `--solvers <dir>` | Also look for solvers here; may be repeated (or `FEMOS_SOLVERS`) |
| `--analyze <id\|all>` | Run analyses; without `--shot`, no window; exit code non-zero if a job fails |
| `--run <script>` | Run a script without a window; exit 0 success, 1 script or input failure, 2 bad command line, 3 refused by the sandbox, 4 solver failure, 5 limit reached |
| `--json` | With `--run`: one JSON document on standard output (messages, result, error) |
| `--trust <program>=<sha256>` | Allow this solver or Gmsh executable, by path and contents, in a run that cannot ask; may be repeated |
| `--arg name=value` | A value the script reads from `args` |
| `--allow <folder>` | Another folder the script may use |
| `--show <specs>` | Put the window into a state, for pictures and testing |
| `--shot <png>` | Open without taking the keyboard, save a picture, exit |
| `--help`, `-h` | Usage |

`--analyze` runs before `--run`, so one command can solve and then report.
The environment variable `FEMOS_NO_CRASH_DIALOG` suppresses the crash
message box in unattended runs. The earlier names `STRESSFIELD_SOLVERS` and
`STRESSFIELD_NO_CRASH_DIALOG` are still honoured; where both solver variables
are set, `FEMOS_SOLVERS` wins and the message log says so.

With `--settings`, `--shot` or `--data`, job folders and logs do not go into the
user's own folders. A `--shot` run writes nothing but the picture (and, if it
runs a job, the job's files).
