---
title: Fatigue and damage tolerance
parent: Theory manual
nav_order: 7
---

<!-- Copied from docs/theory/fatigue.md; edit that file, then copy again. -->

# Fatigue and damage tolerance (`sf-fatigue`): theory as implemented

Units: none are converted. Stresses, lengths and stress intensities
(stress × √length) must be one consistent set. No material data is built in.
Empirical constants that carry units (Paris/Walker/Forman/NASGRO `C`, the
thresholds, `Kc`, `a0`, Peterson `a`, Neuber `ρ`, `σf'`, `K'`) must be in that
set. Changing from MPa√m and m/cycle to ksi√in and in/cycle changes `C`.
Angles are in degrees.

## Provenance of constants

| Item | Status |
|---|---|
| Newman-Raju surface and corner cracks | **Read from the report** (NASA TM-85793, scanned pages) |
| NASGRO 2.0 rate equation, Newman A0 to A3, arctan threshold | **Read from the paper** (NASA NTRS 19950008059) |
| Everything else below | Written from knowledge of the sources. What has since been compared or derived is listed under Source status; printed copies were mostly not read |

## 1. Load spectra and counting

*Turning points*: first point, every reversal, last point; equal neighbours are
merged. `gate_filter` removes reversals smaller than a gate (hysteresis
filtering).

*Rainflow* (ASTM E1049-85):

* `ThreePoint` (§5.4.4): with `X` the newest range, `Y` the previous one: if
  `X ≥ Y` and `Y` contains the starting point, `Y` is a half cycle and its first
  point is dropped; otherwise `Y` is a full cycle and both its points are
  removed. The residue is counted as half cycles.
* `FourPoint`: the inner range of four points is a full cycle when it is not
  larger than either neighbour; residue as half cycles. This is not an ASTM
  procedure.
* `Repeating` (§5.4.5): the period is rearranged to start and end at the largest
  absolute value, then every counted range is a full cycle.

Each cycle is `(range, mean, count)` with count 1 or 0.5.

*Range pair* (§5.3): `Y` is counted as one cycle when the next range is not
smaller, including at the start; what is left is processed again from the end of
the history. Unpaired points are returned as `residue`.

*Level crossing* (§5.1): `AwayFromReference` counts rising crossings of levels at
or above the reference and falling crossings of levels below it; `Rising` and
`Both` are alternatives. Touching a level is not a crossing.

*Spectrum operations*: `scale` (factor and offset), `truncate` (omit ranges
below a value; the removed cycles are returned), `clip` (limit peaks and
valleys), `repeat`, and `exceedance` (cumulative count at or above each maximum
or range). A spectrum is applied in the order given.

## 2. Stress-life

Basquin: `Sa = σf' (2N)^b`, `N` in cycles, `b < 0`; optional endurance limit
(infinite life at or below it). Tabulated curve: straight lines in log S, log N
between points; above the highest stress it extrapolates only if asked; below
the last point either run-out or the last slope is continued. Curves are for
R = −1.

Stress ratio: `R = Smin/Smax`, `Sa = (Smax − Smin)/2`, `Sm = (Smax + Smin)/2`.

Equivalent fully reversed amplitude `Sar`:

| Model | Equation |
|---|---|
| Goodman | `Sa / (1 − Sm/Su)` |
| Gerber | `Sa / (1 − (Sm/Su)²)` |
| Soderberg | `Sa / (1 − Sm/Sy)` |
| Morrow | `Sa / (1 − Sm/σf')` |
| Smith-Watson-Topper | `√(Smax Sa)` |
| Walker | `Smax^(1−γ) Sa^γ` |

For the first four the user chooses whether a compressive mean is used in the
equation or set to zero; Gerber used in the equation penalises compression,
which is unphysical. `Sm` at or beyond the reference strength is an error.
SWT and Walker give zero when `Smax ≤ 0`.

Miner: `D = Σ ni/Ni`; blocks to failure `= Dcrit / D_block` (`Dcrit` is an
input, Miner's value being 1); factored life `= blocks / scatter factor`.
Linear damage ignores load sequence.

## 3. Notches

`Kf = 1 + q (Kt − 1)`.

* Peterson: `q = 1/(1 + a/r)` (R. E. Peterson, *Stress Concentration Factors*).
* Neuber (Kuhn-Hardrath): `q = 1/(1 + √(ρ/r))` (NACA TN 2805).

`a` and `ρ` are inputs.

Kt, infinite plate (elasticity, exact): circular hole under principal stresses
`σ1, σ2`, hoop extremes `3σ1 − σ2` and `3σ2 − σ1` (Kirsch): 3 uniaxial, 2
equibiaxial, 4 pure shear. Elliptical hole in tension, `Kt = 1 + 2a/b`, `a`
across the load (Inglis 1913).

Central hole in a strip of width `W`, net-section `Ktn` (gross
`Ktg = Ktn/(1 − d/W)`):

* Heywood: `Ktn = 2 + (1 − d/W)³`.
* Pilkey (*Peterson's Stress Concentration Factors*, chart fit to Howland):
  `Ktn = 3.00 − 3.14x + 3.667x² − 1.527x³`, `x = d/W`.

Other notches: `Kt` is a user input.

## 4. Strain-life

Cyclic curve (Ramberg-Osgood): `ε = σ/E + (σ/K')^(1/n')`.

Notch rules, nominal stress `S` elastic remote from the notch:

* Neuber (1961): `σ ε = (Kt S)²/E`.
* Glinka (Molski and Glinka 1981), strain-energy density:
  `σ²/(2E) + σ/(n'+1) (σ/K')^(1/n') = (Kt S)²/(2E)`.

`Kf` may be passed in place of `Kt`. Both rules assume local (small-scale)
yielding.

Loop tracking: the first excursion follows the cyclic curve from zero. Later
branches follow Masing's assumption, `Δε = Δσ/E + 2 (Δσ/(2K'))^(1/n')`, obtained
by solving the notch rule for `Kt ΔS/2` and doubling. Material memory: when a
branch reaches the range of the previous one the inner loop closes and the
earlier branch resumes; a branch passing the mirror image of the first point
rejoins the initial curve (recorded as a half loop). `block_life` rearranges the
block to start at the largest \|S\|, so all loops close. Cyclic hardening or
softening transients and mean-stress relaxation are not modelled.

Life, reversals `2N`:

| Form | Equation |
|---|---|
| Coffin-Manson-Basquin | `εa = (σf'/E)(2N)^b + εf' (2N)^c` |
| Morrow | `εa = ((σf' − σm)/E)(2N)^b + εf' (2N)^c` |
| Modified Morrow (Manson-Halford) | ductile coefficient also × `((σf' − σm)/σf')^(c/b)` |
| SWT | `σmax εa = (σf'²/E)(2N)^2b + σf' εf' (2N)^(b+c)` |

Solved by bisection on `ln 2N` between −50 and 150; a longer life is reported as
no damage. Results below one reversal are outside the law's meaning.
Transition life: `2Nt = (εf' E/σf')^(1/(b−c))`.

## 5. Stress intensity factors

`K = β(a) σ √(πa)`, `σ` remote gross stress, mode I, linear elastic.

**Centre crack** `2a`, width `W`, `λ = 2a/W`:

| Name | β |
|---|---|
| Secant (Feddersen 1966) | `√sec(πλ/2)` |
| Tada | `(1 − 0.025λ² + 0.06λ⁴) √sec(πλ/2)` |
| Isida fit (Brown and Srawley, ASTM STP 410), `λ ≤ 0.7` | `1 + 0.128λ − 0.288λ² + 1.525λ³` |
| Koiter | `(1 − 0.5λ + 0.326λ²)/√(1−λ)` |
| Irwin tangent (unconservative) | `√(tan(πλ/2)/(πλ/2))` |

The Irwin tangent factor is for a row of collinear cracks. For a single crack in
a finite strip it is unconservative: 5 % low at `2a/W = 0.5`, 14 % low at 0.8.
Use the Tada form, which is within 0.2 % of an independent strip solution up to
0.8.

**Single edge crack**, `λ = a/W`, ends free to rotate:

* `1.122 − 0.231λ + 10.550λ² − 21.710λ³ + 30.382λ⁴`, `λ ≤ 0.6` (Brown and Srawley).
* Tada: `√(tan x / x) (0.752 + 2.02λ + 0.37(1 − sin x)³)/cos x`, `x = πλ/2`.

**Double edge crack**, each `a`, `λ = 2a/W` (Tada, Paris and Irwin):

* `(1.122 − 0.561λ − 0.205λ² + 0.471λ³ − 0.190λ⁴)/√(1−λ)`
* `(1 + 0.122 cos⁴x) √(tan x / x)`, `x = πλ/2`

The tangent form reads up to 2 % low; prefer the polynomial.

**Through cracks at a hole** (Bowie 1956, Grandt's fit, *Int. J. Fracture* 11,
1975), infinite plate, uniaxial tension, `l` from the hole edge, radius `r`:
`K = σ√(πl) (A/(B + l/r) + C)`; one crack `A, B, C` = 0.8733, 0.3245, 0.6762;
two cracks 0.6866, 0.2772, 0.9439. The fits are good to 2.5 % for `l/r` up to 5
and 4 to 5 % low at `l/r = 100` (they tend to 0.6762 and 0.9439, where the exact
limits are 0.7071 and 1).

**Compounding**: `β = Π βi` (approximate). **Table**: linear in `a`, no
extrapolation; use it for any solution not built in.

### Newman-Raju part-through cracks (NASA TM-85793, 1984)

Depth `a`, surface half-length (surface) or length (corner) `c`, thickness `t`,
plate width `2b` (surface) or `b` (corner), tension `St`, outer-fibre bending
`Sb`, parametric angle `φ` from the face containing `c`:

    K = (St + H Sb) √(πa/Q) F
    Q = 1 + 1.464 (a/c)^1.65        (c/a in place of a/c when a > c)
    fφ = [(a/c)² cos²φ + sin²φ]^¼   (a ≤ c);  [(c/a)² sin²φ + cos²φ]^¼ (a > c)
    H = H1 + (H2 − H1) sin^p φ,     H2 = 1 + G21 (a/t) + G22 (a/t)²

Surface: `F = [M1 + M2 (a/t)² + M3 (a/t)⁴] g fφ fw`,
`fw = √sec((πc/2b) √(a/t))`.

| | `a/c ≤ 1` | `a/c > 1` |
|---|---|---|
| M1 | `1.13 − 0.09 a/c` | `√(c/a) (1 + 0.04 c/a)` |
| M2 | `−0.54 + 0.89/(0.2 + a/c)` | `0.2 (c/a)⁴` |
| M3 | `0.5 − 1/(0.65 + a/c) + 14 (1 − a/c)^24` | `−0.11 (c/a)⁴` |
| g | `1 + [0.1 + 0.35 (a/t)²](1 − sin φ)²` | `1 + [0.1 + 0.35 (c/a)(a/t)²](1 − sin φ)²` |

Corner: `F = [M1 + M2 (a/t)² + M3 (a/t)⁴] g1 g2 fφ fw`,
`fw = 1 − 0.2λ + 9.4λ² − 19.4λ³ + 27.1λ⁴`, `λ = (c/b) √(a/t)`,
`g1 = 1 + [0.08 + 0.4 d](1 − sin φ)³`, `g2 = 1 + [0.08 + 0.15 d](1 − cos φ)³`,
`d = (a/t)²` for `a ≤ c`, `(c/t)²` otherwise.

| | `a/c ≤ 1` | `a/c > 1` |
|---|---|---|
| M1 | `1.08 − 0.03 a/c` | `√(c/a) (1.08 − 0.03 c/a)` |
| M2 | `−0.44 + 1.06/(0.3 + a/c)` | `0.375 (c/a)²` |
| M3 | `−0.5 + 0.25 a/c + 14.8 (1 − a/c)^15` | `−0.25 (c/a)²` |

Bending:

| | `a/c ≤ 1` | `a/c > 1` |
|---|---|---|
| p | `0.2 + a/c + 0.6 a/t` | `0.2 + c/a + 0.6 a/t` |
| H1 | `1 − 0.34 a/t − 0.11 (a/c)(a/t)` | `1 + G11 a/t + G12 (a/t)²` |
| G11, G12 | | `−0.04 − 0.41 c/a`, `0.55 − 1.93 (c/a)^0.75 + 1.38 (c/a)^1.5` |
| G21 | `−1.22 − 0.12 a/c` | `−2.11 + 0.77 c/a` |
| G22 | `k − 1.05 (a/c)^0.75 + 0.47 (a/c)^1.5` | `k − 0.72 (c/a)^0.75 + 0.14 (c/a)^1.5` |

`k = 0.55` surface, `0.64` corner. Enforced ranges: `c/b < 0.5`, `a/t < 1`;
surface `a/c ≤ 2` and `a/t < 1.25(a/c + 0.6)` for `a/c ≤ 0.2`,
`0 ≤ φ ≤ 180`; corner `0.2 ≤ a/c ≤ 2`, `0 ≤ φ ≤ 90`. The report quotes about
±5 % against finite elements and says accuracy above `a/t = 0.8` is not
established. Negative bending factors apply only if tension keeps the crack
open. Embedded cracks and cracks at holes are not implemented.

## 6. Crack growth

`ΔK = Kmax − Kmin`, `R = Kmin/Kmax`. A cycle with `Kmax ≤ 0` does not grow the
crack. For Paris, Walker and Forman the user chooses `Clip` (`Kmin < 0` set to
zero) or `Keep`.

| Law | da/dN |
|---|---|
| Paris and Erdogan (1963) | `C ΔK^m` |
| Walker (ASTM STP 462, 1970) | `C (ΔK/(1−R)^(1−γ))^m` |
| Forman et al. (1967) | `C ΔK^n / ((1−R)Kc − ΔK)` |
| NASGRO 2.0 (Forman and Mettu) | `C [((1−f)/(1−R)) ΔK]^n (1 − ΔKth/ΔK)^p / (1 − Kmax/Kc)^q` |

`Kmax ≥ Kc` is fracture. NASGRO `Kc` is a constant input (its thickness
dependence is not modelled).

Opening function (Newman 1984):
`f = max(R, A0 + A1R + A2R² + A3R³)` for `R ≥ 0`, `A0 + A1R` for `−2 ≤ R < 0`
(`R < −2` is held at −2), with
`A0 = (0.825 − 0.34α + 0.05α²)[cos(πSmax/2σ0)]^(1/α)`,
`A1 = (0.415 − 0.071α) Smax/σ0`, `A2 = 1 − A0 − A1 − A3`,
`A3 = 2A0 + A1 − 1`. `α` and `Smax/σ0` are constant inputs. Alternatively the
four coefficients are given directly, or closure is off (`f = R`).

Threshold: none, constant, or NASGRO 2.0
`ΔKth = ΔK0 (4/π) atan(1−R) √(a/(a+a0))`, `R` held at `r_cut` above it (the
paper quotes about 0.7 for aluminium). Later NASGRO versions use a different
`Cth` form, which is **not** implemented; use `Constant` or user values.

Wheeler (1972): `rp = k (Kmax/σys)²`. While `a + rp` is inside the zone edge
`a_ol + rp_ol` left by an overload, the rate is multiplied by
`(rp/(a_ol + rp_ol − a))^m`. `m`, `σys` and `k` (typically 1/(2π) plane
stress, 1/(6π) plane strain) are inputs. No acceleration or overload shut-off.

Integration (`grow`): spectrum entries in order, repeated. Explicit midpoint
steps with `Δa ≤ max_step_fraction × a` (default 0.01); several cycles of one
entry are taken together, or one at a time if `cycle_by_cycle` or retardation
is on. Ends at the final length, at fracture (the critical length of the load
that causes it is found by bisection), after a pass with no growth, or at
`max_blocks`. More than `max_steps` steps is an error. A spectrum with few
cycles per pass and a very long life therefore runs slowly.

`life_constant_amplitude` evaluates `N = ∫ da/(da/dN)` by adaptive Simpson
quadrature in `ln a`, after scanning 400 points for fracture or arrest.

Inspection interval `= (N(a_critical) − N(a_detectable))/factor`, interpolated
in the growth history.

## 7. Residual strength

Fracture stress `Kc/(β√(πa))`; net-section yield `σys ×` ligament fraction
(centre or double edge `1 − 2a/W`, single edge `1 − a/W` without the
eccentricity bending, hole `1 − (d + na)/W`). Strength is the lower.
`critical_length` scans 2000 points then bisects for the first crossing.

R-curve: table `[Δa, K_R]`. The instability stress is
`max over Δa of K_R(Δa)/(β(a0+Δa)√(π(a0+Δa)))`, equivalent to tangency; a
maximum at the table end is flagged as a lower bound.

## 8. Not covered

Multiaxial fatigue, frequency and environment effects, Willenborg and
closure-based retardation, coupled two-dimensional (`a` and `c`) growth of
part-through cracks, automatic transition to a through crack, weight-function
solutions, composite fatigue.

## 9. Verification (`cargo test -p sf-fatigue`)

| Check | Test |
|---|---|
| E1049 example: ranges 3, 4, 6, 8, 9 counts 0.5, 1.5, 0.5, 1.0, 0.5 (stepped by hand in the test) | `rainflow_e1049_worked_example` |
| Σ 2·count·range = path length | `rainflow_conserves_the_path_length` |
| Offset invariance | `rainflow_is_invariant_to_a_constant_offset` |
| Damage = n/N | `constant_amplitude_damage_is_n_over_n` |
| Corrections at zero mean; hand case Smax 300, Smin 100 (Goodman 166.667) | `mean_stress_corrections_are_neutral_at_zero_mean`, `..._match_their_equations` |
| Gerber < Goodman < Soderberg | `goodman_gerber_soderberg_ordering` |
| Life × 2^(1/b) for double amplitude | `doubling_amplitude_scales_life_by_two_to_one_over_b` |
| Kf limits; analytic Kt; finite-width fits within 2 % for d/W ≤ 0.5 | `kf_limits_and_hand_values`, `analytic_kt_cases`, `finite_width_hole_limits_and_agreement` |
| Neuber on hyperbola and curve; closed symmetric loop; memory; Basquin limit | tests in `tests/strain_life.rs` |
| Centre crack `σ√(πa)`; width forms → 1, within 1.5 % for 2a/W ≤ 0.5 (Irwin 6 %) | `centre_crack_in_infinite_plate`, `centre_width_factors_tend_to_one_and_agree` |
| Edge → 1.122; single-edge forms within 1.5 % (a/W ≤ 0.6); double-edge within 2 % (largest 1.9 %) | `edge_crack_factors` |
| Bowie fit: short crack ≈ 3 × 1.122, long crack ≈ equivalent centre crack (within 6 %) | `cracked_hole_limits` |
| Newman-Raju: report's check case K = 1.11 S√(πc) fw; long surface crack within 5 % of the edge crack; branch continuity | `newman_raju_*` |
| Paris vs closed form (m = 2, 3, 4) to 1e-4; second-order step convergence | `paris_life_matches_closed_form`, `step_size_convergence_is_second_order` |
| Walker = Paris at R = 0; Forman divergence; NASGRO → Paris | `walker_equals_paris_at_zero_ratio`, `forman_rate_diverges_at_kc`, `nasgro_reduces_to_paris` |
| Closure: f = R at α = 5.845, Smax/σ0 = 1 (paper's statement) | `newman_closure_properties` |
| Critical length round trip; R-curve tangency against analysis | `critical_length_round_trip`, `r_curve_tangency` |
| Formula audit against independent solutions and documents | `audit_t01_` to `audit_t15_` (`tests/audit.rs`) |

Hand recomputation. Paris, `C = 1e-11`, `m = 3`, `Δσ = 100`, `a` 0.001 → 0.01:
`N = 2 (31.6228 − 10)/(1e-11 · 1e6 · 5.56833) = 776 636` cycles. Goodman,
`Sa = 100`, `Sm = 200`, `Su = 500`: `100/(1 − 0.4) = 166.667`.

## Source status

Citations and details are in [Sources](sources.md). A check covers the
expression and coefficients, not the validity range or fitness for a given part.

**Verified against a primary source:** Newman-Raju shape factor `Q`, surface and
corner crack `M` and `g` functions, surface and corner finite-width factors, bending
multiplier `H` and the surface `a/t` limit; NASGRO 2.0 rate equation, Newman
`A0` to `A3`, opening function and arctan threshold.

**Verified against secondary sources:** Paris, Walker and Wheeler; Koiter centre
crack; single edge crack polynomial; Neuber notch sensitivity, Kirsch, Inglis
and Heywood; Basquin, Goodman, Gerber, Soderberg, Morrow, SWT, Walker mean
stress and Miner; Coffin-Manson-Basquin and its Morrow, modified Morrow and SWT
forms; Neuber rule and Glinka; Forman law; the usual plastic zone coefficients;
Feddersen centre crack factor; Peterson notch sensitivity; the cyclic
Ramberg-Osgood curve; the ASTM E1049 counting examples (the standard itself was
not read).

**Derived independently:** Tada and Isida centre crack factors; single edge Tada
and both double edge factors; Bowie hole fits (for `l/r` up to 5); Pilkey
polynomial (within 1.2 % up to `d/W = 0.8`).

**Differs:** the Irwin tangent factor reads low for one crack in a strip
(section 5). The number is unchanged.
