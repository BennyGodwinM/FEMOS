---
title: 7. Strength checks
parent: Tutorials
nav_order: 7
---

# Margins on a result, a laminate check and the report

The **margin of safety** used here is MS = allowable / (factors × stress) − 1. A
negative margin fails the check. The allowables and factors in this tutorial are
made-up demonstration values.

## Isotropic and buckling checks

1. Solve `plate_cantilever_static.bdf` on MYSTRAN ([tutorial 1](01-nastran-mystran.md)).
2. Open the **Strength Checks** pane. The demonstration checks are in
   `tools/strength-demo/plate.checks.json`. Load them from a script
   (`app.load_checks`), or add checks with *Add* and enter the values shown below.
3. Press *Run all*.

| Check | Values | Critical element | Minimum MS | Governing mode |
|---|---|---|---|---|
| Plate yield and ultimate | yield 250, ultimate 310, factors 1.0 and 1.5, fitting 1.15 | 1 | **+1.727** | Ultimate |
| Outboard half, yield | elements 6–10 and 16–20, yield 250 | 6 | +6.403 | Yield |
| Root bay buckling | elements 1, 2, 11, 12; long flange, clamped | 1 | +2.790 | Bending buckling |

Hand check of the first: 310 / (1.5 × 1.15 × 65.894) − 1 = 1.727.

![The Strength Checks pane](../assets/img/strength-pane.png)

The pane warns that these stresses are element-centre values: the peak at an edge
is higher than what was checked.

{:start="4"}
4. *Export report...* writes an HTML report: inputs, the working of the critical
   locations and the warnings. A CSV file is written beside it.

## Laminate

**Limitation first.** In this build a laminate check needs shell force and moment
resultants. MYSTRAN 19.0.0 writes no element force table for `PCOMP` elements,
and CalculiX results carry none. So a laminate check on the solved
`tools/strength-demo/plate_laminate.bdf` stops with *"it holds no shell force and
moment resultants"*. You can still do two things.

**a. Check a known resultant from a script.** At the root bay of the cantilever
the bending moment per unit width is 10 N × 190 mm / 40 mm = 47.5 N·mm/mm.

```rust
// stressfield-api: 1.0
let r = strength.laminate_check(1, [0.0, 0.0, 0.0], [47.5, 0.0, 0.0], "TsaiWu");
print(r.margin);   // 2.5377  (load factor 3.5377)
print(strength.laminate_constants(1).ex);   // 52401 MPa
```

```
stressfield plate_laminate.bdf --run laminate.rhai
```

The script function applies no safety factor and no knock-down. Check the sign
convention of the moment in [Composite laminates](../theory/laminates.md).

**b. The demonstration pairing.** The repository's demonstration puts the
laminate check (`laminate.checks.json`: Tsai-Wu, factor 1.5, knock-down 0.8,
interlaminar shear on) on the laminate model loaded with the results of the
**isotropic** plate:

```
stressfield plate_laminate.bdf --results plate_cantilever_static.F06 --run checks.rhai
```

with `app.load_checks("laminate.checks.json"); for c in app.run_checks() { print(c); }`.
It gives MS = +1.049 at element 11. The resultants of this statically determinate
strip are close to the laminate's own, but they are **borrowed from a different
model**. Do not use that method on a real structure.

## Calculators

The *Calculators* tab of the pane does single hand calculations, for example
fastener flexibility.

![A calculator](../assets/img/strength-calculators.png)
