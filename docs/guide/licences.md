---
title: Licences
nav_order: 8
---

# Licences and third-party notices

Stressfield is **MIT** licensed, Copyright (c) 2026 BennyGodwinM. See
[LICENSE](https://github.com/BennyGodwinM/stressfield/blob/main/LICENSE). It is
provided without warranty.

## Programs run by Stressfield

They are **not** part of the repository and are run as separate programs.

| Program | Licence | Notes |
|---|---|---|
| MYSTRAN 19.0.0 | MIT | |
| CalculiX ccx 2.24 | GPL-2.0 | |
| Gmsh 5.0.0 | GPL version 2 or later, with a linking exception | Stressfield writes `.geo` scripts, passes options and reads MSH files; it does not link Gmsh or contain its code |

**To be confirmed by the owner before release.** The project's position is that
running these programs does not affect Stressfield's licence, and that an
installer that ships Gmsh must ship the official binary unmodified with
`LICENSE.txt`, `CREDITS.txt` and `licenses\`, and offer the source
(`https://gmsh.info/src/gmsh-5.0.0-source.tgz`). A release that ships CalculiX
needs the same care for GPL-2.0. This is not legal advice.

## Libraries built into the program

The user-interface font, Public Sans 2.001
(<https://github.com/uswds/public-sans>), is built into the program under the SIL
Open Font License 1.1. A package carries its `OFL.txt` in
`licences\fonts\public-sans\`.

The dependency licences allowed by the project's `deny.toml` are MIT, Apache-2.0,
BSL-1.0, ISC, Unicode-3.0 and Zlib, with two exceptions:

| Crate | Licence |
|---|---|
| `epaint_default_fonts` (fonts built into egui) | OFL-1.1 and Ubuntu Font Licence 1.0 |
| `tiny-keccak` (used at build time) | CC0-1.0 (licence policy to be confirmed by the owner) |

| Family | Used for | Licence |
|---|---|---|
| egui, eframe | user interface | MIT or Apache-2.0 |
| glam | vector maths | MIT or Apache-2.0 |
| serde, serde_json | files | MIT or Apache-2.0 |
| spade, robust | built-in meshing | MIT or Apache-2.0 |
| rfd | file dialogs | MIT |
| rhai | scripting | MIT or Apache-2.0 |

This table lists the main families, not every crate. Run `cargo deny list` for the
full list of a build.

## This guide

The site uses the [Just the Docs](https://github.com/just-the-docs/just-the-docs)
theme (MIT) and [MathJax](https://www.mathjax.org) (Apache-2.0), loaded from a
public content delivery network.

FEMAP, Nastran, Abaqus and other names are trademarks of their owners, used only
descriptively.
