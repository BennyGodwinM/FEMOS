---
title: Audit list of unchecked formulas
parent: Theory manual
nav_order: 10
---

# Audit list: formulas and constants still to check

Every formula or constant used by Stressfield, or quoted by its documents as a
reference value, whose status is **unverified** (no source giving it was read) or
**recalled** (written from memory of a source). Work through it with the printed
references and record the outcome in `docs/theory/SOURCES.md`.

**The references named here are themselves recalled.** Titles, authors, editions,
chapter and article numbers have not been checked; confirm each before relying on
it. Where a row says *own choice* there is nothing to check against: it needs an
engineering decision.

Status words:

* **unverified**: listed as `no source found` in [Sources](sources.md).
* **recalled**: written from memory, outside that audit.
* **own choice**: chosen by the project.

Rows that were compared with a secondary source (`matches secondary` in
[Sources](sources.md)) are not repeated here, although most of them have not been
compared with the original publication either. Huth, Swift, Tate-Rosenfeld,
Boeing and Grumman flexibility are in that group.

## Fastened joints

| No | Item | In Stressfield | Status | Check against (recalled) |
|---|---|---|---|---|
| F1 | Fastener interaction default | m = n = 2; also listed (3,2), (1,1), (2.5,1.5), (1.2,2) | unverified | NASA-STD-5020, *Requirements for Threaded Fastening Systems in Spaceflight Hardware* (NASA); E. F. Bruhn, *Analysis and Design of Flight Vehicle Structures* (1973), ch. D1; MIL-HDBK-5 / MMPDS |
| F2 | Shear-out angle | θ = 40° | unverified | Bruhn (1973), ch. D1 |

## Bonded joints

| No | Item | In Stressfield | Status | Check against (recalled) |
|---|---|---|---|---|
| B1 | Volkersen | closed-form shear lag | unverified | O. Volkersen, *Luftfahrtforschung* 15 (1938); L. J. Hart-Smith, NASA CR-112235 (1973), appendix eqs A.1 to A.15 |
| B2 | Hart-Smith long overlap | P = 2√(2τp ta(γe/2+γp)·2C_soft(1+C_soft/C_stiff)) | unverified | Hart-Smith, NASA CR-112235 (1973), eqs 18 to 22 and 55 |
| B3 | Bond interaction exponents | 2, 2 | own choice | none |

## Composite laminates

| No | Item | In Stressfield | Status | Check against (recalled) |
|---|---|---|---|---|
| L1 | S23 default | Yc/2 | unverified | Z. Hashin, "Failure criteria for unidirectional fiber composites", *J. Applied Mechanics* 47 (1980) |
| L2 | Tsai-Wu F12* default | -0.5 | unverified | S. W. Tsai and E. M. Wu, *J. Composite Materials* 5 (1971); Tsai and Hahn, *Introduction to Composite Materials* (1980) |
| L3 | Shear correction | 5/6 (an input) | unverified | E. Reissner, *J. Applied Mechanics* 12 (1945) |
| L4 | Thin-section ILT | 3M/(2t√(RiRo)) per unit width | unverified | W. C. Jackson and R. H. Martin, NASA TM-107623, eq 2; CMH-17, Vol. 3 |
| L5 | Lekhnitskii curved beam | closed form | unverified | S. G. Lekhnitskii, *Anisotropic Plates*; Jackson and Martin, appendices |
| L6 | Curved-beam β | √(1+Eθ/Er−2ν+Eθ/G) | unverified | Lekhnitskii, *Anisotropic Plates* |
| L7 | ILT/ILS exponents | 2, 2 | unverified | CMH-17, *Composite Materials Handbook*, Vol. 3 |

## Metallic strength and stability

| No | Item | In Stressfield | Status | Check against (recalled) |
|---|---|---|---|---|
| M1 | Batdorf Z | b²√(1−ν²)/(R t) | unverified | S. B. Batdorf, NACA TR 874 (1947) |
| M2 | Gerard straight unloaded edges | 0.67, 0.40, ½ | unverified | G. Gerard, NACA TN 3784 (1957); Bruhn (1973), ch. C7 |
| M3 | One-edge-free C | 0.62 | unverified | NACA TN 684; Bruhn ch. C7 |
| M4 | Winter | a = 0.22 | unverified | G. Winter, *Trans. ASCE* 112 (1947); AISI S100 |
| M5 | Koiter | 1.2x^0.4 − 0.65x^0.8 + 0.45x^1.2 | unverified | W. T. Koiter (1943), effective width of flat plates |
| M6 | Marguerre | (σcr/σ)^⅓ | unverified | K. Marguerre (1937), NACA TM 833 |
| M7 | Shear k, simply supported, constant | 5.34 (sources read give 5.35) | recalled | S. P. Timoshenko and J. M. Gere, *Theory of Elastic Stability*, 2nd ed. (1961), ch. 9 |
| M8 | Shear k, clamped aspect term | 5.60 | unverified | B. Budiansky and R. Connor, NACA TN 1559 (1948); Timoshenko and Gere ch. 9 |
| M9 | Bending k, unloaded edges clamped | 39.6 | unverified | Timoshenko and Gere ch. 9 |
| M10 | Interaction compression + bending | Rb^1.75 | unverified | Bruhn ch. C5 (the NACA TN 3781 attribution in the source comment is wrong) |
| M11 | Three-way interaction | Rc + Rb^1.75 + Rs² | own choice | none |
| M12 | Section interactions | Ra+Rb; Rb²+Rs²; Rt²+Rs² | unverified | Bruhn ch. C4 |
| M13 | Fitting factor 1.15 | 1.15 | unverified | 14 CFR 25.625 |
| M14 | Johnson-Euler | Fco − Fco²L′²/(4π²E); transition π√(2E/Fco) | unverified | Bruhn ch. C2 and C7; NASA TM-108399, eqs 24, 25 |
| M15 | Flexural-torsional | cubic in the critical load | unverified | Timoshenko and Gere ch. 5 |
| M16 | Secant beam-column | secant amplification | unverified | Bruhn ch. A5 |
| M17 | Cozzone | Fb = fm + f0(k−1) | unverified | F. P. Cozzone, *J. Aeronautical Sciences* 10 (1943); Bruhn ch. C3 |
| M18 | Ramberg-Osgood offset | 0.002 | unverified | W. Ramberg and W. R. Osgood, NACA TN 902 (1943) |
| M19 | η short plate column | 0.25 + 0.75 Et/Es | unverified | Gerard and Becker, NACA TN 3781 (1957), Table 2 |
| M20 | η cylinder compression | √(Es Et)/E · √((1−νe²)/(1−ν²)) | unverified | NASA/SP-8007, eq 11; NACA TN 3783 |

## Composite and sandwich panels

| No | Item | In Stressfield | Status | Check against (recalled) |
|---|---|---|---|---|
| P1 | Wrinkling, Allen | 0.78 | unverified | H. G. Allen, *Analysis and Design of Structural Sandwich Panels* (1969) |
| P2 | Core shear exponent | 2 | unverified | Hexcel, *HexWeb Honeycomb Sandwich Design Technology* |
| P3 | Sandwich stiffness | parallel axis, d = c + (t1+t2)/2 | unverified | Allen (1969) |
| P4 | Feddersen secant | √sec(πc/W), finite width of a cracked laminate | unverified | C. E. Feddersen, ASTM STP 410 (1967) |
| P5 | d0, a0 typical values | user input; "1 mm / 4 mm" quoted in the panels note | unverified | R. J. Nuismer and J. M. Whitney, ASTM STP 593 (1975) |
| P6 | Peterson/Howland fit | cross-check in a test only | unverified | R. E. Peterson, *Stress Concentration Factors* |
| P7 | Long orthotropic plate | 2π²/b² (√(D11 D22) + D12 + 2 D66) | unverified | A. W. Leissa, AFWAL-TR-85-3069 (1985) |
| P8 | Anisotropy threshold | 0.1 | own choice | none |
| P9 | Test value 9.34 (and 9.325) | square plate in shear, test only | unverified | Timoshenko and Gere ch. 9 |
| P10 | Test value 10.07 | square clamped plate in compression, test only | unverified | S. Levy, NACA report on clamped rectangular plates (1942) |

## Fatigue and damage tolerance

| No | Item | In Stressfield | Status | Check against (recalled) |
|---|---|---|---|---|
| T1 | Surface finite width | sec(πc/2b·√(a/t))^½ | unverified | J. C. Newman and I. S. Raju, NASA TM-85793 (1984), eq 11 |
| T2 | Forman | CΔK^n/((1−R)Kc − ΔK) | unverified | R. G. Forman et al., *J. Basic Engineering* 89 (1967) |
| T3 | Plastic zone coefficient | 1/(2π), 1/(6π) typical (an input) | unverified | G. R. Irwin (1960) |
| T4 | Centre crack Feddersen secant | √sec(πl/2) | unverified | Feddersen, ASTM STP 410 (1967) |
| T5 | Centre crack Tada | (1−0.025l²+0.06l⁴)·secant | unverified | H. Tada, P. C. Paris and G. R. Irwin, *The Stress Analysis of Cracks Handbook*, 3rd ed. (2000) |
| T6 | Centre crack Isida | 1+0.128l−0.288l²+1.525l³ | unverified | M. Isida (1973); Tada handbook |
| T7 | Centre crack Irwin tangent | √(tan x/x) | unverified | Irwin (1957); Tada handbook |
| T8 | Single edge Tada | (0.752+2.02l+0.37(1−sin x)³)/cos x · √(tan x/x) | unverified | Tada handbook |
| T9 | Double edge polynomial | (1.122−0.561l−0.205l²+0.471l³−0.190l⁴)/√(1−l) | unverified | Tada handbook |
| T10 | Double edge tangent | (1+0.122cos⁴x)√(tan x/x) | unverified | Tada handbook |
| T11 | Bowie fits | (0.8733, 0.3245, 0.6762); (0.6866, 0.2772, 0.9439) | unverified | O. L. Bowie (1956); A. F. Grandt, *Int. J. Fracture* 11 (1975) |
| T12 | Peterson q | r/(r+a) | unverified | R. E. Peterson (1959), notch sensitivity |
| T13 | Pilkey polynomial | 3.00−3.14x+3.667x²−1.527x³ | unverified | W. D. Pilkey, *Peterson's Stress Concentration Factors*, 2nd ed. (1997) |
| T14 | Cyclic Ramberg-Osgood | (σ/K′)^(1/n′) | unverified | N. E. Dowling, *Mechanical Behavior of Materials*, ch. 12 |
| T15 | ASTM E1049 counting | procedures of sections 5.1 to 5.4.5 | unverified | ASTM E1049-85, *Standard Practices for Cycle Counting in Fatigue Analysis* |

## Mesh quality metrics

| No | Item | In Stressfield | Status | Check against (recalled) |
|---|---|---|---|---|
| Q1 | Quadrilateral aspect ratio | longer / shorter midline | recalled | J. Robinson, quadrilateral shape parameters (CRE papers, 1980s) |
| Q2 | Quadrilateral skew | 90° minus the acute angle between midlines | recalled | Robinson, as above |
| Q3 | Quadrilateral taper | largest deviation of the four diagonal-triangle areas | recalled | Robinson, as above (normalisation is own) |

## Reference values used to verify solver results

These are not used in any calculation of the program. They are the "closed form"
side of some benchmarks.

| No | Item | Value or formula | Status | Check against (recalled) |
|---|---|---|---|---|
| V1 | Engesser shear correction of the Euler column | P = P_E/(1 + P_E/(kGA)), k = 5/6 | recalled | Timoshenko and Gere, section 2.17 |
| V2 | Elastica of an end-loaded cantilever | deflection and shortening ratios 0.30172, 0.05643, 0.60325, 0.25442 | recalled | K. E. Bisshopp and D. C. Drucker, *Quarterly of Applied Mathematics* 3 (1945) |
| V3 | Transient conduction in a slab, series solution | insulated-face temperatures 9.0343, 31.3290 | recalled | H. S. Carslaw and J. C. Jaeger, *Conduction of Heat in Solids*, 2nd ed. (1959) |
| V4 | Pinned beam natural frequency | f1 = (π/(2L²))√(EI/(ρA)) | recalled | R. D. Blevins, *Formulas for Natural Frequency and Mode Shape* |
| V5 | Frequency of a pinned beam under axial tension | f1 √2 at a tension equal to the Euler load | recalled | Blevins, as above |
| V6 | Lateral-torsional buckling of a cantilever | 4.013 √(E Iz G J)/L² (end load); π √(E Iz G J)/(2L) (end moment) | recalled | Timoshenko and Gere ch. 6 |

## Counts

| Group | unverified | recalled | own choice | Total |
|---|---|---|---|---|
| Fastened joints | 2 | 0 | 0 | 2 |
| Bonded joints | 2 | 0 | 1 | 3 |
| Composite laminates | 7 | 0 | 0 | 7 |
| Metallic strength and stability | 18 | 1 | 1 | 20 |
| Composite and sandwich panels | 9 | 0 | 1 | 10 |
| Fatigue and damage tolerance | 15 | 0 | 0 | 15 |
| Mesh quality metrics | 0 | 3 | 0 | 3 |
| Verification reference values | 0 | 6 | 0 | 6 |
| **Total** | **53** | **10** | **3** | **66** |
