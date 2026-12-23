//! `strength`: the hand-calculation functions of the strength crates. Nothing
//! is factored and no allowable is assumed unless the script says so.

use super::*;
use crate::convert::to_dynamic;
use rhai::{ImmutableString, Map};
use serde::Serialize;
use serde_json::json;
use sf_fatigue::spectrum::{rainflow, RainflowMethod};
use sf_joints::boltgroup::{solve_bolt_group, GroupFastener, GroupLoad};
use sf_joints::fastener::{check_fastener, FastenerAllowables, FastenerLoads};
use sf_metallic::column::{johnson_euler, Column};
use sf_metallic::strength::{check_static, Allowables, Criterion, StrengthFactors, StressState};
use sf_model::PropertyData;
use sf_panels::plate::{uniaxial_compression, Plate, Stiffness};

fn result<T: Serialize, E: std::fmt::Display>(r: Result<T, E>) -> Fallible<Dynamic> {
    let v = serde_json::to_value(r.map_err(fail)?).map_err(fail)?;
    Ok(to_dynamic(&v))
}

/// A map of numbers with only the names allowed; missing ones are 0.
fn named<const N: usize>(m: &Map, names: [&str; N]) -> Fallible<[f64; N]> {
    if let Some(k) = m.keys().find(|k| !names.contains(&k.as_str())) {
        return Err(fail(format!(
            "unknown name '{k}'; the names are {}",
            names.join(", ")
        )));
    }
    let mut out = [0.0; N];
    for (slot, name) in out.iter_mut().zip(names) {
        if let Some(d) = m.get(name) {
            *slot = number(d, name)?;
        }
    }
    Ok(out)
}

fn laminate<H: Host>(c: &Ctx<H>, property: u32) -> Fallible<sf_laminate::Laminate> {
    c.host(|h| {
        let m = h.model();
        let p = m
            .properties
            .get(&property)
            .ok_or_else(|| format!("there is no property {property}"))?;
        if !matches!(p.data, PropertyData::Laminate { .. }) {
            return Err(format!("property {property} is not a laminate"));
        }
        let materials = |id| m.materials.get(&id).map(|x| &x.data);
        sf_laminate::laminate_from_property(&p.data, materials, &Default::default())
            .map_err(|e| e.to_string())
    })
}

pub(crate) fn register<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    macro_rules! f {
        ($signature:literal, $about:literal, $example:literal, |$c:ident $(, $a:ident : $t:ty)*| -> $out:ty $body:block) => {{
            let $c = ctx.clone();
            def!(r, $signature, $about, $example, move |_: StrengthObj $(, $a: $t)*| -> Fallible<$out> {
                let _ = &$c;
                $body
            });
        }};
    }
    type D = Dynamic;
    f!(
        "von_mises(sx, sy, sxy) -> float",
        "Von Mises stress of a plane stress state.",
        "let s = strength.von_mises(100.0, 0.0, 20.0);",
        |c, sx: D, sy: D, sxy: D| -> f64 {
            Ok(sf_f06::plane_von_mises(
                number(&sx, "sx")?,
                number(&sy, "sy")?,
                number(&sxy, "sxy")?,
            ))
        }
    );
    f!("margin(stress, allowable, factor) -> float", "Margin of safety allowable / (factor * stress) - 1, or () when the stress is not positive.", "let ms = strength.margin(180.0, 324.0, 1.5);", |c, stress: D, allowable: D, factor: D| -> D {
        let (s, a, k) = (number(&stress, "stress")?, number(&allowable, "allowable")?, number(&factor, "factor")?);
        if a <= 0.0 || k <= 0.0 {
            return Err(fail("the allowable and the factor must be positive"));
        }
        Ok(if s > 0.0 { Dynamic::from(a / (k * s) - 1.0) } else { Dynamic::UNIT })
    });
    f!("static_check(stress, yield, ultimate, factors) -> map", "Von Mises yield and ultimate margins. stress: #{xx, yy, zz, xy, yz, zx}; factors: #{yield_factor, ultimate_factor, fitting, casting} (left out means 1).", "let m = strength.static_check(#{xx: 200.0, xy: 40.0}, 324.0, 469.0, #{ultimate_factor: 1.5}).ultimate_margin;", |c, stress: Map, y: D, u: D, factors: Map| -> D {
        let [xx, yy, zz, xy, yz, zx] = named(&stress, ["xx", "yy", "zz", "xy", "yz", "zx"])?;
        let state = StressState { xx, yy, zz, xy, yz, zx };
        let mut all = factors.clone();
        for name in ["yield_factor", "ultimate_factor", "fitting", "casting"] {
            all.entry(name.into()).or_insert(Dynamic::from(1.0_f64));
        }
        let [yf, uf, fit, cast] = named(&all, ["yield_factor", "ultimate_factor", "fitting", "casting"])?;
        let factors = StrengthFactors { yield_factor: yf, ultimate_factor: uf, fitting: fit, casting: cast };
        let allow = Allowables { yield_strength: number(&y, "yield")?, ultimate_strength: number(&u, "ultimate")? };
        result(check_static(&state, &allow, &factors, Criterion::VonMises))
    });
    f!(
        "column(length, radius_of_gyration, fixity, modulus, cutoff) -> map",
        "Johnson-Euler column allowable; cutoff is the short-column stress.",
        "print(strength.column(500.0, 8.0, 1.0, 72000.0, 270.0).stress);",
        |c, l: D, rho: D, fix: D, e: D, cut: D| -> D {
            let column = Column {
                length: number(&l, "length")?,
                radius_of_gyration: number(&rho, "radius of gyration")?,
                fixity: number(&fix, "fixity")?,
            };
            result(johnson_euler(
                &column,
                number(&e, "modulus")?,
                number(&cut, "cutoff")?,
            ))
        }
    );
    f!("plate_buckling(a, b, t, modulus, nu) -> map", "Critical compression running load of a simply supported isotropic plate loaded along a (nx_cr, half-waves m).", "print(strength.plate_buckling(400.0, 150.0, 2.0, 72000.0, 0.33).nx_cr);", |c, a: D, b: D, t: D, e: D, nu: D| -> D {
        let (t, e, nu) = (number(&t, "thickness")?, number(&e, "modulus")?, number(&nu, "nu")?);
        if t <= 0.0 || e <= 0.0 || !(-1.0..1.0).contains(&nu) {
            return Err(fail("thickness and modulus must be positive and nu between -1 and 1"));
        }
        let d = e * t * t * t / (12.0 * (1.0 - nu * nu));
        let plate = Plate { a: number(&a, "a")?, b: number(&b, "b")?, stiffness: Stiffness::isotropic(d, nu) };
        result(uniaxial_compression(&plate))
    });
    f!("orthotropic_buckling(a, b, d11, d12, d22, d66) -> map", "As plate_buckling from the bending stiffnesses of an orthotropic or laminated plate.", "print(strength.orthotropic_buckling(400.0, 150.0, 90000.0, 30000.0, 60000.0, 32000.0).nx_cr);", |c, a: D, b: D, d11: D, d12: D, d22: D, d66: D| -> D {
        let stiffness = Stiffness::orthotropic(number(&d11, "D11")?, number(&d12, "D12")?, number(&d22, "D22")?, number(&d66, "D66")?);
        result(uniaxial_compression(&Plate { a: number(&a, "a")?, b: number(&b, "b")?, stiffness }))
    });
    f!(
        "fastener(shear_x, shear_y, tension, shear_allowable, tension_allowable) -> map",
        "Shear-tension interaction of one fastener with exponents 2 and 2.",
        "print(strength.fastener(3000.0, 0.0, 1000.0, 9000.0, 7000.0).margin);",
        |c, x: D, y: D, t: D, sa: D, ta: D| -> D {
            let loads = FastenerLoads {
                shear: [number(&x, "shear x")?, number(&y, "shear y")?],
                tension: number(&t, "tension")?,
            };
            let allow = FastenerAllowables::new(
                number(&sa, "shear allowable")?,
                number(&ta, "tension allowable")?,
            );
            result(check_fastener(&loads, &allow, Default::default()))
        }
    );
    f!("bolt_group(positions, force, moment, point) -> map", "Fastener loads of a rigid-plate group with equal stiffnesses. positions: [[x, y], ...].", "let g = strength.bolt_group([[0,0],[40,0],[0,40],[40,40]], [1000,0,0], [0,0,0], [20,100,0]); print(g.shares[0].shear_resultant);", |c, at: Array, force: Array, moment: Array, point: Array| -> D {
        let mut fasteners = Vec::new();
        for p in &at {
            let p = p.read_lock::<Array>().ok_or_else(|| fail("each position is [x, y]"))?;
            match numbers(&p, "position")?.as_slice() {
                [x, y] => fasteners.push(GroupFastener::new(*x, *y)),
                _ => return Err(fail("each position is [x, y]")),
            }
        }
        if fasteners.len() > 10_000 {
            return Err(fail("more than 10000 fasteners in one group"));
        }
        let load = GroupLoad { force: vector(&force, "force")?, moment: vector(&moment, "moment")?, point: vector(&point, "point")? };
        result(solve_bolt_group(&fasteners, &load))
    });
    f!("laminate_constants(property) -> map", "Equivalent in-plane and flexural constants (ex, ey, gxy, nu_xy, ...) of a laminate property.", "print(strength.laminate_constants(2).ex);", |c, p: i64| -> D {
        result(laminate(&c, id(p)?)?.engineering_constants())
    });
    f!("laminate_check(property, n, m, criterion) -> map", "First ply failure under force and moment resultants [x, y, xy]. criterion: MaxStress, TsaiWu, TsaiHill, Hoffman, Hashin, ...", "print(strength.laminate_check(2, [100,0,0], [0,0,0], \"TsaiWu\").margin);", |c, p: i64, n: Array, m: Array, criterion: ImmutableString| -> D {
        let criterion: sf_laminate::Criterion = serde_json::from_value(json!(criterion.as_str())).map_err(fail)?;
        let lam = laminate(&c, id(p)?)?;
        let state = sf_laminate::recover_from_resultants(&lam, vector(&n, "n")?, vector(&m, "m")?, 0.0).map_err(fail)?;
        result(sf_laminate::check_recovery(&lam, &state, &sf_laminate::FailureSettings::new(criterion)))
    });
    f!(
        "rainflow(history) -> map",
        "ASTM three-point rainflow count: #{turning_points, cycles}.",
        "for k in strength.rainflow([0, 5, -3, 4, -5, 2]).cycles { print(k); }",
        |c, history: Array| -> D {
            result(rainflow(
                &numbers(&history, "history")?,
                RainflowMethod::ThreePoint,
            ))
        }
    );
    f!(
        "stress_intensity(crack_length, stress, beta) -> float",
        "K = beta * stress * sqrt(pi * a).",
        "let k = strength.stress_intensity(5.0, 100.0, 1.12);",
        |c, a: D, s: D, beta: D| -> f64 {
            let geometry = sf_fatigue::sif::Geometry::Constant(number(&beta, "beta")?);
            sf_fatigue::sif::stress_intensity(
                &geometry,
                number(&a, "crack length")?,
                number(&s, "stress")?,
            )
            .map(|k| k.k)
            .map_err(fail)
        }
    );
}
