//! Stand-alone calculators: thin forms over the calculation crates. Each shows
//! its inputs, its intermediate values and its result; nothing is assumed that
//! is not shown in the form.

use super::{Field, FieldKind, Inputs, Trail};
use serde_json::{json, Map, Value};
use sf_model::{Model, PropertyData};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Calculator {
    Flexibility,
    Bonded,
    Crippling,
    Column,
    RambergOsgood,
    Sandwich,
    Notched,
    Fatigue,
    CrackGrowth,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    pub steps: Trail,
    pub warnings: Vec<String>,
    /// A fastener shear stiffness that may be written to a property.
    pub stiffness: Option<f64>,
}

const HUTH: &str = "Huth";
const METHODS: &[&str] = &[
    HUTH,
    "Swift (Douglas)",
    "Tate-Rosenfeld",
    "Boeing",
    "Grumman",
];
const PLANES: &[&str] = &["Single shear", "Double shear"];
const BONDED: &[&str] = &["Volkersen", "Goland-Reissner", "Hart-Smith"];
const LAPS: &[&str] = &["Single lap", "Double lap"];
const CRIPPLING: &[&str] = &["Gerard", "Needham (angle)", "Inter-rivet buckling"];
const SECTIONS: &[&str] = &[
    "Distorted unloaded edges",
    "Straight unloaded edges",
    "Two-corner section",
];
const COLUMNS: &[&str] = &["Johnson-Euler column", "Beam-column"];
const LATERAL: &[&str] = &[
    "Equal end moments",
    "Uniform load",
    "Central load",
    "Eccentric axial load",
];
const NOTCH: &[&str] = &["Point stress", "Average stress"];
const MEAN: &[&str] = &[
    "None",
    "Goodman",
    "Gerber",
    "Soderberg",
    "Morrow",
    "Smith-Watson-Topper",
];
const COUNTING: &[&str] = &["Repeating history", "Three-point", "Four-point"];
const COMPRESSIVE: &[&str] = &["Use the equation", "Ignore (take as zero)"];
const SOLID_WRINKLING: &[&str] = &[
    "Hoff-Mautner design (k = 0.5)",
    "Allen (k = 0.78)",
    "Williams (k = 0.825)",
    "Hoff-Mautner theory (k = 0.91)",
];
const HONEYCOMB_WRINKLING: &[&str] = &["Rounded (k = 0.82)", "Theoretical (k = 0.816)"];

pub const FLEXIBILITY_NOTE: &str = "The flexibility formulas and constants are verified against secondary sources only (docs/theory/SOURCES.md); only Huth covers double shear.";
/// Huth's joint types; the constants of each are the crate's own.
const HUTH_JOINTS: &[&str] = &[
    "Bolted metallic",
    "Riveted metallic",
    "Bolted graphite/epoxy",
];

fn huth_constants(joint: &str) -> sf_joints::flexibility::HuthConstants {
    use sf_joints::flexibility::HuthConstants;
    match joint {
        j if j == HUTH_JOINTS[1] => HuthConstants::riveted_metallic(),
        j if j == HUTH_JOINTS[2] => HuthConstants::bolted_composite(),
        _ => HuthConstants::bolted_metallic(),
    }
}

impl Calculator {
    pub const ALL: [Calculator; 9] = [
        Calculator::Flexibility,
        Calculator::Bonded,
        Calculator::Crippling,
        Calculator::Column,
        Calculator::RambergOsgood,
        Calculator::Sandwich,
        Calculator::Notched,
        Calculator::Fatigue,
        Calculator::CrackGrowth,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Calculator::Flexibility => "flexibility",
            Calculator::Bonded => "bonded",
            Calculator::Crippling => "crippling",
            Calculator::Column => "column",
            Calculator::RambergOsgood => "ramberg",
            Calculator::Sandwich => "sandwich",
            Calculator::Notched => "notched",
            Calculator::Fatigue => "fatigue",
            Calculator::CrackGrowth => "growth",
        }
    }

    pub fn from_key(key: &str) -> Option<Calculator> {
        Calculator::ALL.into_iter().find(|c| c.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Calculator::Flexibility => "Fastener flexibility",
            Calculator::Bonded => "Bonded joint",
            Calculator::Crippling => "Crippling",
            Calculator::Column => "Column / beam-column",
            Calculator::RambergOsgood => "Ramberg-Osgood",
            Calculator::Sandwich => "Sandwich panel",
            Calculator::Notched => "Notched laminate",
            Calculator::Fatigue => "S-N fatigue (rainflow)",
            Calculator::CrackGrowth => "Crack growth life",
        }
    }

    /// Takes a change made in the form. Choosing another Huth joint type puts
    /// its constants back, so that typed ones never carry over to it.
    pub fn set(self, values: &mut BTreeMap<String, String>, key: String, value: String) {
        if key == "huth_joint" {
            values.remove("huth_a");
            values.remove("huth_b");
        }
        values.insert(key, value);
    }

    pub fn fields(self, values: &BTreeMap<String, String>) -> Vec<Field> {
        let text = |k: &str| values.get(k).map_or("", |v| v.trim());
        let n = |g: &'static str, k: &str, l: &str, u: &'static str| Field {
            unit: u,
            ..Field::number(g, k, l, "")
        };
        let d = |g: &'static str, k: &str, l: &str, v: &'static str, u: &'static str| Field {
            unit: u,
            ..Field::number(g, k, l, v)
        };
        let c = |g: &'static str, k: &str, l: &str, v: f64, u: &'static str| Field {
            unit: u,
            ..Field::number(g, k, l, v.to_string())
        };
        let mut f = Vec::new();
        match self {
            Calculator::Flexibility => {
                f.push(Field::choice("Method", "method", "Method", METHODS));
                // First, so the constants behind the result are on screen.
                if matches!(text("method"), "" | HUTH) {
                    let constants = huth_constants(text("huth_joint"));
                    f.extend([
                        Field::choice("Huth constants", "huth_joint", "Joint type", HUTH_JOINTS),
                        Field::choice("Huth constants", "planes", "Shear planes", PLANES),
                        c("Huth constants", "huth_a", "Exponent a", constants.a, "-"),
                        c("Huth constants", "huth_b", "Constant b", constants.b, "-"),
                    ]);
                }
                f.extend([
                    n("Joint", "t1", "Sheet 1 thickness", "length"),
                    n("Joint", "e1", "Sheet 1 modulus", "stress"),
                    n("Joint", "t2", "Sheet 2 thickness", "length"),
                    n("Joint", "e2", "Sheet 2 modulus", "stress"),
                    n("Joint", "d", "Fastener diameter", "length"),
                    n("Joint", "ef", "Fastener modulus", "stress"),
                    n("Joint", "nu_f", "Fastener Poisson's ratio", "-"),
                ]);
            }
            Calculator::Bonded => {
                f.push(Field::choice("Method", "method", "Method", BONDED));
                let method = text("method");
                if method == BONDED[2] {
                    f.extend([
                        n("Adherends", "e1", "Outer adherend modulus", "stress"),
                        n("Adherends", "t1", "Outer adherend thickness", "length"),
                        n("Adherends", "e2", "Inner adherend modulus", "stress"),
                        n("Adherends", "t2", "Inner adherend thickness", "length"),
                        n("Adhesive", "g", "Shear modulus", "stress"),
                        n("Adhesive", "ta", "Thickness", "length"),
                        n("Adhesive", "strength", "Plastic shear strength", "stress"),
                        n("Adhesive", "plastic", "Plastic shear strain", "-"),
                        n("Joint", "overlap", "Overlap length", "length"),
                    ]);
                } else {
                    let single = method == BONDED[1];
                    if !single {
                        f.push(Field::choice("Joint", "lap", "Joint type", LAPS));
                    }
                    f.extend([
                        n("Adherends", "e1", "Adherend 1 modulus", "stress"),
                        n("Adherends", "t1", "Adherend 1 thickness", "length"),
                    ]);
                    if single {
                        f.push(n("Adherends", "nu", "Adherend Poisson's ratio", "-"));
                    } else {
                        f.extend([
                            n("Adherends", "e2", "Adherend 2 modulus", "stress"),
                            n("Adherends", "t2", "Adherend 2 thickness", "length"),
                        ]);
                    }
                    f.extend([
                        n("Adhesive", "g", "Shear modulus", "stress"),
                        n("Adhesive", "ta", "Thickness", "length"),
                    ]);
                    if single {
                        f.push(n("Adhesive", "ea", "Peel modulus", "stress"));
                    }
                    f.extend([
                        n("Joint", "overlap", "Overlap length", "length"),
                        n("Joint", "load", "Load per unit width", "force/length"),
                    ]);
                    f.extend([
                        n(
                            "Margin (optional)",
                            "shear_allow",
                            "Adhesive shear allowable",
                            "stress",
                        ),
                        n(
                            "Margin (optional)",
                            "peel_allow",
                            "Adhesive peel allowable",
                            "stress",
                        ),
                        n("Margin (optional)", "fs", "Factor of safety", "-"),
                        n("Margin (optional)", "fitting", "Fitting factor", "-"),
                    ]);
                }
            }
            Calculator::Crippling => {
                f.push(Field::choice("Method", "method", "Method", CRIPPLING));
                match text("method") {
                    m if m == CRIPPLING[1] => f.extend([
                        n("Angle", "a", "Flange width a", "length"),
                        n("Angle", "b", "Flange width b", "length"),
                        n("Angle", "t", "Thickness", "length"),
                        n("Material", "e", "Young's modulus", "stress"),
                        n("Material", "fcy", "Compressive yield", "stress"),
                        d(
                            "Material",
                            "cutoff",
                            "Cut-off as a multiple of yield",
                            "1",
                            "-",
                        ),
                    ]),
                    m if m == CRIPPLING[2] => f.extend([
                        n("Sheet", "pitch", "Fastener pitch", "length"),
                        n("Sheet", "t", "Sheet thickness", "length"),
                        n("Sheet", "e", "Young's modulus", "stress"),
                        n("Sheet", "nu", "Poisson's ratio", "-"),
                        n("Sheet", "fixity", "End fixity coefficient c", "-"),
                        n("Sheet", "fcy", "Cut-off stress (blank: none)", "stress"),
                    ]),
                    _ => f.extend([
                        Field::choice("Section", "section", "Section type", SECTIONS),
                        n("Section", "g", "g (flanges plus cuts)", "-"),
                        n("Section", "t", "Thickness", "length"),
                        n("Section", "area", "Section area", "length^2"),
                        n("Material", "e", "Young's modulus", "stress"),
                        n("Material", "fcy", "Compressive yield", "stress"),
                        d(
                            "Material",
                            "cutoff",
                            "Cut-off as a multiple of yield",
                            "1",
                            "-",
                        ),
                    ]),
                }
            }
            Calculator::Column => {
                f.push(Field::choice("Method", "method", "Method", COLUMNS));
                if text("method") == COLUMNS[1] {
                    f.extend([
                        n("Member", "length", "Length", "length"),
                        n("Member", "area", "Area", "length^2"),
                        n("Member", "i", "Second moment of area", "length^4"),
                        n("Member", "c", "Extreme fibre distance", "length"),
                        n("Member", "e", "Young's modulus", "stress"),
                        n("Loads", "p", "Axial compression", "force"),
                        Field::choice("Loads", "lateral", "Lateral load", LATERAL),
                        n(
                            "Loads",
                            "value",
                            "Moment, load, load per length or eccentricity",
                            "by lateral load: force*length, force, force/length or length",
                        ),
                    ]);
                } else {
                    f.extend([
                        n("Column", "length", "Length", "length"),
                        n("Column", "rho", "Radius of gyration", "length"),
                        n("Column", "fixity", "End fixity coefficient c", "-"),
                        n("Material", "e", "Young's modulus", "stress"),
                        n(
                            "Material",
                            "cutoff",
                            "Cut-off (crippling or yield) stress",
                            "stress",
                        ),
                    ]);
                }
            }
            Calculator::RambergOsgood => f.extend([
                n("Curve", "e", "Young's modulus", "stress"),
                n("Curve", "fy", "Yield strength (offset)", "stress"),
                // The crate's own offset, as its constructor sets it.
                Field {
                    unit: "-",
                    ..Field::number(
                        "Curve",
                        "offset",
                        "Offset strain",
                        sf_metallic::material::RambergOsgood::new(1.0, 1.0, 2.0)
                            .map_or_else(|_| String::new(), |r| r.offset.to_string()),
                    )
                },
                n("Exponent", "n", "Exponent n (blank: from ultimate)", "-"),
                n("Exponent", "fu", "Ultimate strength", "stress"),
                n("Exponent", "eu", "Total strain at ultimate", "-"),
                n("Point", "stress", "Stress to evaluate", "stress"),
            ]),
            Calculator::Sandwich => {
                for (g, p) in [("Face 1", "f1"), ("Face 2", "f2")] {
                    f.extend([
                        n(g, &format!("{p}_t"), "Thickness", "length"),
                        n(g, &format!("{p}_e"), "Modulus", "stress"),
                        n(g, &format!("{p}_nu"), "Poisson's ratio", "-"),
                        n(g, &format!("{p}_ft"), "Tension allowable", "stress"),
                        n(g, &format!("{p}_fc"), "Compression allowable", "stress"),
                        n(g, &format!("{p}_fs"), "Shear allowable", "stress"),
                    ]);
                }
                f.extend([
                    n("Core", "c", "Thickness", "length"),
                    n("Core", "gx", "Shear modulus x", "stress"),
                    n("Core", "gy", "Shear modulus y", "stress"),
                    n("Core", "ez", "Flatwise modulus", "stress"),
                    n(
                        "Core",
                        "cell",
                        "Honeycomb cell size (blank: solid core)",
                        "length",
                    ),
                    n("Core", "sx", "Shear allowable x", "stress"),
                    n("Core", "sy", "Shear allowable y", "stress"),
                    n("Core", "cc", "Compression allowable", "stress"),
                    n("Core", "ct", "Tension allowable", "stress"),
                    // The formula, and so the list of them, follows the core.
                    if text("cell").is_empty() {
                        Field::choice("Core", "wrinkle_solid", "Face wrinkling", SOLID_WRINKLING)
                    } else {
                        Field::choice(
                            "Core",
                            "wrinkle_honeycomb",
                            "Face wrinkling",
                            HONEYCOMB_WRINKLING,
                        )
                    },
                    d(
                        "Loads per width",
                        "nx",
                        "Nx (compression positive)",
                        "0",
                        "force/length",
                    ),
                    d(
                        "Loads per width",
                        "ny",
                        "Ny (compression positive)",
                        "0",
                        "force/length",
                    ),
                    d("Loads per width", "nxy", "Nxy", "0", "force/length"),
                    d("Loads per width", "mx", "Mx", "0", "force*length/length"),
                    d("Loads per width", "my", "My", "0", "force*length/length"),
                    d("Loads per width", "vx", "Vx", "0", "force/length"),
                    d("Loads per width", "vy", "Vy", "0", "force/length"),
                    n(
                        "Panel",
                        "a",
                        "Length a (blank: no overall buckling)",
                        "length",
                    ),
                    n("Panel", "b", "Width b", "length"),
                    n("Panel", "fs", "Factor of safety", "-"),
                ]);
            }
            Calculator::Notched => f.extend([
                Field::choice("Method", "method", "Criterion", NOTCH),
                n("Laminate", "ex", "Ex", "stress"),
                n("Laminate", "ey", "Ey", "stress"),
                n("Laminate", "gxy", "Gxy", "stress"),
                n("Laminate", "nuxy", "Poisson's ratio xy", "-"),
                n("Laminate", "unnotched", "Unnotched strength", "stress"),
                n("Hole", "radius", "Hole radius", "length"),
                n(
                    "Hole",
                    "distance",
                    "Characteristic distance d0 or a0",
                    "length",
                ),
                n("Hole", "width", "Plate width (blank: infinite)", "length"),
            ]),
            Calculator::Fatigue => f.extend([
                Field {
                    kind: FieldKind::Text,
                    ..n(
                        "History",
                        "history",
                        "Stress history (space or comma separated)",
                        "stress",
                    )
                },
                Field::choice("History", "counting", "Counting", COUNTING),
                n("S-N curve", "sf", "Basquin coefficient sf", "stress"),
                n("S-N curve", "b", "Basquin exponent b (negative)", "-"),
                n(
                    "S-N curve",
                    "limit",
                    "Endurance limit (blank: none)",
                    "stress",
                ),
                Field::choice("Mean stress", "mean", "Correction", MEAN),
                n(
                    "Mean stress",
                    "strength",
                    "Su, Sy or sf of the correction",
                    "stress",
                ),
                Field::choice(
                    "Mean stress",
                    "compressive",
                    "Compressive mean",
                    COMPRESSIVE,
                ),
                d("Damage", "critical", "Damage at failure", "1", "-"),
                n("Damage", "scatter", "Scatter factor on life", "-"),
            ]),
            Calculator::CrackGrowth => f.extend([
                n(
                    "Paris law",
                    "c",
                    "C",
                    "length/cycle per (stress*length^0.5)^m",
                ),
                n("Paris law", "m", "m", "-"),
                n("Crack", "ai", "Initial length", "length"),
                n("Crack", "af", "Final length", "length"),
                n("Crack", "beta", "Geometry factor beta (constant)", "-"),
                n("Loading", "max", "Maximum stress", "stress"),
                n("Loading", "min", "Minimum stress", "stress"),
                n(
                    "Crack",
                    "toughness",
                    "Fracture toughness (blank: not checked)",
                    "stress*length^0.5",
                ),
            ]),
        }
        f
    }

    /// Every input of the calculator, whichever method shows it. It is read off
    /// the form itself, so the form and scripts cannot drift apart.
    pub fn inputs(self) -> Vec<Field> {
        let one = |k: &str, v: &str| BTreeMap::from([(k.to_string(), v.to_string())]);
        // A cell size turns a solid core into a honeycomb, with its own input.
        let mut forms = vec![BTreeMap::new(), one("cell", "1")];
        for f in self.fields(&BTreeMap::new()) {
            if let FieldKind::Choice(options) = f.kind {
                forms.extend(options.iter().map(|o| one(&f.key, o)));
            }
        }
        let mut all: Vec<Field> = Vec::new();
        for f in forms.iter().flat_map(|form| self.fields(form)) {
            if !all.iter().any(|x| x.key == f.key) {
                all.push(f);
            }
        }
        all
    }

    /// What `calc.fields` gives: per input, the value `calc.run` would take
    /// from it (the worked example's, else the default) and its description.
    pub fn describe(self) -> Map<String, Value> {
        self.inputs()
            .into_iter()
            .map(|f| {
                let value = self
                    .example()
                    .iter()
                    .find(|x| x.0 == f.key)
                    .map_or(&*f.default, |x| x.1);
                let (kind, choices) = match f.kind {
                    FieldKind::Choice(c) => ("choice", c),
                    FieldKind::Text => ("text", &[][..]),
                    _ => ("number", &[][..]),
                };
                let entry = json!({
                    "value": value, "default_value": f.default, "unit": f.unit,
                    "label": f.label, "kind": kind, "choices": choices,
                });
                (f.key, entry)
            })
            .collect()
    }

    /// The inputs of a script, as the form holds them. Nothing is passed over:
    /// an unknown name, choice or kind of value is an error.
    pub fn read(self, given: &Value) -> Result<BTreeMap<String, String>, String> {
        let Some(given) = given.as_object() else {
            return Err("a map of inputs is needed".into());
        };
        let inputs = self.inputs();
        let name = self.key();
        let mut out = BTreeMap::new();
        for (key, value) in given {
            let Some(field) = inputs.iter().find(|f| f.key == *key) else {
                let names: Vec<&str> = inputs.iter().map(|f| f.key.as_str()).collect();
                return Err(format!(
                    "calculator '{name}' has no input '{key}'; its inputs are: {}",
                    names.join(", ")
                ));
            };
            // An entry of calc.fields passed back as it came. One left at its
            // default is left out, so that a default which follows another
            // input (the Huth constants) still follows it.
            let value = match value.get("default_value") {
                Some(default) => match value.get("value") {
                    Some(v) if v != default => v,
                    _ => continue,
                },
                None => value,
            };
            let wrong = |wanted: &str| {
                let shown = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_string);
                Err(format!(
                    "calculator '{name}': '{shown}' is not {wanted} input '{key}'"
                ))
            };
            let text = match (&field.kind, value) {
                (FieldKind::Choice(options), v) => {
                    match v.as_str().map(str::trim).filter(|t| options.contains(t)) {
                        Some(t) => t.to_string(),
                        None => {
                            return wrong(&format!(
                                "one of the allowed values ({}) of",
                                options.join(", ")
                            ))
                        }
                    }
                }
                (_, Value::Null) => String::new(),
                (_, Value::Number(n)) => n.to_string(),
                (FieldKind::Text, Value::String(s)) => s.clone(),
                (FieldKind::Text, _) => return wrong("text, as needed by"),
                (_, Value::String(s))
                    if s.trim().is_empty() || s.trim().parse::<f64>().is_ok_and(f64::is_finite) =>
                {
                    s.clone()
                }
                _ => return wrong("a number, as needed by"),
            };
            out.insert(key.clone(), text);
        }
        Ok(out)
    }

    /// Values that fill the form with a worked example. They are offered on
    /// request only and are not defaults.
    pub fn example(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Calculator::Flexibility => &[
                ("t1", "2"),
                ("e1", "72000"),
                ("t2", "2"),
                ("e2", "72000"),
                ("d", "4.8"),
                ("ef", "110000"),
                ("nu_f", "0.31"),
            ],
            Calculator::Bonded => &[
                ("e1", "70000"),
                ("t1", "2"),
                ("e2", "70000"),
                ("t2", "2"),
                ("g", "1000"),
                ("ta", "0.15"),
                ("overlap", "25"),
                ("load", "200"),
            ],
            Calculator::Crippling => &[
                ("g", "2"),
                ("t", "1.6"),
                ("area", "80"),
                ("e", "72000"),
                ("fcy", "400"),
            ],
            Calculator::Column => &[
                ("length", "600"),
                ("rho", "12"),
                ("fixity", "2"),
                ("e", "72000"),
                ("cutoff", "400"),
            ],
            Calculator::RambergOsgood => &[
                ("e", "72000"),
                ("fy", "450"),
                ("fu", "520"),
                ("eu", "0.09"),
                ("stress", "450"),
            ],
            Calculator::Sandwich => &[
                ("f1_t", "0.5"),
                ("f1_e", "70000"),
                ("f1_nu", "0.33"),
                ("f1_ft", "400"),
                ("f1_fc", "350"),
                ("f1_fs", "200"),
                ("f2_t", "0.5"),
                ("f2_e", "70000"),
                ("f2_nu", "0.33"),
                ("f2_ft", "400"),
                ("f2_fc", "350"),
                ("f2_fs", "200"),
                ("c", "12"),
                ("gx", "140"),
                ("gy", "90"),
                ("ez", "310"),
                ("cell", "6"),
                ("sx", "1.4"),
                ("sy", "0.9"),
                ("cc", "2.4"),
                ("ct", "3"),
                ("nx", "40"),
                ("mx", "200"),
                ("vx", "8"),
                ("a", "500"),
                ("b", "400"),
                ("fs", "1.5"),
            ],
            Calculator::Notched => &[
                ("ex", "70000"),
                ("ey", "70000"),
                ("gxy", "26923.0769"),
                ("nuxy", "0.3"),
                ("unnotched", "600"),
                ("radius", "3"),
                ("distance", "1"),
            ],
            Calculator::Fatigue => &[
                ("history", "-2 1 -3 5 -1 3 -4 4 -2"),
                ("counting", "Three-point"),
                ("sf", "900"),
                ("b", "-0.1"),
                ("scatter", "1"),
            ],
            Calculator::CrackGrowth => &[
                ("c", "1e-11"),
                ("m", "3"),
                ("ai", "0.001"),
                ("af", "0.01"),
                ("beta", "1"),
                ("max", "100"),
                ("min", "0"),
            ],
        }
    }

    pub fn run(self, values: &BTreeMap<String, String>) -> Result<Output, String> {
        let fields = self.fields(values);
        let i = Inputs::new(values, &fields);
        let mut out = Output::default();
        match self {
            Calculator::Flexibility => flexibility(&i, &mut out)?,
            Calculator::Bonded => bonded(&i, &mut out)?,
            Calculator::Crippling => crippling(&i, &mut out)?,
            Calculator::Column => column(&i, &mut out)?,
            Calculator::RambergOsgood => ramberg(&i, &mut out)?,
            Calculator::Sandwich => sandwich(&i, &mut out)?,
            Calculator::Notched => notched(&i, &mut out)?,
            Calculator::Fatigue => fatigue(&i, &mut out)?,
            Calculator::CrackGrowth => growth(&i, &mut out)?,
        }
        Ok(out)
    }
}

fn say<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn flexibility(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_joints::flexibility::{
        shear_flexibility, BoeingConstants, FlexibilityMethod, GrummanConstants, HuthConstants,
        JointGeometry, ShearPlanes, SwiftConstants, TateRosenfeldConstants,
    };
    let joint = JointGeometry {
        t1: i.positive("t1")?,
        e1: i.positive("e1")?,
        t2: i.positive("t2")?,
        e2: i.positive("e2")?,
        d: i.positive("d")?,
        ef: i.positive("ef")?,
        nu_f: i.num("nu_f")?,
    };
    let method = match i.text("method") {
        m if m == METHODS[1] => FlexibilityMethod::Swift(SwiftConstants::default()),
        m if m == METHODS[2] => FlexibilityMethod::TateRosenfeld(TateRosenfeldConstants::default()),
        m if m == METHODS[3] => FlexibilityMethod::Boeing(BoeingConstants::default()),
        m if m == METHODS[4] => FlexibilityMethod::Grumman(GrummanConstants::default()),
        _ => {
            let constants = HuthConstants {
                a: i.positive("huth_a")?,
                b: i.positive("huth_b")?,
            };

            let planes = if i.text("planes") == PLANES[1] {
                ShearPlanes::Double
            } else {
                ShearPlanes::Single
            };
            FlexibilityMethod::Huth { constants, planes }
        }
    };
    let f = shear_flexibility(&joint, method).map_err(say)?;
    out.steps.head("Working");
    for t in &f.terms {
        out.steps.num(t.name.to_string(), t.value);
    }
    out.steps.head("Result");
    out.steps.num("Shear compliance", f.compliance);
    out.steps.num("Shear stiffness", f.stiffness);
    out.stiffness = Some(f.stiffness);
    out.warnings.push(FLEXIBILITY_NOTE.into());
    Ok(())
}

fn bonded(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_joints::bonded::{
        check_bond, goland_reissner, hart_smith, volkersen, Adherend, BondAllowables,
        GolandReissnerInput, HartSmithInput, LapKind, VolkersenInput,
    };
    let t = &mut out.steps;
    let first = Adherend {
        e: i.positive("e1")?,
        t: i.positive("t1")?,
    };
    let (g, ta, overlap) = (i.positive("g")?, i.positive("ta")?, i.positive("overlap")?);
    let gr = i.text("method") == BONDED[1];
    let peaks = match i.text("method") {
        m if m == BONDED[2] => {
            let r = hart_smith(&HartSmithInput {
                outer: first,
                inner: Adherend {
                    e: i.positive("e2")?,
                    t: i.positive("t2")?,
                },
                shear_modulus: g,
                adhesive_thickness: ta,
                shear_strength: i.positive("strength")?,
                plastic_strain: i.num("plastic")?,
                overlap,
            })
            .map_err(say)?;
            t.head("Working");
            t.num("Elastic shear strain limit", r.elastic_strain);
            t.num("Elastic-plastic omega", r.omega);
            t.text("Yield state", format!("{:?}", r.state));
            t.num("Plastic length, soft end", r.plastic_length_soft_end);
            t.num("Plastic length, stiff end", r.plastic_length_stiff_end);
            t.num("Elastic length", r.elastic_length);
            t.head("Result");
            t.num("Joint strength per unit width (double lap)", r.strength);
            t.num("Elastic-limit strength", r.elastic_strength);
            t.num("Long-overlap strength", r.long_overlap_strength);
            out.warnings.push("The Hart-Smith long-overlap coefficients are unverified against print (docs/theory/SOURCES.md).".into());
            out.warnings.push("No margin was computed: the Hart-Smith method gives a joint strength and takes no allowable.".into());
            return Ok(());
        }
        m if m == BONDED[1] => {
            let r = goland_reissner(&GolandReissnerInput {
                adherend: first,
                poisson: i.num("nu")?,
                shear_modulus: g,
                peel_modulus: i.positive("ea")?,
                adhesive_thickness: ta,
                overlap,
                load: i.num("load")?,
            })
            .map_err(say)?;
            t.head("Working");
            t.num("Bending moment factor k", r.k);
            t.num("Transverse force factor k'", r.k_prime);
            t.num("Edge moment", r.edge_moment);
            t.num("Average shear stress", r.average_shear);
            t.head("Result");
            t.num("Peak shear stress", r.peak_shear);
            t.num("Peak peel stress", r.peak_peel);
            t.num("Peak adherend stress", r.max_adherend_stress);
            (r.peak_shear, r.peak_peel)
        }
        _ => {
            let r = volkersen(&VolkersenInput {
                kind: if i.text("lap") == LAPS[1] {
                    LapKind::Double
                } else {
                    LapKind::Single
                },
                adherend1: first,
                adherend2: Adherend {
                    e: i.positive("e2")?,
                    t: i.positive("t2")?,
                },
                shear_modulus: g,
                adhesive_thickness: ta,
                overlap,
                load: i.num("load")?,
                thermal: None,
            })
            .map_err(say)?;
            t.head("Working");
            t.num("Shear lag omega", r.omega);
            t.num("Average shear stress", r.average);
            t.num("Shear at x = -l/2", r.tau_start);
            t.num("Shear at x = +l/2", r.tau_end);
            t.head("Result");
            t.num("Peak shear stress", r.peak);
            if let Some(c) = r.concentration {
                t.num("Peak over average", c);
            }
            out.warnings.push(
                "The Volkersen solution was not compared with print (docs/theory/SOURCES.md)."
                    .into(),
            );
            (r.peak, 0.0)
        }
    };
    let shear = i.opt_positive("shear_allow")?;
    let peel = i.opt_positive("peel_allow")?;
    let Some(given) = shear.or(peel) else {
        out.warnings.push("No margin was computed: neither the adhesive shear allowable nor the peel allowable is given.".into());
        return Ok(());
    };
    let factors = sf_joints::Factors {
        safety: i.positive("fs")?,
        fitting: i.positive("fitting")?,
    };
    // The crate takes both allowables; a stand-in for a missing one only feeds
    // margins that are not reported.
    let allow = BondAllowables::new(shear.unwrap_or(given), peel.unwrap_or(given));
    let c = check_bond(peaks.0, peaks.1, &allow, factors).map_err(say)?;
    let both = shear.is_some() && peel.is_some();
    out.steps.head("Margins");
    for (label, wanted, m) in [
        ("Shear margin", shear.is_some(), c.shear_margin),
        ("Peel margin", peel.is_some(), c.peel_margin),
        ("Interaction margin", both, c.interaction_margin),
    ] {
        if let Some(m) = m.filter(|_| wanted) {
            out.steps.num(label, m);
        }
    }
    if shear.is_none() {
        out.warnings.push("Shear not checked: the adhesive shear allowable is missing. The interaction margin needs both.".into());
    }
    if !gr {
        out.warnings
            .push("Peel not checked: the Volkersen method gives no peel stress.".into());
    } else if peel.is_none() {
        out.warnings.push("Peel not checked: the adhesive peel allowable is missing. The interaction margin needs both.".into());
    }
    if both {
        out.warnings.push(
            "The shear-peel interaction exponents (2, 2) are this project's own choice.".into(),
        );
    }
    Ok(())
}

fn crippling(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_metallic::crippling::{
        gerard, inter_rivet, needham, AngleElement, FreeEdges, GerardCoefficients, GerardSection,
        NeedhamCoefficients,
    };
    let t = &mut out.steps;
    match i.text("method") {
        m if m == CRIPPLING[1] => {
            let angle = AngleElement {
                a: i.positive("a")?,
                b: i.positive("b")?,
                t: i.positive("t")?,
                edges: FreeEdges::Two,
            };
            let r = needham(
                &[angle],
                NeedhamCoefficients::default(),
                i.positive("e")?,
                i.positive("fcy")?,
                i.positive("cutoff")?,
            )
            .map_err(say)?;
            t.head("Result");
            t.num("Area", r.area);
            t.num("Crippling load", r.load);
            t.num("Crippling stress", r.stress);
        }
        m if m == CRIPPLING[2] => {
            let r = inter_rivet(
                i.positive("pitch")?,
                i.positive("t")?,
                i.positive("e")?,
                i.num("nu")?,
                i.positive("fixity")?,
                None,
                i.opt_positive("fcy")?,
            )
            .map_err(say)?;
            t.head("Result");
            t.num("Elastic buckling stress", r.elastic_stress);
            t.num("Inter-rivet buckling stress", r.stress);
        }
        _ => {
            let coefficients = match i.text("section") {
                s if s == SECTIONS[1] => GerardCoefficients::straight_edges(),
                s if s == SECTIONS[2] => GerardCoefficients::two_corner(),
                _ => GerardCoefficients::distorted_edges(),
            };
            let section = GerardSection {
                g: i.positive("g")?,
                thickness: i.positive("t")?,
                area: i.positive("area")?,
            };
            let r = gerard(
                &section,
                coefficients,
                i.positive("e")?,
                i.positive("fcy")?,
                i.positive("cutoff")?,
            )
            .map_err(say)?;
            t.head("Working");
            t.num("beta", coefficients.beta);
            t.num("m", coefficients.m);
            t.num("Fcc / Fcy", r.ratio);
            t.num("Cut-off stress", r.cutoff_stress);
            t.text(
                "Cut-off applied",
                if r.cutoff_applied { "yes" } else { "no" },
            );
            t.head("Result");
            t.num("Crippling stress", r.stress);
        }
    }
    out.warnings.push(
        "The Gerard and Needham constants were not compared with print (docs/theory/metallic.md)."
            .into(),
    );
    Ok(())
}

fn column(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_metallic::column::{beam_column, johnson_euler, BeamColumnData, Column, LateralLoad};
    let t = &mut out.steps;
    if i.text("method") == COLUMNS[1] {
        let data = BeamColumnData {
            length: i.positive("length")?,
            area: i.positive("area")?,
            i: i.positive("i")?,
            c: i.positive("c")?,
            e: i.positive("e")?,
        };
        let v = i.num("value")?;
        let load = match i.text("lateral") {
            x if x == LATERAL[1] => LateralLoad::Uniform(v),
            x if x == LATERAL[2] => LateralLoad::Central(v),
            x if x == LATERAL[3] => LateralLoad::Eccentric(v),
            _ => LateralLoad::EndMoments(v),
        };
        let r = beam_column(&data, i.num("p")?, load).map_err(say)?;
        t.head("Working");
        t.num("Euler load", r.euler_load);
        t.num("Primary moment", r.primary_moment);
        t.num("Approximate moment M0 / (1 - P/Pe)", r.approximate_moment);
        t.head("Result");
        t.num("Maximum moment", r.max_moment);
        t.num("Maximum stress", r.max_stress);
    } else {
        let c = Column {
            length: i.positive("length")?,
            radius_of_gyration: i.positive("rho")?,
            fixity: i.positive("fixity")?,
        };
        let r = johnson_euler(&c, i.positive("e")?, i.positive("cutoff")?).map_err(say)?;
        t.head("Working");
        t.num("Effective slenderness", r.slenderness);
        t.num("Transition slenderness", r.transition_slenderness);
        t.num("Euler stress", r.euler_stress);
        t.num("Johnson stress", r.johnson_stress);
        t.text("Regime", format!("{:?}", r.regime));
        t.head("Result");
        t.num("Allowable column stress", r.stress);
    }
    Ok(())
}

fn ramberg(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_metallic::material::RambergOsgood;
    let (e, fy, offset) = (i.positive("e")?, i.positive("fy")?, i.positive("offset")?);
    let curve = match i.opt_positive("n")? {
        Some(n) => {
            let c = RambergOsgood {
                e,
                yield_stress: fy,
                offset,
                n,
            };
            c.validate().map_err(say)?;
            c
        }
        None => RambergOsgood::from_yield_and_ultimate(
            e,
            fy,
            offset,
            i.positive("fu")?,
            i.positive("eu")?,
        )
        .map_err(say)?,
    };
    let p = curve.point(i.num("stress")?).map_err(say)?;
    let t = &mut out.steps;
    t.head("Curve");
    t.num("Exponent n", curve.n);
    t.head("At the stress");
    t.num("Stress", p.stress);
    t.num("Total strain", p.strain);
    t.num("Plastic strain", p.plastic_strain);
    t.num("Tangent modulus", p.tangent_modulus);
    t.num("Secant modulus", p.secant_modulus);
    Ok(())
}

fn sandwich(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_panels::sandwich::{
        check, Core, Face, HoneycombWrinkling, SandwichLoads, SandwichOptions, SandwichPanel,
        SolidWrinkling, WrinklingModel,
    };
    let face = |p: &str| -> Result<Face, String> {
        Ok(Face {
            thickness: i.positive(&format!("{p}_t"))?,
            modulus: i.positive(&format!("{p}_e"))?,
            poisson: i.num(&format!("{p}_nu"))?,
            tension_allowable: i.opt_positive(&format!("{p}_ft"))?,
            compression_allowable: i.opt_positive(&format!("{p}_fc"))?,
            shear_allowable: i.opt_positive(&format!("{p}_fs"))?,
        })
    };
    let core = Core {
        thickness: i.positive("c")?,
        shear_modulus_x: i.positive("gx")?,
        shear_modulus_y: i.positive("gy")?,
        flatwise_modulus: i.positive("ez")?,
        cell_size: i.opt_positive("cell")?,
        shear_allowable_x: i.opt_positive("sx")?,
        shear_allowable_y: i.opt_positive("sy")?,
        compression_allowable: i.opt_positive("cc")?,
        tension_allowable: i.opt_positive("ct")?,
    };
    let honeycomb = core.cell_size.is_some();
    let panel = SandwichPanel {
        face1: face("f1")?,
        face2: face("f2")?,
        core,
    };
    let loads = SandwichLoads {
        nx: i.num("nx")?,
        ny: i.num("ny")?,
        nxy: i.num("nxy")?,
        mx: i.num("mx")?,
        my: i.num("my")?,
        vx: i.num("vx")?,
        vy: i.num("vy")?,
        ..SandwichLoads::default()
    };
    let options = SandwichOptions {
        safety_factor: i.positive("fs")?,
        panel_size: match (i.opt_positive("a")?, i.opt_positive("b")?) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        },
        wrinkling: if honeycomb {
            WrinklingModel::Honeycomb(match i.text("wrinkle_honeycomb") {
                x if x == HONEYCOMB_WRINKLING[1] => HoneycombWrinkling::Theoretical,
                _ => HoneycombWrinkling::Rounded,
            })
        } else {
            WrinklingModel::Solid(match i.text("wrinkle_solid") {
                x if x == SOLID_WRINKLING[1] => SolidWrinkling::Allen,
                x if x == SOLID_WRINKLING[2] => SolidWrinkling::Plantema,
                x if x == SOLID_WRINKLING[3] => SolidWrinkling::HoffMautnerTheory,
                _ => SolidWrinkling::HoffMautnerDesign,
            })
        },
        ..SandwichOptions::default()
    };
    let r = check(&panel, &loads, &options).map_err(say)?;
    let t = &mut out.steps;
    t.head("Stiffness");
    t.num(
        "Distance between face centroids",
        r.stiffness.face_separation,
    );
    t.num("Bending stiffness (thick faces)", r.stiffness.bending_thick);
    t.num("Shear stiffness x", r.stiffness.shear_x);
    t.num("Shear stiffness y", r.stiffness.shear_y);
    t.head("Stresses");
    for (k, s) in r.face_stress.iter().enumerate() {
        t.list(
            format!("Face {} stress x, y, xy (tension positive)", k + 1),
            &[s.x, s.y, s.xy],
        );
    }
    t.list("Core shear x, y", &r.core_shear);
    t.head("Modes (applied, allowable)");
    for m in &r.modes {
        let face = m.face.map_or(String::new(), |f| format!(" face {f}"));
        t.text(
            format!("{:?}{face}", m.mode),
            format!(
                "{} against {}, margin {}",
                super::format_number(m.applied),
                super::format_number(m.allowable),
                super::format_number(m.margin)
            ),
        );
    }
    if let Some(m) = r.governing.and_then(|g| r.modes.get(g)) {
        t.head("Result");
        t.num("Minimum margin", m.margin);
        t.text("Governing mode", format!("{:?}", m.mode));
    }
    out.warnings
        .extend(r.not_checked.iter().map(|x| format!("Not checked: {x}")));
    out.warnings.push(
        "Faces are treated as isotropic; shear buckling is approximate; the wrinkling and dimpling coefficients are from memory and unverified.".into(),
    );
    Ok(())
}

fn notched(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_panels::notched::{average_stress, kt_infinite, point_stress, HoleWidth, Orthotropy};
    let ortho = Orthotropy {
        ex: i.positive("ex")?,
        ey: i.positive("ey")?,
        gxy: i.positive("gxy")?,
        nuxy: i.num("nuxy")?,
    };
    let kt = kt_infinite(&ortho).map_err(say)?.kt;
    let (radius, distance, unnotched) = (
        i.positive("radius")?,
        i.positive("distance")?,
        i.positive("unnotched")?,
    );
    let width = i
        .opt_positive("width")?
        .map_or(HoleWidth::Infinite, HoleWidth::Heywood);
    let r = if i.text("method") == NOTCH[1] {
        average_stress(kt, radius, distance, unnotched, width)
    } else {
        point_stress(kt, radius, distance, unnotched, width)
    }
    .map_err(say)?;
    let t = &mut out.steps;
    t.head("Working");
    t.num("Kt, infinite plate", kt);
    t.num("xi", r.xi);
    t.num("Notched / unnotched (infinite plate)", r.ratio_infinite);
    t.num("Finite width factor", r.width_factor);
    t.head("Result");
    t.num("Notched / unnotched", r.ratio);
    t.num("Notched strength", r.strength);
    out.warnings.push("The characteristic distance is a test-derived value for this laminate; it is not a material constant.".into());
    Ok(())
}

/// Numbers separated by spaces, commas, semicolons or new lines.
fn history(text: &str) -> Result<Vec<f64>, String> {
    let mut out = Vec::new();
    for p in text
        .split([' ', ',', ';', '\n', '\r', '\t'])
        .filter(|p| !p.is_empty())
    {
        match p.parse::<f64>() {
            Ok(v) if v.is_finite() => out.push(v),
            _ => return Err(format!("Stress history: '{p}' is not a number")),
        }
    }
    if out.len() < 2 {
        return Err("Stress history is required: enter at least two values".into());
    }
    Ok(out)
}

fn fatigue(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_fatigue::spectrum::{rainflow, LoadCycle, RainflowMethod};
    use sf_fatigue::stress_life::{spectrum_life, CompressiveMean, MeanStress, SnCurve};
    let h = history(i.text("history"))?;
    let method = match i.text("counting") {
        x if x == COUNTING[1] => RainflowMethod::ThreePoint,
        x if x == COUNTING[2] => RainflowMethod::FourPoint,
        _ => RainflowMethod::Repeating,
    };
    let counted = rainflow(&h, method).map_err(say)?;
    let curve = SnCurve::Basquin {
        sf: i.positive("sf")?,
        b: i.num("b")?,
        endurance_limit: i.opt_positive("limit")?,
    };
    let strength = || i.positive("strength");
    let mean = match i.text("mean") {
        x if x == MEAN[1] => MeanStress::Goodman {
            ultimate: strength()?,
        },
        x if x == MEAN[2] => MeanStress::Gerber {
            ultimate: strength()?,
        },
        x if x == MEAN[3] => MeanStress::Soderberg {
            yield_strength: strength()?,
        },
        x if x == MEAN[4] => MeanStress::Morrow { sf: strength()? },
        x if x == MEAN[5] => MeanStress::Swt,
        _ => MeanStress::None,
    };
    let cycles: Vec<LoadCycle> = counted.cycles.iter().map(|c| c.load_cycle()).collect();
    let life = spectrum_life(
        &cycles,
        &curve,
        mean,
        if i.text("compressive") == COMPRESSIVE[1] {
            CompressiveMean::Ignore
        } else {
            CompressiveMean::Equation
        },
        i.positive("critical")?,
        i.positive("scatter")?,
    )
    .map_err(say)?;
    let t = &mut out.steps;
    t.head("Rainflow cycles (range, mean, count: equivalent amplitude, life)");
    t.num("Cycles counted", counted.cycles.len() as f64);
    for (c, e) in counted.cycles.iter().zip(&life.equivalents).take(60) {
        let n = curve
            .life(e.amplitude)
            .map_err(say)?
            .cycles
            .map_or_else(|| "run-out".into(), super::format_number);
        t.text(
            format!(
                "{}, {}, {}",
                super::format_number(c.range),
                super::format_number(c.mean),
                super::format_number(c.count)
            ),
            format!("{}, {n}", super::format_number(e.amplitude)),
        );
    }
    t.head("Result");
    t.num("Damage per history", life.miner.damage_per_block);
    match (life.miner.blocks_to_failure, life.miner.factored_blocks) {
        (Some(b), Some(f)) => {
            t.num("Histories to failure", b);
            t.num("Histories to failure / scatter factor", f);
        }
        _ => t.text("Histories to failure", "no damage: unlimited"),
    }
    out.warnings
        .push("Linear (Miner) damage takes no account of load order.".into());
    Ok(())
}

fn growth(i: &Inputs, out: &mut Output) -> Result<(), String> {
    use sf_fatigue::growth::{grow, Compression, GrowthLaw, GrowthOptions};
    use sf_fatigue::sif::Geometry;
    use sf_fatigue::spectrum::LoadCycle;
    let law = GrowthLaw::Paris {
        c: i.positive("c")?,
        m: i.positive("m")?,
        compression: Compression::Clip,
    };
    let geometry = Geometry::Constant(i.positive("beta")?);
    let cycle = LoadCycle {
        max: i.num("max")?,
        min: i.num("min")?,
        count: 1.0,
    };
    let (ai, af) = (i.positive("ai")?, i.positive("af")?);
    let options = GrowthOptions {
        toughness: i.opt_positive("toughness")?,
        max_blocks: 1_000_000_000,
        ..GrowthOptions::default()
    };
    let r = grow(law, &geometry, &[cycle], ai, af, options).map_err(say)?;
    let t = &mut out.steps;
    t.head("Working");
    t.num("Stress range used", cycle.max - cycle.min.max(0.0));
    t.num("Integration steps", r.steps as f64);
    let every = (r.history.len() / 8).max(1);
    for p in r.history.iter().step_by(every) {
        t.num(
            format!("Crack length at {} cycles", super::format_number(p[0])),
            p[1],
        );
    }
    t.head("Result");
    t.num("Cycles", r.cycles);
    t.num("Final crack length", r.final_length);
    t.text("Stopped by", format!("{:?}", r.end));
    out.warnings.push("Paris law with a constant geometry factor; no threshold, mean-stress or retardation effect.".into());
    Ok(())
}

/// Writes a fastener shear stiffness to a bush or spring property.
pub fn write_stiffness(model: &mut Model, pid: u32, axis: usize, k: f64) -> Result<(), String> {
    if !(k > 0.0 && k.is_finite()) {
        return Err("there is no stiffness to write".into());
    }
    match model.properties.get_mut(&pid).map(|p| &mut p.data) {
        Some(PropertyData::Spring { k: own, .. }) => *own = k,
        Some(PropertyData::Bush { k: own, .. }) => {
            own[(axis + 1) % 3] = k;
            own[(axis + 2) % 3] = k;
        }
        Some(_) => return Err(format!("property {pid} is not a spring or bush property")),
        None => return Err(format!("property {pid} is not in the model")),
    }
    Ok(())
}
