---
title: Panels
parent: Theory manual
nav_order: 4
---

<!-- Copied from docs/theory/panels.md; edit that file, then copy again. -->

# Panel analysis (`sf-panels`): theory as implemented

This note states every equation the crate evaluates, its assumptions, where it
comes from and how it was checked. **The literature formulas were written from
knowledge of the sources and, except where section 5 says otherwise, have not
been compared with printed copies.** Check the constants against your design
manual before certification use. All constants are inputs.

Units: none are converted. Use one consistent set (e.g. N, mm, MPa).

Signs: `Nx`, `Ny` are **positive in compression**; `Nxy` has the lamination
theory sign; face stresses are positive in tension. `Mx`, `My`, `Mxy` positive
compress face 1. Plates are `a` along x and `b` along y. Bending stiffnesses
`Dij` are plain numbers (force x length), so any laminate code can supply them.

Margin of safety: `allowable / (factor of safety x applied) - 1`, factor 1 by
default.

## 1. Specially orthotropic plates, all edges simply supported (`plate`)

Assumptions: thin (classical plate theory), flat, uniform, linear elastic,
symmetric laminate (`B = 0`), uniform in-plane loads, `D16 = D26 = 0` (the
closed forms refuse other values). `D` must be positive definite.

Uniaxial compression, one half-wave across, `m` along (Lekhnitskii,
*Anisotropic Plates*; Jones, *Mechanics of Composite Materials*, 5.3):

    Nx,cr = (pi^2/b^2) [ D11 (m b/a)^2 + 2 (D12 + 2 D66) + D22 (a/(m b))^2 ]

The bracket is convex in `m`, with continuous minimum at
`m = (a/b)(D22/D11)^(1/4)`; the two neighbouring integers are compared.
`k = Nx,cr b^2 / (pi^2 sqrt(D11 D22))`.

Biaxial, fixed load ratio, either load may be tensile:

    lambda = pi^2 [D11 (m/a)^4 + 2(D12+2D66)(m/a)^2(n/b)^2 + D22 (n/b)^4]
             / [Nx (m/a)^2 + Ny (n/b)^2]

minimised over `m, n` up to a limit you give; an error is returned if the
minimum sits on the limit.

Long plate (lower bound over the length), half-wavelength `b (D11/D22)^(1/4)`:

    Nx,cr = (2 pi^2/b^2) [ sqrt(D11 D22) + D12 + 2 D66 ]

### Transverse shear

    N = 1 / (1/N_bend + 1/N_shear)

`N_shear` is the transverse shear stiffness per unit width (`k G h`, or
`Gc d^2/c`). **An approximation**: exact for a wide column (Engesser),
approximate for two-dimensional modes and for shear loading. Infinite
`N_shear` gives no reduction.

### Bending-twisting coupling

Nemeth (AIAA J. 24, 1986) parameters

    gamma = D16 / (D11^3 D22)^(1/4),   delta = D26 / (D11 D22^3)^(1/4)

are flagged when either magnitude exceeds a threshold. The default 0.1 is this
crate's choice, not a published limit. When flagged, use the Ritz solution.

## 2. Rayleigh-Ritz solution (`ritz`)

`w = sum c_mn X_m(x) Y_n(y)` with each edge simply supported, clamped or free.

    U = 1/2 int [ D11 w_xx^2 + 2 D12 w_xx w_yy + D22 w_yy^2 + 4 D66 w_xy^2
                 + 4 D16 w_xx w_xy + 4 D26 w_yy w_xy ] dA
    V = 1/2 int [ Nx w_x^2 + Ny w_y^2 - 2 Nxy w_x w_y ] dA
    K c = lambda G c

Basis, per direction:

* both edges simply supported: `sin(m pi x/a)` (up to 80 terms);
* otherwise `s^p (1-s)^q P_k(2s-1)`, `s = x/a`, `P_k` Legendre polynomials,
  `p, q` = 0 free, 1 simply supported, 2 clamped (up to 24 terms). Polynomials
  are used instead of beam functions: they cover every edge combination with
  one formula and avoid the hyperbolic cancellation of high beam modes.

The essential conditions are built in; the natural ones (zero moment, Kirchhoff
shear) are met in the limit. Integrals use Gauss-Legendre quadrature. The
eigenproblem is solved with the crate's own dense solver (scaled Cholesky, then
cyclic Jacobi); total unknowns are limited to 1000.

`lambda` is the smallest positive factor on `(Nx, Ny, Nxy)` together, so it is
the proportional-loading interaction; no interaction curve is fitted. It is
`None` when the loads cannot buckle the plate. The result is an **upper bound**
that falls as terms are added; `convergence` lists solutions with 4, 2 and 0
fewer terms per direction (default 12 x 12) and `relative_change` compares the
last two. Use about three terms per expected half-wave, so long plates and
shear need more along the length. `D16`/`D26` with sine series converge more
slowly than the orthotropic case. A support set that allows a rigid body motion
is reported as an error.

## 3. Sandwich panels (`sandwich`)

Two thin faces on a core that carries transverse shear only. Faces are
isotropic (or effective quasi-isotropic) properties. `d = c + (t1+t2)/2`,
`E' = E/(1-nu^2)` for a wide panel or `E` for a beam (input).

Stiffness (Allen, *Structural Sandwich Panels*, 1969; Zenkert, *Introduction to
Sandwich Construction*):

    thin faces:  D = E'1 t1 E'2 t2 d^2 / (E'1 t1 + E'2 t2)     (equal faces: E' t d^2/2)
    thick faces: D + (E'1 t1^3 + E'2 t2^3)/12
    shear:       S = Gc d^2 / c        (Sx from Gxz, Sy from Gyz)

### Overall buckling

First-order shear deformation Navier solution, simply supported, specially
orthotropic (Reddy, *Laminated Composite Plates and Shells*):

    w = W sin sin,  phi_x = X cos sin,  phi_y = Y sin cos
    K_w = k^T (H^-1 + S^-1)^-1 k,      k = (alpha, beta),  S = diag(Sx, Sy)
    H = [[D11 a^2 + D66 b^2, (D12+D66) a b], [.., D22 b^2 + D66 a^2]]
    lambda = K_w / (Nx alpha^2 + Ny beta^2),  alpha = m pi/a,  beta = n pi/b

In `check`, the faces give an isotropic `D` (thick-face form unless you choose
thin) with face 1's Poisson's ratio. The model has one shear angle, so face
local bending does not raise the crimping load; for very thick faces use
Allen's thick-face theory.

With `Nxy`, `check` takes the classical Ritz factor and applies the series
reduction with `min(Sx, Sy)` on the largest compressive principal running load
(approximate).

### Shear crimping

    N_crimp = S = Gc d^2 / c

It is the limit of the buckling load above as the **wavelength tends to zero**
(half-wave number to infinity), not to infinite wavelength (where the load is
bending-controlled). When crimping governs, the overall-buckling minimum sits
at the half-wave limit slightly above `S`. `check` compares the largest
compressive principal running load with `min(Sx, Sy)` (conservative).

### Face wrinkling

Solid core: `sigma = k (Ef Ec Gc)^(1/3)` (Hoff and Mautner, J. Aero. Sci. 12,
1945).

| Preset | k | Source |
|---|---|---|
| `HoffMautnerDesign` (default) | 0.5 | Hoff and Mautner, fitted to tests |
| `Allen` | 0.78 | Allen 1969, theory |
| `Plantema` | 0.825 | D. Williams 1947, per Ley et al., theory |
| `HoffMautnerTheory` | 0.91 | Hoff and Mautner, theory |

The value 0.825 is eq 9 of NASA/CR-1999-208994, which credits D. Williams
(1947), not Plantema. That form also divides by `(1 - nu_f^2)^(1/3)`; the code
omits it, which is conservative. A face strip on a half-space core gives 0.794
(core `nu = 0`) to 0.780 (`nu = 1/3`), against Allen's 0.78.

Honeycomb core: `sigma = k sqrt(Ec Ef tf / c)`.

| Preset | k | Source |
|---|---|---|
| `Rounded` (default) | 0.82 | usual rounding, attributed to Yusuff in NASA/CR-1999-208994 |
| `Theoretical` | sqrt(2/3) = 0.816 | elastic-foundation derivation below |

The Hexcel guide does not give 0.82; its wrinkling formula is
`0.5 (Gc Ec Ef)^(1/3)`. Both honeycomb values are for perfect faces; enter a test-based value with
`Custom` for design. Derivation: each face on a foundation `K = 2 Ec/c` has
`sigma tf = D q^2 + K/q^2`, minimum `2 sqrt(D K)`, `D = Ef tf^3/12`. (For a
plate strip divide `D` by `1-nu^2`; the classical formula does not.)

`check` uses the face modulus `E`, the smaller core shear modulus and the
largest compressive principal stress of each face. Biaxial wrinkling
interaction and face waviness are not modelled.

### Intracell dimpling

    sigma = k Ef/(1-nu^2) (tf/s)^2,   k = 2 (input)

`k = 2` with `1 - nu^2` is eq 2.1-3 of NASA CR-1457 (Norris, FPL-026). The
Hexcel guide prints it without `1 - nu^2`, which is 11 % lower at `nu = 0.33`.
Honeycomb only (`cell_size` given); `s` is the cell inscribed-circle diameter.

### Face stress, core shear, flatwise

Membrane load is shared in proportion to `E' t`; moments are a couple
`M/(d t)` (thin-face). Face checks are maximum-stress on x, y and shear against
the allowables given (composite faces needing ply criteria belong to
`sf-laminate`). Core shear `tau = V/d`, interaction
`(tau_x/F_x)^p + (tau_y/F_y)^p = 1`, `p = 2` (input). Local load: `P/A` against
the flatwise tension allowable (core or bond, the lower) or core crushing
allowable. No source was read for the exponent `p = 2`; with equal allowables
it makes the margin independent of the shear direction. No load spreading
through the face is assumed. Missing allowables
are listed in `not_checked`.

## 4. Notched laminates (`notched`)

Uniaxial load along x, infinite homogeneous orthotropic laminate.

    Kt_inf = 1 + sqrt( 2 (sqrt(Ex/Ey) - nu_xy) + Ex/Gxy )          (Lekhnitskii)

Net section, `y >= R` (Konish and Whitney, J. Composite Materials 9, 1975):

    sigma_x(0,y)/sigma = 1 + (R/y)^2/2 + 3 (R/y)^4/2
                         - (Kt-3)/2 [5 (R/y)^6 - 7 (R/y)^8]

It is exact at `y = R` and for isotropy, and its excess integrates to exactly
`sigma R`, so it carries the far-field load with no error. The pointwise error
against the exact solution, as a fraction of far-field stress, was:

| Material (Ex, Ey, Gxy, nu) | Kt | largest error |
|---|---|---|
| 70, 70, 26, 0.33 | 3.01 | 0.0003 |
| 60, 55, 22, 0.30 | 3.05 | 0.007 |
| 90, 40, 22, 0.35 | 3.53 | 0.035 |
| 20, 20, 35, 0.75 | 2.04 | 0.14 |
| 140, 10, 5, 0.30 (unidirectional) | 6.91 | 1.24 |

So it is poor for strongly anisotropic laminates.

Whitney and Nuismer (J. Composite Materials 8, 1974):

    point   (xi = R/(R+d0)):  sN/s0 = 2 / (2 + xi^2 + 3 xi^4 - (Kt-3)(5 xi^6 - 7 xi^8))
    average (xi = R/(R+a0)):  sN/s0 = 2 (1-xi) / (2 - xi^2 - xi^4 + (Kt-3)(xi^6 - xi^8))

Both tend to 1 as `R -> 0` and `1/Kt` as `R -> infinity`. `d0`, `a0` are inputs
with **no default** (they carry units and depend on laminate and hole size);
NASA CR-3784 quotes Whitney and Nuismer: `d0` = 1.02 mm and `a0` = 3.81 mm for
T300/5208 [0/±45]s. Do not use them for another laminate without test data.

Finite width (optional), gross stress, `D = 2R` (Heywood 1952):

    Kt_gross(D/W) / Kt_inf = (2 + (1-D/W)^3) / (3 (1-D/W))

and strength is divided by it. It tends to 1 for `D/W -> 0`, and the net-section
`Kt` to 2 as `D/W -> 1`. It is an isotropic result, approximate for laminates.
Against a solution of Howland's problem it is 2.3 % low at `D/W = 0.5`.

Centre crack, half length `c`, from `sigma x/sqrt(x^2-c^2)`:

    point:   sN/s0 = sqrt(1 - xi^2),          xi = c/(c+d0)
    average: sN/s0 = sqrt((1-xi)/(1+xi)),     xi = c/(c+a0)

Optional finite width `sqrt(sec(pi c/W))` (Feddersen, ASTM STP 410).

Loaded holes, off-axis loading, compression-loaded notches and damage
tolerance are not covered.

## 5. Verification

Run with `cargo test -p sf-panels -- --nocapture` to see measured values.

| Check | Measured | Test |
|---|---|---|
| Isotropic compression `k = 4` at integer `a/b`; long plate 4 | exact | `plate::isotropic_compression_coefficient_is_four_at_integer_aspect` |
| Closed form = brute force = Ritz; hand case 3.594 | within 1e-9 | `plate::closed_form_compression_matches_brute_force_and_ritz` |
| Biaxial closed form = Ritz | within 1e-9 | `plate::biaxial_closed_form_matches_ritz_and_reduces_to_uniaxial` |
| Shear, square, 14x14 (published 9.34, also quoted 9.325) | 9.3248 | `plate::ritz_shear_square_and_long_plate` |
| Shear, `a/b = 10`, 40x6 (infinite strip 5.35) | 5.3891 (+0.7 %) | same |
| Convergence from above (shear, 4 to 12 terms) | 9.404, 9.338, 9.328, 9.326, 9.325 | `plate::ritz_converges_from_above` |
| Clamped unloaded edges: exact Levy 6.9709, Ritz | 6.9709 | `plate::clamped_long_plate_compression` |
| All clamped `a/b = 8`; square (published 10.07) | 7.031; 10.074 | same |
| One free edge against exact Levy, `a/b` = 1, 3 | 1.4016, 0.5331 (agree to 1e-4) | `plate::one_free_edge_matches_exact_levy_solution` |
| Pure loads recovered from combined solver; linear scaling | within 1e-9 | `plate::combined_loads_recover_pure_cases_and_scale` |
| `D16`/`D26` behaviour and direct energy integration | pass | `plate::bending_twisting_coupling_lowers_compression_and_splits_shear_sign`, `plate::coupling_terms_match_direct_energy_integration` |
| Shear correction vanishes for rigid shear | pass | `plate::transverse_shear_correction_vanishes_for_rigid_shear` |
| Sandwich stiffness limits, parallel axis theorem | pass | `sandwich::bending_stiffness_limits` |
| Rigid core gives classical plate | within 1e-8 | `sandwich::rigid_core_gives_classical_plate` |
| Condensed solution = direct 3x3 determinant | within 1e-8 | `sandwich::shear_deformable_solution_matches_direct_determinant` |
| Wide column = series form | within 1e-8 | `sandwich::wide_column_equals_series_form` |
| Crimping limit: `lambda/S` at 5, 20, 80, 320 half-waves | 1.0086, 1.00018, 1.00001, 1.000001 | `sandwich::crimping_is_the_short_wavelength_limit` |
| Wrinkling hand case 327.1; 0.816 by numerical minimisation | pass | `sandwich::wrinkling_hand_cases_and_derivation` |
| Dimpling hand case 1091; trends | pass | `sandwich::dimpling_hand_case_and_trends` |
| Full check: margins, governing mode, skipped modes | pass | `sandwich::full_check_hand_values_and_governing_mode`, `sandwich::check_reports_what_it_skips_and_handles_shear` |
| Isotropic `Kt = 3` | exact | `notched::isotropic_kt_is_three` |
| Polynomial against exact Lekhnitskii (and `Kt` at the edge) | table above | `notched::polynomial_against_exact_lekhnitskii_solution` |
| Net section carries the far-field load | within 1e-8 | `notched::net_section_carries_the_far_field_load` |
| Criteria = stress field evaluated/integrated | within 1e-9 | `notched::point_and_average_stress_match_the_stress_field` |
| Hole size limits 1 and `1/Kt` | pass | `notched::hole_size_limits` |
| Point stress hand case 341.7 | pass | `notched::hand_case_point_stress` |
| Heywood vs Peterson's fit of Howland, `D/W <= 0.5` | within 1.5 % | `notched::finite_width_factor_limits_and_published_fit` |
| Formula audit: square shear; square clamped compression | 9.3245; 10.074 (9.34 is 0.17 % high) | `audit::p9_`, `audit::p10_` |
| Formula audit: Allen; stiffness; secant; width factors; long plate | see Sources | `audit::p1_`, `p3_`, `p4_`, `p6_`, `p7_` |
| Crack criteria against integrated stress | within 1e-9 | `notched::centre_crack_criteria` |

Compared with secondary sources (not the original publications): wrinkling
values 0.91, 0.5 (Hoff-Mautner), 0.825, 0.816 and 0.82; the dimpling expression;
the Heywood width factor. The square plate values are derived in the audit
tests: 9.3245 in shear (9.325 is right, 9.34 is 0.17 % high) and 10.074 clamped
in compression; 6.97 and the free-edge values are also reproduced by the exact
solutions in the tests. The Peterson polynomial agrees with Roark Table 6-1
case 2a and serves only as a cross-check of the Heywood formula.

## Source status

Citations and details are in [Sources](sources.md). A check covers the
expression and coefficients, not the validity range or fitness for a given part.

**Verified against a primary source:** the bending-twisting coupling parameters
`gamma` and `delta`; the long-plate shear test value 5.35.

**Verified against secondary sources:** wrinkling factors 0.5, 0.91, 0.825 (by
D. Williams, not Plantema), honeycomb 0.82 and 0.816; the dimpling expression
(FPL Report 1817 was not read); Lekhnitskii `Kt`, Konish-Whitney, point and
average stress criteria for holes and cracks; Heywood width factor; the
Feddersen secant; the Peterson fit; the `d0` and `a0` values quoted above.

**Derived independently:** Allen wrinkling 0.78; sandwich stiffness (thin faces
for `S`); long orthotropic plate formula; the square plate values 9.325 and
10.074.

**Not yet verified against a source:** core shear interaction exponent; the 0.1
anisotropy threshold (the project's own choice).
