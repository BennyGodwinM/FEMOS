# NASA demonstration problem d14011a: which displacements are right

Written by `tools\nastran95-d14-check.ps1`. Do not edit: run the script again.

The problem is a circular plate of 6 segments with pressure on segment 2 only, solved with dihedral cyclic symmetry (rigid format 14). "Ours" is the bundled NASTRAN-95. "NASA" is the 1995 listing shipped with the source.

## How the half segments lie

- Segment n covers theta = 60(n-1) to 60n degrees. Segment 2 is 60 to 120.
- Right half (subcase 2n-1): theta = 60(n-1) + local theta. Left half (subcase 2n): theta = 60n - local theta.
- The left half is a mirror image. Its T2, R1 and R3 have the opposite sign to the global cylindrical components. T1, T3 and R2 keep their sign.
- The full model has 2 bars on top of each other on each of the 6 segment boundaries: one from each half segment that meets there. There are 60 CBARs, 120 CQUAD2 and 144 grids.
- Structure and load are mirror-symmetric about theta = 90, the middle of segment 2.

## Symmetry conditions, deck unchanged (KMAX 2)

Largest absolute difference of each condition. A correct result gives zero to print precision. The script accepts up to 2.9E-05.

| Condition | Ours | NASA | NASA is worst at |
|---|---|---|---|
| R1 = 0 at the theta = 30 grids, subcases 3 and 4 | 3.5E-17 | 2.6E-01 | subcase 3, grid 62 R1 |
| R2 at grid 11: subcase 3 = subcase 4 | 0 | 1.6E-02 | subcase 3, grid 11 R2 |
| mirror pair: subcase 3 = subcase 4, all grids and components | 6.9E-17 | 5.3E-01 | subcase 3, grid 62 R1 |
| mirror pair: subcase 1 = subcase 6, all grids and components | 0 | 5.1E-01 | subcase 1, grid 62 R1 |
| mirror pair: subcase 2 = subcase 5, all grids and components | 0 | 5.1E-01 | subcase 2, grid 62 R1 |
| mirror pair: subcase 7 = subcase 12, all grids and components | 0 | 2.6E-01 | subcase 7, grid 62 R1 |
| mirror pair: subcase 8 = subcase 11, all grids and components | 0 | 2.6E-01 | subcase 8, grid 62 R1 |
| mirror pair: subcase 9 = subcase 10, all grids and components | 2.4E-16 | 1.0E+00 | subcase 9, grid 62 R1 |
| continuity at theta = 30 (right and left half of one segment) | 0 | 0 | - |
| continuity at theta = 0 (segment n right half and segment n-1 left half) | 1.0E-08 | 2.4E-01 | subcase 5, grid 60 R1 |

## The numbers that differ

| Value | Ours, KMAX 2 | NASA | Ours, KMAX 3 | Full model |
|---|---|---|---|---|
| subcase 3, grid 11, R2 | 2.779961 | 2.787945 | 2.823330 | 2.823331 |
| subcase 4, grid 11, R2 | 2.779961 | 2.771978 | 2.823330 | 2.823331 |
| subcase 3, grid 62, R1 | 0.000000 | -0.263329 | 0.000000 | 0.000000 |
| subcase 4, grid 62, R1 | 0.000000 | 0.263329 | 0.000000 | 0.000000 |
| subcase 3, grid 20, T3 | 0.859171 | 0.865441 | 0.859171 | 0.859171 |

## Cyclic runs against the full model

Largest difference over all 18 grids of all 12 half segments. The percentage is relative to the largest value of that component in the full model.

| Component | Largest in full model | Ours, KMAX 3 | Ours, KMAX 2 | NASA listing (KMAX 2) |
|---|---|---|---|---|
| T1 | 0.000000 | 0 | 0 | 0 |
| T2 | 0.000000 | 0 | 0 | 0 |
| T3 | 2.234586 | 1.0E-06 (0.00%) | 1.4E-02 (0.64%) | 6.4E-02 (2.89%) |
| R1 | 0.506349 | 2.0E-07 (0.00%) | 5.5E-02 (10.88%) | 1.0E+00 (200.00%) |
| R2 | 2.905195 | 1.0E-06 (0.00%) | 5.9E-02 (2.02%) | 1.8E-01 (6.03%) |
| R3 | 0.000000 | 0 | 0 | 0 |

KMAX 3 is the complete set of harmonics for 6 segments. NASTRAN User's Manual, section 2.14.5: the default is all, which is NSEGS/2 for an even number of segments. A run with no KMAX card differs from the KMAX 3 run by at most 0.

## Does any NASA subcase match any of our half segments?

This does not depend on how subcases are assigned to positions. Each NASA subcase is compared with all 12 of ours (KMAX 2), with R1 of either sign. The difference is the largest over T3, R1 and R2 of all 18 grids.

| NASA subcase | Closest of ours | R1 sign | Largest difference |
|---|---|---|---|
| 1 | 2 | same | 0.00% |
| 2 | 1 | same | 0.00% |
| 3 | 8 | reversed | 41.07% |
| 4 | 7 | reversed | 41.07% |
| 5 | 9 | same | 4.39% |
| 6 | 9 | same | 4.39% |
| 7 | 8 | same | 0.00% |
| 8 | 7 | same | 0.00% |
| 9 | 1 | same | 4.39% |
| 10 | 2 | same | 4.39% |
| 11 | 9 | reversed | 16.35% |
| 12 | 9 | reversed | 16.35% |

## MYSTRAN, a second opinion

The same full model in MYSTRAN with CQUAD4. The element is different from CQUAD2, so only rough agreement is expected. This part does not decide the result.

| Component | Largest difference from the NASTRAN-95 full model |
|---|---|
| T3 | 8.39% |
| R1 | 24.25% |
| R2 | 19.88% |

## Conclusion

With the deck unchanged, our build satisfies every symmetry and continuity condition above. NASA's listing breaks 9 of the 10 conditions. At KMAX 3 our cyclic run matches the full model, which uses no cyclic symmetry: the largest difference is 0.00% of the component. At KMAX 2, as the deck asks, ours differs from the full model by up to 10.88% and NASA's listing by up to 200.00%. KMAX 2 leaves out one harmonic, so it is not expected to equal the full model. NASA's subcases 3, 4, 5, 6, 9, 10, 11, 12 match none of our half segments, so relabelling the subcases does not explain the difference. These numbers do not show why the 1995 listing differs.
