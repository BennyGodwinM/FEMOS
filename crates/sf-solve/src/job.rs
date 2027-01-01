//! One run of one solver.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sf_model::{Analysis, JobStatus, Model, Provenance, Results};

use crate::passes;
use crate::process::{self, Ended, Stream};
use crate::{
    find_executable, has_errors, preflight_with, CheckRules, Converted, DeckText, Error, Issue,
    NextProgram, Registry, RunFiles, SolutionOptions, Solver, SolverConfig,
};

/// Everything about a job that is not the model, the analysis or the solver.
#[derive(Clone, Debug)]
pub struct JobSettings {
    /// Job folders are made inside this one.
    pub folder: PathBuf,
    /// Job name; `None` takes the analysis title. Cleaned by [`job_name`].
    pub name: Option<String>,
    /// Use `folder/<name>` even when it exists, removing that job's old result
    /// files. Otherwise a new folder `<name>_2`, `_3`, ... is made.
    pub overwrite: bool,
    /// Keep the solver's working files after a good run. They are always kept
    /// after a failed one.
    pub keep_scratch: bool,
    pub solution: SolutionOptions,
    /// Deck choices for Nastran-dialect solvers.
    pub nastran: sf_nastran::Options,
    /// Deck choices for CalculiX. `print_dat` is on by default here, so that
    /// reference and mass-only nodes get results.
    pub calculix: sf_calculix::Options,
    /// Rules about known solver weaknesses.
    pub checks: CheckRules,
}

impl Default for JobSettings {
    fn default() -> Self {
        JobSettings {
            folder: std::env::temp_dir().join("femos_jobs"),
            name: None,
            overwrite: false,
            keep_scratch: false,
            solution: SolutionOptions::default(),
            nastran: sf_nastran::Options::default(),
            calculix: sf_calculix::Options {
                print_dat: true,
                ..sf_calculix::Options::default()
            },
            checks: CheckRules::default(),
        }
    }
}

/// What a running job reports, in order.
#[derive(Clone, PartialEq, Debug)]
pub enum JobEvent {
    Started {
        pid: u32,
        command: String,
    },
    /// One line of the solver's console output.
    Output {
        stream: Stream,
        line: String,
    },
}

/// How the run ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobEnd {
    /// The solver ran to its own end, well or badly: see [`JobOutcome::status`].
    Completed,
    Cancelled,
    TimedOut,
    /// The deck could not be written or the program not started.
    NotStarted,
}

/// The result of [`Job::run`].
#[derive(Clone, Debug)]
pub struct JobOutcome {
    pub end: JobEnd,
    /// The solver's verdict from its own messages; `ok` is false for any end
    /// but a successful completion.
    pub status: JobStatus,
    /// Empty unless the run succeeded.
    pub results: Results,
    pub reader_warnings: Vec<String>,
    /// What the deck writer warned about.
    pub deck_warnings: Vec<String>,
    pub deck_path: PathBuf,
    /// The solver's console output.
    pub log_path: PathBuf,
    /// Files of the job folder after the run.
    pub files: Vec<PathBuf>,
    pub duration: Duration,
    pub exit_code: Option<i32>,
}

/// The deck of a job, and the converted copy of the model it was written from
/// when the choices ask for one. Jobs, previews and exports all come here.
pub fn deck_for(
    solver: &dyn Solver,
    model: &Model,
    analysis: &Analysis,
    settings: &JobSettings,
) -> Result<(DeckText, Option<Converted>), Error> {
    // The choices stored on the analysis, unless the job brings its own.
    let mut own = settings.clone();
    if own.solution == SolutionOptions::default() {
        own.solution = analysis.solution.clone();
    }
    let settings = &own;
    let Some(converted) = solver.convert(model, settings)? else {
        return Ok((solver.write_deck(model, analysis, settings)?, None));
    };
    let mut settings = settings.clone();
    // Reduced integration is what matches the closed forms.
    settings.calculix.quad8 = sf_calculix::Quad8Type::S8R;
    let mut deck = solver.write_deck(&converted.model, analysis, &settings)?;
    deck.warnings.extend(converted.warnings.iter().cloned());
    Ok((deck, Some(converted)))
}

/// The variables a run sets, in the order they win: the solver's defaults, the
/// configuration, the method choices, then what the solver insists on. Names
/// are matched without regard to case, as Windows does.
pub fn run_environment(
    solver: &dyn Solver,
    config: &SolverConfig,
    settings: &JobSettings,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let all = solver
        .default_environment()
        .into_iter()
        .chain(config.env.clone())
        .chain(solver.environment(settings))
        .chain(solver.forced_environment(config, settings));
    for (name, value) in all {
        out.retain(|have: &String, _| !have.eq_ignore_ascii_case(&name));
        out.insert(name, value);
    }
    out
}

/// The solution choices and analysis parameters in words.
pub fn options_text(analysis: &Analysis, solution: &SolutionOptions) -> String {
    let s = solution;
    let mut parts = Vec::new();
    parts.extend(
        s.equation_solver
            .as_ref()
            .map(|v| format!("equation solver {v}")),
    );
    parts.extend(
        s.eigen_method
            .as_ref()
            .map(|v| format!("eigenvalue method {v}")),
    );
    parts.extend(s.threads.map(|n| format!("{n} threads")));
    parts.extend(s.mass.map(|m| format!("{m:?} mass")));
    if s.allow_multithreaded_spooles {
        parts.push("multithreaded SPOOLES allowed".into());
    }
    parts.extend(s.extra.iter().map(|(k, v)| format!("{k}={v}")));
    let params = analysis.params.iter();
    parts.extend(params.map(|(k, v)| format!("PARAM {k}={v}")));
    if parts.is_empty() {
        "solver default".into()
    } else {
        parts.join(", ")
    }
}

/// The version in a line of a solver's banner.
pub fn version_in(line: &str) -> Option<String> {
    let tagged = [
        "MYSTRAN Version ",
        "CalculiX Version ",
        "This is Version ",
        "MAIN: Version: ",
    ]
    .iter()
    .find_map(|tag| line.split_once(tag).map(|(_, rest)| rest));
    let Some(rest) = tagged else {
        // code_aster heads its files with "Version x.y.z du <date>".
        return sf_aster::version(line);
    };
    let word = rest.split_whitespace().next()?.trim_end_matches([',', '.']);
    (!word.is_empty() && word.starts_with(|c: char| c.is_ascii_digit())).then(|| word.to_string())
}

/// A job name usable by every solver: letters, digits, `-` and `_`, at most 60
/// characters.
pub fn job_name(text: &str) -> String {
    let mut name = String::new();
    for c in text.trim().chars() {
        if name.len() >= 60 {
            break;
        }
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            name.push(c);
        } else if !name.ends_with('_') {
            name.push('_');
        }
    }
    let name = name.trim_matches('_').to_string();
    let upper = name.to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || (upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")));
    match (name.is_empty(), device) {
        (true, _) => "job".to_string(),
        (_, true) => format!("{name}_job"),
        _ => name,
    }
}

/// A prepared or finished job. It shares no state with other jobs and can be
/// moved to another thread.
pub struct Job {
    solver: Arc<dyn Solver>,
    model: Arc<Model>,
    analysis: Analysis,
    config: SolverConfig,
    settings: JobSettings,
    prepared: Option<Prepared>,
}

#[derive(Clone)]
struct Prepared {
    files: RunFiles,
    deck: PathBuf,
    warnings: Vec<String>,
    converted: Option<Arc<Converted>>,
}

fn io(path: &std::path::Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_path_buf(),
        source,
    }
}

impl Job {
    /// The solver is `config.key`, or the analysis's when that is empty.
    pub fn new(
        registry: &Registry,
        model: impl Into<Arc<Model>>,
        analysis: Analysis,
        config: SolverConfig,
        mut settings: JobSettings,
    ) -> Result<Job, Error> {
        // Choices given with the job win; otherwise those stored on the analysis.
        if settings.solution == SolutionOptions::default() {
            settings.solution = analysis.solution.clone();
        }
        let key = if config.key.is_empty() {
            &analysis.solver
        } else {
            &config.key
        };
        let solver = registry
            .get(key)
            .ok_or_else(|| Error::UnknownSolver(key.clone()))?;
        Ok(Job {
            solver,
            model: model.into(),
            analysis,
            config,
            settings,
            prepared: None,
        })
    }

    /// [`crate::preflight`] with this job's settings.
    pub fn preflight(&self) -> Vec<Issue> {
        preflight_with(
            self.solver.as_ref(),
            &self.model,
            &self.analysis,
            &self.config,
            &self.settings,
        )
    }

    /// The job folder, once prepared.
    pub fn folder(&self) -> Option<&std::path::Path> {
        self.prepared.as_ref().map(|p| p.files.folder.as_path())
    }

    /// The deck, once prepared. It may be edited before [`Job::run`].
    pub fn deck_path(&self) -> Option<&std::path::Path> {
        self.prepared.as_ref().map(|p| p.deck.as_path())
    }

    /// Makes the job folder and writes the deck; returns the writer warnings.
    pub fn prepare(&mut self) -> Result<Vec<String>, Error> {
        let def = self.solver.def();
        let text = self
            .settings
            .name
            .as_deref()
            .unwrap_or(&self.analysis.title);
        let name = job_name(text);
        let (deck, converted) = deck_for(
            self.solver.as_ref(),
            &self.model,
            &self.analysis,
            &self.settings,
        )?;
        let root = std::path::absolute(&self.settings.folder).map_err(io(&self.settings.folder))?;
        std::fs::create_dir_all(&root).map_err(io(&root))?;
        let folder = if self.settings.overwrite {
            let folder = root.join(&name);
            std::fs::create_dir_all(&folder).map_err(io(&folder))?;
            // Old results must not pass for new ones.
            let old = RunFiles {
                folder: folder.clone(),
                job: name.clone(),
            };
            for extension in def.output_extensions.iter().chain(def.scratch_extensions) {
                let path = old.file(extension);
                match std::fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(&path)(e)),
                    _ => {}
                }
            }
            for path in self.solver.stale_outputs(&old) {
                std::fs::remove_file(&path).map_err(io(&path))?;
            }
            folder
        } else {
            let mut number = 1u32;
            loop {
                let folder = root.join(if number == 1 {
                    name.clone()
                } else {
                    format!("{name}_{number}")
                });
                match std::fs::create_dir(&folder) {
                    Ok(()) => break folder,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && number < 100_000 => {
                        number += 1
                    }
                    Err(e) => return Err(io(&folder)(e)),
                }
            }
        };
        let files = RunFiles { folder, job: name };
        let path = files.file(def.deck_extension);
        std::fs::write(&path, &deck.text).map_err(io(&path))?;
        deck.write_files(&files.folder).map_err(io(&files.folder))?;
        self.prepared = Some(Prepared {
            files,
            deck: path,
            warnings: deck.warnings.clone(),
            converted: converted.map(Arc::new),
        });
        Ok(deck.warnings)
    }

    /// Runs the solver (preparing first if need be) and reads the results.
    /// Setting `cancel` from any thread stops it. [`Job::preflight`] is the
    /// caller's business; what it would block fails here with the solver's or
    /// writer's own message.
    pub fn run(&mut self, on_event: &mut dyn FnMut(JobEvent), cancel: &AtomicBool) -> JobOutcome {
        let started = Instant::now();
        let mut outcome = JobOutcome {
            end: JobEnd::NotStarted,
            status: JobStatus::default(),
            results: Results::default(),
            reader_warnings: Vec::new(),
            deck_warnings: Vec::new(),
            deck_path: PathBuf::new(),
            log_path: PathBuf::new(),
            files: Vec::new(),
            duration: Duration::ZERO,
            exit_code: None,
        };
        if self.prepared.is_none() {
            if let Err(e) = self.prepare() {
                outcome.status.errors.push(e.to_string());
                return outcome;
            }
        }
        let Some(prepared) = self.prepared.clone() else {
            return outcome;
        };
        outcome.deck_warnings = prepared.warnings.clone();
        outcome.deck_path = prepared.deck.clone();
        let files = prepared.files.clone();
        let converted = prepared.converted.as_deref();
        let ran = self
            .fill_damping(&prepared, &mut outcome, on_event, cancel)
            .and_then(|()| self.execute(&files, converted, &mut outcome, on_event, cancel))
            .and_then(|()| self.film_passes(&prepared, &mut outcome, on_event, cancel));
        if let Err(message) = ran {
            outcome.status.ok = false;
            outcome.status.errors.push(message);
        }
        outcome.files = list(&files.folder);
        outcome.duration = started.elapsed();
        outcome
    }

    /// Solves the modes and writes the modal damping of a table against
    /// frequency into the deck, in place of its marker line. Other edits of the
    /// deck are kept.
    fn fill_damping(
        &self,
        prepared: &Prepared,
        outcome: &mut JobOutcome,
        on_event: &mut dyn FnMut(JobEvent),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        if !passes::needs_frequencies(&self.analysis) {
            return Ok(());
        }
        let deck = &prepared.deck;
        let text = std::fs::read_to_string(deck).map_err(|e| format!("{}: {e}", deck.display()))?;
        if !text.contains(sf_calculix::DAMPING_MARK) {
            return Ok(());
        }
        let settings = JobSettings {
            folder: prepared.files.folder.clone(),
            name: Some("modes".into()),
            overwrite: true,
            ..self.settings.clone()
        };
        let mut job = Job {
            solver: self.solver.clone(),
            model: self.model.clone(),
            analysis: passes::modes_of(&self.analysis),
            config: self.config.clone(),
            settings,
            prepared: None,
        };
        let modes = job.run(on_event, cancel);
        if !modes.status.ok {
            outcome.end = modes.end;
            return Err(format!(
                "the modes the damping table is read at were not solved: {}",
                modes.status.errors.join("; ")
            ));
        }
        let frequencies = passes::frequencies(&modes.results);
        let block = sf_calculix::modal_damping_block(
            &self.model,
            &self.analysis,
            &frequencies,
            self.settings.calculix.precision,
        )
        .ok_or("the damping table could not be read at the natural frequencies")?;
        outcome
            .deck_warnings
            .retain(|w| !w.contains("NO modal damping"));
        outcome.deck_warnings.push(format!(
            "modal damping read from function {} at the frequencies {} Hz",
            self.analysis
                .settings
                .frequency_damping
                .map_or(0, |d| d.function),
            frequencies
                .iter()
                .map(|f| format!("{f:.6}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        std::fs::write(deck, text.replace(sf_calculix::DAMPING_MARK, &block))
            .map_err(|e| format!("{}: {e}", deck.display()))
    }

    /// Solves again with the film coefficient at the surface temperature until
    /// the two agree.
    fn film_passes(
        &self,
        prepared: &Prepared,
        outcome: &mut JobOutcome,
        on_event: &mut dyn FnMut(JobEvent),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let mut films = passes::films(&self.model, &self.analysis);
        if films.is_empty() || !outcome.status.ok {
            return Ok(());
        }
        let settings = &self.analysis.settings;
        let most = settings.film_passes.unwrap_or(crate::DEFAULT_FILM_PASSES);
        let tolerance = settings
            .film_tolerance
            .unwrap_or(crate::DEFAULT_FILM_TOLERANCE);
        let (mut relax, mut before) = (1.0, f64::INFINITY);
        let mut pass = 1;
        loop {
            let change = passes::update(&self.model, &mut films, &outcome.results, relax)?;
            if change <= tolerance {
                outcome
                    .deck_warnings
                    .retain(|w| !w.contains("film coefficient is written at"));
                outcome.deck_warnings.push(format!(
                    "the film coefficient agrees with the surface temperature after {pass} solution(s), to {change:.1e}"
                ));
                return Ok(());
            }
            if pass >= most {
                return Err(format!(
                    "the film coefficient still changes by {change:.1e} after {pass} solutions (tolerance {tolerance:.1e}): allow more, or check the function"
                ));
            }
            if change > before {
                relax *= 0.5;
            }
            before = change;
            pass += 1;
            let model = passes::frozen(&self.model, &films);
            let (deck, converted) =
                deck_for(self.solver.as_ref(), &model, &self.analysis, &self.settings)
                    .map_err(|e| e.to_string())?;
            std::fs::write(&prepared.deck, &deck.text)
                .map_err(|e| format!("{}: {e}", prepared.deck.display()))?;
            self.execute(
                &prepared.files,
                converted.as_ref(),
                outcome,
                on_event,
                cancel,
            )?;
            if !outcome.status.ok {
                return Ok(());
            }
        }
    }

    fn execute(
        &self,
        files: &RunFiles,
        converted: Option<&Converted>,
        outcome: &mut JobOutcome,
        on_event: &mut dyn FnMut(JobEvent),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let def = self.solver.def();
        if cancel.load(Ordering::SeqCst) {
            outcome.end = JobEnd::Cancelled;
            return Err("cancelled by the user".to_string());
        }
        let program = find_executable(def, &self.config)?;
        let template: Vec<String> = match &self.config.arguments {
            Some(a) => a.clone(),
            None => def.arguments.iter().map(|a| a.to_string()).collect(),
        };
        let arguments: Vec<String> = template
            .iter()
            .map(|a| a.replace("{job}", &files.job))
            .chain(self.config.extra_args.clone())
            .collect();
        let solver = self.solver.as_ref();
        let mut environment = run_environment(solver, &self.config, &self.settings);
        solver.localise(files, &mut environment)?;

        outcome.log_path = files.file("log");
        let log = File::create(&outcome.log_path)
            .map_err(|e| format!("{}: {e}", outcome.log_path.display()))?;
        let mut log = BufWriter::new(log);
        let mut stdout = String::new();
        let timeout = self
            .config
            .timeout_seconds
            .and_then(|s| Duration::try_from_secs_f64(s).ok());
        // Events come from two callbacks, never at the same time.
        let events = std::cell::RefCell::new(on_event);
        // The solver's own program, then whatever it says comes next.
        let mut stage = NextProgram {
            program: program.clone(),
            arguments,
            output: None,
        };
        let mut done = 0;
        loop {
            if cancel.load(Ordering::SeqCst) {
                outcome.end = JobEnd::Cancelled;
                return Err("cancelled by the user".to_string());
            }
            let shown = std::iter::once(stage.program.display().to_string())
                .chain(stage.arguments.clone())
                .collect::<Vec<_>>()
                .join(" ");
            let mut command = Command::new(&stage.program);
            command
                .args(&stage.arguments)
                .current_dir(&files.folder)
                .envs(&environment);
            let mut captured = match &stage.output {
                Some(path) => Some(BufWriter::new(
                    File::create(path).map_err(|e| format!("{}: {e}", path.display()))?,
                )),
                None => None,
            };
            let mut capture_failed = None;
            let ended = process::run(
                command,
                cancel,
                timeout,
                &mut |pid| {
                    (events.borrow_mut())(JobEvent::Started {
                        pid,
                        command: shown.clone(),
                    })
                },
                &mut |stream, line| {
                    if let (Stream::Out, Some(file)) = (stream, captured.as_mut()) {
                        if let Err(e) = writeln!(file, "{line}") {
                            capture_failed.get_or_insert(e);
                        }
                        return;
                    }
                    // The log is a convenience: a full disk shows up in the results.
                    let _ = writeln!(log, "{line}");
                    if stream == Stream::Out {
                        stdout.push_str(&line);
                        stdout.push('\n');
                    }
                    (events.borrow_mut())(JobEvent::Output { stream, line });
                },
            )
            .map_err(|e| format!("cannot run {}: {e}", stage.program.display()))?;
            let _ = log.flush();
            if let Some(mut file) = captured {
                if let Err(e) = file.flush() {
                    capture_failed.get_or_insert(e);
                }
            }
            if let (Some(e), Some(path)) = (capture_failed, &stage.output) {
                return Err(format!("{}: {e}", path.display()));
            }

            match ended {
                Ended::Cancelled => {
                    outcome.end = JobEnd::Cancelled;
                    return Err("cancelled by the user".to_string());
                }
                Ended::TimedOut => {
                    outcome.end = JobEnd::TimedOut;
                    return Err(format!(
                        "stopped after the time limit of {} s",
                        self.config.timeout_seconds.unwrap_or_default()
                    ));
                }
                Ended::Exited(status) => {
                    outcome.end = JobEnd::Completed;
                    outcome.exit_code = status.and_then(|s| s.code());
                }
            }
            done += 1;
            if outcome.exit_code != Some(0) {
                break;
            }
            match solver.next_program(files, &self.config, done)? {
                Some(next) => stage = next,
                None => break,
            }
        }
        outcome.status = self.solver.status(files, &stdout, outcome.exit_code);
        if !outcome.status.ok {
            return Ok(());
        }
        let solved = converted.map_or(self.model.as_ref(), |c| &c.model);
        let (mut results, warnings) = self
            .solver
            .read_results_for(files, solved, &self.analysis)
            .map_err(|e| format!("the run succeeded but its results cannot be read: {e}"))?;
        if let Some(c) = converted {
            c.restore(&mut results);
        }
        let raised = self.solver.raised_modes(&self.analysis, &self.settings);
        if let Some(raised) = raised {
            raised.keep_asked(&mut results);
        }
        let mut options = options_text(&self.analysis, &self.settings.solution);
        let mut deck_options = self.settings.calculix.clone();
        if converted.is_some() {
            deck_options.quad8 = sf_calculix::Quad8Type::S8R;
        }
        let buckling = matches!(self.analysis.kind, sf_model::AnalysisKind::Buckling { .. });
        crate::formulation::apply_calculix(&mut deck_options, &self.settings.solution, buckling);
        let elements =
            crate::formulation::used(def.key, solved, &self.settings.solution, &deck_options);
        if !elements.is_empty() {
            options = format!("{options}; elements {elements}");
        }
        if let Some(raised) = raised {
            options = format!("{options}; {raised}");
        }
        let stamp = std::fs::metadata(&program).ok();
        let provenance = Provenance {
            solver: def.name.to_string(),
            experimental: def.maturity.reason().unwrap_or_default().to_string(),
            version: stdout.lines().find_map(version_in).unwrap_or_default(),
            deck: outcome.deck_path.display().to_string(),
            job_folder: files.folder.display().to_string(),
            executable: program.display().to_string(),
            executable_size: stamp.as_ref().map_or(0, |m| m.len()),
            executable_modified: stamp
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs()),
            options,
            solved_as_quadratic: converted.is_some(),
            ..Provenance::default()
        };
        for set in &mut results.sets {
            set.provenance = Some(provenance.clone());
        }
        let mut warnings = warnings;
        let tolerance = self.settings.checks.equilibrium_tolerance_ppm;
        let static_run = matches!(self.analysis.kind, sf_model::AnalysisKind::Static);
        if static_run && tolerance > 0 {
            for set in &mut results.sets {
                if set.kind != sf_model::ResultKind::Static {
                    continue;
                }
                let text = match crate::equilibrium::balance(
                    &self.model,
                    solved,
                    &self.analysis,
                    set,
                    def.key == "calculix",
                ) {
                    Ok(b) => {
                        if b.imbalance > f64::from(tolerance) * 1e-6 {
                            warnings.push(format!(
                                "EQUILIBRIUM: {}: applied load and reactions differ by {:.3}% (tolerance {:.3}%)",
                                set.title,
                                100.0 * b.imbalance,
                                f64::from(tolerance) * 1e-4
                            ));
                        }
                        b.describe()
                    }
                    Err(why) => format!("not checked: {why}"),
                };
                if let Some(p) = &mut set.provenance {
                    p.equilibrium = text;
                }
            }
        }
        outcome.results = results;
        outcome.reader_warnings = warnings;
        if !self.settings.keep_scratch {
            let scratch = def.scratch_extensions.iter().map(|x| files.file(x));
            for path in scratch.chain(def.scratch_files.iter().map(|f| files.folder.join(f))) {
                // A file that cannot be removed does no harm.
                let _ = std::fs::remove_file(path);
            }
        }
        Ok(())
    }

    /// Whether [`Job::preflight`] allows a run.
    pub fn is_runnable(&self) -> bool {
        !has_errors(&self.preflight())
    }
}

fn list(folder: &std::path::Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}
