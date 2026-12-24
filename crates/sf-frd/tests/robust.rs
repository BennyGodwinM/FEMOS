//! No input may crash the reader: every real fixture output is fed back
//! damaged, from a fixed seed.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use sf_frd::{job_status, read_dat, read_frd, read_job, Context, Dat};
use sf_model::{ResultKind, Results};
use std::sync::Arc;

/// A case that takes this long counts as a hang. Far above any real case, so
/// that a busy machine does not fail the run.
const HANG_SECONDS: u64 = 60;

fn finite(results: &Results) -> Result<(), String> {
    for set in &results.sets {
        let numbers = match set.kind {
            ResultKind::Mode {
                frequency_hz,
                eigenvalue,
                ..
            } => [frequency_hz, eigenvalue],
            ResultKind::Buckling { factor, .. } => [factor, 0.0],
            ResultKind::Step { time } => [time, 0.0],
            ResultKind::Frequency { frequency_hz } => [frequency_hz, 0.0],
            ResultKind::Static => [0.0; 2],
        };
        if numbers.iter().any(|v| !v.is_finite()) {
            return Err(format!("non-finite set header in '{}'", set.title));
        }
        for v in &set.vectors {
            if v.ids.len() != v.values.len() || v.values.iter().any(|x| !x.is_finite()) {
                return Err(format!("bad values in '{}' of '{}'", v.name, set.title));
            }
        }
    }
    Ok(())
}

fn finite_dat(d: &Dat) -> bool {
    let tables = d.displacements.iter().chain(&d.forces);
    tables
        .flat_map(|t| t.rows.iter().flat_map(|r| r.1).chain([t.stamp.time]))
        .all(f64::is_finite)
        && d.total_forces
            .iter()
            .flat_map(|t| t.force)
            .all(f64::is_finite)
        && d.stresses
            .iter()
            .flat_map(|t| t.rows.iter().flat_map(|r| r.values))
            .all(f64::is_finite)
        && d.eigenfrequencies
            .iter()
            .all(|e| e.eigenvalue.is_finite() && e.frequency_hz.is_finite())
        && d.buckling_factors.iter().all(|b| b.factor.is_finite())
}

/// Condensed and full-size mutations of every fixture with the extension.
fn cases<R>(extension: &str, read: impl Fn(&str, &str) -> R) -> Vec<(String, Mutation, Arc<R>)> {
    let mut out = Vec::new();
    for (name, text) in fixtures(extension) {
        let small = condense(&text);
        for (full, text) in [(false, &small), (true, &text)] {
            let baseline = Arc::new(read(&name, text));
            let seed = hash(&name) ^ u64::from(full);
            for m in mutations(text, seed, full) {
                out.push((
                    format!("{name} (seed {seed:#x}): {}", m.what),
                    m,
                    baseline.clone(),
                ));
            }
        }
    }
    println!("sf-frd: {} mutated .{extension} inputs", out.len());
    out
}

fn report(failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures[..failures.len().min(40)].join("\n")
    );
}

#[test]
fn mutated_frd_files_never_panic() {
    let logs = fixtures("12d");
    let log = |name: &str| {
        logs.iter()
            .find(|l| l.0 == name.replace(".frd", ".12d"))
            .map(|l| l.1.as_str())
    };
    let cases = cases("frd", |name, text| {
        let ctx = Context {
            model: None,
            expansion_log: log(name),
        };
        (name.to_string(), read_frd(text, &ctx).unwrap().0)
    });
    report(run_all(&cases, |(what, m, baseline)| {
        let fail = |e: String| format!("{what}: {e}");
        let ctx = Context {
            model: None,
            expansion_log: log(&baseline.0),
        };
        match read_frd(&String::from_utf8_lossy(&m.bytes), &ctx) {
            Ok((results, warnings)) => {
                finite(&results).map_err(fail)?;
                if m.same_results && results != baseline.1 {
                    return Err(fail("results changed".into()));
                }
                if let Some(line) = m.garbled_line {
                    if results != baseline.1 && !names_line(&warnings, line) {
                        return Err(fail(format!(
                            "results changed without naming the line: {warnings:?}"
                        )));
                    }
                }
                Ok(())
            }
            Err(e) if m.same_results || e.to_string().is_empty() => {
                Err(fail(format!("unexpected error: {e}")))
            }
            Err(_) => Ok(()),
        }
    }));
}

#[test]
fn mutated_dat_files_never_panic() {
    let tables = |mut d: Dat| {
        let warnings = std::mem::take(&mut d.warnings);
        (d, warnings)
    };
    let cases = cases("dat", |_, text| tables(read_dat(text).unwrap()).0);
    report(run_all(&cases, |(what, m, baseline)| {
        let fail = |e: String| format!("{what}: {e}");
        let (dat, warnings) =
            tables(read_dat(&String::from_utf8_lossy(&m.bytes)).map_err(|e| fail(e.to_string()))?);
        if !finite_dat(&dat) {
            return Err(fail("non-finite number".into()));
        }
        if m.same_results && &dat != baseline.as_ref() {
            return Err(fail("tables changed".into()));
        }
        if m.bytes.iter().all(u8::is_ascii_whitespace) && warnings.is_empty() {
            return Err(fail("an empty file gave no warning".into()));
        }
        if let Some(line) = m.garbled_line {
            if &dat != baseline.as_ref() && !names_line(&warnings, line) {
                return Err(fail(format!(
                    "tables changed without naming the line: {warnings:?}"
                )));
            }
        }
        Ok(())
    }));
}

#[test]
fn mutated_expansion_logs_never_panic() {
    let frds = fixtures("frd");
    let mut cases = Vec::new();
    for (name, text) in fixtures("12d") {
        let Some(frd) = frds.iter().find(|f| f.0 == name.replace(".12d", ".frd")) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let frd = Arc::new(condense(&frd.1));
        let seed = hash(&name);
        for m in mutations(&condense(&text), seed, false)
            .into_iter()
            .step_by(4)
        {
            cases.push((
                format!("{name} (seed {seed:#x}): {}", m.what),
                m,
                frd.clone(),
            ));
        }
    }
    println!("sf-frd: {} mutated .12d inputs", cases.len());
    report(run_all(&cases, |(what, m, frd)| {
        let log = String::from_utf8_lossy(&m.bytes);
        match read_frd(
            frd,
            &Context {
                model: None,
                expansion_log: Some(&log),
            },
        ) {
            Ok((results, _)) => finite(&results).map_err(|e| format!("{what}: {e}")),
            Err(e) => Err(format!("{what}: {e}")),
        }
    }));
}

/// `read_job` merges the files, and takes them as bytes.
#[test]
fn mutated_jobs_never_panic() {
    let all = [fixtures("frd"), fixtures("dat")];
    let dir = std::env::temp_dir().join(format!("sf-frd-robust-{}", std::process::id()));
    let mut cases = Vec::new();
    for (name, frd) in &all[0] {
        let job = name.trim_end_matches(".frd");
        let Some(dat) = all[1].iter().find(|d| d.0.trim_end_matches(".dat") == job) else {
            continue;
        };
        let (frd, dat) = (condense(frd), condense(&dat.1));
        let seed = hash(job);
        for (extension, damaged, whole) in [("frd", &frd, &dat), ("dat", &dat, &frd)] {
            for (k, m) in mutations(damaged, seed, false)
                .into_iter()
                .enumerate()
                .step_by(97)
            {
                let other = if extension == "frd" { "dat" } else { "frd" };
                let folder = dir.join(format!("{job}-{extension}-{k}"));
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(folder.join(format!("{job}.{extension}")), &m.bytes).unwrap();
                std::fs::write(folder.join(format!("{job}.{other}")), whole).unwrap();
                cases.push((
                    format!("{job}.{extension} (seed {seed:#x}): {}", m.what),
                    folder,
                    job.to_string(),
                ));
            }
        }
    }
    println!("sf-frd: {} mutated jobs", cases.len());
    let failures = run_all(&cases, |(what, folder, job)| {
        job_status(
            &String::from_utf8_lossy(&std::fs::read(folder.join(format!("{job}.frd"))).unwrap()),
            None,
        );
        match read_job(folder, job, None) {
            Ok((results, _)) => finite(&results).map_err(|e| format!("{what}: {e}")),
            Err(e) if e.to_string().is_empty() => Err(format!("{what}: empty error")),
            Err(_) => Ok(()),
        }
    });
    std::fs::remove_dir_all(&dir).unwrap();
    report(failures);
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

/// The fixture outputs with one of the extensions.
fn fixtures(extension: &str) -> Vec<(String, String)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut out = Vec::new();
    // Outputs of the analysis types the fixtures do not cover.
    let own = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    for file in std::fs::read_dir(own).unwrap().flatten().map(|f| f.path()) {
        if file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension))
        {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read(&file).unwrap();
            out.push((name, String::from_utf8_lossy(&text).into_owned()));
        }
    }
    for case in std::fs::read_dir(&root).unwrap().flatten() {
        for solver in ["mystran", "calculix"] {
            let Ok(files) = std::fs::read_dir(case.path().join(solver)) else {
                continue;
            };
            for file in files.flatten().map(|f| f.path()) {
                if file
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(extension))
                {
                    let name = file.file_name().unwrap().to_string_lossy().into_owned();
                    out.push((
                        name,
                        String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned(),
                    ));
                }
            }
        }
    }
    out.sort();
    assert!(!out.is_empty(), "no .{extension} fixtures");
    out
}

/// Keeps every heading but only the ends of long runs of data rows, so that
/// thousands of mutations of a large file stay quick in a debug build.
fn condense(text: &str) -> String {
    const HEAD: usize = 6;
    const TAIL: usize = 3;
    let is_row = |l: &str| {
        let t = l.trim_start();
        t.is_empty() || t.starts_with("-1 ") || t.starts_with("-2 ") || t.starts_with("GRD") || {
            t.starts_with(|c: char| c.is_ascii_digit() || c == '-')
                && !l.starts_with("    1")
                && !t.starts_with("-3")
        }
    };
    if text.len() < 30_000 {
        return text.to_string();
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let run = lines[i..].iter().take_while(|l| is_row(l)).count();
        if run > HEAD + TAIL {
            out.extend_from_slice(&lines[i..i + HEAD]);
            out.extend_from_slice(&lines[i + run - TAIL..i + run]);
            i += run;
        } else {
            let n = run.max(1);
            out.extend_from_slice(&lines[i..i + n]);
            i += n;
        }
    }
    out.join("\n") + "\n"
}

/// Byte ranges of the numbers that stand on their own (not inside a name).
fn numbers(line: &str) -> Vec<(usize, usize)> {
    let b = line.as_bytes();
    let digits = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let free = i == 0 || b[i - 1] == b' ' || out.last().is_some_and(|r| r.1 == i);
        let start = i + usize::from(b[i] == b'-');
        let mut end = digits(start);
        if !free || end == start {
            i += 1;
            continue;
        }
        if b.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if b.get(end) == Some(&b'E') && matches!(b.get(end + 1), Some(b'+' | b'-')) {
            end = digits(end + 2);
        }
        if matches!(b.get(end), None | Some(b' ' | b'-')) {
            out.push((i, end));
        }
        i = end;
    }
    out
}

struct Mutation {
    what: String,
    bytes: Vec<u8>,
    /// Line (from 1) whose number was replaced by something that is not one.
    garbled_line: Option<usize>,
    /// Only the line endings changed, so the results must not.
    same_results: bool,
}

fn mutation(what: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Mutation {
    Mutation {
        what: what.into(),
        bytes: bytes.into(),
        garbled_line: None,
        same_results: false,
    }
}

fn join(lines: &[String]) -> String {
    lines.join("\n") + "\n"
}

/// Every mutation of one file. `scale` thins the list for full-size files.
fn mutations(text: &str, seed: u64, full: bool) -> Vec<Mutation> {
    let mut rng = Rng::new(seed);
    let bytes = text.as_bytes();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let count = |n: usize| if full { (n / 50).max(1) } else { n };
    let mut out = Vec::new();

    for k in 0..count(200) {
        let cut = bytes.len() * k / count(200);
        out.push(mutation(format!("truncated at {cut}"), &bytes[..cut]));
    }
    for _ in 0..count(500) {
        let cut = rng.below(bytes.len());
        out.push(mutation(
            format!("truncated at random {cut}"),
            &bytes[..cut],
        ));
    }
    for k in 0..count(30) {
        let (mut fewer, mut more) = (lines.clone(), lines.clone());
        for _ in 0..=k % 4 {
            fewer.remove(rng.below(fewer.len()));
            let i = rng.below(more.len());
            more.insert(i, more[i].clone());
        }
        out.push(mutation(format!("deleted lines #{k}"), join(&fewer)));
        out.push(mutation(format!("duplicated lines #{k}"), join(&more)));
    }
    type Edit = (&'static str, fn(char) -> bool, &'static str);
    let edits: [Edit; 5] = [
        ("digit to letter", |c| c.is_ascii_digit(), "q"),
        (". to ,", |c| c == '.', ","),
        ("E to X", |c| c == 'E', "X"),
        ("space removed", |c| c == ' ', ""),
        ("minus doubled", |c| c == '-', "--"),
    ];
    for (name, wanted, with) in edits {
        let places: Vec<usize> = text
            .char_indices()
            .filter(|&(_, c)| wanted(c))
            .map(|(i, _)| i)
            .collect();
        for _ in 0..count(25).min(places.len()) {
            let at = places[rng.below(places.len())];
            let mut t = text.to_string();
            t.replace_range(at..at + 1, with);
            out.push(mutation(format!("{name} at {at}"), t));
        }
    }
    let with_numbers: Vec<usize> = (0..lines.len())
        .filter(|&i| !numbers(&lines[i]).is_empty())
        .collect();
    for bad in [
        "NaN",
        "Infinity",
        "1.0E+999",
        "********",
        "",
        "99999999999999999999",
    ] {
        // The last is an id beyond u64; as a value it would simply be a big number.
        let ids_only = bad.starts_with("999");
        for _ in 0..count(60).min(with_numbers.len()) {
            let i = with_numbers[rng.below(with_numbers.len())];
            let fields = numbers(&lines[i]);
            let (a, b) = fields[rng.below(fields.len())];
            if ids_only && lines[i][a..b].contains('.') {
                continue;
            }
            let mut changed = lines.clone();
            // Right-justified in the old width, so fixed columns stay put.
            changed[i].replace_range(a..b, &format!("{bad:>width$}", width = b - a));
            let mut m = mutation(
                format!(
                    "line {}: '{}' replaced by '{bad}' in {:?}",
                    i + 1,
                    &lines[i][a..b],
                    lines[i].trim()
                ),
                join(&changed),
            );
            m.garbled_line = Some(i + 1);
            out.push(m);
        }
    }
    for k in 0..count(30) {
        let i = rng.below(lines.len());
        let mut changed = lines.clone();
        let filler = [" ", "x", "9", " 1.0E+00", "*", "A "][k % 6];
        changed[i].push_str(&filler.repeat(10_000 / filler.len()));
        out.push(mutation(
            format!("line {} made long with '{filler}'", i + 1),
            join(&changed),
        ));
    }
    for k in 0..count(40) {
        let mut b = bytes.to_vec();
        for _ in 0..=k % 3 {
            let at = rng.below(b.len());
            b[at] = 0x80 + rng.below(128) as u8;
        }
        out.push(mutation(format!("non-UTF-8 bytes #{k}"), b));
    }
    for (name, ending) in [("LF", "\n"), ("CRLF", "\r\n"), ("CR", "\r")] {
        let mut m = mutation(format!("{name} line endings"), lines.join(ending) + ending);
        m.same_results = true;
        out.push(m);
    }
    out.push(mutation("empty file", Vec::new()));
    out.push(mutation("whitespace only", " \t \r\n\n   \r".repeat(50)));
    let headings: Vec<String> = lines
        .iter()
        .filter(|l| numbers(l).len() < 3)
        .cloned()
        .collect();
    out.push(mutation("headings without data", join(&headings)));
    for k in 0..count(20) {
        let i = rng.below(lines.len());
        let mut changed = lines.clone();
        changed.splice(
            i..i,
            std::iter::repeat_n(lines[i].clone(), if k % 2 == 0 { 2 } else { 2000 }),
        );
        out.push(mutation(format!("line {} repeated", i + 1), join(&changed)));
    }
    let huge: Vec<String> = lines
        .iter()
        .map(|l| {
            let mut l = l.clone();
            if let Some(&(a, b)) = numbers(&l).iter().find(|r| !l[r.0..r.1].contains('.')) {
                l.replace_range(a..b, "4294967296");
            }
            l
        })
        .collect();
    out.push(mutation("every first id beyond u32", join(&huge)));
    out.push(mutation(
        "concatenated with itself",
        [bytes, bytes].concat(),
    ));
    out
}

/// True if a warning names the line, as "line 7" or "(line 3, 7)".
fn names_line(warnings: &[String], line: usize) -> bool {
    warnings.iter().any(|w| {
        w.match_indices("line ").any(|(at, _)| {
            w[at + 5..]
                .split(|c: char| !(c.is_ascii_digit() || c == ',' || c == ' '))
                .next()
                .is_some_and(|list| list.split([',', ' ']).any(|n| n.parse() == Ok(line)))
        })
    })
}

/// Runs every case on all cores and collects the failures.
fn run_all<T: Sync>(cases: &[T], check: impl Fn(&T) -> Result<(), String> + Sync) -> Vec<String> {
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
                            Err(format!(
                                "PANIC: {}",
                                text.or_else(|| p.downcast_ref::<&str>().copied())
                                    .unwrap_or("?")
                            ))
                        });
                    let slow = started.elapsed().as_secs() >= HANG_SECONDS;
                    let mut failures = failures.lock().unwrap();
                    if let Err(e) = outcome {
                        failures.push(e);
                    }
                    if slow {
                        failures.push(format!("a case took {:?}", started.elapsed()));
                    }
                }
            });
        }
    });
    failures.into_inner().unwrap()
}
