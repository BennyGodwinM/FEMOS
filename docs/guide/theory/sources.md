---
title: Sources and their status
parent: Theory manual
nav_order: 9
---

<!-- Copied from docs/theory/SOURCES.md; edit that file, then copy again. -->

# Sources for empirical formulas and constants

Audit date: 2026-12-22. Paths are relative to `crates/`.

## How to read the verdicts

| Verdict | Meaning |
|---|---|
| `matches primary` | The equation was read in the originating report or the governing design document. |
| `matches secondary` | The equation was read in a later work that quotes the original. |
| `DIFFERS` | The source read gives another value. Both values are shown. |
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

## sf-joints

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Huth form, `sf-joints/src/flexibility.rs:218` | ((t1+t2)/2d)^a (b/n)[1/t1E1 + 1/nt2E2 + 1/2t1Ef + 1/2nt2Ef] | Same. ANOW notes that the ASTM print has 1/(n t1 Ef) in the third term | DIVA eq 2.14; IOP eq 2; ANOW | matches secondary |
| Huth bolted metallic (default), `flexibility.rs:56` | **a = 0.4**, b = 3.0 | **a = 2/3**, b = 3.0 | DIVA Table 2.1, p.~12; IOP Table 1; ANOW | **DIFFERS** (a) |
| Huth riveted metallic, `flexibility.rs:59` | a = 0.4, b = 2.2 | a = 2/5, b = 2.2 | DIVA Table 2.1; IOP Table 1 | matches secondary |
| Huth bolted composite, `flexibility.rs:62` | a = 2/3, b = 4.2 | a = 2/3, b = 4.2 | same | matches secondary |
| Swift (Douglas), `flexibility.rs:82` | 5/(dEf) + 0.8(1/t1E1 + 1/t2E2) | A = 5, B = 0.8 | IOP eq 5; ICAS eq 2 | matches secondary |
| Tate-Rosenfeld, `flexibility.rs:98-99` (terms near :247) | bearing terms + 32/9 (1+ν) shear + 8/5 cubic bending, over Ef π d² or d⁴ | Same. Sources disagree on shear plane: IOP and ANOW assign parts of TN 1051 to double shear; code calls this single shear. NACA TN 1051 itself (https://ntrs.nasa.gov/citations/19930081668) was too large to read | ICAS eq 5 | matches secondary |
| Boeing, `flexibility.rs:119-120` | 2^((t/d)^0.85)/t (1/E + 3/(8Ef)), per plate | Same ("Boeing 2") | IOP eq 7; ANOW | matches secondary |
| Grumman, `flexibility.rs:138` | (t1+t2)²/(Ef d³) + 3.72 (...) | 3.72 (ICAS eq 3 and ANOW print 3.7) | DIVA eq 2.13; IOP eq 4; KPI | matches secondary |
| Volkersen, `bonded.rs:105` | closed-form shear lag | not compared | HS appendix eqs A.1-A.15 to check | no source found |
| Goland-Reissner k, k', β, γ, shear and peel, `bonded.rs:214-270` | u2c = (c/t)√(1.5(1-ν²)P/Et); k = 1/(1+2√2 tanh u2c); β = √(8Gat/Eta); γ = (6Eat/Eta)^¼ | Same | TUT steps (a)-(j) and stress equations | matches secondary |
| Hart-Smith long overlap, `bonded.rs:351` | P = 2√(2τp ta(γe/2+γp)·2C_soft(1+C_soft/C_stiff)) | Method found; coefficients illegible in the scan | HS eqs 18-22, 55, pp.~10-19 to check in print | no source found |
| Bond interaction exponents, `bonded.rs:468-469` | 2, 2 | Project's own engineering criterion | none | no source found |
| Fastener interaction default, `fastener.rs:35-36` | m = n = 2; docs `fastener.rs:10-11` list (1,1), (2.5,1.5), (1.2,2) | not checked | NASA-STD-5020; Bruhn ch. D1; MIL-HDBK-5 | no source found |
| Shear-out angle, `hole.rs:89` (documentation) | θ = 40° | not checked | Bruhn ch. D1 | no source found |

## sf-laminate

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Hashin matrix compression, `sf-laminate/src/failure.rs:330` onward | (σ2/2S23)² + [(Yc/2S23)²-1]σ2/Yc + (τ/S)² | Same | LARC Table 1 (1980, plane stress) | matches secondary |
| Hashin other three modes, `failure.rs:330` onward | fibre tension with α(τ/S)²; fibre compression (σ1/Xc)²; matrix tension quadratic | Same surfaces; LARC writes fibre compression linearly as σ11/Xc (same failure load, different index away from failure) | LARC Table 1 | matches secondary |
| Hashin α default, `failure.rs:73` | 1.0 | 1 (shear term included) | LARC Table 1 | matches secondary |
| S23 default, `failure.rs:236` | Yc/2 | No source read gives this as the recommended default | Hashin, J. Appl. Mech. 47 (1980); LARC fracture-plane discussion | no source found |
| Tsai-Hill, `failure.rs:283` | (σ1/X)² - σ1σ2/X² + (σ2/Y)² + (τ/S)², X and Y by stress sign | Same (Azzi-Tsai form) | ROODE eq 9 (OCR partial) | matches secondary |
| Tsai-Wu polynomial, `failure.rs:297` | F1, F2, F11 = 1/XtXc, F22, F66 = 1/S² | Same tensor form; F12 is an independent test value | ROODE eq 18 ff. | matches secondary |
| Tsai-Wu F12* default, `failure.rs:72` | -0.5 | Not given by any source read | Tsai & Wu 1971; Tsai & Hahn 1980 | no source found |
| Hoffman F12, `failure.rs:301` | -0.5 F11 | Follows from Hoffman's coefficients with Z = Y | ROODE eqs 11-12 | matches secondary |
| Shear correction, `laminate.rs:259` (input, 5/6 suggested) | 5/6 | not checked | Reissner 1945 | no source found |
| Thin-section ILT, `ilt.rs:101` | 3M/(2t√(RiRo)) | Denominator 2wt√(ri ro) legible; numerator lost in OCR | Jackson & Martin, NASA TM-107623 eq 2, https://ntrs.nasa.gov/api/citations/19920020150/downloads/19920020150.pdf | no source found |
| Lekhnitskii curved beam, `ilt.rs:145` | closed form | not compared term by term | Jackson & Martin appendices; Lekhnitskii, *Anisotropic Plates* | no source found |
| Curved-beam β, `ilt.rs:233` | √(1+Eθ/Er-2ν+Eθ/G) | not checked | Lekhnitskii | no source found |
| ILT/ILS exponents, `ilt.rs:283` | 2, 2 | not checked | CMH-17 Vol. 3 | no source found |

## sf-metallic

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Cylinder knock-down, `sf-metallic/src/shell.rs:35-36` | 0.901 (axial), 0.731 (bending) | Same | SP8007 eqs 9-10, 14-15, pp.~23-26 | matches primary |
| φ and limit, `shell.rs:27-28` | √(R/t)/16, R/t < 1500 | Same | SP8007 eqs 10, 15 | matches primary |
| Classical cylinder stress, `shell.rs:68` | 1/√(3(1-ν²)) | Same | SP8007 eqs 7-8 | matches primary |
| Batdorf Z, `shell.rs:106` | definition | not checked | NACA TR 874 | no source found |
| Gerard distorted sections, `crippling.rs:24` | 0.56, 0.85, ½ | 0.56, 0.85, ½ (TM108399 also tabulates β 0.46-0.56 by stiffener type) | TM108399 eq 13, pp.13-14 | matches secondary |
| Gerard straight unloaded edges, `crippling.rs:34` | 0.67, 0.40, ½ | Equation text lost in OCR | TM108399 eq 14; TN3784 | no source found |
| Gerard two-corner, `crippling.rs:43-44` | 3.2, 0.75, ⅓ | Same. TN3784 gives an average β = 3.6 (3.3-4.0 with corner yield ratio), so 3.2 is the lower handbook value | TM108399 eq 15; TN3784 appendix eqs A7-A8, table 14 | matches secondary |
| Needham Ce, `crippling.rs:130-133` | 0.316 / 0.342 / 0.366, exp 0.75 | Same | TM108399 eq 10, p.~13; exponent also TN3784 eq 36 | matches secondary |
| Rivet end fixity, `crippling.rs:204` (doc) | 4 flat head, 3.5 spot weld, 3 brazier, 1 countersunk | Same | TN3785 Table II, p.50 | matches primary |
| von Kármán effective width, `crippling.rs:244-245` | C = 1.90; 1.7 | 1.90; 1.7 (Newell) | TM108399 eq 27, p.~18 | matches secondary |
| One-edge-free C, `crippling.rs:246` | 0.62 | not found | NACA TN 684; Bruhn ch. C7 | no source found |
| Winter, `crippling.rs:250` | a = 0.22 | not found | Winter 1947; AISI S100 | no source found |
| Koiter, `crippling.rs:297` | 1.2x^0.4 - 0.65x^0.8 + 0.45x^1.2 | not found | Koiter 1943 | no source found |
| Marguerre, `crippling.rs:291` | (σcr/σ)^⅓ | not found | Marguerre 1937, NACA TM 833 | no source found |
| Shear k, simply supported, `plate.rs:175` | 5.34 + 4.00(b/a)² | 5.35 + 4(b/a)² (PolyU); long plate 5.35 (TN3781 table, from NACA TN 1222). 5.34 is the Timoshenko rounding, not read here | https://www.polyu.edu.hk/aae/AAEVirtualLab/modules/panel-buckling/plates.html; TN3781 | **DIFFERS** (5.34 vs 5.35, rounding) |
| Shear k, clamped constant, `plate.rs:183` | 8.98 | 8.98 (long plate) | TN3781 table (ref. 43) | matches primary |
| Shear k, clamped aspect term, `plate.rs:184` | 5.60 | not found | Budiansky & Connor, NACA TN 1559; Timoshenko & Gere ch. 9 | no source found |
| Bending k, simply supported, `plate.rs:202` | 23.9 | 23.9 | TN3781 table (NACA TN 1323) | matches primary |
| Bending k, unloaded edges clamped, `plate.rs:204` | 39.6 | Not found (TN3781 gives 41.8 for all edges clamped, a different case) | Timoshenko & Gere ch. 9 | no source found |
| Interaction compression + shear, `plate.rs:302-304` | Rc + Rs² | Rs² + Rc = 1 | TN3781 Table 5 | matches primary |
| Interaction bending + shear, `plate.rs:313` | Rb² + Rs² | Rb² + Rs² = 1 | TN3781 Table 5 | matches primary |
| Interaction compression + bending, `plate.rs:303` | Rb^1.75 | TN3781 Table 5 gives no equation. Weaver & Nemeth use Rx + Rb² (https://ntrs.nasa.gov/api/citations/20080015745/downloads/20080015745.pdf eq 3); 1.75 is more conservative. The doc attribution to TN 3781 is wrong | Bruhn ch. C5 | no source found |
| Three-way interaction, `plate.rs:289` onward | own combination | none | none | no source found |
| Section interactions, `strength.rs:217-229` | Ra+Rb; Rb²+Rs²; Rt²+Rs² | not checked for sections | Bruhn ch. C4 | no source found |
| Fitting factor 1.15, `strength.rs:107` (doc) | 1.15 | not checked | 14 CFR 25.625 | no source found |
| Column fixity, `column.rs:11` (doc) | 1, 4, 2.046, 0.25 | 1, 4, 2.05, 0.25 | TM108399 Fig. 8, p.~15 | matches secondary |
| Johnson-Euler, `column.rs:59-61` | Fco - Fco²L'²/(4π²E); transition π√(2E/Fco) | Transition √(2Ec/Fcs) legible (π lost); parabola is an image | TM108399 eqs 24-25 (OCR partial) | no source found |
| Flexural-torsional, `column.rs:139-159` | standard cubic | not checked | Timoshenko & Gere ch. 5 | no source found |
| Secant beam-column, `column.rs:218-230` | secant amplification | not checked | Bruhn ch. A5 | no source found |
| Cozzone, `bending.rs:125` | Fb = fm + f0(k-1) | not checked | Cozzone, J. Aero. Sci. 10 (1943); Bruhn ch. C3 | no source found |
| Ramberg-Osgood offset, `material.rs:47` | 0.002 | not checked | NACA TN 902 | no source found |
| Plastic Poisson ratio, `material.rs:292` | 0.5 | ½ for isotropic materials | TN3781 text at the ν equation | matches primary |
| Poisson transition, `material.rs:177` | ν = νp - (νp-νe)Es/E | Same | TN3781 | matches primary |
| η long flange, clamped, `material.rs:312` | 0.330 + 0.335√(1+3Et/Es) | Same | TN3781 Table 2 | matches primary |
| η long plate, SS, `material.rs:313` | 0.500 + 0.250√ | Same (OCR partial) | TN3781 Table 2 | matches primary |
| η long plate, clamped, `material.rs:314` | 0.352 + 0.324√ | Same | TN3781 Table 2 | matches primary |
| η short plate column, `material.rs:315` | 0.25 + 0.75Et/Es | OCR reads ambiguously ("0.291 + 3Et/Es") | TN3781 Table 2; check in print | no source found |
| η square plate column, `material.rs:316` | 0.114 + 0.886Et/Es | Same | TN3781 Table 2 | matches primary |
| η shear, `material.rs:317` | 0.83 + 0.17Et/Es | Same | TN3781 Table 2 | matches primary |
| η cylinder compression, `material.rs:318` | √(EsEt)/E · √((1-νe²)/(1-ν²)) | Symbols lost in OCR | SP8007 eq 11; TN3783 | no source found |

## sf-fatigue

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Shape factor Q, `sf-fatigue/src/surface_crack.rs:70` | 1 + 1.464(a/c)^1.65 | Same | TM85793 eq 2 | matches primary |
| Surface crack M1-M3, g, `surface_crack.rs:129-139` | see code | Same, both a/c ranges | TM85793 eqs 16-19, 26-29 | matches primary |
| Surface a/t limit, `surface_crack.rs:120` | 1.25(a/c+0.6), a/c ≤ 0.2 | Same | TM85793 eq 4 | matches primary |
| Surface finite width, `surface_crack.rs:141` | sec(πc/2b·√(a/t))^½ | Eq 11 illegible; hole form eq 62 has the same structure | TM85793 eq 11; check in print | no source found |
| Corner crack M, g1, g2, `surface_crack.rs:171-183` | see code | Same | TM85793 eqs 39-43, 47-51 | matches primary |
| Corner finite width, `surface_crack.rs:186` | 1 - 0.2λ + 9.4λ² - 19.4λ³ + 27.1λ⁴ | Same | TM85793 eq 44 | matches primary |
| Bending multiplier H, `surface_crack.rs:86-99` | see code | Same, incl. 0.64 for corner | TM85793 eqs 21-25, 30-36, 46, 52 | matches primary |
| Newman A0-A3, `growth.rs:53-56` | (0.825-0.34α+0.05α²)cos^(1/α); 0.415-0.071α | Same | NASGRO eqs 4-7 | matches primary |
| Opening function f, `growth.rs:74-76` | max(R, cubic); A0+A1R | Same | NASGRO eq 3 | matches primary |
| NASGRO rate, `growth.rs:283-284` | C((1-f)ΔK/(1-R))^n (1-ΔKth/ΔK)^p/(1-Kmax/Kc)^q | Equivalent | NASGRO eq 1 | matches primary |
| Arctan threshold, `growth.rs:276` | ΔK0 (4/π)atan(1-R)√(a/(a+a0)) | "arctan" rule with 4 and a/(a+a0) legible | NASGRO eq 8 (OCR partial) | matches primary |
| Paris, `growth.rs:245` | CΔK^m | Same | WCG | matches secondary |
| Walker, `growth.rs:247-249` | C(ΔK/(1-R)^(1-γ))^m | Same | WCG | matches secondary |
| Forman, `growth.rs:251` | CΔK^n/((1-R)Kc - ΔK) | Page layout garbled | Forman et al., J. Basic Eng. 89 (1967) | no source found |
| Wheeler, `growth.rs:470` | (rp/(a_ol+rp_ol-a))^m | (r_pi/r_max)^k, same meaning | WCG | matches secondary |
| Plastic zone coefficient, `growth.rs:466` (input) | 1/(2π), 1/(6π) typical | not checked | Irwin 1960 | no source found |
| Centre crack Feddersen secant, `sif.rs:67` | √sec(πl/2) | not read | Feddersen, ASTM STP 410 (1967) | no source found |
| Centre crack Tada, `sif.rs:70` | (1-0.025l²+0.06l⁴)·secant | not read | Tada, Paris & Irwin handbook | no source found |
| Centre crack Isida, `sif.rs:73` | 1+0.128l-0.288l²+1.525l³ | not read | Isida 1973; Tada handbook | no source found |
| Centre crack Koiter, `sif.rs:75` | (1-0.5l+0.326l²)/√(1-l) | Same (with l = a/b) | WSIF | matches secondary |
| Centre crack Irwin tangent, `sif.rs:76` | √(tan x/x) | not read | Irwin 1957 | no source found |
| Single edge polynomial, `sif.rs:93` | **1.12**, -0.231, 10.55, **-21.72**, **30.39** | **1.122**, -0.231, 10.55, **-21.71**, **30.382** (WSIF); 1.12, ..., -21.71, 30.38 (KTU) | WSIF; KTU | **DIFFERS** (rounding) |
| Single edge Tada, `sif.rs:97` | (0.752+2.02l+0.37(1-sin x)³)/cos x | not read | Tada handbook | no source found |
| Double edge polynomial, `sif.rs:109` | (1.122-0.561l-0.205l²+0.471l³-0.190l⁴)/√(1-l) | not read | Tada handbook | no source found |
| Double edge tangent, `sif.rs:112` onward | (1+0.122cos⁴x)√(tan x/x) | not read | Tada handbook | no source found |
| Bowie fits, `sif.rs:126-127` | (0.8733, 0.3245, 0.6762); (0.6866, 0.2772, 0.9439) | not found | Bowie 1956; Grandt, Int. J. Fracture 11 (1975) | no source found |
| Peterson q, `notch.rs:10` | r/(r+a) | not read | Peterson 1959 | no source found |
| Neuber q, `notch.rs:38` | 1/(1+√(ρ/r)) | Kf = 1+(Kt-1)/(1+√(A/ρ)), same form | PNOTCH | matches secondary |
| Kirsch, `notch.rs:60` | Kt = 3 solution | Same | PNOTCH | matches secondary |
| Inglis, `notch.rs:72` | 1 + 2a/b | Same | PNOTCH | matches secondary |
| Heywood, `notch.rs:110` | 2 + (1-d/W)³ | Same | PNOTCH | matches secondary |
| Pilkey polynomial, `notch.rs:111` | 3.00-3.14x+3.667x²-1.527x³ | not found | Pilkey, *Peterson's Stress Concentration Factors* | no source found |
| Basquin, `stress_life.rs:177` | Sa = sf(2N)^b | Same | https://en.wikipedia.org/wiki/Fatigue_(material) | matches secondary |
| Goodman, Gerber, Soderberg, `stress_life.rs:282-284` | standard lines | Same | INCE eqs 1-3; https://en.wikipedia.org/wiki/Goodman_relation | matches secondary |
| Morrow, `stress_life.rs:285` | 1 - Sm/sf' | Same | INCE eq 4 | matches secondary |
| SWT, `stress_life.rs:286` | √(Smax Sa) | Same | INCE eq 6 | matches secondary |
| Walker, `stress_life.rs:295` | Smax^(1-γ)Sa^γ | Same | INCE eq 5 | matches secondary |
| Miner, `stress_life.rs:330` onward | Σn/N, failure at 1 | Same | Wikipedia Fatigue (material) | matches secondary |
| Coffin-Manson-Basquin, `strain_life.rs:261-262` | (sf/E)(2N)^b + ef(2N)^c | Same | INCE eq 8 | matches secondary |
| Morrow strain form, `strain_life.rs` enum at :225 | ((sf-sm)/E)(2N)^b + ef(2N)^c | Same | INCE eq 9 | matches secondary |
| Modified Morrow (Manson-Halford), `strain_life.rs:318` | ef((sf-sm)/sf)^(c/b) | Same | INCE eq 10 | matches secondary |
| SWT strain form, `strain_life.rs:326-327` | (sf²/E)(2N)^2b + sf ef(2N)^(b+c) | Same | INCE eq 11 | matches secondary |
| Neuber rule, `strain_life.rs:92` | σε = (Kt S)²/E | Same | INCE13 eq 1 | matches secondary |
| Glinka ESED, `strain_life.rs:93` onward | σ²/2E + σ/(n'+1)(σ/K')^(1/n') | Integral form ∫σdε matches; closed form is its integration with Ramberg-Osgood | INCE13 eq 3 | matches secondary |
| Cyclic Ramberg-Osgood, `strain_life.rs:53` | (σ/K')^(1/n') | not read in a source | Dowling ch. 12 | no source found |
| ASTM E1049 counting, `spectrum.rs:136-290` | §§5.1-5.4.5 procedures | standard not read (paywalled) | ASTM E1049-85 | no source found |

## sf-panels

| Item (file:line) | Code | Source | Citation | Verdict |
|---|---|---|---|---|
| Wrinkling, Hoff-Mautner design, `sf-panels/src/sandwich.rs:266` | 0.5 | 0.50 recommended from tests | LEY eq 16 discussion, p.~15 | matches secondary |
| Wrinkling, Allen, `sandwich.rs:267` | 0.78 | not found (LEY lists 0.76-0.96) | Allen 1969 | no source found |
| Wrinkling 0.825, `sandwich.rs:268` | 0.825, attributed to Plantema | 0.825 theoretical; LEY attributes it to Williams, not Plantema | ANSYS eq 5-114; LEY eq 9 | matches secondary (attribution unverified) |
| Wrinkling, Hoff-Mautner theory, `sandwich.rs:269` | 0.91 | 0.910 | LEY eq 8 | matches secondary |
| Honeycomb wrinkling, `sandwich.rs:292`, form at :354 | 0.82 √(Ec Ef tf/tc) | Same | LEY eqs 11, 17 | matches secondary |
| Honeycomb theoretical, `sandwich.rs:293` | √(2/3) = 0.816 | 0.816 | ANSYS eq 5-115 | matches secondary |
| Dimpling, `sandwich.rs:360` | 2.0 E/(1-ν²) (t/s)² | Same. The Norris / FPL 1817 attribution in the comment was not verified | VAC eq 19 (cites Collier, p.241) | matches secondary |
| Core shear exponent, `sandwich.rs:432` | 2 | not found | HexWeb sandwich design guide | no source found |
| Sandwich stiffness, `sandwich.rs:127` onward | parallel-axis, d = c+(t1+t2)/2 | not compared | Allen 1969 | no source found |
| Lekhnitskii Kt, `notched.rs:55` | 1+√(2(√(Ex/Ey)-ν)+Ex/Gxy) | Equivalent compliance form | MDPI eq 2 | matches secondary |
| Konish-Whitney, `notched.rs:73` | 1+ρ²/2+3ρ⁴/2-(Kt-3)/2(5ρ⁶-7ρ⁸) | Same | MDPI eq 1 | matches secondary |
| Point stress, hole, `notched.rs:161` | 2/(2+ξ²+3ξ⁴-(Kt-3)(5ξ⁶-7ξ⁸)) | Direct evaluation of MDPI eq 1 (algebra checked here) | MDPI eq 1; Whitney & Nuismer 1974 not read | matches secondary |
| Average stress, hole, `notched.rs:179` | 2(1-ξ)/(2-ξ²-ξ⁴+(Kt-3)(ξ⁶-ξ⁸)) | Direct integration of MDPI eq 1 (algebra checked here) | same | matches secondary |
| Heywood width factor, `notched.rs:97` | (2+(1-D/W)³)/(3(1-D/W)) | Same (given as its inverse) | MDPI eq 3; PNOTCH | matches secondary |
| Feddersen secant, `notched.rs:214` | √sec(πc/W) | not read | Feddersen 1967 | no source found |
| Crack point and average, `notched.rs:231, :246` | √(1-ξ²); √((1-ξ)/(1+ξ)) | Same | MDPI eqs 6-7 | matches secondary |
| d0, a0 typical values (docs/theory/panels.md) | user input; "1 mm / 4 mm" quoted in docs | not checked | Nuismer & Whitney, ASTM STP 593 | no source found |
| Peterson/Howland fit, `tests/notched.rs:193` (test only) | polynomial cross-check | not found | Peterson | no source found |
| Long orthotropic plate, `plate.rs:247` | 2π²/b²(√(D11D22)+D12+2D66) | not read | Leissa, AFWAL-TR-85-3069 | no source found |
| Anisotropy γ, δ, `plate.rs:311-312` | D16/(D11³D22)^¼; D26/(D11D22³)^¼ | Same | TP3568 eqs 3-4 | matches primary |
| Anisotropy threshold, `plate.rs:302` | 0.1 | project's own choice | none | no source found |
| Test value 9.34 (and 9.325), `tests/plate.rs:106` | square SS shear | not read (PolyU's 5.35+4 gives 9.35) | Timoshenko & Gere | no source found |
| Test value 5.35, `tests/plate.rs:113` | long SS shear | 5.35 | TN3781 table | matches primary |
| Value 6.97, `tests/plate.rs:195` | clamped unloaded edges, compression | 6.98 (third-digit difference, inside test tolerance) | TN3781 table (ref. 29) | **DIFFERS** (6.97 vs 6.98, test only) |
| Test value 10.07, `tests/plate.rs:237` | square clamped, compression | not found | Levy 1942 | no source found |

## Differences to fix

Ordered by effect on a margin. Fixes are not applied here.

1. **Huth bolted metallic exponent** (fixed on 2026-12-22) (`sf-joints/src/flexibility.rs:56`): change
   `a: 0.4` to `a: 2.0 / 3.0`. For t1 = t2 = 2, d = 4.8 the compliance falls by
   about 21 %, so joints become stiffer and the end fasteners of a multi-row
   joint pick up more load. The present value can be unconservative for
   fastener margins. Also update `docs/theory/joints.md` line 29 (2/5 to 2/3),
   the hand value at line 65 (3.896e-5) and any test that pins it. Since this is
   the default method, re-run every joint example. All three sources are
   secondary; confirm against ASTM STP 927 if a copy is available.
2. **Single edge crack polynomial** (fixed on 2026-12-22) (`sf-fatigue/src/sif.rs:93` and doc at :30):
   sources give -21.71 and 30.38 (30.382); code has -21.72 and 30.39. The net
   effect on K is below 0.1 %. Both roundings circulate; either adopt
   `1.122, -0.231, 10.55, -21.71, 30.382` and cite it, or keep and cite the Tada
   form once read.
3. **Shear k 5.34** (`sf-metallic/src/plate.rs:175`): 0.2 % from 5.35. No change
   recommended; cite Timoshenko & Gere after checking the print copy.
4. **6.97** (`sf-panels/tests/plate.rs:195`): test value only; no change needed.

Attribution fixes (no numbers change):

- `sf-metallic` `PlateInteraction`: remove the NACA TN 3781 attribution for the
  1.75 bending exponent.
- `sf-panels` `SolidWrinkling::Plantema`: the source read attributes 0.825 to
  Williams.
- `sf-panels` `dimpling`: mark the Norris report 1817 citation unverified.

## Highest-value items still unverified

These drive margins and need a printed or library copy:

- Hart-Smith long-overlap strength coefficients.
- Gerard straight-edge coefficients 0.67 / 0.40.
- Compression + bending exponent 1.75; clamped plate 39.6 and 5.60.
- Cozzone, Johnson-Euler parabola, Forman.
- S23 = Yc/2 and Tsai-Wu F12* = -0.5 defaults.
- Fastener interaction exponents and the 40° shear-out angle.
- Feddersen, Bowie and the Tada/Isida geometry factors.
- Pilkey and Peterson fits.
