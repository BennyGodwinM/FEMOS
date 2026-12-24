//! No deck may crash, hang or exhaust the reader: every fixture deck is fed
//! back damaged, from a fixed seed. Whatever the damage, the answer is a model
//! holding only finite numbers, or an error that names a line.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use sf_calculix::{read_inp_file_with, read_inp_with, Error, Imported, ReadOptions};

/// A case that takes this long counts as a hang. Far above any real case, so
/// that a busy machine does not fail the run.
const HANG_SECONDS: u64 = 60;

const EXTENSION: &str = "inp";

/// Numbers that must never get through as they are, and some that stress ids.
const BAD: [&str; 18] = [
    "NaN",
    "Infinity",
    "-inf",
    "1.0E+999",
    "1.+999",
    "********",
    "",
    "99999999999999999999",
    "4294967295",
    "4294967296",
    "-1",
    "0",
    "1.0E+300",
    "-1.0+308",
    "THRU",
    "abc",
    "1.0.0",
    "é€",
];

/// Lines a hostile or broken deck might hold, dropped into real decks.
const INSERTS: [&str; 39] = [
    "*NSET, NSET=A, GENERATE\n1, 4294967295",
    "*NSET, NSET=B, GENERATE\n1, 9000000",
    "*ELSET, ELSET=C, GENERATE\n1, 4000000, 0",
    "*NSET, NSET=D\nD, D, D, D",
    "*NSET, NSET=SF_NALL\nSF_NALL, SF_NALL, SF_NALL, SF_NALL, SF_NALL, SF_NALL, SF_NALL, SF_NALL",
    "*INCLUDE, INPUT=nowhere.inp",
    "*INCLUDE",
    "*STEP",
    "*END STEP",
    "*ELEMENT",
    "*ELEMENT, TYPE=C3D20\n1, 1, 2,",
    "*ELEMENT, TYPE=DCOUP3D\n4294967295, 1",
    "*NODE\n4294967295, 1e308, 1e308, 1e308",
    "*EQUATION\n4294967295\n1, 1, 1.",
    "*CLOAD\n1, 1, 1e308\n1, 1, 1e308",
    "*DLOAD\n1, P, 1e308\n1, P, 1e308\n1, P1, 1e308\n1, P1, 1e308",
    "*DLOAD\n1, GRAV, 1e308, 1e200, 1e200, 0.",
    "*DLOAD\n1, CENTRIF, 1e308, 1e308, 0., 0., 1e200, 1e200, 0.",
    "*ORIENTATION, NAME=Q\n1e200, 1e200, 0., -1e200, 1e200, 0.",
    "*TRANSFORM, NSET=SF_NALL, TYPE=C\n1e308, 0, 0, -1e308, 0, 0",
    "*BOUNDARY\n1, 1, 4294967295",
    "*SHELL SECTION, ELSET=NOPE, MATERIAL=NOPE",
    "*SOLID SECTION",
    "*RIGID BODY, NSET=SF_NALL, REF NODE=1",
    "*COUPLING, REF NODE=1, SURFACE=S\n*KINEMATIC\n4294967295, 4294967295",
    "*MATERIAL, NAME=",
    "*MATERIAL, NAME=Z\n*ELASTIC, TYPE=ENGINEERING CONSTANTS\n1e-308, 1e308, 1e308, 0, 1e308",
    "*BEAM SECTION, ELSET=SF_NALL, SECTION=RECT, MATERIAL=M\n1e200, 1e200",
    "*FREQUENCY\n1e308, 1e308, -1e308",
    "*TEMPERATURE\nSF_NALL, NaN",
    "*HEADING",
    "*",
    "**",
    ",,,,,,,",
    "*MATERIAL, NAME=Y\n*ELASTIC\n1., .3\n*ELEMENT, TYPE=B31, ELSET=HB\n4294967000, 1, 2\n*BEAM SECTION, ELSET=HB, MATERIAL=Y, SECTION=RECT\n1e200, 1e200\n1., 1., 1.",
    "*ELEMENT, TYPE=S4, ELSET=HS\n4294967001, 1, 2, 3, 4\n*SHELL SECTION, ELSET=HS, MATERIAL=Y, OFFSET=1e200\n1e200",
    "*ELEMENT, TYPE=S8R, ELSET=HC\n4294967002, 1, 2, 3, 4, 1, 2, 3, 4\n*SHELL SECTION, ELSET=HC, COMPOSITE, OFFSET=1e200\n1e308, , Y\n1e308, , Y",
    "*STEP\n*STATIC\n*CLOAD\n1, 4, 1.\n*END STEP",
    "*SURFACE, NAME=S, TYPE=NODE\nSF_NALL",
];

#[test]
fn mutated_decks_never_panic() {
    let mut cases = Vec::new();
    for (name, text) in fixtures() {
        let seed = hash(&name);
        for m in mutations(&text, seed) {
            cases.push((format!("{name} (seed {seed:#x}): {}", m.0), m.1));
        }
    }
    println!("sf-calculix: {} mutated inputs", cases.len());
    let failures = run_all(&cases, |(what, bytes)| {
        check(read_inp_with(&String::from_utf8_lossy(bytes), &options()))
            .map_err(|(k, e)| (k, format!("{what}: {e}")))
    });
    report(&failures);
}

#[test]
fn mutated_files_never_panic() {
    let dir = std::env::temp_dir().join(format!("sf_calculix_robust_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cases = Vec::new();
    for (name, text) in fixtures() {
        let mut rng = Rng::new(hash(&name) ^ 7);
        let lines: Vec<&str> = text.lines().collect();
        let includes = [
            ("include of itself", "*INCLUDE, INPUT=SELF"),
            ("missing include", "*INCLUDE, INPUT=nowhere.inp"),
            ("include of a folder", "*INCLUDE, INPUT=."),
            (
                "include above the deck",
                "*INCLUDE, INPUT=../../../../../../nowhere.inp",
            ),
            (
                "include of a share",
                "*INCLUDE, INPUT=\\\\nohost.invalid\\share\\a.inp",
            ),
            ("include of another drive", "*INCLUDE, INPUT=Q:\\a.inp"),
            ("include of a device", "*INCLUDE, INPUT=NUL"),
            ("include without a name", "*INCLUDE, INPUT="),
            ("long include", "*INCLUDE, INPUT=LONG"),
        ];
        for (what, line) in includes {
            for k in 0..3 {
                let file = format!(
                    "{}_{}_{k}.inp",
                    name.replace('.', "_"),
                    what.replace(' ', "_")
                );
                let line = line
                    .replace("SELF", &file)
                    .replace("LONG", &"x".repeat(5000));
                let mut changed: Vec<&str> = lines.clone();
                changed.insert(rng.below(lines.len() + 1), &line);
                let path = dir.join(&file);
                std::fs::write(&path, changed.join("\n")).unwrap();
                cases.push((format!("{name}: {what}"), path));
            }
        }
        // Raw bytes, as a file on disk would hold them.
        for k in 0..6 {
            let mut bytes = text.clone().into_bytes();
            for _ in 0..=k {
                let at = rng.below(bytes.len());
                bytes[at] = 0x80 + rng.below(128) as u8;
            }
            let path = dir.join(format!("{}_bytes_{k}.inp", name.replace('.', "_")));
            std::fs::write(&path, &bytes).unwrap();
            cases.push((format!("{name}: non-UTF-8 file {k}"), path));
        }
    }
    println!("sf-calculix: {} mutated files", cases.len());
    let failures = run_all(&cases, |(what, path)| {
        check(read_inp_file_with(path, &options())).map_err(|(k, e)| (k, format!("{what}: {e}")))
    });
    std::fs::remove_dir_all(&dir).unwrap();
    report(&failures);
}

/// A small cap on generated entries keeps the hostile ranges quick in a debug
/// build; the default cap has its own test.
fn options() -> ReadOptions {
    ReadOptions {
        max_generated: 2_000_000,
        ..ReadOptions::default()
    }
}

/// What is wrong with an outcome: a failure kind and the detail.
fn check(outcome: Result<Imported, Error>) -> Result<(), (&'static str, String)> {
    match outcome {
        Ok(imported) => match non_finite(&format!("{:?}", imported.model)) {
            Some(context) => Err(("non-finite number accepted", context)),
            None => Ok(()),
        },
        Err(Error::Parse { line, .. }) if line > 0 => Ok(()),
        // A file that cannot be opened names the line that asked for it.
        Err(Error::Io { message, .. }) if message.starts_with("line ") => Ok(()),
        Err(e) => Err(("error without a line", e.to_string())),
    }
}

/// The surroundings of the first NaN or infinity outside quoted text.
fn non_finite(debug: &str) -> Option<String> {
    let b = debug.as_bytes();
    let mut quoted = false;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if quoted => i += 1,
            b'"' => quoted = !quoted,
            b'N' | b'i'
                if !quoted && (b[i..].starts_with(b"NaN") || b[i..].starts_with(b"inf")) =>
            {
                let from = i.saturating_sub(80);
                return Some(String::from_utf8_lossy(&b[from..(i + 20).min(b.len())]).into_owned());
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn report(failures: &[(&'static str, String)]) {
    let mut kinds: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for (kind, detail) in failures {
        kinds.entry(kind).or_default().push(detail);
    }
    let text: Vec<String> = kinds
        .iter()
        .map(|(k, v)| format!("{k}: {}\n  {}", v.len(), v[..v.len().min(8)].join("\n  ")))
        .collect();
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        text.join("\n")
    );
}

/// Deterministic xorshift generator.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// Every deck of this format under `fixtures/`.
fn fixtures() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for path in std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
        {
            if path.is_dir() {
                walk(&path, out);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
            {
                out.push(path);
            }
        }
    }
    let mut paths = Vec::new();
    walk(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures"),
        &mut paths,
    );
    paths.sort();
    assert!(!paths.is_empty(), "no .{EXTENSION} fixtures");
    paths
        .iter()
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(p).unwrap(),
            )
        })
        .collect()
}

/// Byte ranges of the fields that look like numbers.
fn numbers(line: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in line.char_indices().chain([(line.len(), ' ')]) {
        if c == ' ' || c == ',' || c == '\t' || c == '=' {
            if let Some(a) = start.take() {
                if line[a..i].starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
                    out.push((a, i));
                }
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    out
}

/// A line with its comma separated fields spaced out or ended with a comma.
fn reformat(line: &str, spaced: bool) -> Option<String> {
    if !line.contains(',') {
        return None;
    }
    let fields: Vec<&str> = line.split(',').map(str::trim).collect();
    Some(if spaced {
        fields.join("  ,  ")
    } else {
        fields.join(",") + ","
    })
}

/// Every mutation of one deck, as (description, bytes).
fn mutations(text: &str, seed: u64) -> Vec<(String, Vec<u8>)> {
    let mut rng = Rng::new(seed);
    let bytes = text.as_bytes();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let join = |l: &[String]| (l.join("\n") + "\n").into_bytes();
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();

    for k in 0..100 {
        let cut = bytes.len() * k / 100;
        out.push((format!("truncated at {cut}"), bytes[..cut].to_vec()));
        let cut = rng.below(bytes.len());
        out.push((format!("truncated at random {cut}"), bytes[..cut].to_vec()));
    }
    for k in 0..30 {
        let (mut fewer, mut more, mut swapped) = (lines.clone(), lines.clone(), lines.clone());
        for _ in 0..=k % 4 {
            fewer.remove(rng.below(fewer.len()));
            let i = rng.below(more.len());
            more.insert(i, more[i].clone());
            let (a, b) = (rng.below(swapped.len()), rng.below(swapped.len()));
            swapped.swap(a, b);
        }
        out.push((format!("deleted lines #{k}"), join(&fewer)));
        out.push((format!("duplicated lines #{k}"), join(&more)));
        out.push((format!("swapped lines #{k}"), join(&swapped)));
    }
    let with_numbers: Vec<usize> = (0..lines.len())
        .filter(|&i| !numbers(&lines[i]).is_empty())
        .collect();
    for bad in BAD {
        for _ in 0..25 {
            if with_numbers.is_empty() {
                break;
            }
            let i = with_numbers[rng.below(with_numbers.len())];
            let fields = numbers(&lines[i]);
            let (a, b) = fields[rng.below(fields.len())];
            let mut changed = lines.clone();
            // Right-justified in the old width, so fixed columns stay put.
            changed[i].replace_range(a..b, &format!("{bad:>width$}", width = b - a));
            out.push((
                format!("line {}: '{}' replaced by '{bad}'", i + 1, &lines[i][a..b]),
                join(&changed),
            ));
        }
    }
    // Every number of one line at once.
    for bad in ["1.0+200", "1.0+308", "4294967295", "0"] {
        for &i in &with_numbers {
            let mut changed = lines.clone();
            for &(a, b) in numbers(&lines[i])
                .iter()
                .rev()
                .filter(|r| lines[i][r.0..r.1].contains('.') || bad.len() > 3)
            {
                changed[i].replace_range(a..b, &format!("{bad:>width$}", width = b - a));
            }
            out.push((
                format!("line {}: every number replaced by '{bad}'", i + 1),
                join(&changed),
            ));
        }
    }
    for insert in INSERTS {
        for k in 0..6 {
            let at = if k == 0 {
                lines.len()
            } else if k == 1 {
                0
            } else {
                rng.below(lines.len())
            };
            let mut changed = lines.clone();
            changed.insert(at, insert.to_string());
            out.push((
                format!("'{insert}' inserted at line {}", at + 1),
                join(&changed),
            ));
        }
        out.push((
            format!("'{insert}' repeated"),
            join(&[lines.clone(), vec![insert.to_string(); 40]].concat()),
        ));
    }
    for k in 0..40 {
        let mut changed = lines.clone();
        for _ in 0..=k % 5 {
            let i = rng.below(changed.len());
            if let Some(new) = reformat(&changed[i], k % 2 == 0) {
                changed[i] = new;
            }
        }
        out.push((format!("mixed field formats #{k}"), join(&changed)));
        let mut tabbed = text.to_string();
        for _ in 0..=k % 8 {
            let spaces: Vec<usize> = tabbed.match_indices(' ').map(|m| m.0).collect();
            if !spaces.is_empty() {
                let at = spaces[rng.below(spaces.len())];
                tabbed.replace_range(at..at + 1, if k % 3 == 0 { "\t\t" } else { "\t" });
            }
        }
        out.push((format!("tabs #{k}"), tabbed.into_bytes()));
    }
    for k in 0..30 {
        let i = rng.below(lines.len());
        let mut changed = lines.clone();
        let filler = [
            " ", "x", "9", " 1.0E+00", "*", ",", ",1", "\t", ",THRU", "é",
        ][k % 10];
        changed[i].push_str(&filler.repeat(20_000 / filler.len()));
        out.push((
            format!("line {} made long with '{filler}'", i + 1),
            join(&changed),
        ));
    }
    for k in 0..40 {
        let mut b = bytes.to_vec();
        for _ in 0..=k % 3 {
            let at = rng.below(b.len());
            b[at] = if k % 4 == 0 {
                0
            } else {
                0x80 + rng.below(128) as u8
            };
        }
        out.push((format!("non-UTF-8 bytes #{k}"), b));
    }
    for (name, ending) in [("CRLF", "\r\n"), ("CR", "\r")] {
        out.push((
            format!("{name} line endings"),
            (lines.join(ending) + ending).into_bytes(),
        ));
    }
    let mixed: String = lines
        .iter()
        .map(|l| format!("{l}{}", ["\n", "\r\n", "\r", "\n\n"][rng.below(4)]))
        .collect();
    out.push(("mixed line endings".into(), mixed.into_bytes()));
    out.push(("empty file".into(), Vec::new()));
    out.push((
        "whitespace only".into(),
        " \t \r\n\n   \r".repeat(50).into_bytes(),
    ));
    out.push((
        "byte order mark".into(),
        [&[0xEF, 0xBB, 0xBF][..], bytes].concat(),
    ));
    out.push(("concatenated with itself".into(), [bytes, bytes].concat()));
    out
}

/// Runs every case on all cores and collects the failures.
fn run_all<T: Sync>(
    cases: &[T],
    check: impl Fn(&T) -> Result<(), (&'static str, String)> + Sync,
) -> Vec<(&'static str, String)> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let started = Instant::now();
                    let outcome =
                        catch_unwind(AssertUnwindSafe(|| check(case))).unwrap_or_else(|p| {
                            let text = p.downcast_ref::<String>().map(String::as_str);
                            Err((
                                "panic",
                                text.or_else(|| p.downcast_ref::<&str>().copied())
                                    .unwrap_or("?")
                                    .to_string(),
                            ))
                        });
                    let time = started.elapsed();
                    let mut failures = failures.lock().unwrap();
                    if time.as_secs() >= HANG_SECONDS {
                        let detail = outcome
                            .as_ref()
                            .err()
                            .map_or(String::new(), |e| e.1.clone());
                        failures.push((
                            "hung (a minute or more)",
                            format!(
                                "case #{} took {time:?} {detail}",
                                next.load(Ordering::Relaxed)
                            ),
                        ));
                    }
                    if let Err(e) = outcome {
                        failures.push(e);
                    }
                }
            });
        }
    });
    failures.into_inner().unwrap()
}
