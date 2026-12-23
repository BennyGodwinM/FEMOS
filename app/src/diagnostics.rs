//! Help > Collect diagnostics: one zip with what support needs and nothing of
//! the model. The zip is written uncompressed, so no compression code is needed.

use crate::settings::Settings;
use std::path::{Path, PathBuf};

/// Largest single file taken, and most crash reports.
const MOST_BYTES: u64 = 16 * 1024 * 1024;
const MOST_REPORTS: usize = 20;

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in (0u32..).zip(table.iter_mut()) {
        *t = (0..8).fold(i, |c, _| {
            if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            }
        });
    }
    !data.iter().fold(!0u32, |c, b| {
        table[((c ^ u32::from(*b)) & 0xFF) as usize] ^ (c >> 8)
    })
}

/// A zip archive of stored (uncompressed) entries.
fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let word = |out: &mut Vec<u8>, v: u16| out.extend_from_slice(&v.to_le_bytes());
    let dword = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    // Version needed, flags (UTF-8 names), method, time, date (1 January 1980).
    let common = |out: &mut Vec<u8>, data: &[u8], name: &str| {
        for v in [20, 0x0800, 0, 0, 0x0021] {
            word(out, v);
        }
        dword(out, crc32(data));
        dword(out, data.len() as u32);
        dword(out, data.len() as u32);
        word(out, name.len() as u16);
        word(out, 0); // extra field
    };
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = out.len() as u32;
        dword(&mut out, 0x0403_4B50);
        common(&mut out, data, name);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        dword(&mut directory, 0x0201_4B50);
        word(&mut directory, 20); // version that made it
        common(&mut directory, data, name);
        for v in [0, 0, 0] {
            word(&mut directory, v); // comment, disk, internal attributes
        }
        dword(&mut directory, 0); // external attributes
        dword(&mut directory, at);
        directory.extend_from_slice(name.as_bytes());
    }
    let (start, size) = (out.len() as u32, directory.len() as u32);
    out.extend_from_slice(&directory);
    dword(&mut out, 0x0605_4B50);
    for v in [0, 0, files.len() as u16, files.len() as u16] {
        word(&mut out, v);
    }
    dword(&mut out, size);
    dword(&mut out, start);
    word(&mut out, 0);
    out
}

/// Settings without the things that may be private: recent file names and the
/// solvers' extra arguments, which can name licence servers or keys.
fn settings_text(settings: &Settings) -> String {
    let mut s = settings.clone();
    s.recent.clear();
    for solver in &mut s.solvers {
        if !solver.extra_args.is_empty() {
            solver.extra_args = "(removed)".into();
        }
    }
    serde_json::to_string_pretty(&s).unwrap_or_else(|e| e.to_string())
}

fn solvers_text(settings: &Settings) -> String {
    let line = |s: &crate::settings::SolverEntry| {
        let found = if s.path.is_empty() {
            "no path set".into()
        } else {
            match std::fs::metadata(&s.path) {
                Ok(m) => format!("{} ({} bytes)", s.path, m.len()),
                Err(e) => format!("{} ({e})", s.path),
            }
        };
        format!("{} [{}]: {found}; version not known\r\n", s.name, s.key)
    };
    settings.solvers.iter().map(line).collect()
}

/// The newest files of a folder that `want` accepts.
fn folder_files(
    dir: Option<PathBuf>,
    prefix: &str,
    want: impl Fn(&str) -> bool,
    most: usize,
) -> Vec<(String, Vec<u8>)> {
    let Some(dir) = dir else { return Vec::new() };
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| want(n))
                .collect()
        })
        .unwrap_or_default();
    names.sort_by(|a, b| b.cmp(a));
    names
        .into_iter()
        .take(most)
        .filter_map(|n| {
            let path = dir.join(&n);
            let small =
                std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MOST_BYTES);
            let data = if small {
                std::fs::read(&path).ok()?
            } else {
                b"(too large, left out)".to_vec()
            };
            Some((format!("{prefix}/{n}"), data))
        })
        .collect()
}

/// Writes the zip and returns what it holds.
pub fn collect(to: &Path, settings: &Settings) -> Result<Vec<String>, String> {
    let system = format!(
        "{}UI scale:  {}\r\nSettings defaults file: {}\r\n",
        crate::crash::system_info(),
        settings.ui_scale,
        crate::settings::DEFAULTS_FILE
    );
    let mut files = vec![
        ("system.txt".to_string(), system.into_bytes()),
        (
            "settings.json".to_string(),
            settings_text(settings).into_bytes(),
        ),
        (
            "solvers.txt".to_string(),
            solvers_text(settings).into_bytes(),
        ),
    ];
    files.extend(folder_files(
        settings.safety.log_folder(),
        "logs",
        |n| n.ends_with(".log"),
        100,
    ));
    files.extend(folder_files(
        settings.safety.crash_folder(),
        "crashes",
        |n| n.starts_with("crash-"),
        MOST_REPORTS,
    ));
    crate::safeio::write_atomic(to, &zip(&files))?;
    Ok(files.into_iter().map(|f| f.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safeio::test_dir::TestDir;

    #[test]
    fn the_checksum_and_the_archive_layout_are_right() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let z = zip(&[("a.txt".into(), b"hello".to_vec())]);
        assert_eq!(&z[..4], b"PK\x03\x04");
        assert_eq!(&z[30..40], b"a.txthello");
        assert_eq!(&z[z.len() - 22..z.len() - 18], b"PK\x05\x06");
    }

    #[test]
    fn a_bundle_holds_logs_and_reports_but_no_secrets() {
        let d = TestDir::new("diag");
        for (folder, name) in [("logs", "stressfield.log"), ("crashes", "crash-1.txt")] {
            std::fs::create_dir_all(d.path(folder)).unwrap_or_else(|e| panic!("{e}"));
            std::fs::write(d.path(folder).join(name), "x").unwrap_or_else(|e| panic!("{e}"));
        }
        let mut s = Settings::default();
        s.safety.log_dir = d.path("logs").display().to_string();
        s.safety.crash_dir = d.path("crashes").display().to_string();
        s.solvers[0].extra_args = "--key=SECRET".into();
        s.add_recent(Path::new("secret-project.sfm"));
        let out = d.path("diag.zip");
        let names = collect(&out, &s).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            names.contains(&"logs/stressfield.log".to_string())
                && names.contains(&"crashes/crash-1.txt".to_string())
        );
        let bytes = std::fs::read(&out).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("SECRET") && !text.contains("secret-project"));
    }
}
