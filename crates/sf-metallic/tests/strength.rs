mod common;
use common::close;
use sf_metallic::strength::*;

#[test]
fn invariants_of_known_states() {
    let u = invariants(&StressState {
        xx: 100.0,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(u.principal, [100.0, 0.0, 0.0]);
    close(u.von_mises, 100.0, 1e-14);
    close(u.tresca, 100.0, 1e-14);
    for s in [
        StressState {
            xy: 50.0,
            ..Default::default()
        },
        StressState {
            yz: 50.0,
            ..Default::default()
        },
        StressState {
            zx: -50.0,
            ..Default::default()
        },
    ] {
        let r = invariants(&s).unwrap();
        close(r.von_mises, 3f64.sqrt() * 50.0, 1e-14);
        close(r.tresca, 100.0, 1e-14);
    }
    let h = invariants(&StressState {
        xx: -30.0,
        yy: -30.0,
        zz: -30.0,
        ..Default::default()
    })
    .unwrap();
    assert_eq!((h.von_mises, h.tresca), (0.0, 0.0));
    // Full 3D state against the characteristic polynomial.
    let s = StressState {
        xx: 80.0,
        yy: -20.0,
        zz: 35.0,
        xy: 40.0,
        yz: -15.0,
        zx: 25.0,
    };
    let r = invariants(&s).unwrap();
    let i1 = s.xx + s.yy + s.zz;
    let i2 = s.xx * s.yy + s.yy * s.zz + s.zz * s.xx - s.xy * s.xy - s.yz * s.yz - s.zx * s.zx;
    let i3 = s.xx * (s.yy * s.zz - s.yz * s.yz) - s.xy * (s.xy * s.zz - s.yz * s.zx)
        + s.zx * (s.xy * s.yz - s.yy * s.zx);
    for p in r.principal {
        assert!((p.powi(3) - i1 * p * p + i2 * p - i3).abs() < 1e-7);
    }
    close(r.von_mises, (i1 * i1 - 3.0 * i2).sqrt(), 1e-12);
}

#[test]
fn margins_with_factors() {
    let allow = Allowables {
        yield_strength: 400.0,
        ultimate_strength: 480.0,
    };
    let f = StrengthFactors {
        ultimate_factor: 1.5,
        fitting: 1.15,
        casting: 1.25,
        ..Default::default()
    };
    let r = check_static(
        &StressState::plane(100.0, 0.0, 0.0),
        &allow,
        &f,
        Criterion::VonMises,
    )
    .unwrap();
    close(
        r.yield_margin.unwrap(),
        400.0 / (100.0 * 1.15 * 1.25) - 1.0,
        1e-13,
    );
    close(
        r.ultimate_margin.unwrap(),
        480.0 / (100.0 * 1.5 * 1.15 * 1.25) - 1.0,
        1e-13,
    );
    let c = StressState::plane(-100.0, 0.0, 0.0);
    let m = check_static(&c, &allow, &f, Criterion::MaxPrincipal).unwrap();
    assert!(m.ultimate_margin.is_none());
    let a = check_static(&c, &allow, &f, Criterion::MaxAbsPrincipal).unwrap();
    close(a.stress, 100.0, 1e-14);
}

#[test]
fn strength_ratio_lands_on_interaction_curve() {
    let terms = [
        Term::new(0.3, 1.0),
        Term::new(0.5, 1.5),
        Term::new(0.2, 3.0),
    ];
    let r = interaction(&terms).unwrap();
    let s = r.strength_ratio.unwrap();
    let v: f64 = terms.iter().map(|t| (s * t.ratio).powf(t.exponent)).sum();
    close(v, 1.0, 1e-12);
    close(
        axial_bending(0.25, 0.25).unwrap().strength_ratio.unwrap(),
        2.0,
        1e-12,
    );
    close(
        bending_shear(0.3, 0.4).unwrap().strength_ratio.unwrap(),
        2.0,
        1e-12,
    );
    close(
        tension_shear(0.6, 0.8).unwrap().margin.unwrap() + 1.0,
        1.0,
        1e-12,
    );
    assert!(interaction(&[Term::new(0.5, 0.0)]).is_err());
}
