//! The "Solid element formulations" table of `docs/BENCHMARKS.md`: every
//! choice of `sf_solve::formulations` for the solid elements, on the solid
//! fixtures and on the same block meshed with 20-node hexahedra.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::common::*;
use super::number;
use sf_model::results::names;
use sf_model::*;
use sf_solve::{formulation_key, SolverConfig};

/// Consistent nodal loads of a force spread evenly over the face x = 100.
fn end_load(m: &mut Model, total: V3) {
    let at = |id: Id| m.nodes.get(&id).map_or([0.0; 3], |n| n.xyz);
    let mut weight: BTreeMap<Id, f64> = BTreeMap::new();
    for e in m.elements.values() {
        for ring in e.kind.face_rings() {
            let ids: Vec<Id> = ring
                .iter()
                .filter_map(|&i| e.nodes.get(i).copied())
                .collect();
            if !ids.iter().all(|&n| (at(n)[0] - 100.0).abs() < 1e-9) {
                continue;
            }
            // Rectangular faces: 4 corners, or 8 nodes alternating corner, mid.
            let shares: &[f64] = match ids.len() {
                4 => &[0.25; 4],
                8 => &[
                    -1.0 / 12.0,
                    1.0 / 3.0,
                    -1.0 / 12.0,
                    1.0 / 3.0,
                    -1.0 / 12.0,
                    1.0 / 3.0,
                    -1.0 / 12.0,
                    1.0 / 3.0,
                ],
                _ => continue,
            };
            let span = |axis: usize| {
                let v = ids.iter().map(|&n| at(n)[axis]);
                v.clone().fold(f64::MIN, f64::max) - v.fold(f64::MAX, f64::min)
            };
            let area = span(1) * span(2);
            for (&n, share) in ids.iter().zip(shares) {
                *weight.entry(n).or_default() += share * area / 400.0;
            }
        }
    }
    let loads = weight
        .into_iter()
        .map(|(node, w)| Load::Force {
            node,
            cs: 0,
            vector: total.map(|f| f * w),
        })
        .collect();
    m.load_sets.insert(
        1,
        LoadSet {
            id: 1,
            title: String::new(),
            loads,
        },
    );
}

/// Mean displacement of the four corners of the loaded face.
fn end_mean(results: &Results, m: &Model, name: &str) -> Option<f64> {
    let v = results.sets.first()?.vector(name)?;
    let edge = |x: f64| x.abs() < 1e-9 || (x - 20.0).abs() < 1e-9;
    let values: Vec<f64> = m
        .nodes
        .values()
        .filter(|n| (n.xyz[0] - 100.0).abs() < 1e-9 && edge(n.xyz[1]) && edge(n.xyz[2]))
        .filter_map(|n| v.get(n.id))
        .collect();
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

fn with(config: &SolverConfig, analysis: &Analysis, kind: ElementKind, choice: &str) -> Analysis {
    let mut a = analysis.clone();
    a.solver = config.key.clone();
    a.solution
        .elements
        .insert(formulation_key(&config.key, kind), choice.to_string());
    a
}

fn first_value(results: &Results) -> Option<f64> {
    results
        .sets
        .iter()
        .filter_map(|s| match s.kind {
            ResultKind::Mode { frequency_hz, .. } => Some(frequency_hz),
            ResultKind::Buckling { factor, .. } => Some(factor),
            _ => None,
        })
        .next()
}

fn run(config: &SolverConfig, model: &Model, analysis: &Analysis) -> Results {
    solve(config, model, analysis, cross_settings()).results
}

fn shown(v: Option<f64>) -> String {
    v.map_or_else(|| "-".into(), number)
}

pub fn section(mystran: Option<&SolverConfig>, calculix: Option<&SolverConfig>) -> String {
    let mut out = String::from(
        "\n## Solid element formulations\n\n\
         The evidence for the defaults of `crates/sf-solve/src/formulation.rs` (the analysis option\n\
         \"Element formulation\"). Cantilever block 100 x 20 x 20, E = 210000, fixed in all translations at x = 0.\n\
         Fixture decks for hexahedra (`solid_block`, 10 x 2 x 2) and tetrahedra (`solid_block_tet`); closed forms\n\
         as in the table above. Axial: 1000 N on the free end, PL/AE = 1.1905e-3 (the built-in end makes every\n\
         formulation a little stiffer). The 20-node meshes are the same block, 5 x 1 x 1 and 10 x 2 x 2 elements,\n\
         with consistent face loads; bending is the mean of the four end corners.\n\n\
         | Element | Solver | Formulation | Bending tip (0.012276) | Axial (1.1905e-3) | Frequency 1 (1671) | Buckling factor (673.6) |\n\
         |---|---|---|---|---|---|---|\n",
    );
    let mut meshes: Vec<(String, ElementKind, Model)> = Vec::new();
    let (hexa, _) = fixture("solid_block", "solid_block");
    meshes.push(("Hexa8 10x2x2".into(), ElementKind::Hexa8, hexa));
    for (nx, ny, nz) in [(5, 1, 1), (10, 2, 2)] {
        let mut m = block(nx, ny, nz);
        if sf_mesh::refine::to_quadratic(&mut m, None, &Default::default()).is_ok() {
            let spcs = m
                .nodes
                .values()
                .filter(|n| n.xyz[0].abs() < 1e-9)
                .map(|n| Spc {
                    node: n.id,
                    dofs: Dofs::TRANSLATIONS,
                    value: 0.0,
                })
                .collect();
            if let Some(set) = m.constraint_sets.get_mut(&1) {
                set.spcs = spcs;
            }
            meshes.push((format!("Hexa20 {nx}x{ny}x{nz}"), ElementKind::Hexa20, m));
        }
    }
    let static_case = analysis("static", AnalysisKind::Static);
    let modes_case = analysis("modes", modes(4));
    let buckling_case = analysis("buckling", AnalysisKind::Buckling { count: 4 });
    for (label, kind, model) in &meshes {
        for config in [calculix, mystran].into_iter().flatten() {
            let Some(f) = sf_solve::formulation(&config.key, *kind) else {
                continue;
            };
            for &(choice, _) in f.choices {
                let mut bent = model.clone();
                end_load(&mut bent, [0.0, 0.0, -100.0]);
                let r = run(config, &bent, &with(config, &static_case, *kind, choice));
                let bending = end_mean(&r, &bent, names::T3).map(|v| -v);
                let mut pulled = model.clone();
                end_load(&mut pulled, [1000.0, 0.0, 0.0]);
                let r = run(config, &pulled, &with(config, &static_case, *kind, choice));
                let axial = end_mean(&r, &pulled, names::T1);
                let r = run(config, &bent, &with(config, &modes_case, *kind, choice));
                let frequency = first_value(&r);
                let mut pushed = model.clone();
                end_load(&mut pushed, [-1000.0, 0.0, 0.0]);
                let r = run(
                    config,
                    &pushed,
                    &with(config, &buckling_case, *kind, choice),
                );
                let factor = first_value(&r);
                let _ = writeln!(
                    out,
                    "| {label} | {} | {choice} | {} | {} | {} | {} |",
                    config.key,
                    shown(bending),
                    shown(axial),
                    shown(frequency),
                    shown(factor)
                );
            }
        }
    }
    if let Some(config) = calculix {
        for choice in ["C3D10", "C3D10T"] {
            let (m, a) = fixture("solid_block_tet", "solid_block_tet");
            let r = run(config, &m, &with(config, &a, ElementKind::Tetra10, choice));
            let bending = r
                .sets
                .first()
                .and_then(|s| s.vector(names::T3))
                .and_then(|v| v.get(55))
                .map(|v| -v);
            let (m, a) = fixture("solid_block_tet", "solid_block_tet_modes");
            let r = run(config, &m, &with(config, &a, ElementKind::Tetra10, choice));
            let _ = writeln!(
                out,
                "| Tetra10 fixture | calculix | {choice} | {} | - | {} | - |",
                shown(bending),
                shown(first_value(&r))
            );
        }
    }
    out.push_str(
        "\nDefaults taken from the table:\n\n\
         * CalculiX Hexa8: **C3D8I**. C3D8 is 14% stiff in bending on this mesh and 6% high in frequency\n  \
         (shear locking), C3D8R 15% soft; the three agree within 0.5% in the axial case.\n\
         * CalculiX Hexa20: **C3D20R**, and **C3D20** in buckling analyses: with one element through the section\n  \
         C3D20R gives a spurious buckling factor near zero.\n\
         * CalculiX Tetra10: C3D10 (C3D10T differs only in how it takes temperatures).\n\
         * MYSTRAN Hexa8 and Penta6: **PSOLID IN=2** with reduced integration, the nearest MYSTRAN comes in\n  \
         bending; IN=3 and ISOP=FULL lock.\n\
         * Tetra4, Penta6 and Penta15 have one formulation in CalculiX.\n",
    );
    out
}
