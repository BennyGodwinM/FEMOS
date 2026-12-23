# Security

Stressfield is pre-release software. There are no supported releases; fixes go to
the `main` branch. It has had no independent security review.

## Reporting a vulnerability

Report privately. Do not put details of a vulnerability in a public issue.

1. On the repository's **Security** tab, choose **Report a vulnerability** (GitHub
   private vulnerability reporting).
2. If that button is not offered, open an issue that says only that you need a
   private way to report, with no details, and send them over the channel the
   maintainer gives you.

Say what you did, what happened, and which commit you used. A small input file
that shows the problem helps most. This is a small project with no promised
response time.

## Threat model

**Assumed hostile:** every file you open, import or run. That means solver decks
and their include files, result files, CAD files, model and check files, layout
files and scripts.

**Assumed trusted:** you, your Windows account, the Stressfield program, the
settings file (yours and the machine-wide `stressfield.defaults.json`), and any
solver or mesher you have chosen to run.

### Deck import

* `INCLUDE` / `*INCLUDE` may only open files inside the folder of the top-level
  deck or below it. Network shares (`\\server\...`) and anything outside that
  tree are refused, judged from the text of the path before the file system or
  the network is touched. **Preferences > Safety > allow deck includes outside
  the deck's folder tree** turns this off; use it only for decks you trust,
  because opening a network share makes Windows sign in to that server.
* The deck readers cap include depth (16), the number of includes (10 000), the
  bytes read over a deck and its includes (2 GiB) and the entries a deck can
  generate from ranges and sets (20 000 000).
* The caps bound memory, but a large hostile deck can still use a great deal of
  it and take a long time to read.

### Result, CAD and model files

Readers return errors instead of panicking and are tested with truncated and
corrupted input. That testing does not prove there is no input that crashes or
stalls them. CAD files opened through Gmsh are parsed by Gmsh (and OpenCASCADE
inside it), not by Stressfield, and are as safe as that program.

### Running solvers and Gmsh

Solvers and Gmsh are separate programs with their own behaviour, including any
network use. Stressfield does not sandbox them; they run with your rights.

* They are looked for at the path set in Preferences, in folders named by
  `--solvers` or `STRESSFIELD_SOLVERS`, and in `solvers` beside the program.
  Parent folders, the current folder and `PATH` are searched only if you switch
  that on (off by default).
* A program not seen before (path, size and modification time) is run only after
  you confirm it. An unattended `--analyze` accepts programs already allowed and
  those in a folder named by `--solvers` or the environment variable.
* The program is checked again just before it starts.
* Extra deck lines you add are passed to the solver unchanged.
* Cancelling a job or closing Stressfield ends the program's process tree.

### Scripts

Scripts are Rhai, run in a sandbox:

* no network functions and no way to start another program;
* files only in the model's folder, the scripts folder, the script's folder and
  folders you grant; network paths are refused unless allowed in the script
  settings; links and junctions are resolved so they cannot lead outside;
* programs and command files (`exe`, `dll`, `bat`, `cmd`, `ps1` and others)
  cannot be written, and settings cannot be changed;
* limits on operations, running time, call depth and the size of strings, arrays
  and maps.

A script **can** change or delete anything in the open model and overwrite data
files in the granted folders. Read a script from someone else before running it.
The sandbox is our own code on top of an interpreter and has not been reviewed
independently.

### Data written

Settings in `%APPDATA%\Stressfield`; logs, recovery copies and crash reports in
`%LOCALAPPDATA%\Stressfield`. Crash reports never contain model contents, but do
contain the path of the open file and recent log lines. Help > Collect
Diagnostics makes a zip that you send yourself; look inside it first.

## Network behaviour

* **One optional connection**: the check for a newer release. It is off unless
  you (Preferences > General) or a company defaults file turns it on. When on,
  one HTTPS GET of the project release list is made per run through Windows'
  own WinHTTP, with no cookies, no sign-in and no redirects. Nothing about you,
  the PC or the model is sent beyond what any HTTPS request shows (your address
  and the program name). Nothing is downloaded or installed; a newer version is
  announced with a link. The settings key `update.url` can point it elsewhere
  (`https` only), so a settings file controls where it goes.
* Otherwise Stressfield's own code opens no network connections. There is no
  telemetry.
* The About box has a link to the repository; clicking it opens your web browser.
* A network path that you open, or that you allow a deck or script to use,
  connects to that server.
* Building from source downloads dependencies. `tools\make-importlibs.ps1`
  downloads nothing.

## Supply chain

CI runs `cargo deny` (advisories, yanked crates, licences, sources) against
`deny.toml`. Actions are pinned by tag, not by commit. There are no published or signed
releases.
