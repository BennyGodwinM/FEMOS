//! `calc.run` and `calc.fields` through real scripts: nothing is taken silently.

use super::run::Outcome;
use super::*;
use crate::settings::Settings;
use sf_script::Level;
use std::collections::BTreeMap;

fn go(source: &str) -> (Outcome, Vec<String>) {
    let mut s = AppState::new(Settings::default(), None);
    let mut out = Vec::new();
    let mut take = |_: Level, text: &str| out.push(text.to_string());
    let r = run_blocking(&mut s, source.to_string(), None, BTreeMap::new(), &mut take);
    (r, out)
}

fn ok(source: &str) -> Vec<String> {
    let (r, out) = go(source);
    assert!(r.is_ok(), "{r:?}\n{out:?}\n{source}");
    out
}

fn refusal(source: &str) -> String {
    let (r, out) = go(source);
    match r {
        Err(e) => e.message,
        Ok(_) => panic!("accepted: {source}\n{out:?}"),
    }
}

const KEYS: [&str; 9] = [
    "flexibility",
    "bonded",
    "crippling",
    "column",
    "ramberg",
    "sandwich",
    "notched",
    "fatigue",
    "growth",
];

const CHOICES: [(&str, &str); 13] = [
    ("flexibility", "method"),
    ("flexibility", "huth_joint"),
    ("flexibility", "planes"),
    ("bonded", "method"),
    ("bonded", "lap"),
    ("crippling", "method"),
    ("crippling", "section"),
    ("column", "method"),
    ("column", "lateral"),
    ("notched", "method"),
    ("fatigue", "counting"),
    ("fatigue", "mean"),
    ("fatigue", "compressive"),
];

const SANDWICH_CHOICES: [(&str, &str); 2] = [
    ("sandwich", "wrinkle_solid"),
    ("sandwich", "wrinkle_honeycomb"),
];

#[test]
fn a_misspelt_input_is_refused_with_the_names_there_are() {
    for key in KEYS {
        let why = refusal(&format!("calc.run(\"{key}\", #{{thicknes: 1}});"));
        assert!(why.contains(&format!("calculator '{key}'")), "{why}");
        assert!(why.contains("no input 'thicknes'"), "{why}");
        let names = ok(&format!(
            "for k in calc.fields(\"{key}\").keys() {{ print(k); }}"
        ));
        assert!(!names.is_empty());
        for name in names {
            assert!(why.contains(&name), "{key}: {name} is not in: {why}");
        }
    }
}

#[test]
fn a_wrong_choice_is_refused_with_the_allowed_values() {
    for (key, input) in CHOICES.into_iter().chain(SANDWICH_CHOICES) {
        let why = refusal(&format!("calc.run(\"{key}\", #{{{input}: \"nonsense\"}});"));
        assert!(
            why.contains(&format!("calculator '{key}'"))
                && why.contains(&format!("input '{input}'"))
                && why.contains("'nonsense'"),
            "{why}"
        );
        let choices = ok(&format!(
            "for c in calc.fields(\"{key}\")[\"{input}\"].choices {{ print(c); }}"
        ));
        assert!(choices.len() > 1);
        for c in choices {
            assert!(why.contains(&c), "{key}.{input}: {c} is not in: {why}");
        }
    }
}

#[test]
fn a_value_of_the_wrong_type_is_refused() {
    for (source, wanted) in [
        ("calc.run(\"column\", #{length: true});", "'length'"),
        ("calc.run(\"column\", #{length: \"long\"});", "'long'"),
        ("calc.run(\"column\", #{method: 2});", "'method'"),
        ("calc.run(\"fatigue\", #{history: false});", "'history'"),
        ("calc.run(\"column\", #{length: [1]});", "'length'"),
    ] {
        let why = refusal(source);
        assert!(why.contains(wanted), "{source}: {why}");
    }
}

#[test]
fn the_fields_of_a_calculator_are_all_its_inputs_and_run_as_they_are() {
    let out = ok(r#"
        let f = calc.fields("column");
        print(f.contains("area") && f.contains("lateral"));
        print(f.length.value);
        print(f.length.unit);
        print(f.area.default_value == "");
        print(f.lateral.choices.len());
        let r = calc.run("column", f);
        for s in r.steps { if s.label == "Allowable column stress" { print(s.value.to_int()); } }
        "#);
    assert_eq!(out, ["true", "600", "length", "true", "4", "329"]);
}

/// The constants of a joint type must not stay behind when a script changes it.
#[test]
fn huth_constants_passed_back_still_follow_the_joint_type() {
    let out = ok(r#"
        let f = calc.fields("flexibility");
        f.huth_joint = "Riveted metallic";
        let a = calc.run("flexibility", f);
        f.huth_a = 0.4;
        f.huth_b.value = "2.2";
        let b = calc.run("flexibility", f);
        let of = |r| { for s in r.steps { if s.label == "Shear compliance" { return s.value; } } };
        print(of.call(a) == of.call(b));
        print(of.call(a) > 2.8e-5 && of.call(a) < 2.9e-5);
        "#);
    assert_eq!(out, ["true", "true"]);
}

const BOND: &str = r#"
    let f = #{e1: 70000, t1: 2, e2: 70000, t2: 2, nu: 0.3, g: 1000, ta: 0.15, ea: 3000,
        overlap: 25, load: 200, fs: 1.5, fitting: 1, method: "Goland-Reissner"};
    let show = |r| {
        for s in r.steps { if s.label.ends_with("margin") { print(s.label); } }
        for w in r.warnings { print(w); }
    };
"#;

#[test]
fn a_bond_with_one_allowable_gets_that_margin_and_says_what_was_left_out() {
    for (given, margin, missing) in [
        ("shear_allow", "Shear margin", "Peel not checked"),
        ("peel_allow", "Peel margin", "Shear not checked"),
    ] {
        let out = ok(&format!(
            "{BOND} f.{given} = 40; show.call(calc.run(\"bonded\", f));"
        ));
        assert_eq!(out[0], margin, "{out:?}");
        assert!(
            out[1].starts_with(missing) && out[1].contains("allowable is missing"),
            "{out:?}"
        );
        assert_eq!(out.len(), 2, "{out:?}");
    }
}

#[test]
fn a_bond_with_no_allowable_says_that_no_margin_was_computed() {
    let out = ok(&format!("{BOND} show.call(calc.run(\"bonded\", f));"));
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(out[0].starts_with("No margin was computed"), "{out:?}");
}

/// Every form the pane can show, against what a script is told and may set.
#[test]
fn calc_fields_lists_every_input_the_pane_shows() {
    use crate::checks::calc::Calculator;
    use crate::checks::FieldKind;
    let mut choices_seen = Vec::new();
    for c in Calculator::ALL {
        let mut listed = ok(&format!(
            "for k in calc.fields(\"{}\").keys() {{ print(k); }}",
            c.key()
        ));
        listed.sort();
        let described = c.inputs();
        let mut keys: Vec<String> = described.iter().map(|f| f.key.clone()).collect();
        keys.sort();
        assert_eq!(listed, keys, "{}", c.key());

        let mut forms = vec![BTreeMap::new()];
        forms.push(BTreeMap::from([("cell".to_string(), "6".to_string())]));
        for f in &described {
            match f.kind {
                FieldKind::Choice(options) => {
                    choices_seen.push((c.key(), f.key.clone()));
                    forms.extend(
                        options
                            .iter()
                            .map(|o| BTreeMap::from([(f.key.clone(), o.to_string())])),
                    );
                }
                FieldKind::Number => assert!(!f.unit.is_empty(), "{}.{}", c.key(), f.key),
                _ => {}
            }
        }
        for form in forms {
            for shown in c.fields(&form) {
                assert!(keys.contains(&shown.key), "{}.{}", c.key(), shown.key);
            }
        }
    }
    let mut tried: Vec<(&str, String)> = CHOICES
        .into_iter()
        .chain(SANDWICH_CHOICES)
        .map(|(c, k)| (c, k.to_string()))
        .collect();
    tried.sort();
    choices_seen.sort();
    assert_eq!(choices_seen, tried, "a choice input has no refusal test");
}
