//! Cross-check of the two routes to ply stresses on `fixtures/laminate_plate`
//! against classical lamination theory worked out here: MYSTRAN's ply results,
//! and lamination theory on the strains recovered from the nodal displacements
//! of both solvers. Run with `--nocapture` for the table.

mod common;

use common::*;
use sf_laminate::{
    laminate_from_property, recover_from_strains, shell_strain, NodeMotion, ShellStrain,
};
use sf_model::results::names;
use sf_model::*;

const PLY: [f64; 4] = [135000.0, 10000.0, 0.3, 5000.0]; // E1, E2, nu12, G12
const T: f64 = 0.25;

fn qbar(theta: f64) -> [[f64; 3]; 3] {
    let [e1, e2, nu12, g12] = PLY;
    let nu21 = nu12 * e2 / e1;
    let d = 1.0 - nu12 * nu21;
    let (q11, q22, q12, q66) = (e1 / d, e2 / d, nu12 * e2 / d, g12);
    let (s, c) = theta.to_radians().sin_cos();
    let (c2, s2, cs) = (c * c, s * s, c * s);
    let a = q11 * c2 * c2 + 2.0 * (q12 + 2.0 * q66) * s2 * c2 + q22 * s2 * s2;
    let b = (q11 + q22 - 4.0 * q66) * s2 * c2 + q12 * (s2 * s2 + c2 * c2);
    let dd = q11 * s2 * s2 + 2.0 * (q12 + 2.0 * q66) * s2 * c2 + q22 * c2 * c2;
    let e = (q11 - q12 - 2.0 * q66) * cs * c2 + (q12 - q22 + 2.0 * q66) * cs * s2;
    let f = (q11 - q12 - 2.0 * q66) * cs * s2 + (q12 - q22 + 2.0 * q66) * cs * c2;
    let g = (q11 + q22 - 2.0 * q12 - 2.0 * q66) * s2 * c2 + q66 * (s2 * s2 + c2 * c2);
    [[a, b, e], [b, dd, f], [e, f, g]]
}

/// Mid-ply stresses in material axes, bottom ply first, and the reference
/// strains, by classical lamination theory for resultants N and M.
fn closed_form(angles: &[f64], n: [f64; 3], m: [f64; 3]) -> (Vec<[f64; 3]>, ShellStrain) {
    let h = T * angles.len() as f64;
    let mut abd = [[0.0; 7]; 6];
    for (k, &angle) in angles.iter().enumerate() {
        let (z0, z1) = (-h / 2.0 + T * k as f64, -h / 2.0 + T * (k + 1) as f64);
        let q = qbar(angle);
        for i in 0..3 {
            for j in 0..3 {
                abd[i][j] += q[i][j] * (z1 - z0);
                let b = q[i][j] * (z1 * z1 - z0 * z0) / 2.0;
                abd[i][j + 3] += b;
                abd[i + 3][j] += b;
                abd[i + 3][j + 3] += q[i][j] * (z1.powi(3) - z0.powi(3)) / 3.0;
            }
        }
    }
    for i in 0..3 {
        abd[i][6] = n[i];
        abd[i + 3][6] = m[i];
    }
    for col in 0..6 {
        let pivot = (col..6)
            .max_by(|&a, &b| abd[a][col].abs().total_cmp(&abd[b][col].abs()))
            .unwrap_or(col);
        abd.swap(col, pivot);
        for row in 0..6 {
            if row != col {
                let factor = abd[row][col] / abd[col][col];
                for k in col..7 {
                    abd[row][k] -= factor * abd[col][k];
                }
            }
        }
    }
    let x: [f64; 6] = std::array::from_fn(|i| abd[i][6] / abd[i][i]);
    let strain = ShellStrain {
        eps0: [x[0], x[1], x[2]],
        kappa: [x[3], x[4], x[5]],
    };
    let stresses = angles
        .iter()
        .enumerate()
        .map(|(k, &angle)| {
            let z = -h / 2.0 + T * (k as f64 + 0.5);
            let e: [f64; 3] = std::array::from_fn(|i| strain.eps0[i] + z * strain.kappa[i]);
            let (s, c) = angle.to_radians().sin_cos();
            let m = [
                e[0] * c * c + e[1] * s * s + e[2] * s * c,
                e[0] * s * s + e[1] * c * c - e[2] * s * c,
                2.0 * (e[1] - e[0]) * s * c + e[2] * (c * c - s * s),
            ];
            let [e1, e2, nu12, g12] = PLY;
            let d = 1.0 - nu12 * nu12 * e2 / e1;
            [
                e1 / d * m[0] + nu12 * e2 / d * m[1],
                nu12 * e2 / d * m[0] + e2 / d * m[1],
                g12 * m[2],
            ]
        })
        .collect();
    (stresses, strain)
}

/// Reference strains of one element from a set's displacements and rotations.
/// The plate lies in the basic x-y plane, so element axes are basic axes.
fn recovered(model: &Model, set: &ResultSet, element: Id) -> ShellStrain {
    let e = &model.elements[&element];
    let at = |name: &str, n: Id| {
        set.vector(name)
            .unwrap_or_else(|| panic!("no {name}"))
            .get(n)
            .unwrap_or_else(|| panic!("no {name} at node {n}"))
    };
    let corners: Vec<NodeMotion> = e
        .nodes
        .iter()
        .take(4)
        .map(|&n| NodeMotion {
            xy: [model.nodes[&n].xyz[0], model.nodes[&n].xyz[1]],
            u: [at(names::T1, n), at(names::T2, n)],
            theta: [at(names::R1, n), at(names::R2, n)],
        })
        .collect();
    shell_strain(&corners).unwrap_or_else(|e| panic!("{e}"))
}

/// Largest difference from the closed form over elements, plies and
/// components, in percent of the largest closed-form ply stress.
fn worst(expected: &[[f64; 3]], got: impl Iterator<Item = Vec<[f64; 3]>>) -> f64 {
    let scale = expected
        .iter()
        .flatten()
        .fold(0.0_f64, |m, v| m.max(v.abs()));
    let mut worst = 0.0_f64;
    for plies in got {
        assert_eq!(plies.len(), expected.len());
        for (a, b) in plies.iter().zip(expected) {
            for i in 0..3 {
                worst = worst.max((a[i] - b[i]).abs() / scale * 100.0);
            }
        }
    }
    worst
}

/// The plate as CalculiX should be given it: 8-node shells with the edge loads
/// of a quadratic edge (1/6, 2/3, 1/6). With the loads left at the corner nodes
/// (the deck as modelled, promoted for the solve) the elements near the loaded
/// ends are disturbed and the middle of the plate is 2 to 6% off.
fn quadratic_with_edge_loads(mut model: Model) -> Model {
    sf_mesh::refine::to_quadratic(&mut model, None, &Default::default())
        .unwrap_or_else(|e| panic!("{e}"));
    for (set, moment) in [(1, false), (2, true)] {
        let mut loads = Vec::new();
        for e in model.elements.values() {
            for k in 0..4 {
                let edge = [e.nodes[k], e.nodes[4 + k], e.nodes[(k + 1) % 4]];
                let at = |n: Id| model.nodes[&n].xyz;
                let (a, b) = (at(edge[0]), at(edge[2]));
                let end = match (a[0], b[0]) {
                    (x, y) if x == 0.0 && y == 0.0 => -1.0,
                    (x, y) if x == 200.0 && y == 200.0 => 1.0,
                    _ => continue,
                };
                let length = (a[1] - b[1]).abs();
                for (node, w) in edge.into_iter().zip([1.0 / 6.0, 2.0 / 3.0, 1.0 / 6.0]) {
                    let share = end * length * w;
                    loads.push(if moment {
                        Load::Moment {
                            node,
                            cs: 0,
                            vector: [0.0, 10.0 * share, 0.0],
                        }
                    } else {
                        Load::Force {
                            node,
                            cs: 0,
                            vector: [100.0 * share, 0.0, 0.0],
                        }
                    });
                }
            }
        }
        if let Some(s) = model.load_sets.get_mut(&set) {
            s.loads = loads;
        }
    }
    model
}

#[test]
fn ply_results_and_displacement_recovery_agree_with_lamination_theory() {
    let cases: [(&str, &[f64]); 2] = [
        ("sym", &[0.0, 45.0, -45.0, 90.0, 90.0, -45.0, 45.0, 0.0]),
        ("unsym", &[0.0, 0.0, 90.0, 90.0]),
    ];
    let loads = [
        ("tension Nx=100", [100.0, 0.0, 0.0], [0.0; 3]),
        ("bending Mx=10", [0.0; 3], [10.0, 0.0, 0.0]),
    ];
    let mystran = config("mystran");
    let calculix = config("calculix");
    println!("| Layup | Load | Route | Worst ply stress error % |");
    for (layup, angles) in cases {
        let (model, analysis) = fixture("laminate_plate", &format!("laminate_plate_{layup}"));
        let runs = [("MYSTRAN", &mystran), ("CalculiX", &calculix)];
        for (solver, config) in runs {
            let Some(config) = config else {
                println!("skipped: {solver} not found");
                continue;
            };
            let solved = if solver == "CalculiX" {
                quadratic_with_edge_loads(model.clone())
            } else {
                model.clone()
            };
            let results = solve(config, &solved, &analysis, cross_settings()).results;
            assert_eq!(results.sets.len(), 2, "{solver} {layup}");
            for ((load, n, m), set) in loads.iter().zip(&results.sets) {
                let (stresses, strain) = closed_form(angles, *n, *m);
                let property = &model.properties[&1];
                let laminate = laminate_from_property(
                    &property.data,
                    |mid| model.materials.get(&mid).map(|m| &m.data),
                    &Default::default(),
                )
                .unwrap_or_else(|e| panic!("{e}"));
                let from = |s: ShellStrain| -> Vec<[f64; 3]> {
                    recover_from_strains(&laminate, s.eps0, s.kappa, 0.0)
                        .unwrap_or_else(|e| panic!("{e}"))
                        .plies
                        .iter()
                        .map(|p| p.points[1].stress_12)
                        .collect()
                };
                // The library agrees with the closed form of this test.
                assert!(worst(&stresses, std::iter::once(from(strain))) < 1e-6);
                println!(
                    "hand {layup} {load}: eps0 {:?} kappa {:?} bottom ply {:?} top ply {:?}",
                    strain.eps0,
                    strain.kappa,
                    stresses.first(),
                    stresses.last()
                );
                // Every element for MYSTRAN. CalculiX solves the plate as S8R with
                // the edge loads at the corner nodes, which disturbs the elements
                // near the loaded ends: only the two middle columns of the 8 are
                // held to the closed form.
                let ids: Vec<Id> = model
                    .elements
                    .keys()
                    .copied()
                    .filter(|e| solver == "MYSTRAN" || (3..=4).contains(&((e - 1) % 8)))
                    .collect();
                let error = worst(
                    &stresses,
                    ids.iter().map(|&e| from(recovered(&solved, set, e))),
                );
                println!("| {layup} | {load} | {solver} displacements | {error:.3} |");
                let limit = if solver == "MYSTRAN" { 0.1 } else { 5.0 };
                assert!(error < limit, "{solver} {layup} {load}: {error}%");
                if solver == "MYSTRAN" {
                    let error = worst(
                        &stresses,
                        ids.iter().map(|&e| {
                            (1..=angles.len() as u32)
                                .map(|k| {
                                    std::array::from_fn(|i| {
                                        set.vector(&names::ply(k, names::PLY_STRESSES[i]))
                                            .and_then(|v| v.get(e))
                                            .unwrap_or_else(|| panic!("no ply {k} stress"))
                                    })
                                })
                                .collect()
                        }),
                    );
                    println!("| {layup} | {load} | MYSTRAN ply results | {error:.3} |");
                    assert!(error < 1.0, "ply results {layup} {load}: {error}%");
                }
            }
        }
    }
}

/// The same check without a solver, on the kept CalculiX 2.24 output of the
/// unsymmetric plate (displacement blocks only): the reader finds the nodes of
/// the layered expansion and gives the shell nodes their rotations.
#[test]
fn rotations_from_a_layered_calculix_expansion() {
    let (model, _) = fixture("laminate_plate", "laminate_plate_unsym");
    let model = quadratic_with_edge_loads(model);
    let folder = root().join("fixtures/laminate_plate/calculix");
    let (results, _) = sf_frd::read_job(&folder, "laminate_plate_unsym", Some(&model))
        .unwrap_or_else(|e| panic!("{e}"));
    let angles = [0.0, 0.0, 90.0, 90.0];
    let loads = [([100.0, 0.0, 0.0], [0.0; 3]), ([0.0; 3], [10.0, 0.0, 0.0])];
    assert_eq!(results.sets.len(), 2);
    for ((n, m), set) in loads.into_iter().zip(&results.sets) {
        let (_, want) = closed_form(&angles, n, m);
        // An element in the middle of the plate.
        let got = recovered(&model, set, 12);
        for i in 0..3 {
            let scale = want.kappa[0].abs();
            assert!(
                (got.kappa[i] - want.kappa[i]).abs() < 0.002 * scale,
                "{got:?} {want:?}"
            );
            let scale = want.eps0[0].abs();
            assert!(
                (got.eps0[i] - want.eps0[i]).abs() < 0.002 * scale,
                "{got:?} {want:?}"
            );
        }
    }
}
