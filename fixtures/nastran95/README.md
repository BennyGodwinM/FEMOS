# NASTRAN-95 demonstration problems

Unmodified copies from NASA's source release of NASTRAN-95, used to test `crates/sf-n95`.

* Source: https://github.com/nasa/NASTRAN-95 , branch `master`, commit `65e29e9db7b21a02bb42e723afa74fa7635ed765` (downloaded 2026-12-23).
* `*.n95` are the files of `inp/` renamed from `.inp`, which in this repository means a CalculiX deck; `*.out` are from `demoout/` (printed listings NASA produced with "95 SUN SOLARIS NASTRAN", May 1995). Stressfield did not run them.
* Licence: NASA Open Source Agreement version 1.3; the copy that came with the release is beside these files
  (`NASA Open Source Agreement-NASTRAN 95.doc`). These files are not covered by Stressfield's MIT licence.

| Problem | Rigid format | What the tests read |
|---|---|---|
| `d01011a` | 1, statics | displacements, SPC forces, shear panel and membrane stresses |
| `d03011a` | 3, normal modes | eigenvalue table, eigenvectors, SPC forces |
| `d05011a` | 5, buckling | static tables, triangle forces and stresses, buckling factors and shapes |
| `t01181a` | 1, statics | bar forces and stresses, scalar springs |
| `t01301a` | 1, statics | CQUAD4 forces and stresses |

`excerpts.out` is not a whole listing: a few consecutive lines each cut from `demoout/d01081a.out` (CHEXA1
stresses), `d01131a.out` (CIHEX1 stresses) and `d01161a.out` (CROD stresses), which are too large to carry.
The lines are unchanged.
