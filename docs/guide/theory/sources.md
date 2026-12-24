---
title: Sources and their status
parent: Theory manual
nav_order: 9
---

<!-- Copied from docs/theory/SOURCES.md; edit that file, then copy again. -->

# Sources for empirical formulas and constants

Audit date: 2026-12-22. Code values brought up to the current source on 2026-12-23, and a
second audit was made on 2026-12-23. Paths are
relative to `crates/`; find an item in the file by its name (line numbers were removed because
they went stale). Test names are given by their prefix.

## How to read the verdicts

| Verdict | Meaning |
|---|---|
| `matches primary` | The equation was read in the originating report or the governing design document. |
| `matches secondary` | The equation was read in a later work that quotes the original. |
| `DIFFERS` | The source read gives another value. Both values are shown. |
| `derived: agrees` | The value was re-derived independently by another method and pinned in a test. |
| `derived: DIFFERS` | The independent derivation gives another value. Both values are shown. |
| `no source found` | No source giving the equation was read. **Treat the number as unverified.** A citation to check is listed. |

Many NASA/NACA reports are scans; the text was taken from their OCR layer.
"(OCR partial)" means some symbols were lost and the row rests on the legible
part. A `matches` verdict covers the expression and coefficients, not the
validity range or whether the method suits a given structure.

## Source key

| Key | Source |
|---|---|
| DIVA | "A finite element method for calculating load distributions in ..." (thesis), https://www.diva-portal.org/smash/get/diva2:555866/fulltext01 |
| IOP | J. Phys.: Conf. Ser. 1925 012058 (2021), https://iopscience.iop.org/article/10.1088/1742-6596/1925/1/012058/pdf |
| ANOW | Anowysis, fastened joint stiffness, https://anowysis.com/analysis-tools/structures/joints/fastened-joint-stiffness/ |
| ICAS | ICAS 2018 paper 0659, https://www.icas.org/icas_archive/ICAS2018/data/papers/ICAS2018_0659_paper.pdf |
| KPI | KPI lecture material §1.5.3, http://mmi-dmm.kpi.ua/images/pdf/material-baza/a11.pdf |
| TUT | M. Tuttle, U. Washington ME553 HW6 (Goland-Reissner), https://courses.washington.edu/mengr553/Hmk6.pdf |
| HS | L. J. Hart-Smith, NASA CR-112235, https://ntrs.nasa.gov/api/citations/19740005082/downloads/19740005082.pdf |
| LARC | Davila & Camanho, NASA/TM-2003-212663, https://ntrs.nasa.gov/api/citations/20040001363/downloads/20040001363.pdf |
| ROODE | Literature survey of composite strength criteria, NASA TM-77001 (1983), https://ntrs.nasa.gov/api/citations/19830015090/downloads/19830015090.pdf |
| SP8007 | NASA/SP-8007-2020/REV 2, https://ntrs.nasa.gov/api/citations/20205011530/downloads/20205011530%20Rev%202FINALa%201-2023.pdf |
| TN3781 | Gerard & Becker, NACA TN 3781, https://shellbuckling.com/papers/classicNASAReports/1957gerardNACA-TN-3781.pdf |
| TN3784 | NACA TN 3784, https://ntrs.nasa.gov/api/citations/19930084522/downloads/19930084522.pdf |
| TN3785 | NACA TN 3785, https://ntrs.nasa.gov/api/citations/19930084529/downloads/19930084529.pdf |
| TM108399 | J. Graham, NASA TM-108399 (1993), https://ntrs.nasa.gov/api/citations/19930013915/downloads/19930013915.pdf |
| TM85793 | Newman & Raju, NASA TM-85793 (1984), https://ntrs.nasa.gov/api/citations/19840015857/downloads/19840015857.pdf |
| NASGRO | Forman, Shivakumar & Newman, NASGRO 2.0 paper, https://ntrs.nasa.gov/api/citations/19950008059/downloads/19950008059.pdf |
| INCE | Ince & Glinka, Fatigue Fract. Engng Mater. Struct. 34 (2011) 854, https://uwaterloo.ca/centre-advanced-materials-joining/sites/default/files/uploads/files/3_glinka_2011.pdf |
| INCE13 | Ince & Glinka, J. Strain Analysis 48(4) (2013), https://uwaterloo.ca/centre-advanced-materials-joining/sites/default/files/uploads/files/ince_2013.pdf |
| PNOTCH | HK PolyU, stress concentration, https://www.polyu.edu.hk/aae/AAEVirtualLab/modules/fatigue-crack-growth/stress-concentration.html |
| WSIF | Wikipedia, Stress intensity factor, https://en.wikipedia.org/wiki/Stress_intensity_factor |
| WCG | Wikipedia, Crack growth equation, https://en.wikipedia.org/wiki/Crack_growth_equation |
| KTU | Mechanika (KTU) article 31226, https://mechanika.ktu.lt/index.php/Mech/article/view/31226/15537 |
| LEY | Ley, Lin & Mbanefo, NASA/CR-1999-208994, https://ntrs.nasa.gov/api/citations/19990017863/downloads/19990017863.pdf |
| ANSYS | ANSYS ACP guide, face sheet wrinkling, https://ansyshelp.ansys.com/public/Views/Secured/corp/v242/en/acp_ug/Face_sheet_wrinkling.html |
| VAC | arXiv 1903.05171 (dimpling formula after Collier), https://arxiv.org/pdf/1903.05171 |
| MDPI | Polymers 14, 5552 (2022), https://mdpi.com/2073-4360/14/24/5552 |
| TP3568 | M. P. Nemeth, NASA TP-3568, https://ntrs.nasa.gov/api/citations/19960010159/downloads/19960010159.pdf |
| MDPIM | Metals 13, 1336 (2023), https://www.mdpi.com/2075-4701/13/8/1336 |
| TR874 | S. B. Batdorf, NACA TR 874, https://ntrs.nasa.gov/api/citations/19930091945/downloads/19930091945.pdf |
| TM833 | K. Marguerre, NACA TM 833, https://ntrs.nasa.gov/api/citations/19930094583/downloads/19930094583.pdf |
| TN902 | Ramberg & Osgood, NACA TN 902, https://ntrs.nasa.gov/api/citations/19930081614/downloads/19930081614.pdf |
| TN3781N | NACA TN 3781, NTRS copy, https://ntrs.nasa.gov/api/citations/19930084505/downloads/19930084505.pdf |
| TMX73305 | NASA TM X-73305, Astronautic Structures Manual vol. 1, https://ntrs.nasa.gov/api/citations/19760071125/downloads/19760071125.pdf |
| CFR | 14 CFR 25.625, https://www.ecfr.gov/current/title-14/section-25.625 |
| TM2012 | NASA/TM-2012-217454, https://ntrs.nasa.gov/api/citations/20120003667/downloads/NASA_TM_2012_217454_Corrected.pdf |
| STD5020B | NASA-STD-5020B, https://standards.nasa.gov/sites/default/files/standards/NASA/B/0/2021-08-06-nasa-std-5020b_final.pdf |
| MECH | MechaniCalc, lug analysis, https://mechanicalc.com/reference/lug-analysis |
| TM107623 | Jackson & Martin, NASA TM-107623, https://ntrs.nasa.gov/api/citations/19920020150/downloads/19920020150.pdf |
| AIAA98 | AIAA-98-1743, https://ntrs.nasa.gov/api/citations/19980236424/downloads/19980236424.pdf |
| ABD | ABD Composites, Tsai-Wu (commercial web page), https://www.abdcomposites.com/docs/failure-criteria/tsai-wu/ |
| TND8244 | NASA TN D-8244, https://ntrs.nasa.gov/api/citations/19760019499/downloads/19760019499.pdf |
| CR3784 | NASA CR-3784, https://ntrs.nasa.gov/api/citations/19840012580/downloads/19840012580.pdf |
| CR1457 | NASA CR-1457, https://ntrs.nasa.gov/api/citations/19700004831/downloads/19700004831.pdf |
| HEXCEL | Hexcel, *HexWeb Honeycomb Sandwich Design Technology* (AGU 075b), no link recorded |
| ROARK | Roark's *Formulas for Stress and Strain*, Table 6-1, no link recorded |
| TM103591 | NASA TM-103591, https://ntrs.nasa.gov/api/citations/19920021173/downloads/19920021173.pdf |
| FETT | T. Fett, FZKA 6025 (1998), https://publikationen.bibliothek.kit.edu/270042963/3813657 |
| ANOWN | Anowysis, notch sensitivity, https://www.anowysis.com/analysis-tools/structures/fatigue/notch-sensitivity/ |
| ARX1806 | arXiv 1806.04389, https://arxiv.org/pdf/1806.04389 |
| FFPACK | `ffpack` documentation, ASTM counting methods, https://ffpack.readthedocs.io/en/latest/moduleCookbook/lccASTMCountingMethods.html |

## sf-joints

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Huth form, `sf-joints/src/flexibility.rs` | ((t1+t2)/2d)^a (b/n)[1/t1E1 + 1/nt2E2 + 1/2t1Ef + 1/2nt2Ef] | Same. ANOW notes that the ASTM print has 1/(n t1 Ef) in the third term | DIVA eq 2.14; IOP eq 2; ANOW | matches secondary |
| Huth bolted metallic (default), `flexibility.rs` | a = 2/3, b = 3.0 (was a = 0.4 until 2026-12-22) | a = 2/3, b = 3.0 | DIVA Table 2.1, p.~12; IOP Table 1; ANOW | matches secondary |
| Huth riveted metallic, `flexibility.rs` | a = 0.4, b = 2.2 | a = 2/5, b = 2.2 | DIVA Table 2.1; IOP Table 1 | matches secondary |
| Huth bolted composite, `flexibility.rs` | a = 2/3, b = 4.2 | a = 2/3, b = 4.2 | same | matches secondary |
| Swift (Douglas), `flexibility.rs` | 5/(dEf) + 0.8(1/t1E1 + 1/t2E2) | A = 5, B = 0.8 | IOP eq 5; ICAS eq 2 | matches secondary |
| Tate-Rosenfeld, `flexibility.rs` (terms near :247) | bearing terms + 32/9 (1+ν) shear + 8/5 cubic bending, over Ef π d² or d⁴ | Same. Sources disagree on shear plane: IOP and ANOW assign parts of TN 1051 to double shear; code calls this single shear. NACA TN 1051 itself (https://ntrs.nasa.gov/citations/19930081668) was too large to read | ICAS eq 5 | matches secondary |
| Boeing, `flexibility.rs` | 2^((t/d)^0.85)/t (1/E + 3/(8Ef)), per plate | Same ("Boeing 2") | IOP eq 7; ANOW | matches secondary |
| Grumman, `flexibility.rs` | (t1+t2)²/(Ef d³) + 3.72 (...) | 3.72 (ICAS eq 3 and ANOW print 3.7) | DIVA eq 2.13; IOP eq 4; KPI | matches secondary |
| Volkersen, `bonded.rs` | closed-form shear lag | Shear-lag equations integrated directly (RK4, unequal adherends, thermal mismatch, 1e-7). The equation is also HS eqs 7-8 | `crates/sf-joints/tests/audit.rs::b1_` | derived: agrees |
| Goland-Reissner k, k', β, γ, shear and peel, `bonded.rs` | u2c = (c/t)√(1.5(1-ν²)P/Et); k = 1/(1+2√2 tanh u2c); β = √(8Gat/Eta); γ = (6Eat/Eta)^¼ | Same | TUT steps (a)-(j) and stress equations | matches secondary |
| Hart-Smith long overlap, `bonded.rs` | P = 2√(τp ta(γe/2+γp)·2C_soft(1+C_soft/C_stiff)) | Same. The form printed in the documents until 2026-12-23 had an extra 2 under the root, √2 too large; the code was right | HS eqs 8, 22, 54-56; `crates/sf-joints/tests/audit.rs::b2_` | matches primary |
| Bond interaction exponents, `bonded.rs` | 2, 2 | Project's own engineering criterion (documented) | joints.md section 5.4 | no source found |
| Fastener interaction default, `fastener.rs` | m = n = 2 | m = n = 2 (TM2012 eqs 3-4). Also (3,2) for AN bolts (eq 5), (2.5,1.5) (STD5020B eqs 20-21), (1.2,2) (eqs 22-23). (1,1) is the project's own conservative choice. The default is not the 5020B criterion for threads in the shear plane | TM2012; STD5020B; `crates/sf-joints/tests/audit.rs::f1_` | matches primary |
| Shear-out angle, `hole.rs` (documentation) | θ = 40° | One web page states 40° for lugs (MECH); no primary source. The test checks the geometry only | Bruhn ch. D1 (not read); `crates/sf-joints/tests/audit.rs::f2_` | no source found |

## sf-laminate

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Hashin matrix compression, `sf-laminate/src/failure.rs` onward | (σ2/2S23)² + [(Yc/2S23)²-1]σ2/Yc + (τ/S)² | Same | LARC Table 1 (1980, plane stress) | matches secondary |
| Hashin other three modes, `failure.rs` onward | fibre tension with α(τ/S)²; fibre compression (σ1/Xc)²; matrix tension quadratic | Same surfaces; LARC writes fibre compression linearly as σ11/Xc (same failure load, different index away from failure) | LARC Table 1 | matches secondary |
| Hashin α default, `failure.rs` | 1.0 | 1 (shear term included) | LARC Table 1 | matches secondary |
| S23 default, `failure.rs` | Yc/2 | Yc/2 is a textbook value (45° fracture plane); 53° gives 0.378 Yc. Hashin not read | LARC eq 10 and text; `crates/sf-laminate/tests/audit.rs::l1_` | matches secondary |
| Tsai-Hill, `failure.rs` | (σ1/X)² - σ1σ2/X² + (σ2/Y)² + (τ/S)², X and Y by stress sign | Same (Azzi-Tsai form) | ROODE eq 9 (OCR partial) | matches secondary |
| Tsai-Wu polynomial, `failure.rs` | F1, F2, F11 = 1/XtXc, F22, F66 = 1/S² | Same tensor form; F12 is an independent test value | ROODE eq 18 ff. | matches secondary |
| Tsai-Wu F12* default, `failure.rs` | -0.5 | F12 = -½√(F11 F22), citing Tsai-Hahn (weak: a commercial web page). Gives the von Mises limit | ABD; `crates/sf-laminate/tests/audit.rs::l2_` | matches secondary |
| Hoffman F12, `failure.rs` | -0.5 F11 | Follows from Hoffman's coefficients with Z = Y | ROODE eqs 11-12 | matches secondary |
| Shear correction, `laminate.rs` (input, 5/6 suggested) | 5/6 | Shear energy of a homogeneous section gives 5/6. An input; no constant in the crate | `crates/sf-laminate/tests/audit.rs::l3_` | derived: agrees |
| Thin-section ILT, `ilt.rs` | 3M/(2t√(RiRo)) | Same (numerator lost in OCR). The limit of the exact curved beam was also derived | TM107623 eq 2; `crates/sf-laminate/tests/audit.rs::l4_` | matches secondary |
| Lekhnitskii curved beam, `ilt.rs` | closed form | Differential equations solved numerically; TM107623 eqs A1-A9, A11 agree | `crates/sf-laminate/tests/audit.rs::l5_`, `crates/sf-laminate/tests/audit.rs::l6_` | derived: agrees |
| Curved-beam β, `ilt.rs` | √(1+Eθ/Er-2ν+Eθ/G) | Compatibility equation solved numerically; TM107623 eq A10 agrees (their νrθ·Eθ/Er is the code's ν) | `crates/sf-laminate/tests/audit.rs::l6_` | derived: agrees |
| ILT/ILS exponents, `ilt.rs` | 2, 2 | Brewer-Lagace quadratic criterion. CMH-17 not read | AIAA98 p. 5; `crates/sf-laminate/tests/audit.rs::l7_` | matches secondary |

## sf-metallic

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Cylinder knock-down, `sf-metallic/src/shell.rs` | 0.901 (axial), 0.731 (bending) | Same | SP8007 eqs 9-10, 14-15, pp.~23-26 | matches primary |
| φ and limit, `shell.rs` | √(R/t)/16, R/t < 1500 | Same | SP8007 eqs 10, 15 | matches primary |
| Classical cylinder stress, `shell.rs` | 1/√(3(1-ν²)) | Same | SP8007 eqs 7-8 | matches primary |
| Batdorf Z, `shell.rs` | b²√(1−ν²)/(R t) | Z = L²√(1−μ²)/rt. The panel use of the arc width b is not from this report | TR874 fig. 3; `crates/sf-metallic/tests/audit.rs::m1_` | matches primary |
| Gerard distorted sections, `crippling.rs` | 0.56, 0.85, ½ | 0.56, 0.85, ½ (TM108399 also tabulates β 0.46-0.56 by stiffener type) | TM108399 eq 13, pp.13-14 | matches secondary |
| Gerard straight unloaded edges, `crippling.rs` | 0.67, 0.40, ½ | Same. The report cuts off at ¾ Fcy; the code's cut-off is a user input | TN3784 eq 71, table 13; `crates/sf-metallic/tests/audit.rs::m2_` | matches primary |
| Gerard two-corner, `crippling.rs` | 3.2, 0.75, ⅓ | Same. TN3784 gives an average β = 3.6 (3.3-4.0 with corner yield ratio), so 3.2 is the lower handbook value | TM108399 eq 15; TN3784 appendix eqs A7-A8, table 14 | matches secondary |
| Needham Ce, `crippling.rs` | 0.316 / 0.342 / 0.366, exp 0.75 | Same | TM108399 eq 10, p.~13; exponent also TN3784 eq 36 | matches secondary |
| Rivet end fixity, `crippling.rs` (doc) | 4 flat head, 3.5 spot weld, 3 brazier, 1 countersunk | Same | TN3785 Table II, p.50 | matches primary |
| von Kármán effective width, `crippling.rs` | C = 1.90; 1.7 | 1.90; 1.7 (Newell) | TM108399 eq 27, p.~18 | matches secondary |
| One-edge-free C, `crippling.rs` | 0.62 | 1/√(2(1+ν)) = 0.620, from the plate solution. Document value only, no constant computed from it | `crates/sf-metallic/tests/audit.rs::m3_` | derived: agrees |
| Winter, `crippling.rs` | (1 − a/λ)/λ, λ = √(σ/σcr), a = 0.22 | Full width only for λ ≤ 0.673. Was **DIFFERS** (the code gave full width up to λ = 1), corrected 2026-12-23 | MDPIM eq 5; `crates/sf-metallic/tests/audit.rs::m4_winter_constant`, `crates/sf-metallic/tests/audit.rs::m4_winter_joins_the_full_width_without_a_step` | matches secondary |
| Koiter, `crippling.rs` | 1.2x^0.4 - 0.65x^0.8 + 0.45x^1.2 | Searched the web, NTRS, the NASA manual, TN 3781 and TN 3784; no source read. No test | Koiter 1943 | no source found |
| Marguerre, `crippling.rs` | (σcr/σ)^⅓ | Same (page image read) | TM833 eq 7.9; `crates/sf-metallic/tests/audit.rs::m6_` | matches primary |
| Shear k, simply supported, `plate.rs` | 5.34 + 4.00(b/a)² | Long strip derived: 5.3363. 5.34 is 0.07 % high and is kept; 5.35 (PolyU, TN3781 table) is 0.26 % high | `crates/sf-metallic/tests/audit.rs::m7_` | derived: agrees |
| Shear k, clamped constant, `plate.rs` | 8.98 | 8.98 (long plate) | TN3781 table (ref. 43) | matches primary |
| Shear k, clamped aspect term, `plate.rs` | 5.60 | Rayleigh-Ritz. It is a fit: −0.4 % for a square, +1.3 % (unconservative) at a/b = 2 | `crates/sf-metallic/tests/audit.rs::m8_` | derived: agrees |
| Bending k, simply supported, `plate.rs` | 23.9 | 23.9 | TN3781 table (NACA TN 1323) | matches primary |
| Bending k, unloaded edges clamped, `plate.rs` | 39.6 | Rayleigh-Ritz gives 39.56 | `crates/sf-metallic/tests/audit.rs::m9_` | derived: agrees |
| Interaction compression + shear, `plate.rs` | Rc + Rs² | Rs² + Rc = 1 | TN3781 Table 5 | matches primary |
| Interaction bending + shear, `plate.rs` | Rb² + Rs² | Rb² + Rs² = 1 | TN3781 Table 5 | matches primary |
| Interaction compression + bending, `plate.rs` | Rb^1.75 | Rb^1.75 + Rc ≤ 1. This is the right attribution, not TN 3781 | TMX73305 section B4.8 eq 13 (also eqs 10, 12); `crates/sf-metallic/tests/audit.rs::m10_` | matches secondary |
| Three-way interaction, `plate.rs` onward | own combination | Project's own choice | none | no source found |
| Section interactions, `strength.rs` | Ra+Rb; Rb²+Rs²; Rt²+Rs² | Point stresses derived; not a section-level proof. TMX73305 section A3.2.1 eq 3 gives Rf² + Rs² = 1 | `crates/sf-metallic/tests/audit.rs::m12_` | derived: agrees |
| Fitting factor 1.15, `strength.rs` (doc) | 1.15 (doc); default factor 1.0, an input | At least 1.15 | CFR 25.625(a) | matches primary |
| Column fixity, `column.rs` (doc) | 1, 4, 2.046, 0.25 | 1, 4, 2.05, 0.25 | TM108399 Fig. 8, p.~15 | matches secondary |
| Johnson-Euler, `column.rs` | Fco - Fco²L'²/(4π²E); transition π√(2E/Fco) | Tangency to the Euler curve derived. TM108399 eq 24 misprints "−" as "=" | TM108399 eqs 24-25; `crates/sf-metallic/tests/audit.rs::m14_` | derived: agrees |
| Flexural-torsional, `column.rs` | standard cubic | Finite-difference solution of the differential equations | `crates/sf-metallic/tests/audit.rs::m15_` | derived: agrees |
| Secant beam-column, `column.rs` | secant amplification | Runge-Kutta integration of the beam equation | `crates/sf-metallic/tests/audit.rs::m16_` | derived: agrees |
| Cozzone, `bending.rs` | Fb = fm + f0(k-1) | Same | TMX73305 section B4.5 eqs 4.5.0-1, -2; `crates/sf-metallic/tests/audit.rs::m17_` | matches secondary |
| Ramberg-Osgood offset, `material.rs` | 0.002 | 0.002 | TN902 eq 21; `crates/sf-metallic/tests/audit.rs::m18_` | matches primary |
| Plastic Poisson ratio, `material.rs` | 0.5 | ½ for isotropic materials | TN3781 text at the ν equation | matches primary |
| Poisson transition, `material.rs` | ν = νp - (νp-νe)Es/E | Same | TN3781 | matches primary |
| η long flange, clamped, `material.rs` | 0.330 + 0.335√(1+3Et/Es) | Same | TN3781 Table 2 | matches primary |
| η long plate, SS, `material.rs` | 0.500 + 0.250√ | Same (OCR partial) | TN3781 Table 2 | matches primary |
| η long plate, clamped, `material.rs` | 0.352 + 0.324√ | Same | TN3781 Table 2 | matches primary |
| η short plate column, `material.rs` | 0.25 + 0.75Et/Es | .250(1 + 3Et/Es). Also derived from deformation theory | TN3781N table 2; `crates/sf-metallic/tests/audit.rs::m19_` | matches primary |
| η square plate column, `material.rs` | 0.114 + 0.886Et/Es | Same | TN3781 Table 2 | matches primary |
| η shear, `material.rs` | 0.83 + 0.17Et/Es | Same | TN3781 Table 2 | matches primary |
| η cylinder compression, `CylinderCompressionSp8007` (added 2026-12-23) | √(EsEt)/E | Same | SP8007 eq 11; `crates/sf-metallic/tests/audit.rs::m19_m20_` | matches primary |
| η cylinder compression, Gerard form, `CylinderCompression` | √(EsEt)/E · √((1-νe²)/(1-ν²)) | SP8007 eq 11 gives √(EsEt)/E only. The Poisson factor is Gerard's (TN 3783 not read). Derived agrees at ν = ½. Kept beside the SP-8007 form | SP8007 eq 11; `crates/sf-metallic/tests/audit.rs::m19_m20_` | **DIFFERS** (from SP-8007) |

## sf-fatigue

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Shape factor Q, `sf-fatigue/src/surface_crack.rs` | 1 + 1.464(a/c)^1.65 | Same | TM85793 eq 2 | matches primary |
| Surface crack M1-M3, g, `surface_crack.rs` | see code | Same, both a/c ranges | TM85793 eqs 16-19, 26-29 | matches primary |
| Surface a/t limit, `surface_crack.rs` | 1.25(a/c+0.6), a/c ≤ 0.2 | Same | TM85793 eq 4 | matches primary |
| Surface finite width, `surface_crack.rs` | sec(πc/2b·√(a/t))^½ | Same (page image read); also TM103591 eq 36 | TM85793 eq 11; `crates/sf-fatigue/tests/audit.rs::audit_t01_surface_crack_finite_width` | matches primary |
| Corner crack M, g1, g2, `surface_crack.rs` | see code | Same | TM85793 eqs 39-43, 47-51 | matches primary |
| Corner finite width, `surface_crack.rs` | 1 - 0.2λ + 9.4λ² - 19.4λ³ + 27.1λ⁴ | Same | TM85793 eq 44 | matches primary |
| Bending multiplier H, `surface_crack.rs` | see code | Same, incl. 0.64 for corner | TM85793 eqs 21-25, 30-36, 46, 52 | matches primary |
| Newman A0-A3, `growth.rs` | (0.825-0.34α+0.05α²)cos^(1/α); 0.415-0.071α | Same | NASGRO eqs 4-7 | matches primary |
| Opening function f, `growth.rs` | max(R, cubic); A0+A1R | Same | NASGRO eq 3 | matches primary |
| NASGRO rate, `growth.rs` | C((1-f)ΔK/(1-R))^n (1-ΔKth/ΔK)^p/(1-Kmax/Kc)^q | Equivalent | NASGRO eq 1 | matches primary |
| Arctan threshold, `growth.rs` | ΔK0 (4/π)atan(1-R)√(a/(a+a0)) | "arctan" rule with 4 and a/(a+a0) legible | NASGRO eq 8 (OCR partial) | matches primary |
| Paris, `growth.rs` | CΔK^m | Same | WCG | matches secondary |
| Walker, `growth.rs` | C(ΔK/(1-R)^(1-γ))^m | Same | WCG | matches secondary |
| Forman, `growth.rs` | CΔK^n/((1-R)Kc - ΔK) | Same | TM103591 eq 48; `crates/sf-fatigue/tests/audit.rs::audit_t02_forman` | matches secondary |
| Wheeler, `growth.rs` | (rp/(a_ol+rp_ol-a))^m | (r_pi/r_max)^k, same meaning | WCG | matches secondary |
| Plastic zone coefficient, `growth.rs` (input) | 1/(2π), 1/(6π) typical | Same. An input only; the full zone is twice this (eq 18) | TM103591 eqs 15, 16; `crates/sf-fatigue/tests/audit.rs::audit_t03_plastic_zone_form` | matches secondary |
| Centre crack Feddersen secant, `sif.rs` | √sec(πl/2) | √sec(πa/W). Also within 0.8 % of an independent strip solution to 2a/W = 0.8 | TM103591 section 3.4.1; `crates/sf-fatigue/tests/audit.rs::audit_t04_secant` | matches secondary |
| Centre crack Tada, `sif.rs` | (1-0.025l²+0.06l⁴)·secant | Independent strip solution: within 0.2 % | `crates/sf-fatigue/tests/audit.rs::audit_t05_tada_centre` | derived: agrees |
| Centre crack Isida, `sif.rs` | 1+0.128l-0.288l²+1.525l³ | Independent strip solution: within 1.2 %, range to 0.7 | `crates/sf-fatigue/tests/audit.rs::audit_t06_isida_centre` | derived: agrees |
| Centre crack Koiter, `sif.rs` | (1-0.5l+0.326l²)/√(1-l) | Same (with l = a/b) | WSIF | matches secondary |
| Centre crack Irwin tangent, `sif.rs` | √(tan x/x) | Against one crack in a strip it reads 5 % low at 2a/W = 0.5 and 14 % low at 0.8 (unconservative). Documented; number unchanged | `crates/sf-fatigue/tests/audit.rs::audit_t07_irwin_tangent` | **derived: DIFFERS** |
| Single edge polynomial, `sif.rs` | 1.122, -0.231, 10.550, -21.710, 30.382 (was 1.12, ..., -21.72, 30.39 until 2026-12-22) | 1.122, -0.231, 10.55, -21.71, 30.382 (WSIF); 1.12, ..., -21.71, 30.38 (KTU) | WSIF; KTU | matches secondary |
| Single edge Tada, `sif.rs` | √(tan x/x) (0.752+2.02l+0.37(1-sin x)³)/cos x | Collocation values: within 0.5 %, exact limits | FETT Table 1; `crates/sf-fatigue/tests/audit.rs::audit_t08_single_edge_tada` | derived: agrees |
| Double edge polynomial, `sif.rs` | (1.122-0.561l-0.205l²+0.471l³-0.190l⁴)/√(1-l) | Collocation values: within 0.5 % | FETT Table 30; `crates/sf-fatigue/tests/audit.rs::audit_t09_double_edge_polynomial` | derived: agrees |
| Double edge tangent, `sif.rs` onward | (1+0.122cos⁴x)√(tan x/x) | Collocation values: reads low, up to 2 % | FETT Table 30; `crates/sf-fatigue/tests/audit.rs::audit_t10_double_edge_tangent` | derived: agrees |
| Bowie fits, `sif.rs` | (0.8733, 0.3245, 0.6762); (0.6866, 0.2772, 0.9439) | Independent solution: within 2.5 % for l/r up to 5; 4 to 5 % low at l/r = 100. Bowie and Grandt not read | `crates/sf-fatigue/tests/audit.rs::audit_t11_bowie_fits`, `crates/sf-fatigue/tests/audit.rs::audit_t11_one_crack_against_second_fit` (TM103591 section 3.4.1 item 4) | derived: agrees |
| Peterson q, `notch.rs` | r/(r+a) | Same | ANOWN; `crates/sf-fatigue/tests/audit.rs::audit_t12_peterson` | matches secondary |
| Neuber q, `notch.rs` | 1/(1+√(ρ/r)) | Kf = 1+(Kt-1)/(1+√(A/ρ)), same form | PNOTCH | matches secondary |
| Kirsch, `notch.rs` | Kt = 3 solution | Same | PNOTCH | matches secondary |
| Inglis, `notch.rs` | 1 + 2a/b | Same | PNOTCH | matches secondary |
| Heywood, `notch.rs` | 2 + (1-d/W)³ | Same | PNOTCH | matches secondary |
| Pilkey polynomial, `notch.rs` | 3.00-3.14x+3.667x²-1.527x³ | Independent strip solution: within 1.2 % to d/W = 0.8; end values 3 and 2. Howland not read | `crates/sf-fatigue/tests/audit.rs::audit_t13_pilkey_polynomial` | derived: agrees |
| Basquin, `stress_life.rs` | Sa = sf(2N)^b | Same | https://en.wikipedia.org/wiki/Fatigue_(material) | matches secondary |
| Goodman, Gerber, Soderberg, `stress_life.rs` | standard lines | Same | INCE eqs 1-3; https://en.wikipedia.org/wiki/Goodman_relation | matches secondary |
| Morrow, `stress_life.rs` | 1 - Sm/sf' | Same | INCE eq 4 | matches secondary |
| SWT, `stress_life.rs` | √(Smax Sa) | Same | INCE eq 6 | matches secondary |
| Walker, `stress_life.rs` | Smax^(1-γ)Sa^γ | Same | INCE eq 5 | matches secondary |
| Miner, `stress_life.rs` onward | Σn/N, failure at 1 | Same | Wikipedia Fatigue (material) | matches secondary |
| Coffin-Manson-Basquin, `strain_life.rs` | (sf/E)(2N)^b + ef(2N)^c | Same | INCE eq 8 | matches secondary |
| Morrow strain form, `strain_life.rs` enum at :225 | ((sf-sm)/E)(2N)^b + ef(2N)^c | Same | INCE eq 9 | matches secondary |
| Modified Morrow (Manson-Halford), `strain_life.rs` | ef((sf-sm)/sf)^(c/b) | Same | INCE eq 10 | matches secondary |
| SWT strain form, `strain_life.rs` | (sf²/E)(2N)^2b + sf ef(2N)^(b+c) | Same | INCE eq 11 | matches secondary |
| Neuber rule, `strain_life.rs` | σε = (Kt S)²/E | Same | INCE13 eq 1 | matches secondary |
| Glinka ESED, `strain_life.rs` onward | σ²/2E + σ/(n'+1)(σ/K')^(1/n') | Integral form ∫σdε matches; closed form is its integration with Ramberg-Osgood | INCE13 eq 3 | matches secondary |
| Cyclic Ramberg-Osgood, `strain_life.rs` | (σ/K')^(1/n') | Same | ARX1806 eq 3; `crates/sf-fatigue/tests/audit.rs::audit_t14_cyclic_ramberg_osgood` | matches secondary |
| ASTM E1049 counting, `spectrum.rs` | §§5.1-5.4.5 procedures | Exact counts of the E1049 examples. The standard itself not read; FourPoint is not an ASTM procedure | FFPACK; `crates/sf-fatigue/tests/audit.rs::audit_t15_rainflow`, `crates/sf-fatigue/tests/audit.rs::audit_t15_range_pair`, `crates/sf-fatigue/tests/audit.rs::audit_t15_level_crossing` | matches secondary |

## sf-panels

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Wrinkling, Hoff-Mautner design, `sf-panels/src/sandwich.rs` | 0.5 | 0.50 recommended from tests | LEY eq 16 discussion, p.~15 | matches secondary |
| Wrinkling, Allen, `sandwich.rs` | 0.78 | Finite-element half-space core: k = 0.794 (νc = 0), 0.780 (νc = 0.3 and 1/3). 0.78 is near the minimum over νc; LEY eq 4 gives 0.794. Allen not read | `crates/sf-panels/tests/audit.rs::p1_` | derived: agrees |
| Wrinkling 0.825, `sandwich.rs` | 0.825, variant named Plantema | D. Williams (1947). The form also divides by (1−νf²)^⅓, which the code omits (conservative) | LEY eq 9; ANSYS eq 5-114 | matches secondary |
| Wrinkling, Hoff-Mautner theory, `sandwich.rs` | 0.91 | 0.910 | LEY eq 8 | matches secondary |
| Honeycomb wrinkling, `sandwich.rs`, form at :354 | 0.82 √(Ec Ef tf/tc) | Same. Not from HEXCEL, whose wrinkling is 0.5(GcEcEf)^⅓ | LEY eqs 11, 17 | matches secondary |
| Honeycomb theoretical, `sandwich.rs` | √(2/3) = 0.816 | 0.816 | ANSYS eq 5-115 | matches secondary |
| Dimpling, `sandwich.rs` | 2.0 E/(1-ν²) (t/s)² | Same, citing FPL-026 (1964). FPL Report 1817 not read. HEXCEL prints it without (1−ν²), 11 % lower at ν = 0.33 | CR1457 eq 2.1-3; VAC eq 19 | matches secondary |
| Core shear exponent, `sandwich.rs` | 2 | HEXCEL gives no interaction. The test shows only direction independence when Fx = Fy. A maximum-stress check for orthotropic cores is less conservative than p = 2 | `crates/sf-panels/tests/audit.rs::p2_` | no source found |
| Sandwich stiffness, `sandwich.rs` onward | parallel-axis, d = c+(t1+t2)/2 | Section integration and shear energy. S = Gc d²/c assumes thin faces | `crates/sf-panels/tests/audit.rs::p3_` | derived: agrees |
| Lekhnitskii Kt, `notched.rs` | 1+√(2(√(Ex/Ey)-ν)+Ex/Gxy) | Equivalent compliance form | MDPI eq 2 | matches secondary |
| Konish-Whitney, `notched.rs` | 1+ρ²/2+3ρ⁴/2-(Kt-3)/2(5ρ⁶-7ρ⁸) | Same | MDPI eq 1 | matches secondary |
| Point stress, hole, `notched.rs` | 2/(2+ξ²+3ξ⁴-(Kt-3)(5ξ⁶-7ξ⁸)) | Direct evaluation of MDPI eq 1 (algebra checked here) | MDPI eq 1; Whitney & Nuismer 1974 not read | matches secondary |
| Average stress, hole, `notched.rs` | 2(1-ξ)/(2-ξ²-ξ⁴+(Kt-3)(ξ⁶-ξ⁸)) | Direct integration of MDPI eq 1 (algebra checked here) | same | matches secondary |
| Heywood width factor, `notched.rs` | (2+(1-D/W)³)/(3(1-D/W)) | Same (given as its inverse) | MDPI eq 3; PNOTCH | matches secondary |
| Feddersen secant, `notched.rs` | √sec(πc/W) | S√(πc·sec(πc/W)); collocation within 0.9 % to 2c/W = 0.8. Feddersen not read | TND8244 eq A9; `crates/sf-panels/tests/audit.rs::p4_` | matches secondary |
| Crack point and average, `notched.rs, :246` | √(1-ξ²); √((1-ξ)/(1+ξ)) | Same | MDPI eqs 6-7 | matches secondary |
| d0, a0 typical values (docs/theory/panels.md) | user input; no constant in the code | d0 = 1.02 mm, a0 = 3.81 mm, T300/5208 [0/±45]s, quoting Whitney-Nuismer | CR3784 | matches secondary |
| Peterson/Howland fit, `tests/notched.rs` (test only) | polynomial cross-check | 3 − 3.14x + 3.667x² − 1.527x³. Fit within 0.9 %; Heywood 2.3 % low at D/W = 0.5 | ROARK case 2a; `crates/sf-panels/tests/audit.rs::p6_` | matches secondary |
| Long orthotropic plate, `plate.rs` | 2π²/b²(√(D11D22)+D12+2D66) | Finite differences across the width. Leissa not read | `crates/sf-panels/tests/audit.rs::p7_` | derived: agrees |
| Anisotropy γ, δ, `plate.rs` | D16/(D11³D22)^¼; D26/(D11D22³)^¼ | Same | TP3568 eqs 3-4 | matches primary |
| Anisotropy threshold, `plate.rs` | 0.1 | Project's own choice; no threshold found in TP3568 | TP3568 | no source found |
| Test value 9.34 (and 9.325), `tests/plate.rs` | square SS shear | Ritz gives 9.3245: 9.325 is right, 9.34 is 0.17 % high | `crates/sf-panels/tests/audit.rs::p9_` | derived: agrees |
| Test value 5.35, `tests/plate.rs` | long SS shear | 5.35 | TN3781 table | matches primary |
| Value 6.97, `tests/plate.rs` | clamped unloaded edges, compression | 6.98 (third-digit difference, inside test tolerance) | TN3781 table (ref. 29) | **DIFFERS** (6.97 vs 6.98, test only) |
| Test value 10.07, `tests/plate.rs` | square clamped, compression | Ritz with beam functions gives 10.074 | `crates/sf-panels/tests/audit.rs::p10_` | derived: agrees |

## sf-mesh

Audited 2026-12-23. Pinned on hand-worked shapes in `sf-mesh/tests/audit.rs`.
AUTO is the GEOMCHECK page of the Autodesk Nastran 2022 reference,
https://help.autodesk.com/cloudhelp/2022/DEU/NSTRN-Reference/files/GUID-69125711-AB89-4A46-8FA9-B7DB2C856A13.htm ;
VERD is the Verdict library manual, Sandia SAND2007-1751, https://www.osti.gov/servlets/purl/901967 .
Verdict credits J. Robinson (1987) for these measures; his papers were not read.

| Item | In FEMOS | Source read | Verdict |
|---|---|---|---|
| Quadrilateral aspect ratio | longer / shorter midline | VERD section 5.9, "maximum edge ratio" | `matches secondary` |
| Quadrilateral skew | 90 minus the acute angle between the midlines, degrees | AUTO, Q4_SKEW: midline angle minus 90 | `matches secondary` (same size). VERD section 5.20 reports the cosine of the midline angle |
| Quadrilateral taper | largest deviation of the four diagonal-triangle areas from their mean, over the mean | AUTO, Q4_TAPER: corner triangle area over half the face area, minus one, largest of four | `matches secondary` for a flat convex face. A concave face differs (a dart gives 1 here). VERD section 5.22 is another measure |

## Reference values of the benchmarks

Not used in any calculation of the program: the closed-form side of some solver
benchmarks. Audited 2026-12-23 by solving the governing equation numerically,
without the formula, in `sf-solve/tests/audit_reference.rs`. The books usually
cited for them (Timoshenko and Gere; Bisshopp and Drucker 1945; Carslaw and
Jaeger; Blevins) were not read.

| Item | Value | Re-derived by | Verdict |
|---|---|---|---|
| Shear-flexible column, P = P_E/(1 + P_E/(kGA)), k = 5/6 | 673.6 kN in the benchmark | shooting on the column equations with the shear force normal to the deflected axis | `derived: agrees`. This is Engesser's form; Haringx's gives 674.0 kN |
| Elastica of an end-loaded cantilever, PL²/EI = 1 and 3 | 0.30172, 0.05643; 0.60325, 0.25442 | shooting on the elastica equation | `derived: agrees` (within 4e-6) |
| Transient conduction in a slab | insulated face 9.0343, 31.3290 | Crank-Nicolson with Richardson extrapolation | `derived: agrees` (within 2e-5) |
| Pinned beam, f1 = (π/(2L²))√(EI/(ρA)) | 23.4533 Hz | shooting on the beam equation | `derived: agrees` |
| Pinned beam under a tension equal to its Euler load | f1 √2 = 33.1680 Hz | the same with the tension term | `derived: agrees` |
| Lateral-torsional buckling of a narrow cantilever | 4.013 √(E Iz G J)/L² (end load at the centroid); π √(E Iz G J)/(2L) (end moment) | shooting on the twist equation, no warping | `derived: agrees` (4.0126; π/2) |

## Differences

Ordered by effect on a margin.

Fixed on 2026-12-22 (commit "Fix Huth exponent for bolted metallic joints (2/3), edge-crack polynomial;
source status in theory notes"):

1. **Huth bolted metallic exponent** (`sf-joints/src/flexibility.rs`): the code had `a = 0.4`; it is now
   `a = 2/3`. For t1 = t2 = 2, d = 4.8 the compliance is about 21 % lower than before, so margins worked
   with a build older than this fix should be re-run. All three sources are secondary; confirm against
   ASTM STP 927 if a copy is available.
2. **Single edge crack polynomial** (`sf-fatigue/src/sif.rs`): now `1.122, -0.231, 10.55, -21.71, 30.382`.
   The effect on K was below 0.1 %.

Fixed on 2026-12-23:

3. **Winter effective width** (`sf-metallic/src/crippling.rs`): the full width was given up to
   λ = 1; it now ends at λ = 0.673. The old values were unconservative.
4. **Hart-Smith long-overlap formula in the documents**: it had an extra 2 under the root (√2 too
   large). The code was right.
5. **Cylinder compression plasticity** (`sf-metallic/src/material.rs`): the SP-8007 form was added
   beside Gerard's form.

Still different, no change planned:

6. **Irwin tangent** (`sf-fatigue/src/sif.rs`): unconservative for one crack in a strip.
7. **`CylinderCompression`**: up to 10 % above SP-8007 eq 11 at an elastic Poisson ratio of 0.3.
8. **Shear k 5.34** (`sf-metallic/src/plate.rs`): 0.07 % above the derived 5.3363.
9. **6.97** (`sf-panels/tests/plate.rs`): a test value only.

Attributions corrected (no numbers change); the source comments in the crates now carry them:

- `sf-metallic` `PlateInteraction`: the 1.75 bending exponent is TMX73305, not NACA TN 3781.
- `sf-panels` `SolidWrinkling::Plantema`: 0.825 is by Williams.
- `sf-panels` `dimpling`: CR1457 and FPL-026; FPL Report 1817 is not cited.

## Highest-value items still unverified

These have no source read:

- Koiter effective width.
- Core shear interaction exponent.
- The 40° shear-out angle (one web page only).
- Own choices: bond interaction exponents, three-way plate interaction, anisotropy threshold.
