//! The "NASTRAN-95" table of `docs/BENCHMARKS.md`: the same fixtures on the
//! program built from NASA's source (`docs/NASTRAN95-BUILD.md`).

use std::fmt::Write as _;

use super::common::*;
use super::number;
use sf_model::results::names;
use sf_solve::{JobSettings, SolverConfig};

/// The section, or nothing where NASTRAN-95 is not built (an old one stays).
pub fn section(rows: &[Row]) -> Option<String> {
    let nastran = config("nastran95")?;
    let mut text = String::from(
        "\n## NASTRAN-95\n\n\
         NASA's program built by `tools/build-nastran95.ps1`, on the same fixtures; MYSTRAN's and CalculiX's values are\n\
         those of the first table. Linear shells are CQUAD4/CTRIA3, bars CBAR, 8-node hexahedra CIHEX1.\n\
         `solid_block_tet` is not run: NASTRAN-95 has no 10-node tetrahedron.\n\n\
         | Case | Quantity | Closed form | NASTRAN-95 | % | MYSTRAN | CalculiX |\n\
         |---|---|---|---|---|---|---|\n",
    );
    let value = |v: Option<f64>| v.map_or_else(|| "not run".into(), number);
    for (case, row) in cases().iter().zip(rows) {
        if case.name == "solid_block_tet" {
            continue;
        }
        let v = run_case(case, Some(&nastran), None).mystran?;
        let _ = writeln!(
            text,
            "| {} | {} | {} | {} | {:+.2} | {} | {} |",
            case.name,
            case.quantity,
            number(case.closed),
            number(v),
            percent(v, case.closed),
            value(row.mystran),
            value(row.calculix),
        );
    }
    text.push_str(
        "\n`solid_block`: CIHEX1 is fully integrated (as CalculiX C3D8 and MYSTRAN `ISOP=FULL` in the next tables), so\n\
         this coarse mesh locks in bending: 14% stiff in deflection, 5% high in frequency, 7% high in buckling. Refine,\n\
         or use 20-node hexahedra (CIHEX2).\n\n\
         Composite plate (no closed form): largest nodal displacement.\n\n\
         | Case | NASTRAN-95 | MYSTRAN | CalculiX |\n|---|---|---|---|\n",
    );
    for deck in ["laminate_plate_sym", "laminate_plate_unsym"] {
        let (model, analysis) = fixture("laminate_plate", deck);
        let largest = |c: &SolverConfig| {
            let out = solve(c, &model, &analysis, JobSettings::default());
            let v = out.results.sets.first()?.vector(names::T_TOTAL)?;
            v.values.iter().copied().reduce(f64::max)
        };
        let _ = writeln!(
            text,
            "| {deck} | {} | {} | {} |",
            value(largest(&nastran)),
            value(config("mystran").and_then(|c| largest(&c))),
            value(config("calculix").and_then(|c| largest(&c))),
        );
    }
    Some(text)
}
