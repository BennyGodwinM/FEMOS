//! Stressfield: finite element pre- and post-processor. See app\README.md.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod commands;
mod demo;
mod dialogs;
mod document;
mod entity;
mod icons;
mod log;
mod menus;
mod model_ops;
mod panes;
mod settings;
mod shot;
mod state;
mod theme;
mod toolbars;
mod viewport;

use commands::Command;
use settings::{Settings, Startup};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use theme::ThemeChoice;

const USAGE: &str = "stressfield [file.sfm] [--demo] [--theme dark|light] [--settings <file>] \
[--show <spec>[,<spec>...]] [--shot <file.png>]";

#[derive(Default, Debug, PartialEq)]
struct Args {
    file: Option<PathBuf>,
    demo: bool,
    theme: Option<ThemeChoice>,
    settings: Option<PathBuf>,
    show: Vec<shot::Show>,
    shot: Option<PathBuf>,
    help: bool,
}

fn parse_args(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let word = a.to_string_lossy().into_owned();
        let mut value = || it.next().ok_or_else(|| format!("{word} needs a value"));
        match word.as_str() {
            "--demo" => out.demo = true,
            "--help" | "-h" => out.help = true,
            "--settings" => out.settings = Some(value()?.into()),
            "--shot" => out.shot = Some(value()?.into()),
            "--show" => out.show.extend(shot::parse_show(&value()?.to_string_lossy())?),
            "--theme" => {
                out.theme = Some(match value()?.to_string_lossy().as_ref() {
                    "dark" => ThemeChoice::Dark,
                    "light" => ThemeChoice::Light,
                    other => return Err(format!("unknown theme '{other}'")),
                })
            }
            w if w.starts_with("--") => return Err(format!("unknown option {w}")),
            _ if out.file.is_none() => out.file = Some(a.into()),
            _ => return Err("only one model file can be given".into()),
        }
    }
    Ok(out)
}

/// A plain window icon drawn here: a small stress contour square.
fn window_icon() -> eframe::egui::IconData {
    const N: u32 = 32;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let grid = x % 10 == 1 || y % 10 == 1;
            let t = (x + y) as f32 / (2 * N) as f32;
            let inside = (1..N - 1).contains(&x) && (1..N - 1).contains(&y);
            let c = if grid { [10, 12, 18] } else { [(20.0 + 90.0 * t) as u8, (90.0 + 120.0 * t) as u8, 255] };
            rgba.extend_from_slice(&[c[0], c[1], c[2], if inside { 255 } else { 0 }]);
        }
    }
    eframe::egui::IconData { rgba, width: N, height: N }
}

/// Settings come from `--settings`, else `%APPDATA%`. A picture run never
/// writes them, and without `--settings` does not read the user's either.
fn startup_state(args: &Args) -> state::AppState {
    let picture = args.shot.is_some();
    let read_from = args.settings.clone().or_else(|| if picture { None } else { Settings::default_path() });
    let (settings, warning) = match &read_from {
        Some(p) => Settings::load(p),
        None => (Settings::default(), None),
    };
    let write_to = if picture { None } else { read_from };
    let mut s = state::AppState::new(settings, write_to);
    s.theme_override = args.theme;
    s.log.info(format!("Stressfield {} ready.", env!("CARGO_PKG_VERSION")));
    if let Some(w) = warning {
        s.log.warn(w);
    }
    if let Some(file) = &args.file {
        commands::dispatch(&mut s, Command::OpenPath(file.clone()));
    } else if args.demo {
        commands::dispatch(&mut s, Command::OpenExample);
    } else if !picture {
        match s.settings.startup {
            Startup::Empty => {}
            Startup::Example => commands::dispatch(&mut s, Command::OpenExample),
            Startup::ReopenLast => {
                if let Some(last) = s.settings.recent.first().cloned() {
                    commands::dispatch(&mut s, Command::OpenPath(last));
                }
            }
        }
    }
    s
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("stressfield: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    let mut state = startup_state(&args);
    let force_menu = shot::apply(&mut state, &args.show);
    let failed: Arc<Mutex<Option<String>>> = Arc::default();
    let shot = args.shot.clone().map(|p| shot::Shot::new(p, failed.clone()));

    let size = if shot.is_some() { [1440.0, 880.0] } else { state.settings.layout.window };
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Stressfield")
        .with_app_id("stressfield")
        .with_icon(window_icon())
        .with_inner_size(size)
        .with_min_inner_size([800.0, 500.0])
        // A picture run must not take the keyboard from whatever the user is doing.
        .with_active(shot.is_none());
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        depth_buffer: 24,
        multisampling: 4,
        ..Default::default()
    };
    let run = eframe::run_native(
        "Stressfield",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, state, shot, force_menu)))),
    );
    if let Err(e) = run {
        eprintln!("stressfield: cannot open the window: {e}");
        return ExitCode::FAILURE;
    }
    match failed.lock().ok().and_then(|f| f.clone()) {
        Some(e) => {
            eprintln!("stressfield: {e}");
            ExitCode::FAILURE
        }
        None => ExitCode::SUCCESS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse_args(list.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn command_line() {
        let a = args(&["m.sfm", "--demo", "--theme", "light", "--shot", "x.png"]);
        assert!(a.is_ok_and(|a| a.demo && a.theme == Some(ThemeChoice::Light) && a.file.is_some() && a.shot.is_some()));
        assert!(args(&["--theme", "blue"]).is_err());
        assert!(args(&["--shot"]).is_err());
        assert!(args(&["--nope"]).is_err());
    }

    #[test]
    fn a_picture_run_never_writes_settings() {
        let path = std::env::temp_dir().join(format!("stressfield-pic-{}.json", std::process::id()));
        for a in [args(&["--shot", "x.png", "--demo"]), args(&["--shot", "x.png", "--settings", &path.to_string_lossy()])] {
            let s = startup_state(&a.unwrap_or_default());
            assert_eq!(s.settings_path, None);
        }
        assert!(!path.exists());
    }

    #[test]
    fn an_empty_start_is_empty() {
        let path = std::env::temp_dir().join(format!("stressfield-empty-{}.json", std::process::id()));
        let s = startup_state(&args(&["--settings", &path.to_string_lossy()]).unwrap_or_default());
        assert!(s.doc.model.nodes.is_empty() && !s.doc.dirty());
    }
}
