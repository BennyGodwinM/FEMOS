mod common;
use std::collections::BTreeMap;

use common::*;
use sf_laminate::*;
use sf_model::types::{MaterialData, Ply, PropertyData};

fn iso() -> MaterialData {
    MaterialData::Isotropic {
        e: Some(210_000.0),
        g: None,
        nu: Some(0.3),
        rho: 0.0,
        alpha: 1.2e-5,
        tref: 0.0,
        ge: 0.0,
        allowables: [300.0, 250.0, 150.0],
    }
}

fn mat8() -> MaterialData {
    MaterialData::Orthotropic2d {
        e1: 140_000.0,
        e2: 10_000.0,
        nu12: 0.3,
        g12: 5_000.0,
        g1z: 5_000.0,
        g2z: 3_500.0,
        rho: 0.0,
        alpha: [-0.3e-6, 28e-6],
        tref: 0.0,
        allowables: [2000.0, 1500.0, 60.0, 200.0, 90.0],
        ge: 0.0,
    }
}

fn pcomp(mid: u32, thickness: f64, angles: &[f64], theory: &str, layup: &str) -> PropertyData {
    PropertyData::Laminate {
        plies: angles
            .iter()
            .map(|&angle| Ply {
                mid,
                thickness,
                angle,
                output: true,
            })
            .collect(),
        z0: None,
        nsm: 0.0,
        allowable_shear: 70.0,
        failure_theory: theory.into(),
        tref: 20.0,
        ge: 0.0,
        layup: layup.into(),
    }
}

/// MYSTRAN 19.0.0, fixtures/plate_cantilever static, element 1 (t = 2, tip
/// load toward -Z, so the +z face is in tension at the root).
#[test]
fn mystran_moment_sign_reproduces_printed_top_stresses() {
    let mat = iso();
    let prop = pcomp(1, 2.0, &[0.0], "", "");
    let forces = ShellResultants {
        n: [0.0; 3],
        m: [-47.5, -8.943403, -2.474672],
        q: [-0.25, 0.3921179],
    };
    let opts = BridgeOptions::new(MomentSign::PositiveCompressionTop, Criterion::MaxStress);
    let r = analyze_element(&prop, |id| (id == 1).then_some(&mat), &forces, None, &opts).unwrap();
    let top = r.recovery.plies[0].points[2].stress_xy;
    for (v, w) in top.iter().zip([71.25, 13.4151, 3.71201]) {
        close(*v, w, 1e-5);
    }
}

#[test]
fn property_material_and_rotation() {
    let mat = mat8();
    let lookup = |id: u32| (id == 3).then_some(&mat);
    let forces = ShellResultants {
        n: [120.0, -30.0, 15.0],
        m: [3.0, 1.0, -0.5],
        q: [8.0, -5.0],
    };
    let opts = BridgeOptions::new(MomentSign::PositiveTensionTop, Criterion::MaxStress);
    let prop = pcomp(3, 0.2, &[0.0, 45.0], "TSAI", "SYM");
    let r = analyze_element(&prop, lookup, &forces, Some(-55.0), &opts).unwrap();
    assert_eq!(r.laminate.plies.len(), 4);
    assert_eq!(r.recovery.delta_t, -75.0);
    assert_eq!(r.strength.plies[0].result.criterion, Criterion::TsaiWu);
    assert_eq!(r.ils.allowable, Some(70.0));
    assert_eq!(r.margin, r.strength.margin.min(r.ils.margin.unwrap()));

    // Turning the material axes by 30 degrees equals adding 30 to every ply.
    let mut turned = opts.clone();
    turned.material_angle = 30.0;
    let a = analyze_element(&prop, lookup, &forces, None, &turned).unwrap();
    let b = analyze_element(
        &pcomp(3, 0.2, &[30.0, 75.0, 75.0, 30.0], "TSAI", ""),
        lookup,
        &forces,
        None,
        &opts,
    )
    .unwrap();
    for (p, q) in a.recovery.plies.iter().zip(&b.recovery.plies) {
        for (x, y) in p.points.iter().zip(&q.points) {
            for i in 0..3 {
                near(x.stress_12[i], y.stress_12[i], 1e-7);
            }
        }
    }
    close(a.strength.load_factor, b.strength.load_factor, 1e-9);
    // The interlaminar shear is not compared: the cylindrical bending
    // assumption is tied to the laminate x, y axes.
}

#[test]
fn mid_plane_moments_and_governing_shear() {
    let mat = mat8();
    let mut prop = pcomp(3, 0.5, &[0.0, 0.0], "", "");
    let mut opts = BridgeOptions::new(MomentSign::PositiveTensionTop, Criterion::Hashin);
    let f = ShellResultants {
        n: [10.0, 0.0, 0.0],
        m: [0.0; 3],
        q: [200.0, 0.0],
    };
    let a = analyze_element(&prop, |_| Some(&mat), &f, None, &opts).unwrap();
    assert_eq!(a.governing, GoverningCheck::InterlaminarShear);
    if let PropertyData::Laminate { z0, .. } = &mut prop {
        *z0 = Some(0.0);
    }
    opts.moment_plane = MomentPlane::MidPlane;
    let b = analyze_element(&prop, |_| Some(&mat), &f, None, &opts).unwrap();
    near(b.resultants.m[0], 5.0, 1e-12);
    close(a.strength.load_factor, b.strength.load_factor, 1e-9);
}

#[test]
fn errors_and_overrides() {
    let mat = mat8();
    let f = ShellResultants {
        n: [1.0, 0.0, 0.0],
        ..Default::default()
    };
    let opts = BridgeOptions::new(MomentSign::PositiveTensionTop, Criterion::MaxStress);
    let prop = pcomp(9, 0.2, &[0.0], "", "");
    let r = analyze_element(&prop, |_| None, &f, None, &opts);
    assert_eq!(r.unwrap_err(), LamError::MissingMaterial(9));
    let shell = PropertyData::Shear {
        mid: 1,
        thickness: 1.0,
        nsm: 0.0,
    };
    assert!(analyze_element(&shell, |_| Some(&mat), &f, None, &opts).is_err());
    let bad = pcomp(9, 0.2, &[0.0], "XYZ", "");
    assert!(analyze_element(&bad, |_| Some(&mat), &f, None, &opts).is_err());

    let mut blank = mat8();
    if let MaterialData::Orthotropic2d { allowables, .. } = &mut blank {
        *allowables = [0.0; 5];
    }
    let r = analyze_element(&prop, |_| Some(&blank), &f, None, &opts);
    assert!(matches!(r, Err(LamError::MissingData(_))));
    let mut with = opts.clone();
    with.strengths = BTreeMap::from([(9, strengths())]);
    assert!(analyze_element(&prop, |_| Some(&blank), &f, None, &with).is_ok());

    let g_only = MaterialData::Isotropic {
        e: None,
        g: Some(27_000.0),
        nu: Some(0.3),
        rho: 0.0,
        alpha: 0.0,
        tref: 0.0,
        ge: 0.0,
        allowables: [0.0; 3],
    };
    close(Lamina::from_material(&g_only).unwrap().e1, 70_200.0, 1e-12);
}
