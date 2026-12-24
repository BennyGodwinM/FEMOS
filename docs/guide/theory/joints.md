---
title: Joints
parent: Theory manual
nav_order: 6
---

<!-- Copied from docs/theory/joints.md; edit that file, then copy again. -->

# Joint analysis (`sf-joints`): theory as implemented

This note states every equation the crate evaluates, its assumptions, where it
comes from and how it was checked. **The literature formulas were written from
knowledge of the sources and, except where Source status says otherwise, have not
been compared with printed copies.**
Check the constants against your design manual before using results for
certification. All constants are inputs.

Units: none are converted. Use one consistent set (e.g. N, mm, MPa). Bonded
joint loads `P` are per unit width.

Load factors: `f = factor of safety × fitting factor` (both default 1.0)
multiplies applied loads. Margin of safety is `allowable / (f × applied) − 1`
and is absent when nothing is applied.

## 1. Fastener shear flexibility

`C` is relative shear deflection per unit load (length/force); stiffness is
`1/C`. Plate 1: `t1, E1`; plate 2: `t2, E2`; fastener: `d, Ef, ν`.

### Huth (H. Huth, ASTM STP 927, 1986)

    C = ((t1+t2)/(2d))^a · (b/n) · [ 1/(t1 E1) + 1/(n t2 E2) + 1/(2 t1 Ef) + 1/(2n t2 Ef) ]

`n = 1` single shear, `n = 2` double shear (`t1` centre plate, `t2` each outer).

| Joint | a | b |
|---|---|---|
| Bolted metallic (default) | 2/3 | 3.0 |
| Riveted metallic | 2/5 | 2.2 |
| Bolted graphite/epoxy | 2/3 | 4.2 |

### Swift / Douglas (T. Swift, ASTM STP 486, 1971), single shear

    C = A/(d Ef) + B [ 1/(t1 E1) + 1/(t2 E2) ],   A = 5, B = 0.8

`A` and `B` are empirical and were fitted to rivets of a particular kind; other
values are quoted for other fasteners.

### Tate and Rosenfeld (NACA TN 1051, 1946), single shear

    C = 1/(Ef t1) + 1/(Ef t2) + 1/(E1 t1) + 1/(E2 t2)
      + (32/9) (t1+t2)(1+ν) / (Ef π d²)
      + (8/5) (t2³ + 5 t2² t1 + 5 t2 t1² + t1³) / (Ef π d⁴)

Fastener bearing, plate bearing, fastener shear, fastener bending.

### Boeing (company method, quoted in the open literature), single shear

    C = Σ_{i=1,2} 2^((ti/d)^0.85) / ti · [ 1/Ei + 3/(8 Ef) ]

### Grumman (company method, quoted in the open literature), single shear

    C = (t1+t2)² / (Ef d³) + 3.72 [ 1/(E1 t1) + 1/(E2 t2) ]

Some references print 3.7 for 3.72.

### Comparison for a typical joint

2 mm + 2 mm aluminium (E = 72 000 MPa), 4.8 mm titanium fastener
(Ef = 110 000 MPa, ν = 0.31):

| Method | C (mm/N) | 1/C (N/mm) |
|---|---|---|
| Huth bolted metallic | 3.085e-5 | 32 413 |
| Huth riveted metallic | 2.857e-5 | 34 997 |
| Huth graphite/epoxy constants | 4.319e-5 | 23 153 |
| Huth bolted metallic, double shear (2 mm outers) | 1.157e-5 | 86 436 |
| Swift | 2.058e-5 | 48 589 |
| Tate-Rosenfeld | 2.616e-5 | 38 231 |
| Boeing | 2.405e-5 | 41 589 |
| Grumman | 5.298e-5 | 18 874 |

Hand value for Huth bolted metallic, single shear:
`(4/9.6)^(2/3) = 0.557859`; the bracket is
`2/(2·72000) + 2/(2·2·110000) = 1.8434343e-5`; so
`C = 0.557859 · 3 · 1.8434343e-5 = 3.085e-5` mm/N.

A spread of about 2.6 between single-shear methods is normal for these
formulas. Choose by the joint type the method was calibrated on.

### Axial and rotational stiffness, bush element

    k_axial = Ef (π d²/4) / L

`L` is the user's effective length (head, nut and washer compliance ignored).
`bush_stiffness` returns `[Tx,Ty,Tz,Rx,Ry,Rz]` with the chosen element axis
along the fastener: translations normal to it `1/C`, along it the axial value;
torsion about it and bending about the others either user-given or, as a beam
estimate, `G J/L` and `E I/L` (`I = π d⁴/64`, `J = 2I`, `G = Ef/(2(1+ν))`).
The beam estimate is not a test-based joint property.

## 2. Fastener strength

    V = sqrt(Vx² + Vy²),  T = max(tension, 0)
    Rs = f V / Ps,        Rt = f T / Pt
    Rs^m + Rt^n <= 1

Strength ratio `SR` solves `(SR·Rs)^m + (SR·Rt)^n = 1` (bisection, any
exponents); margin `= SR − 1`. Default `m = n = 2` (NASA/TM-2012-217454
eqs 3 and 4). Other choices in use:

* `m = 3, n = 2`: eq 5 of the same report (AN bolts).
* `m = 2.5, n = 1.5`: NASA-STD-5020B eqs 20 and 21, full shank in the shear plane.
* `m = 1.2, n = 2`: NASA-STD-5020B eqs 22 and 23, threads in the shear plane.
* `m = n = 1`: the project's own conservative choice.

The default is not the NASA-STD-5020B criterion for threads in the shear plane;
set the exponents for that case. An optional pull-through allowable is
checked against `f T` alone. Not included: preload, prying, fastener bending,
gapping.

## 3. Plate checks at a hole

| Check | Stress |
|---|---|
| Bearing | `σ = P / (d t)` |
| Net section | `σ = Kt P / ((w − n d) t)`, `Kt` default is the caller's 1.0 |
| Shear-out | `τ = P / (2 L t)` |

Shear-out length `L`: `e − d/2` (default, conservative), `e`, or
`e − (d/2) cos θ` (customarily θ = 40°, Bruhn). `e` is centre to edge; `e > d/2`
is required.

### Bearing / bypass

    σ_br = P / (d t)
    bypass = N_bp / t          (stress)   or  N_bp / (t E)   (strain)
    N_bp = N_total − P / w     (helper for a strip of width w)

The envelope is a user polyline of `[bypass, bearing]` points (tension positive).
The smallest `s > 0` for which `s·f·(bypass, σ_br)` lies on the polyline gives
margin `s − 1`. If the ray never meets the curve an error is returned. Allowable
envelopes come from test; none is built in.

## 4. Bolt groups

Rigid plate, fasteners at `(x, y, 0)` with shear weights `k` and tension
weights `kt`. Loads `F`, `M` act at point `p`.

Shear (elastic vector method; Bruhn, ch. D1), about the `k`-weighted centroid:

    Tz = Mz + (px − xc) Fy − (py − yc) Fx
    Vi = (ki/Σk) (Fx, Fy) + Tz ki (−dyi, dxi) / J,    J = Σ k (dx² + dy²)

Tension, about the `kt`-weighted centroid `(xt, yt)`:

    Mx' = Mx + (py − yt) Fz − pz Fy
    My' = My + pz Fx − (px − xt) Fz
    Ti = kt_i (a + gx xi + gy yi),   a = Fz/Σkt
    Ixy gx + Iyy gy = Mx',    Ixx gx + Ixy gy = −My'

(`xi, yi` from the tension centroid, `Ixx = Σ kt x²`, `Iyy = Σ kt y²`,
`Ixy = Σ kt x y`.) Collinear tension fasteners react only the bending normal to
their line; other cases that cannot be reacted are errors. Negative tension is
returned where the plane goes into compression: there is **no contact or
heel-toe model and no prying**, so for joints bearing on a flange this
under-predicts the peak tension. The result reports the reassembled resultant
and its residuals. "Most loaded" indices are given for shear, tension and
`sqrt(V² + T²)`; run `check_fastener` on each for margins.

## 5. Bonded joints

### 5.1 Volkersen shear lag (O. Volkersen, Luftfahrtforschung 15, 1938)

Assumptions: linear elastic; adherends carry axial stress only; adhesive carries
shear only, uniform through its thickness; no bending, no peel; uniaxial (plate
Poisson effects ignored). Peak stress of a real single lap is under-predicted.

`x` from the middle of the overlap `L`; adherend 1 is loaded at `−L/2`,
adherend 2 at `+L/2`; `Ci = Ei ti`; `q` = load per bond line.

    δ = u2 − u1,  τ = Ga δ/ta
    N1' = −τ,  N2' = +τ
    τ'' = ω² τ,   ω² = (Ga/ta)(1/C1 + 1/C2)
    τ'(−L/2) = (Ga/ta)(−q/C1 + Δε),  τ'(+L/2) = (Ga/ta)(q/C2 + Δε)
    Δε = (α2 − α1) ΔT

    τ = (ω q/2) cosh ωx / sinh(ωL/2)
      + (Ga/(ta ω)) [ (q/2)(1/C2 − 1/C1) + Δε ] sinh ωx / cosh(ωL/2)

`∫τ dx = q`; the largest magnitude is at an end. Evaluated with scaled
exponentials, so long overlaps do not overflow. Double lap: `adherend1` is each
outer plate, `adherend2` the whole inner plate; `C2 = E2 t2/2`, `q = P/2`.

### 5.2 Goland-Reissner single lap (J. Appl. Mech. 11, 1944, A17)

Assumptions: identical adherends; adhesive thin and flexible relative to them;
outer adherends long compared with `sqrt(D/P)`; adhesive thickness neglected in
the eccentricity; linear elastic. Overlap `2c`.

    u2c = (c/t) sqrt( (3/2)(1−ν²) P/(E t) )
    k   = M0/(P t/2) = 1 / (1 + 2√2 tanh u2c)
    k'  = V0 c/(P t) = (k c/t) sqrt( 3 (1−ν²) P/(E t) )

`k → 1` as `P → 0`, `k → 1/(1+2√2) = 0.261` for large loads.

Shear (positive here in the sense of the load):

    τ(x) = (P/(8c)) [ (βc/t)(1+3k) cosh(βx/t)/sinh(βc/t) + 3(1−k) ],  β² = 8 Ga t/(E ta)

Peel (tension positive), `γ⁴ = 6 Ea t/(E ta)`, `λ = γ c/t`:

    σ(x) = (P t/(c² R3)) [ (R2 λ² k/2 + λ k' cosh λ cos λ) cosh(λx/c) cos(λx/c)
                         + (R1 λ² k/2 + λ k' sinh λ sin λ) sinh(λx/c) sin(λx/c) ]
    R1 = cosh λ sin λ + sinh λ cos λ
    R2 = sinh λ cos λ − cosh λ sin λ
    R3 = (sinh 2λ + sin 2λ)/2

As published, `k, k'` use plate (plane strain) rigidity `E t³/(12(1−ν²))` while
`β, γ` use `E` without `(1−ν²)`. Both conventions are kept.

**Resultants.** `∫τ dx = P`. `∫σ dx = V0 = k' P t/c`, **not zero**: each
adherend carries the transverse force `V0` at its loaded end and none at its
free end, so the peel stress must balance it. Only the moment-driven (`k`) part
of `σ` is self-equilibrated.

Adherend stress at the overlap end: `P/t` (net) `+ 6 M0/t² = 3kP/t` (bending).

The classical solution overstates the shear at a free overlap end (real shear
falls to zero there) and takes stresses constant through the adhesive. Later
models (Hart-Smith, Oplinger, Tsai-Morton) change `k`; they are not included.

### 5.3 Hart-Smith double lap, elastic-plastic adhesive (NASA CR-112235, 1973)

Balanced or unbalanced, adhesive elastic to `τp` at `γe = τp/G`, then constant
to `γe + γp`. Per bond line `C_outer = Eo to`, `C_inner = Ei ti/2`; `C_s` the
smaller, `C_h` the larger, `ρ = C_s/C_h`, `ω² = (G/ta)(1/C_s + 1/C_h)`,
`δe = ta γe`, `r = 1 + γp/γe`. Failure: largest adhesive strain `= γe + γp`.
Plastic zones `b` (soft end, strained most) and `a`, elastic middle of length
`e = L − a − b`.

* **Both ends yielded**, `e = 2h`, `T = tanh ωh`:
  `ωb = sqrt(T² + 2(r−1)) − T`, `ωa = ρ(T + ωb) − T >= 0`,
  `2h + a + b = L`, `q = C_s δe ω (T + ωb)`.
* **One end yielded** (`a = 0`), `E = ω(L−b)`:
  `q = δe ω (tanh E + ωb) / (1/C_s + 1/(C_h cosh E))`,
  elastic slope at the yield boundary `s = tanh E − q/(C_h δe ω cosh E)`,
  `r = 1 + s ωb + (ωb)²/2`.
* **Full overlap yielded** before the strain limit: `q = τp L`.

Joint strength `P = 2q`. With `γp = 0` this is exactly Volkersen's first-yield
load. For long overlaps

    P∞ = 2 sqrt( τp ta (γe/2 + γp) · 2 C_s (1 + ρ) )

which for a balanced joint is `sqrt(8 Ei ti ta τp (γe/2 + γp))`.

**Thermal mismatch is not included in this elastic-plastic analysis** (it is in
the elastic Volkersen analysis). Adherend peel failure is not assessed by it.

### 5.4 Margins

Peak shear and tensile peel (compression → 0) against adhesive allowables, their
interaction `(τ/S)^m + (σ/N)^n` (default 2, 2; an engineering criterion, not
from the sources above), and optionally against the adherend laminate's ILS and
ILT strengths, using the adhesive stresses as the estimate at the surface ply.
This is a screening estimate; ply-level interlaminar analysis is in
`sf-laminate`. `check_adherend` compares `f(|σ_net| + |σ_bend|)`.

## 6. Verification performed

Tests are in `crates/sf-joints/tests/`. Numerical references are written in the
tests from the mechanics, not from the closed forms.

| Item | Check | Test |
|---|---|---|
| Flexibility dimensions | lengths × s, moduli × m gives C/(s m) | `dimensional_scaling` |
| Plate symmetry | all single-shear forms symmetric | `plate_swap_symmetry` |
| Typical joint | spread < 4; hand values | `typical_joint_methods_within_band`, `hand_values` |
| Interaction | scaled loads land on the curve | `strength_ratio_lands_on_the_curve` |
| Hole checks | hand cases | `bearing_net_section_shear_out_hand_cases`, `bearing_bypass_envelope` |
| Bolt group | 500 random patterns in equilibrium (1e-9 relative); torque on 4 bolts `T/(4r)` | `random_patterns_are_in_equilibrium`, `pure_torque_on_four_bolts` |
| Volkersen | integral, symmetry, 1000-segment spring chain (incl. thermal, double lap) < 1 % | `volkersen_integral_and_symmetry`, `volkersen_matches_spring_chain`, `volkersen_hand_value` |
| G-R `k` | limits and monotonic; finite-difference beam-column of the whole joint (0.2 %) and `k'` (0.5 %) | `goland_reissner_moment_factor_limits`, `goland_reissner_k_and_k_prime_match_beam_column` |
| G-R shear | integral; finite differences of the shear ODE | `goland_reissner_shear_and_peel_resultants`, `goland_reissner_shear_matches_finite_differences` |
| G-R peel | resultant; two beams on peel springs by finite elements (1 % of peak) | `goland_reissner_peel_matches_beams_on_elastic_foundation` |
| Hart-Smith | elastic = Volkersen; shooting integration of the nonlinear ODE; monotonic; plateau | `hart_smith_elastic_case_is_volkersen`, `hart_smith_matches_nonlinear_integration`, `hart_smith_monotonic_and_plateau` |
| Formula audit | default interaction; shear-out geometry; Volkersen by RK4 (1e-7); long overlap against CR-112235 | `f1_`, `f2_`, `b1_`, `b2_` (audit) |

Limits of this verification:

* Flexibility formulas and their empirical constants are checked only for
  consistency and arithmetic, not against test data or the original papers.
* The numerical checks of G-R shear and peel confirm that the closed forms solve
  the G-R idealisation (with its boundary conditions), not that the idealisation
  matches a continuum model of the joint.
* Fastener, hole and interaction checks are definitions; only their arithmetic
  is tested.

## Source status

Citations and details are in [Sources](sources.md). A check covers the
expression and coefficients, not the validity range or fitness for a given part.

**Verified against a primary source:** the default fastener interaction
exponents (NASA/TM-2012-217454); the Hart-Smith long-overlap strength (NASA
CR-112235).

**Verified against secondary sources:** the Huth formula and its three constant
sets; Swift, Tate-Rosenfeld, Boeing and Grumman flexibility; Goland-Reissner
moment factors, shear and peel.

**Derived independently:** Volkersen shear lag, including unequal adherends and
thermal mismatch.

**Not yet verified against a source:** bond interaction exponents (the project's
own criterion); the 40° shear-out angle (one web page states it for lugs,
https://mechanicalc.com/reference/lug-analysis; no primary source read).
