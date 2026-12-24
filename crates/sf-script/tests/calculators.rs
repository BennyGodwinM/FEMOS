//! The calculators of the Strength Checks pane, seen from a script.

use sf_script::{run, MemoryHost, Options, ScriptError};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

fn go(source: &str) -> (MemoryHost, Result<(), ScriptError>) {
    let host = Rc::new(RefCell::new(MemoryHost::default()));
    let result = run(&host, source, &Options::default());
    let host = Rc::try_unwrap(host).unwrap().into_inner();
    (host, result)
}

/// The numbers a script printed, one per message.
fn printed(source: &str) -> Vec<f64> {
    let (host, result) = go(source);
    assert_eq!(result, Ok(()), "{}", host.text());
    host.messages.iter().map(|m| m.1.parse().unwrap()).collect()
}

fn refusal(source: &str) -> String {
    go(source).1.unwrap_err().message
}

fn close(script: &[f64], direct: &[f64]) {
    assert_eq!(script.len(), direct.len(), "{script:?} {direct:?}");
    for (s, d) in script.iter().zip(direct) {
        assert!((s - d).abs() <= 1e-9 * d.abs().max(1.0), "{s} against {d}");
    }
}

#[test]
fn ramberg_from_yield_and_ultimate_matches_the_crate() {
    use sf_metallic::material::RambergOsgood;
    let c = RambergOsgood::from_yield_and_ultimate(72000.0, 450.0, 0.002, 520.0, 0.09).unwrap();
    close(
        &printed(
            "let c = metallic.ramberg_from_yield_and_ultimate(#{e: 72000, yield_stress: 450,
                offset: 0.002, ultimate_stress: 520, ultimate_strain: 0.09});
             print(c.n);",
        ),
        &[c.n],
    );
    let wanted = RambergOsgood::from_yield_and_ultimate(72000.0, 450.0, 0.002, 400.0, 0.09)
        .unwrap_err()
        .to_string();
    let message = refusal(
        "metallic.ramberg_from_yield_and_ultimate(#{e: 72000, yield_stress: 450,
            offset: 0.002, ultimate_stress: 400, ultimate_strain: 0.09});",
    );
    assert!(message.contains(&wanted), "{message}");
}

#[test]
fn ramberg_point_matches_the_crate() {
    use sf_metallic::material::RambergOsgood;
    let c = RambergOsgood::new(72000.0, 450.0, 15.0).unwrap();
    let p = c.point(430.0).unwrap();
    close(
        &printed(
            "let p = metallic.ramberg_point(#{curve: #{e: 72000, yield_stress: 450,
                offset: 0.002, n: 15}, stress: 430});
             print(p.strain); print(p.plastic_strain);
             print(p.tangent_modulus); print(p.secant_modulus);",
        ),
        &[
            p.strain,
            p.plastic_strain,
            p.tangent_modulus,
            p.secant_modulus,
        ],
    );
    let bad = RambergOsgood { n: 0.5, ..c };
    let wanted = bad.point(430.0).unwrap_err().to_string();
    let message = refusal(
        "metallic.ramberg_point(#{curve: #{e: 72000, yield_stress: 450, offset: 0.002,
            n: 0.5}, stress: 430});",
    );
    assert!(message.contains(&wanted), "{message}");
}

#[test]
fn sn_life_matches_the_crate() {
    use sf_fatigue::stress_life::SnCurve;
    let curve = |b| SnCurve::Basquin {
        sf: 900.0,
        b,
        endurance_limit: None,
    };
    let life = curve(-0.1).life(200.0).unwrap();
    close(
        &printed(
            "print(fatigue.sn_life(#{curve: #{Basquin: #{sf: 900, b: -0.1,
                endurance_limit: ()}}, amplitude: 200}).cycles);",
        ),
        &[life.cycles.unwrap()],
    );
    let wanted = curve(0.1).life(200.0).unwrap_err().to_string();
    let message = refusal(
        "fatigue.sn_life(#{curve: #{Basquin: #{sf: 900, b: 0.1, endurance_limit: ()}},
            amplitude: 200});",
    );
    assert!(message.contains(&wanted), "{message}");
}

/// Each pane calculator and the library functions that do its work. The pane
/// lives in `app/`, so its list is read from the source text.
const CALCULATORS: &[(&str, &[&str])] = &[
    ("Flexibility", &["joints.shear_flexibility"]),
    (
        "Bonded",
        &[
            "joints.volkersen",
            "joints.goland_reissner",
            "joints.hart_smith",
            "joints.check_bond",
        ],
    ),
    (
        "Crippling",
        &[
            "metallic.gerard",
            "metallic.needham",
            "metallic.inter_rivet",
        ],
    ),
    (
        "Column",
        &["metallic.johnson_euler", "metallic.beam_column"],
    ),
    (
        "RambergOsgood",
        &[
            "metallic.ramberg_from_yield_and_ultimate",
            "metallic.ramberg_point",
        ],
    ),
    ("Sandwich", &["panels.sandwich_check"]),
    (
        "Notched",
        &[
            "panels.kt_infinite",
            "panels.point_stress",
            "panels.average_stress",
        ],
    ),
    (
        "Fatigue",
        &[
            "fatigue.rainflow",
            "fatigue.spectrum_life",
            "fatigue.sn_life",
        ],
    ),
    ("CrackGrowth", &["fatigue.grow"]),
];

/// The `<prefix>Name` items of the list that follows `head` in an app file.
fn listed(file: &str, head: &str, end: &str, prefix: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    let (_, rest) = text
        .split_once(head)
        .unwrap_or_else(|| panic!("no '{head}' in {file}"));
    let (body, _) = rest.split_once(end).unwrap();
    body.lines()
        .filter_map(|l| l.trim().strip_prefix(prefix))
        .map(|l| {
            l.chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect()
        })
        .collect()
}

#[test]
fn the_pane_and_the_script_interface_list_the_same_calculators() {
    let pane = listed(
        "checks/calc.rs",
        "pub const ALL: [Calculator;",
        "];",
        "Calculator::",
    );
    // What calc.list() and the application answer with.
    let by_name = listed("script/ops.rs", "pub const CALCULATORS:", "};", "C::");
    let here: Vec<&str> = CALCULATORS.iter().map(|c| c.0).collect();
    assert_eq!(pane, here, "the pane's list and this table differ");
    assert_eq!(pane, by_name, "the pane's list and calc.list() differ");

    let known: Vec<String> = sf_script::documented()
        .iter()
        .map(|d| format!("{}.{}", d.object, d.name()))
        .collect();
    for (calculator, functions) in CALCULATORS {
        for f in *functions {
            assert!(known.iter().any(|k| k == f), "{calculator}: no {f}");
        }
    }
}
