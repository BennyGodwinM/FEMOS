//! One run of one solver.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sf_model::{Analysis, JobStatus, Model, Results};

use crate::process::{self, Ended, Stream};
use crate::{
    find_executable, has_errors, preflight_with, Error, Issue, Registry, RunFiles, SolutionOptions,
    Solver, SolverConfig,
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
}

impl Default for JobSettings {
    fn default() -> Self {
        JobSettings {
            folder: std::env::temp_dir().join("stressfield_jobs"),
            name: None,
            overwrite: false,
            keep_scratch: false,
            solution: SolutionOptions::default(),
            nastran: sf_nastran::Options::default(),
            calculix: sf_calculix::Options {
                print_dat: true,
                ..sf_calculix::Options::default()
            },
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
        let deck = self
            .solver
            .write_deck(&self.model, &self.analysis, &self.settings)?;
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
        self.prepared = Some(Prepared {
            files,
            deck: path,
            warnings: deck.warnings.clone(),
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
        outcome.deck_warnings = prepared.warnings;
        outcome.deck_path = prepared.deck;
        let files = prepared.files;
        if let Err(message) = self.execute(&files, &mut outcome, on_event, cancel) {
            outcome.status.ok = false;
            outcome.status.errors.push(message);
        }
        outcome.files = list(&files.folder);
        outcome.duration = started.elapsed();
        outcome
    }

    fn execute(
        &self,
        files: &RunFiles,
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
        let shown = std::iter::once(program.display().to_string())
            .chain(arguments.clone())
            .collect::<Vec<_>>()
            .join(" ");
        let mut command = Command::new(&program);
        command.args(&arguments).current_dir(&files.folder);
        command.envs(self.solver.default_environment());
        command.envs(&self.config.env);
        command.envs(self.solver.environment(&self.settings));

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
                // The log is a convenience: a full disk shows up in the results.
                let _ = writeln!(log, "{line}");
                if stream == Stream::Out {
                    stdout.push_str(&line);
                    stdout.push('\n');
                }
                (events.borrow_mut())(JobEvent::Output { stream, line });
            },
        )
        .map_err(|e| format!("cannot run {}: {e}", program.display()))?;
        let _ = log.flush();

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
        outcome.status = self.solver.status(files, &stdout, outcome.exit_code);
        if !outcome.status.ok {
            return Ok(());
        }
        let (results, warnings) = self
            .solver
            .read_results(files, &self.model)
            .map_err(|e| format!("the run succeeded but its results cannot be read: {e}"))?;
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
