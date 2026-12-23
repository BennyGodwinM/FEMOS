//! No file may crash or hang the STEP reader: every fixture is fed back
//! damaged, from a fixed seed. Whatever the damage, the answer is geometry
//! holding only finite numbers, or an error.

use sf_step::{import_step, Limits, Options};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::Instant;

const BAD: [&str; 22] = [
    "NaN",
    "1.E999",
    "-1.E308",
    "1.E300",
    "1.E-300",
    "0.",
    "-1.",
    "0",
    "-1",
    "99999999999999999999",
    "4294967296",
    "",
    "$",
    "*",
    "()",
    "(())",
    "#0",
    "#1",
    "#999999",
    "'é€'",
    ".T.",
    ".BOGUS.",
];

fn next(seed: &mut u64) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 1) as usize
}

/// Byte ranges of the numbers and references in a file.
fn tokens(b: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'#' || b[i] == b'-' || b[i].is_ascii_digit() {
            let from = i;
            i += 1;
            while i < b.len() && (b[i].is_ascii_digit() || b".E+-".contains(&b[i])) {
                i += 1;
            }
            out.push((from, i));
        } else {
            i += 1;
        }
    }
    out
}

fn mutate(original: &[u8], seed: &mut u64) -> Vec<u8> {
    let mut b = original.to_vec();
    for _ in 0..1 + next(seed) % 3 {
        if b.len() < 16 {
            break;
        }
        match next(seed) % 6 {
            // A number or reference replaced by something hostile.
            0 | 1 => {
                let t = tokens(&b);
                if !t.is_empty() {
                    let (a, z) = t[next(seed) % t.len()];
                    let with = if next(seed).is_multiple_of(2) {
                        BAD[next(seed) % BAD.len()].as_bytes().to_vec()
                    } else {
                        let (c, d) = t[next(seed) % t.len()];
                        b[c..d].to_vec()
                    };
                    b.splice(a..z, with);
                }
            }
            2 => {
                let at = next(seed) % b.len();
                b[at] = (next(seed) % 256) as u8;
            }
            3 => b.truncate(next(seed) % b.len()),
            4 => {
                let at = next(seed) % b.len();
                let n = (next(seed) % 200).min(b.len() - at);
                b.drain(at..at + n);
            }
            _ => {
                let at = next(seed) % b.len();
                let n = (next(seed) % 400).min(b.len() - at);
                let copy = b[at..at + n].to_vec();
                let to = next(seed) % b.len();
                b.splice(to..to, copy);
            }
        }
    }
    b
}

#[test]
fn mutated_files_never_panic() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut files = Vec::new();
    for folder in ["step", "step-gmsh"] {
        let Ok(list) = std::fs::read_dir(root.join(folder)) else {
            continue;
        };
        for f in list.flatten() {
            let path = f.path();
            if path.extension().is_some_and(|e| e == "stp" || e == "step") {
                files.push(path);
            }
        }
    }
    files.sort();
    assert!(!files.is_empty());
    let cases = std::env::var("STRESSFIELD_STEP_MUTATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300);
    // Small caps, so that a runaway file is refused rather than obeyed.
    let options = Options {
        max_instances: 8,
        limits: Limits {
            max_entities: 20_000,
            max_values: 500_000,
            ..Limits::default()
        },
        ..Options::default()
    };
    let (mut failures, mut run, mut read) = (Vec::new(), 0, 0);
    let mut slowest = (0.0, String::new());
    for path in &files {
        let original = std::fs::read(path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let mut seed = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
            (h ^ u64::from(c)).wrapping_mul(0x1000_0000_01b3)
        });
        for case in 0..cases {
            let bytes = mutate(&original, &mut seed);
            let start = Instant::now();
            let result = catch_unwind(AssertUnwindSafe(|| {
                import_step(&bytes, &options, &|_, _| true)
            }));
            let took = start.elapsed().as_secs_f64();
            if took > slowest.0 {
                slowest = (took, format!("{name} case {case}"));
            }
            run += 1;
            match result {
                Err(_) => failures.push(format!("{name} case {case}: panic")),
                Ok(Ok(i)) => {
                    read += 1;
                    let finite = i
                        .geometry
                        .points
                        .values()
                        .all(|p| p.xyz.iter().all(|v| v.is_finite()));
                    if !finite {
                        failures.push(format!("{name} case {case}: a number that is not finite"));
                    }
                }
                Ok(Err(e)) => assert!(!e.to_string().is_empty()),
            }
        }
    }
    println!(
        "sf-step: {run} mutated inputs, {read} still imported; slowest {:.2} s ({})",
        slowest.0, slowest.1
    );
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(slowest.0 < 20.0, "{slowest:?}");
}
