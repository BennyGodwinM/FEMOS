//! `io` (models and decks) and `file` (text files), all inside the sandbox.

use super::*;
use crate::{Grants, Level};
use rhai::ImmutableString;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

const DEEPEST_INCLUDE: usize = 33;

/// Makes the folder a file is to be written in.
fn make_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(dir) => std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display())),
        None => Ok(()),
    }
}

#[derive(Clone, Copy)]
enum Dialect {
    Nastran,
    CalculiX,
}

fn dialect(path: &Path) -> Dialect {
    match path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .as_deref()
    {
        Some("inp") => Dialect::CalculiX,
        _ => Dialect::Nastran,
    }
}

/// The files a deck includes, as the readers understand them.
fn includes(text: &str, dialect: Dialect) -> Vec<String> {
    let lines: Vec<&str> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end)
        .collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        match dialect {
            Dialect::Nastran => {
                let Some(rest) = t
                    .get(..7)
                    .filter(|h| h.eq_ignore_ascii_case("INCLUDE"))
                    .map(|_| &t[7..])
                else {
                    continue;
                };
                if !rest.starts_with([' ', '\t', '\'', '"']) && !rest.is_empty() {
                    continue;
                }
                // The name may follow on the next lines.
                let mut next = i + 1;
                let mut rest = rest.trim().to_string();
                if rest.is_empty() {
                    rest = lines
                        .get(next)
                        .map_or_else(String::new, |l| l.trim().to_string());
                    next += 1;
                }
                match rest.chars().next() {
                    Some(q @ ('\'' | '"')) => {
                        let mut body = rest[1..].to_string();
                        while !body.contains(q) {
                            let Some(more) = lines.get(next) else { break };
                            body = format!("{}{}", body.trim_end(), more.trim());
                            next += 1;
                        }
                        out.push(body.split(q).next().unwrap_or("").to_string());
                    }
                    _ => out.push(rest.split('$').next().unwrap_or("").trim().to_string()),
                }
            }
            Dialect::CalculiX => {
                if !t.starts_with('*') || t.starts_with("**") {
                    continue;
                }
                let normal = |s: &str| {
                    s.split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_ascii_uppercase()
                };
                let mut parts = t.trim_start_matches('*').split(',');
                if normal(parts.next().unwrap_or("")) != "INCLUDE" {
                    continue;
                }
                if let Some((_, v)) = parts
                    .filter_map(|p| p.split_once('='))
                    .find(|(k, _)| normal(k) == "INPUT")
                {
                    out.push(v.trim().trim_matches('"').to_string());
                }
            }
        }
    }
    out.retain(|n| !n.is_empty());
    out
}

/// Every include, at any depth, must itself be a file the script may read.
fn check_includes(grants: &Grants, deck: &Path) -> Result<(), String> {
    let kind = dialect(deck);
    let root = deck.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut seen = BTreeSet::new();
    let mut queue: Vec<(PathBuf, usize)> = vec![(deck.to_path_buf(), 0)];
    while let Some((file, depth)) = queue.pop() {
        if depth > DEEPEST_INCLUDE || !seen.insert(file.clone()) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        let here = file.parent().map(Path::to_path_buf).unwrap_or_default();
        for name in includes(&String::from_utf8_lossy(&bytes), kind) {
            let check = |folder: &Path| -> Result<PathBuf, String> {
                let target = folder.join(&name);
                if target
                    .components()
                    .next()
                    .is_none_or(|c| matches!(c, Component::CurDir))
                {
                    return Err(format!("include '{name}' cannot be checked"));
                }
                grants
                    .resolve(&target.to_string_lossy(), false)
                    .map_err(|e| format!("include '{name}': {e}"))
            };
            let mut child = check(&here)?;
            if matches!(kind, Dialect::CalculiX) && !child.exists() {
                child = check(&root)?;
            }
            queue.push((child, depth + 1));
        }
    }
    Ok(())
}

pub(crate) fn register_io<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    macro_rules! f {
        ($signature:literal, $about:literal, $example:literal, |$c:ident $(, $a:ident : $t:ty)*| -> $out:ty $body:block) => {{
            let $c = ctx.clone();
            def!(r, $signature, $about, $example, move |_: IoObj $(, $a: $t)*| -> Fallible<$out> { $body });
        }};
    }
    type S = ImmutableString;
    f!(
        "load(path)",
        "Replaces the model (and its results) with a native .sfm file.",
        "io.load(\"wing.sfm\");",
        |c, p: S| -> () {
            let path = c.path(&p, false)?;
            c.host(|h| h.load_model(&path))
        }
    );
    f!("save(path)", "Saves model and results in the native format. The previous file is kept as a backup by the application.", "io.save(\"wing.sfm\");", |c, p: S| -> () {
        let mut path = c.path(&p, true)?;
        if path.extension().is_none() {
            path.set_extension("sfm");
        }
        make_parent(&path).map_err(fail)?;
        c.host(|h| h.save_model(&path))
    });
    f!("import_deck(path) -> warnings", "Replaces the model with a Nastran (.bdf .dat .nas) or CalculiX (.inp) deck. Returns the importer's warnings.", "for w in io.import_deck(\"plate.bdf\") { print(w); }", |c, p: S| -> Array {
        let path = c.path(&p, false)?;
        check_includes(&c.grants, &path)
            .map_err(|e| c.failure(format!("{} {e}", crate::REFUSED)))?;
        c.host(|h| {
            let (model, warnings) = match dialect(&path) {
                Dialect::Nastran => sf_nastran::read_bdf_file(&path).map(|i| (i.model, i.warnings)).map_err(|e| e.to_string())?,
                Dialect::CalculiX => sf_calculix::read_inp_file(&path).map(|i| (i.model, i.warnings)).map_err(|e| e.to_string())?,
            };
            if model == sf_model::Model::default() {
                return Err(format!("{}: the file holds nothing that could be read", path.display()));
            }
            *h.model_mut() = model;
            h.results_mut().sets.clear();
            h.replaced();
            for w in &warnings {
                h.message(Level::Warning, &format!("Import: {w}"));
            }
            Ok(warnings.into_iter().map(Dynamic::from).collect())
        })
    });
    for with_analysis in [false, true] {
        let c = ctx.clone();
        let export = move |p: &str, analysis: Option<i64>| -> Fallible<Array> {
            let path = c.path(p, true)?;
            let analysis = analysis.map(id).transpose()?;
            c.host(|h| {
                let model = h.model();
                let analysis = match analysis {
                    Some(i) => Some(
                        model
                            .analyses
                            .get(&i)
                            .ok_or_else(|| format!("there is no analysis {i}"))?,
                    ),
                    None => None,
                };
                // As the export dialog does: an analysis that leaves the shell
                // elements open follows the preference.
                let filled = analysis
                    .filter(|a| a.solution.quadratic_shells.is_none())
                    .zip(h.quadratic_shells())
                    .map(|(a, on)| {
                        let mut copy = model.clone();
                        if let Some(a) = copy.analyses.get_mut(&a.id) {
                            a.solution.quadratic_shells = Some(on);
                        }
                        (copy, a.id)
                    });
                let (model, analysis) = match &filled {
                    Some((copy, id)) => (copy, copy.analyses.get(id)),
                    None => (model, analysis),
                };
                let (text, warnings) = match dialect(&path) {
                    Dialect::Nastran => {
                        sf_nastran::write_bdf_with_warnings(model, analysis, &h.nastran_options())
                            .map(|w| (w.text, w.warnings))
                            .map_err(|e| e.to_string())?
                    }
                    Dialect::CalculiX => {
                        sf_calculix::write_inp(model, analysis, &h.calculix_options())
                            .map(|w| (w.text, w.warnings))
                            .map_err(|e| e.to_string())?
                    }
                };
                make_parent(&path)?;
                h.write_file(&path, text.as_bytes())?;
                for w in &warnings {
                    h.message(Level::Warning, &format!("Export: {w}"));
                }
                Ok(warnings.into_iter().map(Dynamic::from).collect())
            })
        };
        if with_analysis {
            def!(
                r,
                "export_deck(path, analysis) -> warnings",
                "Writes a deck with the case control or step of an analysis.",
                "io.export_deck(\"run.inp\", 1);",
                move |_: IoObj, p: S, a: i64| export(&p, Some(a))
            );
        } else {
            def!(r, "export_deck(path) -> warnings", "Writes the model data as a deck; the extension picks Nastran or CalculiX (.inp). Writer options are the ones in the settings.", "io.export_deck(\"model.bdf\");",
                move |_: IoObj, p: S| export(&p, None));
        }
    }
}

pub(crate) fn register_file<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    macro_rules! f {
        ($signature:literal, $about:literal, $example:literal, |$c:ident $(, $a:ident : $t:ty)*| -> $out:ty $body:block) => {{
            let $c = ctx.clone();
            def!(r, $signature, $about, $example, move |_: FileObj $(, $a: $t)*| -> Fallible<$out> { $body });
        }};
    }
    type S = ImmutableString;

    /// Reads a text file no larger than a script string may be.
    fn text(path: &Path, most: usize) -> Result<String, String> {
        let why = |e: std::io::Error| format!("{}: {e}", path.display());
        let size = std::fs::metadata(path).map_err(why)?.len();
        if most > 0 && size > most as u64 {
            return Err(format!(
                "{}: {size} bytes is more than a script may read",
                path.display()
            ));
        }
        std::fs::read(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .map_err(why)
    }

    fn write<H: Host>(c: &Ctx<H>, path: &str, content: &str, append: bool) -> Fallible<()> {
        let path = c.path(path, true)?;
        make_parent(&path).map_err(fail)?;
        let mut all = if append && path.exists() {
            text(&path, 0).map_err(fail)?
        } else {
            String::new()
        };
        all.push_str(content);
        c.host(|h| h.write_file(&path, all.as_bytes()))
    }

    fn csv_cell(d: &Dynamic) -> String {
        let s = if d.is_unit() {
            String::new()
        } else {
            d.to_string()
        };
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s
        }
    }

    f!(
        "read_text(path) -> string",
        "The whole content of a text file.",
        "let t = file.read_text(\"loads.csv\");",
        |c, p: S| -> String {
            let path = c.path(&p, false)?;
            text(&path, c.limits.max_string).map_err(fail)
        }
    );
    f!(
        "write_text(path, text)",
        "Writes a text file, all or nothing. Folders are made as needed.",
        "file.write_text(\"out/note.txt\", \"done\");",
        |c, p: S, t: S| -> () { write(&c, &p, &t, false) }
    );
    f!(
        "append_text(path, text)",
        "Adds to the end of a text file.",
        "file.append_text(\"out/log.txt\", \"next\\n\");",
        |c, p: S, t: S| -> () { write(&c, &p, &t, true) }
    );
    f!(
        "write_csv(path, rows)",
        "Writes rows (arrays of cells) as comma-separated values.",
        "file.write_csv(\"out/m.csv\", [[\"id\", \"ms\"], [1, 0.25]]);",
        |c, p: S, rows: Array| -> () {
            let mut out = String::new();
            for row in &rows {
                let cells = row
                    .read_lock::<Array>()
                    .ok_or_else(|| fail("every row must be an array"))?;
                out.push_str(&cells.iter().map(csv_cell).collect::<Vec<_>>().join(","));
                out.push_str("\r\n");
            }
            write(&c, &p, &out, false)
        }
    );
    f!(
        "exists(path) -> bool",
        "Whether a file or folder exists.",
        "if file.exists(\"a.sfm\") { io.load(\"a.sfm\"); }",
        |c, p: S| -> bool { Ok(c.path(&p, false)?.exists()) }
    );
    for filtered in [false, true] {
        let c = ctx.clone();
        let list = move |folder: &str, extension: &str| -> Fallible<Array> {
            let path = c.path(folder, false)?;
            let entries =
                std::fs::read_dir(&path).map_err(|e| fail(format!("{}: {e}", path.display())))?;
            let wanted = extension.trim_start_matches('.');
            let mut names: Vec<String> = entries
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.path())
                .filter(|p| {
                    wanted.is_empty()
                        || p.extension()
                            .is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(wanted))
                })
                .map(|p| p.display().to_string())
                .collect();
            names.sort();
            Ok(names.into_iter().map(Dynamic::from).collect())
        };
        if filtered {
            def!(
                r,
                "list(folder, extension) -> paths",
                "Files of one extension in a folder, sorted.",
                "for f in file.list(\"runs\", \"f06\") { print(f); }",
                move |_: FileObj, p: S, e: S| list(&p, &e)
            );
        } else {
            def!(
                r,
                "list(folder) -> paths",
                "Files in a folder, sorted.",
                "print(file.list(\".\"));",
                move |_: FileObj, p: S| list(&p, "")
            );
        }
    }
    f!(
        "stem(path) -> string",
        "File name without folder and extension. No file is touched.",
        "print(file.stem(\"runs/wing.f06\")); // wing",
        |_c, p: S| -> String {
            Ok(Path::new(p.as_str())
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default())
        }
    );
}
