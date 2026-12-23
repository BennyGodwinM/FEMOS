# Security

Stressfield is in early development. There are no supported releases; fixes go
to the `main` branch.

## Reporting a vulnerability

Do not put details of a vulnerability in a public issue. If the repository's
Security tab offers "Report a vulnerability", use it. If it does not, open an
issue that only asks the maintainer for a private way to report, and send the
details there.

Say what you did, what happened and which commit you used. A small input file
that shows the problem helps most.

## Network behaviour

As of 2026-12-22, from the source:

- Stressfield's own code opens no network connections. There is no telemetry,
  update check or download.
- The About box has a link to the repository. Clicking it opens your web
  browser.
- **Opening a file can reach the network.** `INCLUDE` in a Nastran deck and
  `*INCLUDE` in a CalculiX deck may name any path. A network share (`\\server\...`)
  makes Windows connect to that server, which can disclose your sign-in hash.
  Do not import decks from people you do not trust.
- Building from source downloads dependencies. `tools\make-importlibs.ps1`
  downloads nothing.

## Running solvers

Solvers are separate programs; their behaviour, including any network use, is
their own. The app does not start them yet. The runner that will
(`crates/sf-solve`) can find a solver in `solvers` folders beside the program or above the current
folder, and on `PATH`. Set the solver path explicitly, and do not start the
program from a folder that others can write to. Deck text you add yourself is
passed to the solver unchanged.
