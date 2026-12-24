---
title: Composite laminates
parent: Theory manual
nav_order: 5
---

<!-- Copied from docs/theory/laminates.md; edit that file, then copy again. -->

# Composite laminate theory (`sf-laminate`)

What the crate computes, with every equation, sign convention and assumption,
and how each was checked. No units are assumed; use any consistent set. Angles
are in degrees. Code is in `crates/sf-laminate/src`, tests in
`crates/sf-laminate/tests`.

## 1. Conventions

* `z` is the shell normal, measured from the reference plane. Plies are listed
  from the bottom (-z) face upward. `z0` is the z of the bottom face; the
  default is `-h/2` (reference at mid-thickness).
* Ply angle `θ`: from the laminate x axis to the fibre (1) axis,
  counter-clockwise about +z.
* Strain `ε(z) = ε⁰ + z κ`, vectors ordered (x, y, xy) with engineering shear
  `γ` and engineering twist `κ_xy`.
* Resultants per unit width: `N = ∫σ dz`, `M = ∫σ z dz`. **A positive moment
  puts the +z face in tension.**
* Transverse shear: `Q_x = ∫τ_xz dz`, and moment equilibrium is
  `∂M_x/∂x + ∂M_xy/∂y = Q_x`, `∂M_xy/∂x + ∂M_y/∂y = Q_y`.

**Solver sign warning.** MYSTRAN's `ELEMENT ENGINEERING FORCES` print the
moments with the opposite sign. In `fixtures/plate_cantilever` (static,
element 1) the tip load is toward -z, so the +z face is in tension at the root,
yet `Mxx = -47.5` while the +z fibre stress is `+71.25 = 6·47.5/2²`. `Mxy` and
`Myy` are reversed in the same way; `Qx = -0.25` agrees with the convention
above. The bridge therefore requires the caller to state the sign
(`MomentSign`). MSC and NASTRAN-95 output were not checked here; check the sign
for each result source with a cantilever before trusting it.

## 2. Ply stiffness

Plane stress, `ν21 = ν12 E2/E1`:

```
Q11 = E1/(1 - ν12 ν21)    Q22 = E2/(1 - ν12 ν21)
Q12 = ν12 E2/(1 - ν12 ν21) Q66 = G12
```

Requires positive moduli and `1 - ν12 ν21 > 0`. Isotropic plies use
`E1 = E2 = E`, `G = E/(2(1+ν))` (a G given on the material is used as written).

With `c = cos θ`, `s = sin θ`:

```
T_ε = [ c²    s²    sc    ]      ε_12 = T_ε ε_xy
      [ s²    c²   -sc    ]
      [-2sc   2sc   c²-s² ]
Q̄ = T_εᵀ Q T_ε
T_σ = [c² s² 2sc; s² c² -2sc; -sc sc c²-s²]      σ_12 = T_σ σ_xy
ᾱ = (α1 c² + α2 s², α1 s² + α2 c², 2sc (α1 - α2))
```

## 3. Laminate stiffness

```
A = Σ Q̄ (z_k - z_{k-1})
B = Σ Q̄ (z_k² - z_{k-1}²)/2
D = Σ Q̄ (z_k³ - z_{k-1}³)/3
[N; M] = [A B; B D] [ε⁰; κ]
[ε⁰; κ] = [a b; bᵀ d] [N; M]
```

The 6×6 inverse uses Gauss-Jordan elimination with partial pivoting after
scaling by the diagonal; a singular matrix is an error. A reference plane many
thicknesses away from the laminate is ill-conditioned and loses digits.

**Layup.** `""` takes the ply list as written; `"SYM"` takes it as the bottom
half and mirrors it. `MEM`, `BEND`, `SMEAR`, `SMCORE` are rejected.

**Transverse shear stiffness** (order xz, yz), shear correction `k` an input
(5/6 for a homogeneous section; it is not computed for the actual stack):

```
A_s = k Σ t_k [ G13 c² + G23 s²    (G13-G23) sc    ]
              [ (G13-G23) sc       G13 s² + G23 c² ]
```

**Engineering constants**, evaluated about the mid-plane, thickness `h`:

```
E_x = 1/(h a11)    E_y = 1/(h a22)    G_xy = 1/(h a66)    ν_xy = -a12/a11
E_x,f = 12/(h³ d11)  E_y,f = 12/(h³ d22)  G_xy,f = 12/(h³ d66)  ν_f = -d12/d11
```

They are true material-like constants only for a symmetric laminate (mid-plane
`B = 0`; flag `symmetric`), and extension is uncoupled from shear only if it is
also balanced (`A16 = A26 = 0`; flag `balanced`). Otherwise they are apparent
values with the coupled deformations free.

## 4. Thermal loads and ply recovery

Uniform temperature change `ΔT` from the stress-free state:

```
N_T = Σ Q̄ ᾱ ΔT (z_k - z_{k-1})      M_T = Σ Q̄ ᾱ ΔT (z_k² - z_{k-1}²)/2
[ε⁰; κ] = abd ([N; M] + [N_T; M_T])
σ_xy(z) = Q̄ (ε⁰ + z κ - ᾱ ΔT)
```

`N`, `M` are the mechanical section resultants. The stress splits into

```
load part      σ_L = Q̄ (ε_L⁰ + z κ_L),            [ε_L⁰; κ_L] = abd [N; M]
residual part  σ_R = Q̄ (ε_T⁰ + z κ_T - ᾱ ΔT),     [ε_T⁰; κ_T] = abd [N_T; M_T]
```

`σ_R` has zero resultants and does not scale with load. Strain input takes
*total* mid-plane strains and curvatures; the load part is what remains after
removing `[ε_T⁰; κ_T]`. Stresses and strains are reported at the bottom, middle
and top of every ply, in laminate axes and in material axes (1, 2, 12).
"Elastic strain" means `ε - ᾱ ΔT` (the strain that produces stress).

In an FE result the resultants include any thermal forces caused by external
restraint; those are treated as load and scale with it. No moisture, no
through-thickness temperature gradient, no free-edge effects.

## 5. Failure criteria

Allowables `X_t, X_c, Y_t, Y_c, S` are positive magnitudes, each multiplied by
the knock-down factor. The stress is `σ(R) = R σ_L + σ_R`.

* **Strength ratio** `R`: smallest `R ≥ 0` at which any mode reaches 1. Each
  mode is `a R² + b R + c` inside the range of R where its sign conditions hold,
  so R is an exact quadratic (or linear) root. `R = 0` if the residual state
  alone fails; infinite if the load cannot cause failure.
* **Failure index**: the criterion value at `R = 1`. For quadratic criteria it
  is not `1/R`. Tensor criteria can give a negative index.
* **Margin** `MS = R / FS - 1`, factor of safety `FS` default 1.

| Criterion | Value |
|---|---|
| Maximum stress | `max(σ1/X_t, -σ1/X_c, σ2/Y_t, -σ2/Y_c, \|τ12\|/S)` |
| Maximum strain | the same on elastic strains `ε1 = σ1/E1 - ν21 σ2/E2`, `ε2 = σ2/E2 - ν12 σ1/E1`, `γ12 = τ12/G12` |
| Tsai-Hill | `(σ1/X)² - σ1σ2/X² + (σ2/Y)² + (τ12/S)²`; X by the sign of σ1, Y by the sign of σ2 |
| Tsai-Wu | `F1σ1 + F2σ2 + F11σ1² + F22σ2² + F66τ12² + 2F12σ1σ2` |
| Hoffman | Tsai-Wu with `F12 = -1/(2 X_t X_c)` |

```
F1 = 1/X_t - 1/X_c    F2 = 1/Y_t - 1/Y_c
F11 = 1/(X_t X_c)     F22 = 1/(Y_t Y_c)     F66 = 1/S²
F12 = input, or f12* √(F11 F22) with f12* = -0.5 by default; F12² < F11 F22 required
```

Strain allowables are inputs; by default `X_t/E1, X_c/E1, Y_t/E2, Y_c/E2,
S/G12`, built from the strengths.

**Hashin (1980), plane stress**, `α` default 1, `S23` default `Y_c/2`:

```
fibre tension      (σ1 ≥ 0)  (σ1/X_t)² + α (τ12/S)²
fibre compression  (σ1 < 0)  (σ1/X_c)²
matrix tension     (σ2 ≥ 0)  (σ2/Y_t)² + (τ12/S)²
matrix compression (σ2 < 0)  (σ2/2S23)² + [(Y_c/2S23)² - 1] σ2/Y_c + (τ12/S)²
```

The indices are the quadratic forms, so for a single linear mode the index is
`1/R²`. The fibre modes switch the shear term on and off at `σ1 = 0`, so with
residual stresses the first index ≥ 1 can occur at a jump; R is then the value
of the load factor at the jump.

The reported mode of Tsai-Hill, Tsai-Wu and Hoffman is a label only: the
direction with the largest stress/strength ratio at failure.

**Laminate level.** Every ply is checked at bottom, middle and top. First ply
failure factor = smallest R; its ply is the critical ply. No progressive damage
or last ply failure. An envelope keeps, for every ply, the case with the lowest
margin, and the overall governing case (the first case wins a tie).

## 6. Interlaminar shear

Equilibrium without body force:

```
∂σ_x/∂x + ∂τ_xy/∂y + ∂τ_xz/∂z = 0
∂τ_xy/∂x + ∂σ_y/∂y + ∂τ_yz/∂z = 0
```

**Assumption (cylindrical bending, laminate x-y axes).** For `Q_x` all
quantities vary with x only, `∂N/∂x = 0` and `∂M/∂x = (Q_x, 0, 0)`; for `Q_y`
they vary with y only, `∂M/∂y = (0, Q_y, 0)`. The two solutions are added.
Hence `∂[ε⁰; κ]/∂x = abd [0; (Q_x,0,0)]`, likewise for y, and

```
τ_xz(z) = -∫_{z0}^{z} [ ∂σ_x/∂x + ∂τ_xy/∂y ] dz
τ_yz(z) = -∫_{z0}^{z} [ ∂τ_xy/∂x + ∂σ_y/∂y ] dz
```

with `∂σ/∂s = Q̄ (∂ε⁰/∂s + z ∂κ/∂s)`. Within a ply τ is quadratic in z and is
integrated exactly. Both faces come out free, `∫τ_xz dz = Q_x`,
`∫τ_yz dz = Q_y`. In unbalanced or angle-ply stacks `Q_x` also produces a
self-balancing `τ_yz` (and `Q_y` a `τ_xz`). Because the moment gradients that
are not given by Q are set to zero, the result depends slightly on the choice
of x-y axes for anisotropic stacks. Uniform temperature adds nothing.

Stations: faces, interfaces, ply mid-planes and interior extrema. The peak is
the largest `τ = √(τ_xz² + τ_yz²)`, compared with a single allowable:
`R = F_ILS/τ`, `MS = R/FS - 1`. For a homogeneous section
`τ = (3Q/2h)(1 - (2z/h)²)`.

## 7. Interlaminar tension in a curved laminate

Unit width, inner radius `R_i = a`, outer `R_o = b`, `t = b - a`,
cylindrically orthotropic with moduli `E_θ` (hoop) and `E_r` (radial). Section
loads per unit width: `M` about the mid radius `R_m`, **positive when it opens
the corner** (inner face in hoop tension, radial stress tensile); hoop force
`N` (tension positive) at `R_m`; radial shear `V = ∫τ_rθ dr`. Body forces and
surface pressures are zero. The solution is a Saint-Venant one: valid away from
the ends of the curved segment and from load points. `M` here is a corner
opening moment; how it maps from shell `M` depends on the model's element
normal, so the caller decides the sign.

### 7.1 Thin-section approximation

```
σ_r,max = 3M / (2 t √(R_i R_o))
```

### 7.2 Pure bending (Lekhnitskii)

`κ = √(E_θ/E_r)`, `c = a/b`:

```
g = (1-c²)/2 - κ/(κ+1) · (1-c^{κ+1})²/(1-c^{2κ}) + κc²/(κ-1) · (1-c^{κ-1})²/(1-c^{2κ})
p = (1-c^{κ+1})/(1-c^{2κ})      q = (1-c^{κ-1})/(1-c^{2κ})
σ_r = -M/(b² g) [1 - p (r/b)^{κ-1} - q (a/r)^{κ+1}]
σ_θ = -M/(b² g) [1 - p κ (r/b)^{κ-1} + q κ (a/r)^{κ+1}]
```

At `κ = 1` the expression is 0/0; there the Lamé/Timoshenko isotropic bar is
used:

```
N* = (b² - a²)² - 4a²b² ln²(b/a)
σ_r = -(4M/N*) [ (a²b²/r²) ln(b/a) + b² ln(r/b) + a² ln(a/r) ]
σ_θ = -(4M/N*) [-(a²b²/r²) ln(b/a) + b² ln(r/b) + a² ln(a/r) + b² - a² ]
```

For `|κ-1| < 1e-3` (cancellation) the crate interpolates linearly in κ² between
the isotropic form and Lekhnitskii at the band edge. `t/R_o < 0.001` is refused.

### 7.3 End forces N and V

Airy function `φ = f(r) sin θ`, `f = C1 r^{1+β} + C2 r^{1-β} + C3 r ln r`, with

```
β² = 1 + E_θ/E_r - 2ν_θr + E_θ/G_rθ        (β = 2 when isotropic)
```

Free faces give `σ_r = N g1(r)`, `τ_rθ = V g1(r)`, `σ_θ = N h1(r)`, where

```
g1 = [1 - (r/b)^β/(1+c^β) - (a/r)^β/(1+c^β)] / (r Λ)
h1 = [1 - (1+β)(r/b)^β/(1+c^β) - (1-β)(a/r)^β/(1+c^β)] / (r Λ)
Λ  = ln(b/a) - 2(1-c^β) / (β (1+c^β))
```

so that `∫g1 dr = 1`. Around the arc `N = H sin θ`, `V = -H cos θ`
(`dN/dθ = -V`). The hoop stress of this field has no moment about the centre of
curvature, so the pure bending field of 7.2 is applied with `M - N R_m`:

```
σ = σ_bending(M - N R_m) + σ_force(N, V)
```

`ν_θr` is the radial contraction ratio under hoop stress. Peak `σ_r` and
`|τ_rθ|` are found by a 400-point scan and golden-section refinement.

### 7.4 Checks

```
ILT margin: (k F_ILT / σ_r,max) / FS - 1          (no failure if σ_r ≤ 0)
interaction: (⟨σ_r⟩/(k F_ILT))^m + (|τ|/(k F_ILS))^n ≤ 1      m = n = 2 by default
```

`R` is the load factor that makes the interaction 1 (bisection), `MS = R/FS - 1`.
`check_corner` evaluates the interaction radius by radius (peaks of σ_r and τ
need not coincide). `E_θ` is normally the laminate `E_x`; `E_r`, `G_rθ`, `ν_θr`
are through-thickness inputs. A layered corner is treated as homogeneous.

### 7.5 Thin-section error (measured, pure bending)

`(exact - approximation)/approximation`, same M:

| t/R_i | E_θ/E_r = 1 | E_θ/E_r = 14 |
|---|---|---|
| 0.01 | +0.0002 % | -0.0003 % |
| 0.1 | +0.018 % | -0.032 % |
| 0.5 | +0.31 % | -0.66 % |

## 8. Bridge to FE results

`analyze_element` takes a `PropertyData::Laminate`, a material lookup, the
element's `Nxx, Nyy, Nxy, Mxx, Myy, Mxy, Qx, Qy` (element axes), an optional
temperature and `BridgeOptions`. It (1) applies the moment sign, (2) rotates to
the material axes (`material_angle`, default 0), (3) moves mid-plane moments to
the reference plane if `MomentPlane::MidPlane` (`M_ref = M_mid + z_mid N`),
(4) recovers plies with `ΔT = T - TREF` (the property's TREF), (5) applies the
criterion (PCOMP `HILL`, `HOFF`, `TSAI`, `STRN`, else the option) and (6) checks
interlaminar shear against `ils_allowable` or PCOMP `SB`. Without either, the
ILS margin is left empty and does not govern. Allowables come from the material
(MAT8 Xt, Xc, Yt, Yc, S) or an override; a zero means not given and is an error.
The default plane for solver moments is the reference plane; this was not
verified against a solver with an offset laminate. Interlaminar tension is not
part of the bridge: it needs corner geometry that a shell element does not have.

### Strains recovered from nodal displacements

`kinematics::shell_strain` finds `eps0` and `kappa` at the centre of a shell
from the motion of its corner nodes, with the first-order (Reissner-Mindlin)
displacement field `u(z) = u + z theta_y`, `v(z) = v - z theta_x`, so
`kappa_x = d theta_y / dx`, `kappa_y = -d theta_x / dy`,
`kappa_xy = d theta_y / dy - d theta_x / dx`, and bilinear (triangles: linear)
shape functions differentiated at the element centre. Formulas recalled (R. M.
Jones, "Mechanics of Composite Materials"; T. J. R. Hughes, "The Finite
Element Method"), not checked against the source. Exact for constant strain and
curvature (tests in `kinematics.rs`); transverse shear is not recovered.
Where the CalculiX result file holds no rotations they are fitted from the
expanded solid nodes (`sf-frd`, `shell.rs`).

## 9. Sources

* R. M. Jones, *Mechanics of Composite Materials*: lamination theory, Q̄.
* A. K. Kaw, *Mechanics of Composite Materials*, 2nd ed.: Examples 4.2, 4.3.
* S. W. Tsai and E. M. Wu, "A general theory of strength for anisotropic
  materials", J. Composite Materials 5 (1971).
* O. Hoffman, "The brittle strength of orthotropic materials", J. Composite
  Materials 1 (1967).
* Z. Hashin, "Failure criteria for unidirectional fiber composites",
  J. Applied Mechanics 47 (1980).
* S. G. Lekhnitskii, *Anisotropic Plates*: curved anisotropic beams.
* S. P. Timoshenko and J. N. Goodier, *Theory of Elasticity*: curved bar in pure
  bending and under an end force (arts. 29, 33).

Apart from the Kaw numbers, the citations are from memory and were not checked
against the books; article numbers may differ between editions. The formulas are
verified independently as listed below. The Hashin, Tsai-Hill and Hoffman
definitions are definitions and have no independent proof beyond
self-consistency: check them against the papers.

## 10. Verification

`cargo test -p sf-laminate`

| Check | Test (file) |
|---|---|
| Isotropic A, D, constants; B = 0 symmetric | `isotropic_single_ply_matches_plate_theory`, `symmetric_layups_have_no_coupling` (clt) |
| Q̄(0), Q̄(90), invariants, Jones expanded form | `qbar_rotation_identities` (clt) |
| Inverse; z0 shift theorem | `inverse_is_inverse`, `offset_reference_plane_shifts_stiffness` (clt) |
| Kaw [0/30/-45]: A, B, D, strains under Nx = Ny (matches to print precision) | `textbook_kaw_example_4_2` (clt) |
| Thermal: free expansion, isotropic N_T, cross-ply bar model | `thermal_free_expansion_of_one_material`, `cross_ply_thermal_stress_matches_bar_model` (clt) |
| σ1 = Nx/t; 6M/t² and sign; 45° Mohr circle | `recovery.rs` |
| Force and moment equilibrium, 300 random stacks | `equilibrium_for_random_stacks` (recovery) |
| Ratio 1 at each allowable, all criteria | `uniaxial_stress_at_the_allowable_has_ratio_one` (failure) |
| Tsai-Hill = Tsai-Wu | `tsai_hill_equals_tsai_wu_for_equal_strengths` (failure) |
| Index 1 at the ratio, with residual stress | `strength_ratio_reaches_index_one`, `thermal_part_does_not_scale_in_laminate_check` (failure) |
| Hand Tsai-Wu value (R = 1.479093; bisection script agrees) | `tsai_wu_hand_value` (failure) |
| Envelope | `laminate_first_ply_failure_and_envelope` (failure) |
| ILS parabola; integral = Q, free faces; finite difference; layered beam formula | `ils.rs` |
| Lekhnitskii faces, equilibrium, resultants; isotropic limit; thin section | `ilt.rs` |
| σ_r(r=6) = 12.443211 (a=5, b=7, κ=2, M=100): separate numerical solution of the stress function | `orthotropic_hand_value_and_maximum_location` (ilt) |
| End-force field against Timoshenko (isotropic) and equilibrium (orthotropic) | `isotropic_end_force_matches_timoshenko`, `radial_and_tangential_equilibrium` (ilt) |
| MYSTRAN moment sign and stresses | `mystran_moment_sign_reproduces_printed_top_stresses` (bridge) |

## Source status

Citations and details are in [Sources](sources.md). A check covers the
expression and coefficients, not the validity range or fitness for a given part.

**Verified against a primary source:** none.

**Verified against secondary sources:** Hashin failure surfaces and default
`α`; Tsai-Hill; the Tsai-Wu polynomial; the Hoffman `F12`; the default
`S23 = Yc/2` (a textbook value for a 45° fracture plane; 53° gives `0.378 Yc`);
the default `F12* = -0.5` (weak: a commercial web page); the thin-section
interlaminar tension formula; the interlaminar interaction exponents.

**Derived independently:** the 5/6 shear correction; the Lekhnitskii curved beam
and `β`; the thin-section formula as the limit of the curved beam.
