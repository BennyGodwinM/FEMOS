# Worker reports received by session 1 after the hand-over

Each section is a worker's final report, as received. NOT yet verified by a
lead: re-run tests, spot-check, then commit.

## Logo (assets/, tools/logo/) — received 2026-12-22

Concepts: A = stress contours around a hole in a loaded plate; B = deflected
3x3 mesh with per-element contour colours; C = an "S" made of three parallel
stress trajectories. Worker recommends A (finished): says "stress analysis"
and stays clearest when small; B and C blur at 16 px.

Files in `assets/`: `logo.svg`, `logo-mark.svg`, `wordmark-{dark,light}.{svg,png}`,
`icon-{16,24,32,48,64,128,256,512}.png`, `stressfield.ico`,
`src/logo-{16,24,32}.svg`, `concepts/` (SVGs, PNGs, `sheet.png`), `README.md`.
Tool: `tools/logo/`. Regenerate: `cargo run --release --manifest-path tools\logo\Cargo.toml`.

Worker's self-check: all four criteria pass (one run rebuilt 15 identical
files; sheet and each icon viewed; ICO lists 16/24/32/48/64/256; 10 SVGs parse).

Open: commit 86d5b47 already holds an earlier `tools/logo/`; `main.rs` has a
later uncommitted change (BMP ICO entries) — commit it with `assets/`. 16 px
drops the pale band; 24 px is slightly soft. App/installer icon not wired up.
The lead has NOT looked at the renders; the owner was sent `sheet.png` and
`icon-256.png` unreviewed.

## M3 panels (crates/sf-panels, docs/theory/panels.md) — received 2026-12-22

Worker's claim: 31/31 tests pass, clippy clean for the crate, no
unwrap/expect/panic in `src`, nothing committed.

Files: `crates/sf-panels/src/{lib,linalg,plate,ritz,sandwich,notched}.rs`,
`crates/sf-panels/tests/{plate,sandwich,notched}.rs`, `docs/theory/panels.md`.

API: root `PanelError`; plate: `Stiffness`, `Plate`, `uniaxial_compression`,
`biaxial_compression`, `long_plate_compression`, `transverse_shear_correction`,
`anisotropy`; ritz: `buckling`, `Edge`, `Edges`, `PanelLoads`, `RitzOptions`;
sandwich: `SandwichPanel`, `Face`, `Core`, `SandwichLoads`, `SandwichOptions`,
`stiffness`, `shear_flexible_buckling`, `wrinkling_solid`,
`wrinkling_honeycomb`, `dimpling`, `check`; notched: `Orthotropy`,
`kt_infinite`, `net_section_stress`, `point_stress`, `average_stress`,
`crack_point_stress`, `crack_average_stress`, `heywood_width_factor`.
Nx, Ny are compression positive. `Dij` are plain numbers; no A terms needed.

Verification the worker reports (test file p = plate, s = sandwich, n = notched):
- k = 4 at integer aspect ratios: exact.
- Shear (Rayleigh-Ritz): square 9.3248, a/b = 10 gives 5.389.
- Clamped long plate compression: 6.9709.
- Closed form = brute force = Ritz to 1e-9.
- Combined loads recover pure cases and scale linearly.
- Rigid shear limits recover classical plate.
- Sandwich stiffness limits; crimping is the SHORT-wavelength limit of
  shear-flexible buckling (ratio 1.000001) — the brief said infinite
  wavelength, which was wrong.
- Wrinkling hand case 327.1; dimpling hand case 1091.
- Kt = 3 isotropic; net-section polynomial carries the far-field load to 1e-8;
  pointwise error vs exact Lekhnitskii: 0.0003 isotropic, 0.035 0-degree
  dominated, 1.24 for UD (Kt 6.9).
- Hand recompute: Nx,cr = 3.594 (m = 3); point stress 600 x 2 / 3.5117 = 341.7.

CODED FROM MEMORY — review before trusting:
- Checked against web summaries only, not originals: wrinkling coefficients
  0.5 / 0.91 (Hoff-Mautner), 0.78 (Allen), 0.825 (Plantema), 0.82 / 0.816
  (honeycomb; 0.816 also derived), dimpling 2.0, Heywood width factor.
- Konish-Whitney: checked numerically against the exact solution.
- Whitney-Nuismer and crack forms: checked by integrating the stress fields.
- NOT verified against a source: the published comparison values 9.34 / 9.325,
  5.35 and 10.07; Peterson fit (cross-check only); Feddersen secant; Nemeth
  gamma, delta; citation details (e.g. Norris report number).

User inputs (no default): d0 and a0, allowables, coefficients. The anisotropy
threshold 0.1 is the worker's own choice. No honeycomb design knock-down
preset (no confident source).

Limits: polynomials replace beam functions for non-simply-supported edges;
sandwich faces are isotropic-equivalent; sandwich Nxy buckling uses the
approximate series reduction; no wrinkling biaxial interaction or waviness;
no loaded holes.

## M1 metallic (crates/sf-metallic, docs/theory/metallic.md) — received 2026-12-22

Worker's claim: 37 tests pass, no crate warnings, clippy clean, nothing committed.

Files: `crates/sf-metallic/src/`, `crates/sf-metallic/tests/`, `docs/theory/metallic.md`.

API: material {StressStrain, RambergOsgood, CurvePoint, ElasticPlastic,
Plasticity, PlasticityReduction, ReductionFactor}; strength {invariants,
check_static, interaction, axial_bending, bending_shear, tension_shear};
bending {Section, cozzone, bending_strength}; column {johnson_euler, engesser,
flexural_torsional, beam_column}; plate {compression_coefficient,
ShearCoefficients, BENDING_K_*, buckling_stress, shear_buckling_stress,
PlateInteraction, combined}; shell {Knockdown, cylinder_axial,
curved_compression, curved_shear}; crippling {gerard, needham, inter_rivet,
effective_width}; MetallicError.

Verification the worker reports (test -> result):
- Ramberg-Osgood: round trip 4e-16; tangent and secant 2.5e-8; offset yield exact.
- Static: invariants of known states and strength ratio on the curve pass.
- Cozzone vs fibre integration: rectangle 0, circle +2.6%, tube -2.3%,
  I -3.7% at strain 0.008; <= 0.21% at 0.09.
- Columns: Johnson meets Euler, Engesser limits, flexural-torsional pass;
  beam-column <= 3e-7.
- Plates: compression 1.2e-6 vs Ritz; shear -3.2 / +1.3%; bending constants 0.1%.
- Interaction (+ = UNCONSERVATIVE): compression+shear +/-0.2%;
  compression+bending conservative 3-7%; bending+shear up to +4.9%;
  three-way -2.8 / +0.8%.
- Plasticity: simply supported exact, clamped 0.8%, CLAMPED FLANGE
  UNCONSERVATIVE BY UP TO 5.1%.
- Cylinder 0.605; crippling hand cases pass.

Defaults checked numerically: shear 5.34+4 and 8.98+5.6 forms; bending 23.9,
39.6; long-plate / flange Stowell factors; interaction exponents 1, 1.75, 2.

FROM MEMORY, NOT VERIFIED — review before trusting:
- Ramberg-Osgood offset 0.002, plastic Poisson ratio 0.5.
- Short/square-column, shear and cylinder plasticity factors (eta).
- SP-8007 knock-down: 0.901, 0.731, phi = sqrt(R/t)/16, R/t < 1500.
- Gerard coefficients (0.56, 0.85, 1/2), (0.67, 0.40, 1/2), (3.2, 0.75, 1/3).
- Needham 0.316 / 0.342 / 0.366, exponent 0.75.
- Documented-only values: rivet fixity 4 / 3.5 / 3 / 1; von Karman 1.9 / 1.7 /
  0.62; Winter 0.22; Koiter 1.2 / -0.65 / 0.45.

User inputs: Gerard g, rivet fixity, knock-downs, mixed-edge shear k,
clamped-loaded-edge compression k.

Assumptions / open: curved-panel shear (Donnell Galerkin) has no independent
curvature check; shells are elastic except cylinders; factors default 1.0;
the three-way interaction form is the worker's own combination; nothing was
compared with a printed source.
