---
title: Metallic strength
parent: Theory manual
nav_order: 3
---

<!-- Copied from docs/theory/metallic.md; edit that file, then copy again. -->

# Metallic strength and stability (`sf-metallic`): theory as implemented

This note states every equation the crate evaluates, its assumptions, validity
range and source, and how it was checked. **The literature formulas and
constants were written from knowledge of the sources and, except where Source
status says otherwise, have not been compared
with printed copies.** Where a numerical check is listed, the check is
independent of the source; where none is listed, confirm the constant against
your design manual. All constants are inputs or named presets.

Units are never converted. Compressive buckling stresses and loads are positive.
Invalid input returns `MetallicError` naming the quantity.

Sources referred to: *Bruhn* (Analysis and Design of Flight Vehicle
Structures), *T&G* (Timoshenko and Gere, Theory of Elastic Stability), NACA
reports.

## 1. Material curve (`material`)

Ramberg-Osgood (NACA TN 902) in Hill's offset form:

    eps = s/E + p0 (|s|/s0)^n sign(s),   p0 = 0.002 by default, n >= 1

- From yield and ultimate: `n = ln(p_u/p0) / ln(Fu/Fy)`, `p_u = eu - Fu/E`,
  `eu` the total strain at ultimate.
- Stress from strain: bisection; each term alone bounds the stress from above.
- `Et = 1 / (1/E + (p0 n/s0)(s/s0)^(n-1))`, `Es = s/eps`.
- Poisson ratio: `nu = nu_p - (nu_p - nu_e) Es/E`, `nu_p = 0.5` by default
  (Gerard and Becker, NACA TN 3781).
- `ElasticPlastic` (elastic, perfectly plastic) is provided for bending.
- Same curve in tension and compression. Give the compression curve for
  stability work.

### Plasticity reduction factors

`eta1 = (Es/E)(1 - nu_e^2)/(1 - nu^2)`. Forms from Stowell (NACA TR 898) and
Gerard as collected in NACA TN 3781:

| `PlasticityReduction` | eta |
|---|---|
| `Elastic` | 1 |
| `TangentRatio`, `SecantRatio`, `SqrtTangentRatio` | Et/E, Es/E, sqrt(Et/E) |
| `LongFlangeSimplySupported` | eta1 |
| `LongFlangeClamped` | eta1 (0.330 + 0.335 sqrt(1 + 3 Et/Es)) |
| `LongPlateSimplySupported` | eta1 (0.500 + 0.250 sqrt(1 + 3 Et/Es)) |
| `LongPlateClamped` | eta1 (0.352 + 0.324 sqrt(1 + 3 Et/Es)) |
| `ShortPlateColumn` | eta1 (0.25 + 0.75 Et/Es) |
| `SquarePlateColumn` | eta1 (0.114 + 0.886 Et/Es) |
| `Shear` | eta1 (0.83 + 0.17 Et/Es), at `sqrt(3) tau` |
| `CylinderCompression` | sqrt(Es Et)/E · sqrt((1-nu_e^2)/(1-nu^2)) |
| `CylinderCompressionSp8007` | sqrt(Es Et)/E |

There are two cylinder forms. `CylinderCompression` is Gerard's form; with an
elastic Poisson ratio of 0.3 it is up to 10 % higher than
`CylinderCompressionSp8007`, which is NASA SP-8007 equation 11.

The buckling stress solves `s = eta(s) s_elastic` by bisection. `eta` is a
ratio taken from the plasticity curve's own `E`; keep it equal to the `E` of
the elastic calculation. The simple ratios have no Poisson correction.

Check: the long-plate factors against the numerically solved
deformation-theory orthotropic plate (`D11 = 1/4 + 3/4 Et/Es`, `D12 = 1/2`,
`D22 = 1`, `D66 = 1/4`), at Et/Es = 0.1, 0.3, 0.6, 1. Simply supported: agrees
to four decimals. Clamped: within 0.8 %. Clamped flange: formula is **higher
(unconservative) by 5.1 %, 2.7 %, 1.0 %, 0 %**. `ShortPlateColumn` and both
cylinder forms (at `nu = 1/2`) agree with deformation theory
(`tests/audit.rs::m19_m20_`). `SquarePlateColumn` and `Shear` are not checked
numerically.

## 2. Static strength (`strength`)

- Principal stresses by Jacobi rotation of the 3x3 tensor;
  `svm = sqrt(((s1-s2)^2 + (s2-s3)^2 + (s3-s1)^2)/2)`, Tresca `s1 - s3`.
- Criteria: von Mises, Tresca, max principal (tension only), max absolute
  principal.
- `MS_yield = Fy / (f_y f_fit f_cast s) - 1`, `MS_ult = Fu / (f_u f_fit f_cast s) - 1`.
  All factors default to 1.0 (typical aircraft: `f_u = 1.5`, fitting 1.15).
- Interaction `sum(R_i^e_i) <= 1`; the strength ratio `s` solves
  `sum((s R_i)^e_i) = 1` by bisection; margin `s - 1`. Ratios are magnitudes.
- Presets: axial + bending (1, 1), bending + shear (2, 2), tension + shear
  (2, 2) (Bruhn ch. C4). Fasteners: see `sf-joints`.

## 3. Plastic bending (`bending`)

Cozzone (J. Aero. Sci. 10, 1943; Bruhn ch. C3):

    Fb = fm + f0 (k - 1),   k = 2 Q c / I,   M = Fb I / c

`fm` is the curve stress at the extreme fibre strain. `f0` is defined so that
the trapezoidal block equals the true moment on a rectangle:

    F_rect = (3/eps_m^2) integral_0^eps_m (s eps) d eps,   f0 = 2 (F_rect - fm)

The integral is closed form. For Ramberg-Osgood, by parts:
`(1/2)[fm eps_m^2 - fm^3/(3E^2) - 2 p0 fm^2 r/(E(n+2)) - p0^2 fm r^2/(2n+1)]`,
`r = (fm/s0)^n`. With `eps_m` at ultimate strain `Fb` is the modulus of
rupture; at `Fy/E + p0` it is the bending yield value.

Shape factors: rectangle 1.5; tube `I = pi(D^4-d^4)/64`, `Q = (D^3-d^3)/12`
(solid circle 16/(3 pi) = 1.698); doubly symmetric I/box
`I = (b h^3 - (b-tw) hw^3)/12`, `Q = b tf (h-tf)/2 + tw hw^2/8`, `hw = h - 2 tf`.

Assumptions: section and curve symmetric about the neutral axis, plane
sections, no local buckling, no permanent-set limit, uniaxial bending.

Measured error against fibre integration (Cozzone/integration − 1), 7000-series
like curve (E 72000, Fy 450, Fu 520 at 9 %):

| Section | eps 0.008 | eps 0.02 | eps 0.09 |
|---|---|---|---|
| rectangle | 0 (by definition) | 0 | 0 |
| solid circle | +2.64 % | +0.96 % | +0.17 % |
| tube d/D 0.9 | −2.29 % | −0.76 % | −0.14 % |
| I 60x100x10x4 | −3.73 % | −1.00 % | −0.21 % |

So near yield the method can be **unconservative by about 3 % for a solid round
bar**.

## 4. Columns (`column`)

`c` is the end-fixity coefficient, `L' = L/sqrt(c)`, `lambda = L'/rho`.

- Euler `pi^2 E / lambda^2`.
- Johnson `Fco - Fco^2 lambda^2/(4 pi^2 E)` below `lambda* = pi sqrt(2E/Fco)`;
  `Fco` is compressive yield or crippling stress (Bruhn ch. C2, C7). At
  `lambda*` both give `Fco/2` with equal slope.
- Engesser: `s = pi^2 Et(s)/lambda^2`, bisection. With Ramberg-Osgood the
  stress has no upper bound as `lambda -> 0`; apply a cut-off where needed.

### Torsional and flexural-torsional (T&G ch. 5)

`r0^2 = x0^2 + y0^2 + (Ix+Iy)/A`, `Fx = pi^2 E Ix/(A Lx^2)`,
`Fy = pi^2 E Iy/(A Ly^2)`, `Fz = (GJ + pi^2 E Cw/Lt^2)/(A r0^2)`; critical is
the lowest root of

    (F-Fx)(F-Fy)(F-Fz) - F^2 (F-Fy)(x0/r0)^2 - F^2 (F-Fx)(y0/r0)^2 = 0

found as the load where the 3x3 stiffness stops being positive definite.
Elastic only; thin-walled open sections; principal axes.

### Beam-column (pin ended; T&G ch. 1)

`u = (L/2) sqrt(P/EI)`, `P < Pe`. Maximum moment at mid-span: end moments
`M0 sec u`; eccentricity `e` (secant formula) `P e sec u`; uniform load
`M0 · 2(sec u - 1)/u^2`, `M0 = wL^2/8`; central load `M0 tan u/u`, `M0 = QL/4`.
`smax = P/A + M c/I`. Also reported: `M0/(1 - P/Pe)`, whose error against the
exact value at P/Pe = 0.2/0.5/0.8 is: uniform −0.6/−1.5/−2.4 %, central
+3.7/+10/+18 %, end moments −4.6/−11/−17 % (unconservative). Use `max_moment`.

## 5. Flat plates (`plate`)

    s_cr = eta k pi^2 E / (12 (1 - nu^2)) (t/b)^2,  optional cut-off stress

### Compression

Loaded edges simply supported; unloaded edges any of simply supported,
clamped, free. Both simply supported: `k = min_m (m b/a + a/(m b))^2`, cusps at
`a/b = sqrt(m(m+1))`. Otherwise the exact Levy solution
`w = f(y) sin(m pi x/a)`, `f'' = (al^2 ± al sqrt(N/D)) f`, `al = m pi/a`, with
the lowest zero of the 4x4 boundary determinant, minimised over `m`
(T&G ch. 9). Free edge: `f'' - nu al^2 f = 0`, `f''' - (2-nu) al^2 f' = 0`.
No empirical coefficient is involved. Range 0.05 <= a/b <= 50. Clamped loaded
edges are not covered: give `k` to `buckling_stress`.

Checks: against a Rayleigh-Ritz solution (polynomial basis), worst difference
1.2e-6; long-plate values 6.971, 5.410, 1.280 against T&G's 6.97, 5.42, 1.277;
one edge free against `0.425 + (b/a)^2` within 1.1 %.

### Shear (on the short side `b`)

`ks = 5.34 + 4.00 (b/a)^2` simply supported, `8.98 + 5.60 (b/a)^2` clamped
(T&G ch. 9). Both are approximations. The long simply supported plate gives
5.3363 when derived, so 5.34 stays. Formula/Ritz − 1:

| a/b | 1 | 1.5 | 2 | 3 |
|---|---|---|---|---|
| simply supported | +0.2 % | +0.7 % | −3.2 % | −1.0 % |
| clamped | −0.4 % | +0.1 % | +1.3 % | +0.7 % |

Mixed edges: supply `ShearCoefficients` or `k`. Plasticity is evaluated at
`sqrt(3) tau`; the cut-off is a shear stress.

### In-plane bending

`k = 23.9` (unloaded edges simply supported) and `39.6` (clamped), the
long-plate minima (T&G ch. 9), for pure bending (neutral axis at mid-width),
`s_cr` being the extreme compressive stress. Ritz minima: 23.88 and 39.56. They
are lower bounds at other lengths. Other gradients or edges: supply `k`.

### Combined loading

`Rc^p + Rb^q + Rs^r <= 1`, default (1, 1.75, 2); `bending_shear()` sets q = 2
(Bruhn ch. C5). The compression + shear and bending + shear pairs are in NACA
TN 3781 and in NASA TM X-73305 (Astronautic Structures Manual) vol. 1, section
B4.8, eqs 10 and 12. The compression + bending interaction `Rb^1.75` is from
eq 13 of the same section, not from NACA TN 3781. The three-term default is a combination chosen here, not a source
equation. Numerical
check, simply supported, a/b = 1 and 2 (strength ratio of the formula at the
Ritz critical point; below 1 is conservative):

| Loading | strength ratio |
|---|---|
| compression + shear | 0.999 to 1.002 |
| compression + bending | 0.933 to 0.972 (conservative) |
| bending + shear (q = 2) | 1.002 to **1.049 (unconservative at a/b 1)** |
| all three | 0.972 to 1.008 |

With the default q = 1.75 bending + shear is more conservative than q = 2.

## 6. Cylinders and curved panels (`shell`)

### Cylinder, axial compression

`s = eta gamma E t / (R sqrt(3(1-nu^2)))` (0.605 E t/R at nu = 0.3), for
moderately long thin cylinders. `gamma`:

- `Factor(g)`: user value in (0, 1].
- NASA SP-8007 (1968): `gamma = 1 - c (1 - exp(-phi))`, `phi = sqrt(R/t)/16`,
  `R/t < 1500`; `c = 0.901` axial compression, `c = 0.731` bending.

### Curved panel (axial length a, arc b, simply supported)

`Z = b^2 sqrt(1-nu^2)/(R t)`. Linear Donnell theory; each `sin sin` mode has
stiffness `D (al^2+be^2)^2 + E t al^4/(R^2 (al^2+be^2)^2)` (Batdorf, NACA TR
874).

- Compression, `DonnellLinear`: `s = min over modes of stiffness/(t al^2)`,
  result `max(flat, gamma s)`.
- Compression, `FlatOrCylinder`: `max(flat, gamma · cylinder)`.
- Shear: Galerkin with the same modes; shear couples modes with `m+r` and
  `n+s` both odd through `4 m n r s / ((r^2-m^2)(n^2-s^2))`; result
  `max(flat, gamma tau)`. Meant for a/b up to about 5.

All elastic. Linear theory overestimates curved shells: the knock-down is a
required input and has no default. SP-8007 values were established for full
cylinders; using them on panels is the user's judgement.

Checks: compression tends to the flat plate as R grows and to the classical
cylinder (within 1 %) at large Z; flat shear k = 6.5463 (a/b = 2) against Ritz
6.5460; shear converged (10 vs 14 terms < 0.02 %) up to Z = 43. The curved
shear values have no independent check.

## 7. Crippling and local stability (`crippling`)

### Gerard (NACA TN 3784; Bruhn ch. C7)

`Fcs/Fcy = beta [(g t^2/A)(E/Fcy)^q]^m`, limited to `cutoff_ratio` (1.0 = at
yield). `g` (flanges plus cuts) is user input.

| Preset | beta | m | q | Sections |
|---|---|---|---|---|
| `distorted_edges` | 0.56 | 0.85 | 1/2 | angle, tube, V, multi-corner, stiffened panel |
| `straight_edges` | 0.67 | 0.40 | 1/2 | plate, T, cruciform, H |
| `two_corner` | 3.2 | 0.75 | 1/3 | Z, J, channel (g = 1) |

### Needham (J. Aero. Sci. 21, 1954; Bruhn ch. C7)

Per angle unit `Fcs = Ce sqrt(Fcy E)/(b'/t)^0.75`, `b' = (a+b)/2`, `Ce` =
0.316 / 0.342 / 0.366 for two / one / no free edges; cut off per unit; section
value is the area-weighted mean with unit area `t(a+b)`.

The Gerard straight-edge constants (0.67, 0.40) were read in NACA TN 3784. That report cuts off at
3/4 of `Fcy`; the cut-off here is your input. The distorted-edge and two-corner Gerard constants and
the Needham constants were compared with a secondary source only (see Source status), not with the originals.

### Inter-rivet buckling

`s = eta c pi^2 E/(12(1-nu^2)) (t/p)^2` (Bruhn ch. C7). `c` is required input;
quoted values: flat head 4, spot weld 3.5, brazier 3, countersunk/dimpled 1.

### Effective width (total width of a skin of width b, never above b)

| Method | w/b |
|---|---|
| `VonKarman { c }` | c t sqrt(E/s)/b (1.90 simply supported; 1.7 conservative; 0.62 one edge free) |
| `Marguerre` | (scr/s)^(1/3) |
| `Winter { a }` | (1 - a/l)/l, l = sqrt(s/scr); full width only for l <= 1/2 + sqrt(1/4 - a) (0.673 for a = 0.22); a at most 0.25 |
| `Koiter` | 1.2x^0.4 - 0.65x^0.8 + 0.45x^1.2, x = scr/s |

`Marguerre` and `Koiter` give the full width for `s <= scr`. With `Winter`,
between l = 0.673 and 1 the width is already reduced although the stress is
below the buckling stress; versions before 2026-12-23 gave the full width there
(unconservative, corrected). 1.90 follows from
`sqrt(k pi^2/(12(1-nu^2)))` with k = 4, nu = 0.3.

### Johnson-Euler with crippling

Pass the crippling stress as the cut-off of `column::johnson_euler`.

## 8. Verification (`cargo test -p sf-metallic`)

| Item | Test (file) | Result |
|---|---|---|
| stress/strain round trip | `round_trip` (material) | 4e-16 of yield |
| Et against derivative | `tangent_and_secant_moduli_match_numerical_derivative` | 2.5e-8 |
| offset at yield | `offset_yield_and_ultimate_points` | exact |
| invariants | `invariants_of_known_states` (strength) | pass |
| strength ratio on curve | `strength_ratio_lands_on_interaction_curve` | 1e-12 |
| Cozzone limits, shape factors | `cozzone_limits`, `shape_factors_from_first_principles` (bending) | pass |
| Cozzone vs integration | `cozzone_against_fibre_integration` | section 3 |
| Johnson/Euler | `johnson_meets_euler_in_value_and_slope`, `johnson_hand_value` (column) | pass |
| tangent-modulus limits | `engesser_limits` | pass |
| torsional modes | `flexural_torsional_buckling` | 1e-10 |
| beam-column | `beam_column_against_finite_differences` | within 3e-7 |
| plate compression | `compression_*` (plate) | section 5 |
| shear, bending k | `shear_formulas_against_ritz`, `bending_constants_against_ritz` | section 5 |
| interaction | `interaction_forms_against_ritz`, `interaction_strength_ratio_lands_on_curve` | section 5 |
| plasticity factors | `plasticity_plate_forms_against_orthotropic_solution` | section 1 |
| cylinder | `classical_cylinder_coefficient` (shell) | pass |
| curved panels | `curved_compression_limits`, `curved_shear_flat_limit_and_curvature` | section 6 |
| crippling, effective width | `gerard_hand_case_and_limits`, `needham_hand_case_and_sum`, `effective_width_cases`, `inter_rivet_buckling` (crippling) | pass |
| formula audit (constants, derivations) | `m1_` to `m20_` (audit) | see [Sources](sources.md) |

The crippling hand cases check the arithmetic of the formulas, not the
empirical constants.

## Source status

Citations and details are in [Sources](sources.md). A check covers the
expression and coefficients, not the validity range or fitness for a given part.

**Verified against a primary source:** Batdorf `Z` (its use with the arc width
of a panel is not from the report); Gerard straight-edge coefficients 0.67 and
0.40; the Marguerre width; the 0.002 offset; the fitting factor value 1.15; the
short plate column factor; cylinder knock-down constants, `phi`,
the `R/t` limit and the classical cylinder stress; rivet end-fixity
coefficients; clamped shear constant 8.98; simply supported bending constant
23.9; the compression + shear and bending + shear interactions; Poisson ratio
rule and plastic value; the plasticity factors for long flanges, long plates,
the square plate column and shear.

**Verified against secondary sources:** Gerard distorted-section and two-corner
coefficients; Needham constants; von Kármán effective width 1.90 and 1.7; the
Winter form and `a = 0.22`; the 1.75 compression + bending exponent; Cozzone;
column fixity values.

**Derived independently (no document needed):** one-edge-free width constant
0.62; shear constant 5.34 (derived 5.3363); clamped shear aspect term 5.60 (a
fit); clamped bending constant 39.6; section interaction exponents at a point;
Johnson-Euler; flexural-torsional; secant beam-column; the short plate column and
cylinder compression factors at `nu = 1/2`.

**Not yet verified against a source:** the Koiter width; the three-way
interaction (chosen here).

**Differs:** `CylinderCompression` keeps Gerard's Poisson factor, which SP-8007
equation 11 does not have; `CylinderCompressionSp8007` is equation 11 itself.
