//! FEMOS: finite element pre- and post-processor. See app\README.md.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod charting;
mod checks;
mod commands;
mod connect;
mod crash;
mod demo;
mod diagnostics;
mod dialogs;
mod dock;
mod document;
mod entity;
mod filedialog;
mod geometry;
mod gfx;
mod gmsh;
mod icons;
mod includes;
mod input;
mod interop;
mod log;
mod menus;
mod meshing;
mod migrate;
mod model_ops;
mod numbers;
mod panes;
mod post;
mod recovery;
mod safeio;
mod script;
mod settings;
mod shot;
mod solve;
mod state;
#[cfg(test)]
mod testing;
mod theme;
mod toolbars;
mod tools;
mod update;
mod viewport;

use commands::Command;
use settings::{Settings, Startup};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use theme::ThemeChoice;

const USAGE: &str = "femos [file.sfm|.bdf|.dat|.nas|.inp|.step|.stp|.iges|.igs|.brep|.brp] [--results <file>] [--demo] [--theme dark|light] [--settings <file>] [--data <dir>] \
[--show <spec>[,<spec>...]] [--shot <file.png>] [--solvers <dir>]... [--analyze <id|all>]... \
[--run <script> [--arg <name>=<value>]... [--allow <folder>]... [--json]] [--trust <program>=<sha256>]... [--version]";

#[derive(Default, Debug, PartialEq)]
struct Args {
    /// Print the version and exit.
    version: bool,
    file: Option<PathBuf>,
    results: Vec<PathBuf>,
    demo: bool,
    theme: Option<ThemeChoice>,
    settings: Option<PathBuf>,
    /// Folder for job scratch, logs, recovery and crash files.
    data: Option<PathBuf>,
    show: Vec<shot::Show>,
    shot: Option<PathBuf>,
    help: bool,
    crash_test: Option<crash::Test>,
    /// Extra folders holding solvers.
    solvers: Vec<PathBuf>,
    /// Analyses to run before the picture, or before leaving.
    analyze: Vec<solve::Which>,
    /// A script to run: without a window, unless a picture is asked for.
    run: Option<PathBuf>,
    run_args: Vec<(String, String)>,
    /// Print one JSON document instead of lines.
    json: bool,
    /// Programs approved by path and SHA-256.
    trust: Vec<solve::approve::Approved>,
    /// Further folders the script may use.
    allow: Vec<PathBuf>,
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
            "--version" => out.version = true,
            "--crash-test" => {
                let kind = value()?.to_string_lossy().into_owned();
                out.crash_test = Some(
                    crash::Test::from_key(&kind)
                        .ok_or_else(|| format!("unknown crash test '{kind}'"))?,
                );
            }
            "--results" => out.results.push(value()?.into()),
            "--solvers" => out.solvers.push(value()?.into()),
            "--run" => out.run = Some(value()?.into()),
            "--allow" => out.allow.push(value()?.into()),
            "--json" => out.json = true,
            "--trust" => out.trust.push(solve::approve::Approved::parse(
                &value()?.to_string_lossy(),
            )?),
            "--arg" => {
                let pair = value()?.to_string_lossy().into_owned();
                let (name, v) = pair
                    .split_once('=')
                    .ok_or_else(|| format!("--arg wants name=value, not '{pair}'"))?;
                out.run_args.push((name.to_string(), v.to_string()));
            }
            "--analyze" => {
                let which = value()?.to_string_lossy().into_owned();
                out.analyze.push(match which.as_str() {
                    "all" => solve::Which::All,
                    id => solve::Which::One(id.parse().map_err(|_| {
                        format!("--analyze wants an analysis id or all, not '{id}'")
                    })?),
                });
            }
            "--settings" => out.settings = Some(value()?.into()),
            "--data" => out.data = Some(value()?.into()),
            "--shot" => out.shot = Some(value()?.into()),
            "--show" => out
                .show
                .extend(shot::parse_show(&value()?.to_string_lossy())?),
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

/// The logo tile from `assets`, for the window and the taskbar.
fn window_icon() -> eframe::egui::IconData {
    icons::logo(icons::LOGO_256)
        .map(|(width, height, rgba)| eframe::egui::IconData {
            rgba,
            width,
            height,
        })
        .unwrap_or_default()
}
/// Where this run keeps what would otherwise go to the user's own folders:
/// `--data`, else beside the `--settings` file, else for a picture a folder in
/// the temporary directory. `None` for an ordinary run.
fn data_folder(args: &Args) -> Option<PathBuf> {
    let absolute = |p: &PathBuf| std::path::absolute(p).unwrap_or_else(|_| p.clone());
    let beside = |f: &PathBuf| absolute(f).parent().map(PathBuf::from);
    let picture = || {
        let name = format!("femos-picture-{}", std::process::id());
        args.shot.is_some().then(|| std::env::temp_dir().join(name))
    };
    args.data
        .as_ref()
        .map(absolute)
        .or_else(|| args.settings.as_ref().and_then(beside))
        .or_else(picture)
}

/// On the first start under the new product name, copies what the old name
/// kept. Only for the user's own folders: never for a picture, and not where
/// `--settings` or `--data` names another place.
fn carry_over(args: &Args) -> Vec<migrate::Note> {
    if args.shot.is_some() || args.settings.is_some() {
        return Vec::new();
    }
    let folder = |name| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let local = args
        .data
        .is_none()
        .then(|| folder("LOCALAPPDATA"))
        .flatten();
    migrate::first_start(folder("APPDATA").as_deref(), local.as_deref())
}

/// Settings come from `--settings`, else `%APPDATA%`. A picture run never
/// writes them, and without `--settings` does not read the user's either.
fn startup_state(args: &Args) -> state::AppState {
    let picture = args.shot.is_some();
    safeio::set_data_folder(data_folder(args));
    let read_from = args.settings.clone().or_else(|| {
        if picture {
            None
        } else {
            Settings::default_path()
        }
    });
    // A company's defaults file beside the program lies under the user's own.
    let defaults = std::env::current_exe()
        .ok()
        .map(|p| settings::defaults_file_beside(&p));
    let defaults = defaults.filter(|_| !picture || read_from.is_some());
    let (settings, warning) = Settings::load_layered(defaults.as_deref(), read_from.as_deref());
    let old_defaults = defaults
        .as_deref()
        .filter(|p| p.ends_with(settings::OLD_DEFAULTS_FILE) && p.is_file())
        .map(|p| {
            format!(
                "Company defaults read from {}; the file's new name is {}.",
                p.display(),
                settings::DEFAULTS_FILE
            )
        });
    // A scripted run changes nothing of the user's.
    let scripted = !args.analyze.is_empty() || args.run.is_some();
    let write_to = if picture || scripted { None } else { read_from };
    let mut s = state::AppState::new(settings, write_to);
    s.theme_override = args.theme;
    s.settings
        .analysis
        .approved
        .extend(args.trust.iter().cloned());
    s.script.allow = args
        .allow
        .iter()
        .map(|d| std::path::absolute(d).unwrap_or_else(|_| d.clone()))
        .collect();
    s.solve.solver_dirs = args
        .solvers
        .iter()
        .map(|d| std::path::absolute(d).unwrap_or_else(|_| d.clone()))
        .collect();
    s.log
        .info(format!("FEMOS {} ready.", env!("CARGO_PKG_VERSION")));
    for note in sf_solve::solvers_env().1.into_iter().chain(old_defaults) {
        s.log.info(note);
    }
    if let Some(w) = warning {
        s.log.warn(w);
    }
    if let Some(file) = &args.file {
        commands::dispatch(&mut s, commands::command_for(file.clone()));
        if (picture || scripted) && sf_gmsh::is_cad_file(file) {
            gmsh::finish_unattended_import(&mut s);
        }
    } else if args.demo {
        commands::dispatch(&mut s, Command::OpenExample);
    } else if !picture && !scripted {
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
    for results in &args.results {
        commands::dispatch(&mut s, Command::LoadResults(results.clone()));
    }
    s
}

/// A CAD file was named and no geometry came of it.
fn cad_unread(args: &Args, s: &state::AppState) -> bool {
    args.file.as_deref().is_some_and(sf_gmsh::is_cad_file)
        && s.gmsh.cad.is_none()
        && s.doc.model.geometry == Default::default()
        && s.log.entries.iter().any(|e| e.level == log::Level::Error)
}

/// Starts the log file, crash folder and recovery session. A picture run
/// writes none of them; asked to show the recovery dialog it only looks.
fn start_safety(s: &mut state::AppState, args: &Args) {
    if args.shot.is_none() && (!args.analyze.is_empty() || args.run.is_some()) {
        return;
    }
    let folder = s.settings.safety.recovery_folder();
    if args.shot.is_some() {
        let asked = args.settings.is_some() && args.show.contains(&shot::Show::Recovery);
        if let Some(dir) = folder.filter(|_| asked) {
            let mut look = recovery::Recovery::look(dir);
            look.scan();
            s.recovery = Some(Box::new(look));
        }
        return;
    }
    let safety = &s.settings.safety;
    crash::set_folder(safety.crash_folder(), safety.crash_log_lines as usize);
    match safety.log_folder() {
        Some(dir) => s.log.attach(log::LogFile::new(
            dir,
            u64::from(safety.log_max_kb) * 1024,
            safety.log_files,
        )),
        None => s
            .log
            .warn("LOCALAPPDATA is not set and no log folder is given; no log file is kept."),
    }
    match folder
        .ok_or_else(|| "LOCALAPPDATA is not set and no folder is given".into())
        .and_then(recovery::Recovery::start)
    {
        Ok(mut r) => {
            r.scan();
            r.dialog = !r.orphans.is_empty();
            s.recovery = Some(Box::new(r));
        }
        Err(e) => s
            .log
            .error(format!("Autosave and crash recovery are off: {e}")),
    }
}

fn main() -> ExitCode {
    // So that a windowed build can print to the console it was started from.
    if std::env::args_os().any(|a| a == "--run" || a == "--help" || a == "-h" || a == "--version") {
        script::cli::attach_console();
    }
    let args = match parse_args(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("femos: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if args.version {
        println!("FEMOS {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args.help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    let picture = args.shot.is_some();
    safeio::set_data_folder(data_folder(&args));
    // Before anything that reads or makes the folders of this product.
    let carried = carry_over(&args);
    if !picture {
        // Before anything that reads a file; the folder follows from the settings below.
        crash::install(safeio::SafetySettings::default().crash_folder(), 200);
    }
    let Some(mut state) = crash::guard(|| {
        let mut state = startup_state(&args);
        start_safety(&mut state, &args);
        state
    }) else {
        crash::die(None)
    };
    for note in carried {
        match note {
            migrate::Note::Done(text) => state.log.info(text),
            migrate::Note::Failed(text) => state.log.warn(text),
        }
    }
    // With --run the script runner reports it; here nothing else would.
    if args.run.is_none() && (picture || !args.analyze.is_empty()) && cad_unread(&args, &state) {
        print_log(&state);
        return ExitCode::FAILURE;
    }
    let mut analyzed = true;
    if !args.analyze.is_empty() {
        // On this thread, so the results are there for what follows.
        let Some(ok) = crash::guard(|| solve::run_blocking(&mut state, &args.analyze)) else {
            crash::die(None)
        };
        analyzed = ok;
        if !args.json {
            print_log(&state);
        }
        if args.shot.is_none() && args.run.is_none() {
            return if analyzed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
    }
    let mut scripted = true;
    if let Some(path) = &args.run {
        // A model that could not be read must not go unnoticed.
        let unread = state
            .log
            .entries
            .iter()
            .any(|e| e.level == log::Level::Error);
        if unread && !args.json {
            print_log(&state);
        }
        let how = script::cli::How {
            json: args.json,
            unread,
        };
        let Some(code) = crash::guard(|| script::cli::run(&mut state, path, &args.run_args, how))
        else {
            crash::die(None)
        };
        scripted = code == 0;
        if args.shot.is_none() {
            return ExitCode::from(code);
        }
    }
    let force_menu = shot::apply(&mut state, &args.show);
    let failed: Arc<Mutex<Option<String>>> = Arc::default();
    let shot = args
        .shot
        .clone()
        .map(|p| shot::Shot::new(p, failed.clone()));

    let size = if shot.is_some() {
        [1440.0, 880.0]
    } else {
        state.settings.layout.window
    };
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title("FEMOS")
        .with_app_id("femos")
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
        "FEMOS",
        options,
        Box::new(move |cc| {
            let mut app = app::App::new(cc, state, shot, force_menu);
            app.crash_test = args.crash_test.filter(|_| !picture);
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = run {
        eprintln!("femos: cannot open the window: {e}");
        return ExitCode::FAILURE;
    }
    match failed.lock().ok().and_then(|f| f.clone()) {
        Some(e) => {
            eprintln!("femos: {e}");
            ExitCode::FAILURE
        }
        None if analyzed && scripted => ExitCode::SUCCESS,
        None => ExitCode::FAILURE,
    }
}

/// The message log on the console, for `--analyze`.
fn print_log(s: &state::AppState) {
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    for e in &s.log.entries {
        // A windowed program may have no console; that is not a failure.
        let _ = writeln!(out, "{}", e.line());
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
        assert!(a.is_ok_and(|a| a.demo
            && a.theme == Some(ThemeChoice::Light)
            && a.file.is_some()
            && a.shot.is_some()));
        assert!(args(&["--theme", "blue"]).is_err());
        assert!(args(&["--shot"]).is_err());
        assert!(args(&["--nope"]).is_err());
    }

    #[test]
    fn a_picture_run_never_writes_settings() {
        let path = std::env::temp_dir().join(format!("femos-pic-{}.json", std::process::id()));
        for a in [
            args(&["--shot", "x.png", "--demo"]),
            args(&["--shot", "x.png", "--settings", &path.to_string_lossy()]),
        ] {
            let s = startup_state(&a.unwrap_or_default());
            assert_eq!(s.settings_path, None);
        }
        assert!(!path.exists());

        // Nor recovery copies, logs or crash reports, even when told where.
        let d = safeio::test_dir::TestDir::new("picture");
        let mut settings = Settings::default();
        let folder = |n: &str| d.path(n).display().to_string();
        (
            settings.safety.recovery_dir,
            settings.safety.log_dir,
            settings.safety.crash_dir,
        ) = (folder("recovery"), folder("logs"), folder("crashes"));
        let file = d.path("settings.json");
        assert_eq!(settings.save(&file), Ok(()));
        for show in ["about", "recovery"] {
            let a = args(&[
                "--shot",
                "x.png",
                "--demo",
                "--show",
                show,
                "--settings",
                &file.to_string_lossy(),
            ])
            .unwrap_or_default();
            let mut s = startup_state(&a);
            start_safety(&mut s, &a);
            s.log.info("in a picture run");
            if let Some(r) = &mut s.recovery {
                r.close(true);
            }
        }
        assert_eq!(d.names(), ["settings.json"]);
    }

    #[test]
    fn pictures_and_given_settings_stay_out_of_the_users_folders() {
        let d = safeio::test_dir::TestDir::new("data-folder");
        let file = d.path("settings.json");
        let file = file.to_string_lossy();
        let spare = d.path("spare");
        let model = d.path("models").join("wing.sfm");
        let temp = std::env::temp_dir();
        for (list, root) in [
            (vec!["--shot", "x.png", "--settings", &file], d.path("")),
            (vec!["--settings", &file], d.path("")),
            (
                vec!["--settings", &file, "--data", spare.to_str().unwrap_or("")],
                spare.clone(),
            ),
            (vec!["--shot", "x.png"], temp.clone()),
        ] {
            let a = args(&list).unwrap_or_default();
            let mut s = startup_state(&a);
            let safety = &s.settings.safety;
            let mut folders = vec![
                safety.recovery_folder(),
                safety.log_folder(),
                safety.crash_folder(),
                Some(solve::jobs_root(&s)),
            ];
            // A model with a file of its own gets no `.jobs` folder beside it.
            s.doc.source = Some(model.clone());
            folders.push(Some(solve::jobs_root(&s)));
            for folder in folders {
                assert!(
                    folder.as_ref().is_some_and(|f| f.starts_with(&root)),
                    "{list:?}: {folder:?} is not in {root:?}"
                );
            }
        }
        // An ordinary run is as it was.
        let _ = startup_state(&args(&["--demo"]).unwrap_or_default());
        assert_eq!(safeio::data_folder(), None);
    }

    fn is_error(e: &log::Entry) -> bool {
        e.level == log::Level::Error
    }

    #[test]
    fn a_cad_file_is_imported_not_opened_as_a_model() {
        let d = safeio::test_dir::TestDir::new("cad-arg");
        let file = d.path("settings.json");
        let settings = file.to_string_lossy();

        // With a window and the built-in reader, the menu's options window.
        let mut built_in = Settings::default();
        built_in.gmsh.engine = gmsh::Engine::BuiltIn;
        assert_eq!(built_in.save(&file), Ok(()));
        let step = testing::fixture("step/box.stp");
        let a = args(&[&step, "--settings", &settings]).unwrap_or_default();
        let s = startup_state(&a);
        assert!(s.geometry.import.is_some() && !s.log.entries.iter().any(is_error));

        // A run that cannot press Import does it itself, with the same settings.
        let a = args(&[&step, "--settings", &settings, "--analyze", "all"]).unwrap_or_default();
        let s = startup_state(&a);
        assert!(s.geometry.import.is_none() && !cad_unread(&a, &s));
        assert_eq!(s.doc.model.geometry.solids.len(), 1);

        // What cannot be read is an error, never a native model.
        for name in ["step/broken.stp", "step/no-such.igs"] {
            let path = testing::fixture(name);
            let a = args(&[&path, "--settings", &settings, "--shot", "x.png"]).unwrap_or_default();
            assert!(cad_unread(&a, &startup_state(&a)), "{name}");
        }
    }

    #[test]
    fn a_cad_file_says_why_gmsh_did_not_run() {
        let d = safeio::test_dir::TestDir::new("cad-gmsh");
        let program = d.path("gmsh.exe");
        assert!(std::fs::write(&program, b"not a program").is_ok());
        let settings = d.path("settings.json");
        let mut set = Settings::default();
        let brep = d.path("part.brep").display().to_string();
        let step = testing::fixture("step/box.stp");
        // Not there, then there but never allowed.
        for (executable, file, expected) in [
            (d.path("none.exe"), &brep, "Import part.brep"),
            (program, &step, "has not been allowed to run"),
        ] {
            set.gmsh.executable = executable.display().to_string();
            assert_eq!(set.save(&settings), Ok(()));
            let path = settings.to_string_lossy();
            let a = args(&[file, "--settings", &path, "--run", "x.rhai"]).unwrap_or_default();
            let s = startup_state(&a);
            assert!(s.gmsh.ask.is_none() && s.gmsh.job.is_none() && cad_unread(&a, &s));
            assert!(
                s.log
                    .entries
                    .iter()
                    .any(|e| is_error(e) && e.text.contains(expected)),
                "{expected}: {:?}",
                s.log.entries.iter().map(|e| &e.text).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn an_empty_start_is_empty() {
        let path = std::env::temp_dir().join(format!("femos-empty-{}.json", std::process::id()));
        let s = startup_state(&args(&["--settings", &path.to_string_lossy()]).unwrap_or_default());
        assert!(s.doc.model.nodes.is_empty() && !s.doc.dirty());
    }
}
