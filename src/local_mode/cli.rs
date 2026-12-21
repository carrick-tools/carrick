//! The local subcommands: parsing, dispatch, and what each one prints.
//!
//! `carrick <path>` is still the scan every CI run performs. These four names
//! are checked before that, and only as the first argument, so the only path
//! they take from the old CLI is a directory literally named `index`, `touch`,
//! `check` or `refresh`.

use std::path::{Path, PathBuf};

use super::contract::{ErrorOutput, ReadError, ReadFailure};
use super::query::{Freshness, Mode};
use super::workspace::Workspace;

/// A local command, once its arguments have been read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalCommand {
    /// Read the shared workspace/service proposal without scanning or writing.
    ///
    /// `--candidates` adds, per service, the env vars and URL origins its
    /// source reads ([`crate::derive_candidates`], carrick#2232).
    Derive {
        workspace: Option<PathBuf>,
        candidates: bool,
    },
    /// `index` and `resume`, the laptop scans, retired (carrick#5324): the
    /// one arm each name keeps prints [`crate::internal_scan::REFUSAL`] and
    /// exits 2, whatever its flags and whatever the internal variable says.
    /// Carrick builds the index in the cloud; `refresh` downloads it.
    Retired { name: &'static str },
    /// What is on the other side of this file.
    Touch {
        file: PathBuf,
        workspace: Option<PathBuf>,
        json: bool,
    },
    /// The same, plus the verdicts the index already holds.
    Check {
        file: PathBuf,
        workspace: Option<PathBuf>,
        json: bool,
        /// Re-extract the file and re-judge it against the index before
        /// answering, when the tree has moved past the index (carrick#1036).
        /// The post-edit hook asks for this; nothing else does.
        recheck: bool,
        /// With `recheck`: answer at once from the index when the file needs
        /// no re-scan, and say `deferred` when it does, without starting one
        /// (`recheck.rs`, "deferred"). Never set without `recheck`.
        no_rescan: bool,
    },
    /// Every file changed since the repo's main branch, re-extracted and
    /// judged against the index in one pass. The one read whose exit code a
    /// verdict moves: an agent runs it with its tests.
    CheckChanged {
        workspace: Option<PathBuf>,
        json: bool,
        all: bool,
    },
    /// Several named files, re-extracted and judged in the same single pass
    /// and answered with the same summary line and exit code.
    CheckFiles {
        files: Vec<PathBuf>,
        workspace: Option<PathBuf>,
        json: bool,
        all: bool,
    },
    /// The single-file `check`, once per named file, in one process: with
    /// `--json`, one JSON array holding one `carrick.check/0` answer (or
    /// refusal) per file, in the order named. The post-edit hook asks this
    /// for a patch that touches several files.
    CheckEach {
        files: Vec<PathBuf>,
        workspace: Option<PathBuf>,
        json: bool,
        recheck: bool,
        /// As on [`LocalCommand::Check`], for every file named.
        no_rescan: bool,
    },
    /// Put the hosted index on this machine, scanning nothing (carrick#5321).
    /// Moves this machine's copy to the cloud's newer one when HEAD holds its
    /// commit; reads the hosted index in whole when there is no copy to move,
    /// or the copy is missing a repo ([`needs_hosted_read`]).
    Refresh {
        workspace: Option<PathBuf>,
        rows: RowsStep,
    },
    /// What the workspace holds, with no file in the question.
    Status {
        workspace: Option<PathBuf>,
        json: bool,
    },
    /// Each indexed service's program init, as the scan loads it. Hidden:
    /// the reader that keeps a compiler open asks it ([`super::held_programs`]).
    HeldPrograms { workspace: Option<PathBuf> },
}

impl LocalCommand {
    /// Whether this command writes anything. `refresh` is the one that does,
    /// and the one that logs; the reads stay silent so a hook's output is the
    /// answer and nothing else.
    pub fn writes(&self) -> bool {
        matches!(self, LocalCommand::Refresh { .. })
    }
}

/// When a `refresh` fetches the cloud's position rows (carrick#3245).
///
/// The two flags are hidden, like `held-programs`: only the hook runner passes
/// them. Its refresh runs under the re-check lock, which a waiting check must
/// never wait on rows for, so that refresh skips the step ([`Self::Later`]) and
/// the runner starts the rows alone ([`Self::Only`]) once the lock is released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RowsStep {
    /// After the refresh, in this process (a typed `carrick refresh`).
    #[default]
    Inline,
    /// Not in this process: a later `Only` run does it.
    Later,
    /// Only the rows step; no index work.
    Only,
}

/// Every subcommand the binary answers. `carrick --help` names each one with a
/// description, and the test in `src/help.rs` holds it to this list.
pub const LOCAL_COMMANDS: [&str; 7] = [
    "derive", "index", "refresh", "resume", "status", "check", "touch",
];

/// Read a local command from the argument list, or `None` when the first
/// argument is not one of those names.
///
/// `held-programs` is parsed here too and named nowhere else: a hidden
/// subcommand for the compiler-held-open reader ([`super::held_programs`]),
/// so it is neither in [`LOCAL_COMMANDS`] nor in `--help`.
const HELD_PROGRAMS: &str = "held-programs";

fn parse_held_programs(rest: &[String]) -> Result<LocalCommand, String> {
    let mut workspace: Option<PathBuf> = None;
    let mut json = false;
    let mut index = 0;
    while index < rest.len() {
        match rest[index].as_str() {
            "--workspace" | "-w" => {
                index += 1;
                let value = rest
                    .get(index)
                    .ok_or_else(|| "--workspace needs a directory".to_string())?;
                workspace = Some(PathBuf::from(value));
            }
            "--json" => json = true,
            other => {
                return Err(format!(
                    "unknown option for `carrick {HELD_PROGRAMS}`: {other}"
                ));
            }
        }
        index += 1;
    }
    if !json {
        return Err(format!(
            "`carrick {HELD_PROGRAMS}` prints JSON only: pass --json"
        ));
    }
    Ok(LocalCommand::HeldPrograms { workspace })
}

pub fn parse(args: &[String]) -> Option<Result<LocalCommand, String>> {
    let name = args.first()?.as_str();
    if name == HELD_PROGRAMS {
        return Some(parse_held_programs(&args[1..]));
    }
    // Retired whole: no flag of theirs is read, so none can make them run.
    match name {
        "index" => return Some(Ok(LocalCommand::Retired { name: "index" })),
        "resume" => return Some(Ok(LocalCommand::Retired { name: "resume" })),
        _ => {}
    }
    if !LOCAL_COMMANDS.contains(&name) {
        return None;
    }
    Some(parse_command(name, &args[1..]))
}

fn parse_command(name: &str, rest: &[String]) -> Result<LocalCommand, String> {
    let mut workspace: Option<PathBuf> = None;
    let mut json = false;
    let mut recheck = false;
    let mut no_rescan = false;
    let mut changed = false;
    let mut all = false;
    let mut each = false;
    let mut candidates = false;
    let mut rows = RowsStep::Inline;
    let mut positional: Vec<String> = Vec::new();

    let mut index = 0;
    while index < rest.len() {
        match rest[index].as_str() {
            "--workspace" | "-w" => {
                index += 1;
                let value = rest
                    .get(index)
                    .ok_or_else(|| "--workspace needs a directory".to_string())?;
                workspace = Some(PathBuf::from(value));
            }
            "--json" => json = true,
            "--candidates" => candidates = true,
            // What `refresh` is now, by its old name: docs and onboarding
            // told people to type it, so it is accepted and does nothing.
            // Left out of `--help` (carrick#5321; a ruled exception to "no
            // backwards compatibility", owner, 2026-12-02).
            "--hosted-only" if name == "refresh" => {}
            // Hidden: the hook runner's two halves of one refresh
            // ([`RowsStep`]); left out of `--help` like the line above.
            "--rows-later" if name == "refresh" => rows = RowsStep::Later,
            "--rows-only" if name == "refresh" => rows = RowsStep::Only,
            "--recheck" => recheck = true,
            "--no-rescan" => no_rescan = true,
            "--changed" => changed = true,
            "--all" => all = true,
            "--each" => each = true,
            // The log level, which is global: `main` reads it off the argument
            // list for every command, the scan path included, and it decides
            // what the terminal layer shows rather than what this command
            // does. Named here so the parser accepts it (carrick#1315).
            "--verbose" | "-v" => {}
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option for `carrick {name}`: {other}"));
            }
            other => positional.push(other.to_string()),
        }
        index += 1;
    }

    // `touch` states no verdict, so re-judging for it would buy a scan and
    // print nothing new.
    if recheck && name != "check" {
        return Err(format!("unknown option for `carrick {name}`: --recheck"));
    }
    // A probe for "does this edit need a re-scan" is a question about a
    // re-check; without one it would have nothing to defer.
    if no_rescan && !recheck {
        return Err(format!(
            "unknown option for `carrick {name}`: --no-rescan (it belongs to `carrick check \
             <file> --recheck`)"
        ));
    }
    if changed && name != "check" {
        return Err(format!("unknown option for `carrick {name}`: --changed"));
    }
    // `--changed` names its own files and always re-extracts them.
    if changed && (recheck || !positional.is_empty()) {
        return Err(
            "`carrick check --changed` takes no file and no --recheck: it checks every file \
             changed since the main branch, re-extracted."
                .to_string(),
        );
    }
    // `--each` is the single-file read, once per file named, in one process:
    // the post-edit hook asks it for every file of one patch, so a patch
    // costs one binary start rather than one per file. It is not the
    // several-file pass, which re-scans with no per-edit budget.
    if each && name != "check" {
        return Err(format!("unknown option for `carrick {name}`: --each"));
    }
    if each {
        if changed || all {
            return Err(
                "`carrick check --each` answers each named file as `carrick check <file>` \
                 does; it takes no --changed and no --all."
                    .to_string(),
            );
        }
        if positional.is_empty() {
            return Err("`carrick check --each` needs at least one file path".to_string());
        }
        return Ok(LocalCommand::CheckEach {
            files: positional.iter().map(PathBuf::from).collect(),
            workspace,
            json,
            recheck,
            no_rescan,
        });
    }
    // The several-file pass always re-extracts, so there is no re-scan to
    // decline.
    if no_rescan && positional.len() > 1 {
        return Err(
            "`--no-rescan` goes with `carrick check <file> --recheck` or `carrick check --each`."
                .to_string(),
        );
    }
    // `--all` widens the list of the two passes that quiet their output: the
    // changed pass and the several-file pass.
    let several = name == "check" && positional.len() > 1;
    if all && !(changed || several) {
        return Err(format!(
            "unknown option for `carrick {name}`: --all (it lists every problem of \
             `carrick check --changed` or of `carrick check` with several files)"
        ));
    }
    if changed {
        return Ok(LocalCommand::CheckChanged {
            workspace,
            json,
            all,
        });
    }
    if several {
        return Ok(LocalCommand::CheckFiles {
            files: positional.iter().map(PathBuf::from).collect(),
            workspace,
            json,
            all,
        });
    }
    // Only the proposal has services to list candidates for.
    if candidates && name != "derive" {
        return Err(format!("unknown option for `carrick {name}`: --candidates"));
    }
    match name {
        "derive" => {
            if workspace.is_none() {
                workspace = positional.first().map(PathBuf::from);
            }
            Ok(LocalCommand::Derive {
                workspace,
                candidates,
            })
        }
        "refresh" => Ok(LocalCommand::Refresh { workspace, rows }),
        "status" => {
            if workspace.is_none()
                && let Some(first) = positional.first()
            {
                workspace = Some(PathBuf::from(first));
            }
            Ok(LocalCommand::Status { workspace, json })
        }
        "touch" | "check" => {
            let file = positional
                .first()
                .ok_or_else(|| format!("`carrick {name}` needs a file path"))?;
            let file = PathBuf::from(file);
            if name == "touch" {
                Ok(LocalCommand::Touch {
                    file,
                    workspace,
                    json,
                })
            } else {
                Ok(LocalCommand::Check {
                    file,
                    workspace,
                    json,
                    recheck,
                    no_rescan,
                })
            }
        }
        _ => unreachable!("the caller matched the name"),
    }
}

/// Run a local command. The returned code is the process exit code: what a
/// read-only command FOUND never moves it — nothing local mode says blocks
/// anything — and the one exception is `check` refusing to answer at all,
/// which a script has to be able to tell from a clean verdict (carrick#1023
/// item 2, [`read`]). `check --changed` is the other: it is the command an
/// agent runs with its tests, so a problem that is a fact exits 1
/// ([`super::changed`]).
pub fn run(command: LocalCommand) -> i32 {
    match command {
        LocalCommand::Derive {
            workspace,
            candidates,
        } => match derive(workspace.as_deref(), candidates) {
            Ok(proposal) => {
                crate::outln!("{proposal}");
                0
            }
            Err(error) => {
                crate::errln!("carrick derive: {error}");
                1
            }
        },
        LocalCommand::Retired { name } => {
            crate::errln!("carrick {name}: {}", crate::internal_scan::REFUSAL);
            2
        }
        LocalCommand::Refresh { workspace, rows } => refresh(workspace.as_deref(), rows),
        LocalCommand::Touch {
            file,
            workspace,
            json,
        } => read(
            &file,
            workspace.as_deref(),
            json,
            Mode::Touch,
            Freshness::Indexed,
        ),
        LocalCommand::Check {
            file,
            workspace,
            json,
            recheck,
            no_rescan,
        } => read(
            &file,
            workspace.as_deref(),
            json,
            Mode::Check,
            freshness_of(recheck, no_rescan),
        ),
        LocalCommand::CheckEach {
            files,
            workspace,
            json,
            recheck,
            no_rescan,
        } => read_each(
            &files,
            workspace.as_deref(),
            json,
            freshness_of(recheck, no_rescan),
        ),
        LocalCommand::CheckChanged {
            workspace,
            json,
            all,
        } => super::changed::run(
            workspace.as_deref(),
            super::changed::Selection::Changed,
            json,
            all,
        ),
        LocalCommand::CheckFiles {
            files,
            workspace,
            json,
            all,
        } => super::changed::run(
            workspace.as_deref(),
            super::changed::Selection::Named(&files),
            json,
            all,
        ),
        LocalCommand::Status { workspace, json } => status(workspace.as_deref(), json),
        LocalCommand::HeldPrograms { workspace } => {
            let Some(root) = super::workspace::locate(workspace.as_deref(), None) else {
                crate::errln!("carrick {HELD_PROGRAMS}: no workspace here");
                return 1;
            };
            match super::held_programs::document(&root) {
                Ok(document) => {
                    crate::outln!("{document}");
                    0
                }
                Err(error) => {
                    crate::errln!("carrick {HELD_PROGRAMS}: {error}");
                    1
                }
            }
        }
    }
}

fn derive(root: Option<&Path>, candidates: bool) -> Result<serde_json::Value, String> {
    let root = root
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok())
        .ok_or("Could not locate the working directory")?;
    let workspace = Workspace::load(&root)?;
    let mut repos = Vec::new();
    for repo in &workspace.repos {
        let derived = crate::service_derivation::resolve(repo)?;
        // `services` carries the manifest facts that decide application from
        // library beside each service; `config` stays the carrick.json
        // skeleton, which those facts are not part of (carrick#994).
        // `warnings` is what this derivation found and a caller prints;
        // `notes` is the standing advice about a proposal of this shape, which
        // rides in this document and nowhere else (carrick#1032).
        // `not_installed` is the preflight's own dependency rule, asked before
        // the handoff rather than by a refused scan: `carrick init` puts the
        // install in the agent's instruction (carrick#1489, carrick#1254).
        let not_installed = not_installed(repo, &derived.services);
        let mut services = derived.service_documents();
        // Additive and only on request, so a derive without the flag prints
        // the same bytes it did before it (carrick#2232).
        if candidates {
            let mut found: Vec<crate::derive_candidates::Candidates> = derived
                .services
                .iter()
                .map(|service| crate::derive_candidates::service_candidates(repo, service))
                .collect();
            crate::derive_reach::cap_repo_units(&mut found);
            for (document, found) in services.iter_mut().zip(found) {
                document["candidates"] =
                    serde_json::to_value(found).expect("candidates serialize as a JSON object");
            }
        }
        repos.push(serde_json::json!({ "path": repo, "reason": derived.reason, "services": services,"config": derived.config, "warnings": derived.warnings, "skipped_patterns": derived.skipped_patterns, "notes": derived.notes, "not_installed": not_installed }));
    }
    Ok(
        serde_json::json!({ "schema": "carrick.derive/0", "workspace": workspace.root, "repos_detected_by": workspace.repos_detected_by, "repos_added": workspace.repos_added, "repos_excluded": workspace.repos_excluded, "missing": workspace.missing, "parent_proposal": workspace.parent_proposal, "repos": repos }),
    )
}

/// The services in one repo whose dependencies a scan would refuse over, each
/// with the directory the install runs in and the command that runs it.
///
/// Only the dependency half of [`crate::preflight::unprepared`]: a mapping to
/// a missing generated directory names no command anyone can be told to run.
fn not_installed(repo: &Path, services: &[crate::config::Config]) -> Vec<serde_json::Value> {
    crate::preflight::unprepared(repo, services)
        .into_iter()
        .filter_map(|row| match row {
            crate::preflight::Unprepared::Dependencies {
                service,
                install_root,
                command,
                ..
            } => Some(serde_json::json!({
                "service": service,
                "directory": if install_root.is_empty() { ".".to_string() } else { install_root },
                "command": command,
            })),
            crate::preflight::Unprepared::Mapping { .. } => None,
        })
        .collect()
}

/// `status`: the workspace, with no file in the question.
fn status(root: Option<&Path>, json: bool) -> i32 {
    let Some(root) = super::workspace::locate(root, None) else {
        return report(
            ReadFailure::detailed(ReadError::NotIndexed, no_index_here(root)),
            json,
            super::contract::STATUS_SCHEMA,
        );
    };
    let index_dir = root.join(super::workspace::INDEX_DIR);
    match super::query::status(&root) {
        Ok(output) => {
            if json {
                match serde_json::to_string_pretty(&output) {
                    Ok(text) => crate::outln!("{text}"),
                    Err(e) => {
                        crate::errln!("carrick: could not serialize the answer: {e}");
                        return report(
                            ReadFailure::new(ReadError::IndexUnreadable),
                            json,
                            super::contract::STATUS_SCHEMA,
                        );
                    }
                }
            } else {
                crate::out!("{}", output.render());
            }
            0
        }
        Err(error) => {
            // No index yet, or one this binary cannot read. `status` takes
            // no file: the refusal is rewritten here rather than in
            // `ReadError`, whose sentence belongs to `touch` and `check`
            // (carrick#1023 item 1).
            // A hosted read that could read nothing in recorded why, repo by
            // repo: that is the answer, not "run refresh" (carrick#5321).
            let kept_back = if error.error == ReadError::NotIndexed {
                super::hosted::kept_repos(&index_dir)
            } else {
                Vec::new()
            };
            let error = if error.error == ReadError::NotIndexed {
                let here = if kept_back.is_empty() {
                    no_index_here(Some(&root))
                } else {
                    let lines: Vec<&str> =
                        kept_back.iter().map(|kept| kept.line.as_str()).collect();
                    format!(
                        "no index in {} yet. {}",
                        index_dir.display(),
                        lines.join(" ")
                    )
                };
                ReadFailure::detailed(ReadError::NotIndexed, here)
            } else {
                error
            };
            report_kept(error, json, super::contract::STATUS_SCHEMA, kept_back)
        }
    }
}

/// `carrick refresh` over an existing copy: a line on stderr per repo saying whether
/// this machine's copy of its hosted index moved or was kept, or one line when
/// nothing moved. Exit 0 unless there is no
/// workspace: a move that did not happen leaves the index as it was, which is
/// not a failure.
fn refresh(root: Option<&Path>, rows: RowsStep) -> i32 {
    let workspace = match resolve_root(root).and_then(|root| Workspace::load(&root)) {
        Ok(workspace) => workspace,
        Err(message) => {
            crate::errln!("carrick refresh: {message}");
            return 1;
        }
    };
    if rows == RowsStep::Only {
        super::hosted::fetch_position_rows(&workspace);
        return 0;
    }
    let code = if !needs_hosted_read(&workspace) {
        forward(&workspace)
    } else {
        match build(Some(&workspace.root)) {
            Ok(()) => 0,
            Err(message) => {
                crate::errln!("carrick refresh: {message}");
                1
            }
        }
    };
    // Best effort, whatever the read did: the rows of the snapshot this
    // machine holds, never a failure of the refresh.
    if rows == RowsStep::Inline {
        super::hosted::fetch_position_rows(&workspace);
    }
    code
}

/// Whether `refresh` reads the hosted index in whole rather than moving this
/// machine's copy forward: there is no copy to move (no local index, or no
/// hosted snapshot beside it that this credential and build can read), the copy was not built from a hosted index, or
/// it lists other repos than the workspace does. A repo the copy holds
/// nothing of is not a reason: the move reads it in once its hosted index is
/// there and HEAD holds it, so a workspace waiting on one repo still moves
/// the others and records where each stands (carrick#5321).
fn needs_hosted_read(workspace: &Workspace) -> bool {
    let Ok(index) = super::read_model::LocalIndex::read(&workspace.index_file()) else {
        return true;
    };
    !super::hosted::holds_movable_snapshot(workspace)
        || index.hosted_source_key.is_none()
        || index
            .repos
            .iter()
            .map(|repo| PathBuf::from(&repo.path))
            .collect::<Vec<_>>()
            != workspace.repos
}

/// `carrick refresh` over a copy it can move: a line on stderr per repo saying
/// whether this machine's copy of its hosted index moved or was kept, or one
/// line when nothing moved.
fn forward(workspace: &Workspace) -> i32 {
    match super::hosted::forward(workspace) {
        super::hosted::Forward::Moved { moved, kept } => {
            for (repo, commit) in moved {
                crate::errln!(
                    "carrick refresh: {} now compares against the hosted index at {}",
                    super::index::repo_label(&repo),
                    commit.get(..7).unwrap_or(&commit)
                );
            }
            // Each reason names its repo.
            for (_, reason) in kept {
                crate::errln!("carrick refresh: kept the hosted index on this machine: {reason}");
            }
        }
        super::hosted::Forward::Current => {
            crate::errln!("carrick refresh: the hosted index on this machine is current");
        }
        super::hosted::Forward::Kept(reason) => {
            crate::errln!("carrick refresh: kept the hosted index on this machine: {reason}");
        }
    }
    0
}

fn build(root: Option<&Path>) -> Result<(), String> {
    let workspace = Workspace::load(&resolve_root(root)?)?;
    build_workspace(&workspace)
}

/// Pass a signal on to the scan this build is waiting on (carrick#1379).
///
/// `main` races the build against the signal, and this is the build's side of
/// what the race then has to do.
/// See [`super::index::forward_to_running_scan`] for which signals travel and
/// why only those.
pub fn forward_to_running_scan(signal: crate::shutdown::Shutdown) -> bool {
    super::index::forward_to_running_scan(signal)
}

/// How long the build waits for a scan it has just signalled.
pub fn forwarded_exit_grace() -> std::time::Duration {
    super::index::forwarded_exit_grace()
}

/// Where a build acts, before anything is loaded from it.
///
/// Build detection starts where the user asked. A parent's existing index is
/// useful to read commands, but must not widen this build's repo list.
fn resolve_root(root: Option<&Path>) -> Result<PathBuf, String> {
    root.map(Path::to_path_buf)
        .or_else(|| {
            std::env::var(super::workspace::WORKSPACE_ENV)
                .ok()
                .filter(|root| !root.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| std::env::current_dir().ok())
        .ok_or_else(|| "Could not locate the working directory".to_string())
}

/// The hosted read itself: say what is about to happen, do it, print the map.
fn build_workspace(workspace: &Workspace) -> Result<(), String> {
    if let Some(proposal) = &workspace.parent_proposal {
        crate::errln!("carrick: {}", proposal.description());
    }
    crate::errln!(
        "carrick: reading the hosted index for {} repos ({}): {}",
        workspace.repos.len(),
        workspace.repos_detected_by,
        workspace
            .repos
            .iter()
            .map(|repo| repo.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    for missing in &workspace.missing {
        crate::errln!(
            "carrick: {} lists '{missing}', which is not a directory on this machine — it is \
             not indexed, so nothing will be said about it",
            super::workspace::WORKSPACE_FILE
        );
    }
    let outcome = match super::index::run(workspace, &super::index::Pass::Hosted)? {
        super::index::Built::Indexed(outcome) => outcome,
        // Nothing to write, and nothing failed: the hosted index for these
        // repos is not there yet, or this checkout cannot read it yet.
        super::index::Built::NothingToRead(left_out) => {
            crate::errln!("carrick refresh: no hosted index was read, so nothing was written");
            for line in &left_out {
                crate::errln!("carrick refresh: not read: {line}");
            }
            return Ok(());
        }
    };
    // A project whose services all carry the hash the cached blobs already
    // hold is not downloaded again, and a download that failed also leaves the
    // cached blobs in place. Saying how many rows each of those was is what
    // tells a skipped download apart from a failed one (carrick#1012 item 2).
    if let Some(line) = &outcome.hosted_download {
        crate::errln!("carrick: {line}");
    }
    for line in &outcome.left_out {
        crate::errln!("carrick refresh: not read: {line}");
    }
    // What this build amounts to, for a parent that renders it: the counts and
    // the next step, without the map's per-service diagnostics (carrick#1315).
    // Stated before the map rather than after it, so a reader of the raw
    // stream meets the summary where the spinners ended.
    crate::progress::report_summary(&summary(&outcome));
    print_map(&outcome);
    Ok(())
}

/// The counts a finished build states to whoever is rendering it.
///
/// Read off the same index the map prints, service by service, so the two
/// cannot disagree. Routes and calls were the whole of it, and on a service
/// of 111 routes, 363 functions and 175 types that read as a nearly empty
/// index (carrick#1321) — so the two largest things the index holds are
/// carried too. `routes_without_response_type` is the one shortfall: it says
/// how much of this index has a producer side to check a consumer against,
/// and the rest of the boundary is a diagnostic.
fn summary(outcome: &super::index::IndexOutcome) -> crate::progress::Summary {
    let services = outcome
        .index
        .repos
        .iter()
        .flat_map(|repo| repo.services.iter())
        .map(|service| crate::progress::ServiceSummary {
            name: service.name.clone(),
            routes: service.routes,
            calls: service.calls,
            functions: service.functions,
            types: service.types,
            routes_without_response_type: service
                .boundary
                .as_ref()
                .map(|boundary| boundary.routes_without_response_type.total)
                .unwrap_or(0),
        })
        .collect();
    crate::progress::Summary {
        services,
        elapsed_secs: outcome.elapsed_secs,
        // A hosted read leaves nothing for a later run and asks no model, so
        // it has no next step and no wait split to state (carrick#1452).
        next: Vec::new(),
        timing: None,
    }
}

/// The map a build prints: every service, what it holds, and what it could not
/// classify.
fn print_map(outcome: &super::index::IndexOutcome) {
    let index = &outcome.index;
    crate::outln!();
    crate::outln!(
        "indexed {} repo(s) in {:.1}s at {}",
        outcome.scanned.len(),
        outcome.elapsed_secs,
        index.indexed_at
    );
    for repo in &index.repos {
        for service in &repo.services {
            // `0 route(s) 0 call(s)` is the same table cell for a service with
            // no API in it and for one whose every candidate is waiting for
            // the paid scan. The third number is what tells them apart
            // (carrick#997 item 8).
            let waiting = service
                .boundary
                .as_ref()
                .and_then(|boundary| boundary.awaiting_model())
                .map(|sentence| format!("  {sentence}"))
                .unwrap_or_default();
            crate::outln!(
                "  {:<28} {:>4} route(s)  {:>4} call(s)  {}{}",
                service.name,
                service.routes,
                service.calls,
                &service.commit[..service.commit.len().min(7)],
                waiting
            );
        }
    }
    let counterparts: usize = index
        .repos
        .iter()
        .flat_map(|repo| repo.files.values())
        .flat_map(|items| items.iter())
        .map(|item| item.counterparts.len())
        .sum();
    crate::outln!("  {counterparts} counterpart link(s) across the workspace");
    // Never silent: a skipped check and a verdict the upload missed are what
    // a first index otherwise leaves unexplained (carrick#1490).
    for line in index.type_check.iter().flat_map(|check| check.lines()) {
        crate::outln!("  {line}");
    }
    crate::outln!();
    for repo in &index.repos {
        for service in &repo.services {
            // The same renderer the read-only commands print from, so the
            // map, the terminal and a hook all say one sentence.
            let note = super::query::enrichment_note(
                &service.enrichment,
                service.boundary.as_ref(),
                &repo.name,
            );
            for line in
                super::query::boundary_lines(&service.name, &note, service.boundary.as_ref())
            {
                crate::outln!("{line}");
            }
        }
    }
}

/// What `carrick status` says when it found no index to read.
///
/// [`ReadError::NotIndexed`]'s own sentence is written for `touch` and
/// `check`, which take a file; this command takes none (carrick#1023 item 1).
fn no_index_here(root: Option<&Path>) -> String {
    match root {
        // Carrick builds the index; what this machine can do is download it
        // (carrick#3361).
        Some(root) => format!(
            "no index in {}. Run `carrick init` in {} to download your index.",
            root.join(super::workspace::INDEX_DIR).display(),
            root.display()
        ),
        None => "no index above this directory. Run `carrick init` in the folder holding your \
                 repos to download your index."
            .to_string(),
    }
}

/// `touch` and `check`: answer about one file.
///
/// A refusal from `check` is the one read that exits non-zero. `check` is the
/// command a script runs to ask whether this file's contracts hold, and "no
/// contract problems" and "there is no index" were the same exit code, so
/// nothing downstream could tell an answer from the absence of one
/// (carrick#1023 item 2). A VERDICT never moves the exit code — the command is
/// advisory and nothing blocks — and `touch`, the editor's read, still exits 0
/// whatever it finds, because an edit must never fail on a missing index.
/// What `--recheck` and `--no-rescan` ask for, as the one value `query` reads.
fn freshness_of(recheck: bool, no_rescan: bool) -> Freshness {
    if recheck {
        Freshness::Recheck { rescan: !no_rescan }
    } else {
        Freshness::Indexed
    }
}

fn read(file: &Path, root: Option<&Path>, json: bool, mode: Mode, freshness: Freshness) -> i32 {
    let refused = match mode {
        Mode::Check => 1,
        Mode::Touch => 0,
    };
    let refuse = |failure: ReadFailure| -> i32 {
        report(failure, json, super::contract::SCHEMA);
        refused
    };
    let Some(root) = super::workspace::locate(root, Some(file)) else {
        return refuse(ReadFailure::new(ReadError::NotIndexed));
    };
    match super::query::answer(
        &mut super::query::Asked::default(),
        &root,
        file,
        mode,
        freshness,
    ) {
        Ok(output) => {
            if json {
                match serde_json::to_string_pretty(&output) {
                    Ok(text) => crate::outln!("{text}"),
                    Err(e) => {
                        crate::errln!("carrick: could not serialize the answer: {e}");
                        return refuse(ReadFailure::new(ReadError::IndexUnreadable));
                    }
                }
            } else {
                crate::out!("{}", output.render());
            }
            // A re-check that could not read the library store (no sign-in, or
            // not reachable) covered nothing, as `check --changed` does
            // (carrick#3249). Nor did one that ran out of time, now or on an
            // earlier edit against this index: its rows are from before the
            // edit, so a clean exit would read as a check (carrick#3860).
            let not_covered = matches!(mode, Mode::Check)
                && output.recheck.as_ref().is_some_and(|recheck| {
                    recheck.not_checked()
                        || matches!(
                            recheck.reason.as_deref(),
                            Some(
                                super::recheck::LIBRARY_NOT_SIGNED_IN
                                    | super::recheck::LIBRARY_UNREACHABLE
                            )
                        )
                        || recheck
                            .reason
                            .as_deref()
                            .is_some_and(super::query::is_answers_unavailable)
                });
            if not_covered {
                super::changed::EXIT_NOTHING_COVERED
            } else {
                0
            }
        }
        Err(error) => refuse(error),
    }
}

/// `check --each`: [`read`] for every file, in one process and in the order
/// named. With `--json` the answers go out as one array, each element the body
/// `read` would print for that file alone (an answer or a refusal), so one
/// unreadable file never takes the others' answers with it. Refuses (1) only
/// when no file got an answer, as `read` does for its one file.
///
/// The files are answered in turn, so a re-check that misses its budget on the
/// first is remembered before the second asks ([`super::recheck::run`]): on a
/// repo whose re-check does not fit, a patch waits out one budget at most.
/// The probe (`--no-rescan`) shares what it reads across the files, so the
/// index, the workspace, git's list of changes and the blobs are read once
/// (carrick#4389); the full re-check reads once per file, as it consumes its
/// read and relies on that miss.
fn read_each(files: &[PathBuf], root: Option<&Path>, json: bool, freshness: Freshness) -> i32 {
    let mut bodies: Vec<serde_json::Value> = Vec::new();
    let mut answered = 0usize;
    let mut shared = super::query::Asked::default();
    for file in files {
        if freshness != (Freshness::Recheck { rescan: false }) {
            shared = super::query::Asked::default();
        }
        let outcome = super::workspace::locate(root, Some(file))
            .ok_or_else(|| ReadFailure::new(ReadError::NotIndexed))
            .and_then(|located| {
                super::query::answer(&mut shared, &located, file, Mode::Check, freshness)
            });
        match outcome {
            Ok(output) => {
                answered += 1;
                if json {
                    match serde_json::to_value(&output) {
                        Ok(value) => bodies.push(value),
                        Err(e) => {
                            crate::errln!("carrick: could not serialize the answer: {e}");
                            let failure = ReadFailure::new(ReadError::IndexUnreadable);
                            bodies.push(error_body(&failure));
                        }
                    }
                } else {
                    crate::out!("{}", output.render());
                }
            }
            Err(failure) => {
                crate::errln!("carrick: {}: {}", file.display(), failure.message());
                if json {
                    bodies.push(error_body(&failure));
                }
            }
        }
    }
    if json {
        match serde_json::to_string_pretty(&bodies) {
            Ok(text) => crate::outln!("{text}"),
            Err(e) => crate::errln!("carrick: could not serialize the answers: {e}"),
        }
    }
    if answered == 0 { 1 } else { 0 }
}

/// The JSON a refusal of one `check` file prints, as a value.
fn error_body(failure: &ReadFailure) -> serde_json::Value {
    serde_json::to_value(ErrorOutput::new(failure, super::contract::SCHEMA))
        .unwrap_or(serde_json::Value::Null)
}

/// Say why there is no answer, in the form the caller asked for, and answer 0.
/// A caller that has decided a refusal of its own is worth an exit code says
/// so itself; see [`read`].
fn report(failure: ReadFailure, json: bool, schema: &str) -> i32 {
    report_kept(failure, json, schema, Vec::new())
}

/// The same, carrying the repos a hosted read kept back, each with why
/// (carrick#5321).
fn report_kept(
    failure: ReadFailure,
    json: bool,
    schema: &str,
    kept_back: Vec<super::hosted::KeptRepo>,
) -> i32 {
    // One sentence, on stderr and on the wire: the surfaces that read the JSON
    // body could not say what the terminal says until this carried it
    // (carrick#1009).
    crate::errln!("carrick: {}", failure.message());
    if json {
        let mut body = ErrorOutput::new(&failure, schema);
        body.kept_back = kept_back;
        if let Ok(text) = serde_json::to_string(&body) {
            crate::outln!("{text}");
        }
    }
    0
}

fn print_help() {
    crate::errln!("{}", HELP);
}

/// The text `carrick --help` prints. `check --help`'s re-check wording names
/// what goes on the wire; `help_says_what_a_recheck_sends` pins it
/// (carrick-cloud#2884).
const HELP: &str = r#"Carrick — read-only facts from your disk

USAGE:
    carrick derive  [--workspace <dir>] --json
    carrick status  [--workspace <dir>] [--json]
    carrick touch   <file> [--workspace <dir>] [--json]
    carrick check   <file> [--workspace <dir>] [--json] [--recheck [--no-rescan]]
    carrick check   <file> <file>... [--workspace <dir>] [--json] [--all]
    carrick check   --each <file>... [--workspace <dir>] [--json] [--recheck [--no-rescan]]
    carrick check   --changed [--workspace <dir>] [--json] [--all]
    carrick refresh [--workspace <dir>]

    derive     Print the workspace and service proposal without writing files.
    status     What the workspace holds: every service, the commit it was
               indexed at, how far its repo has moved since, and its boundary.
    touch      The routes and calls in one file, and their counterparts in
               every other repo in the workspace. Reads the index only.
    check      The same, plus the contract verdicts the index already holds.
               --recheck re-extracts the file and re-judges it against the
               index before answering, when the tree has moved past the index:
               one repo is re-scanned and the join runs over blobs already on
               disk, with no model. It asks Carrick's library store, read-only
               and signed in, about the installed packages: package names,
               versions, import specifiers and the TypeScript library globals
               the code uses go on the wire, no source code, and the store
               builds nothing for the ask. Re-checks have 10
               seconds (`CARRICK_RECHECK_BUDGET_MS`); past that the answer comes
               from the index, says "not checked" and exits 2.
               --no-rescan (with --recheck) never starts that re-scan: what
               the index and the file alone can answer is answered at once,
               and any other edit comes back with `recheck.deferred` true and
               the indexed rows.
               --each answers several files one by one, each as `check <file>`
               would, in one process (with --json, one array of answers).
               --changed takes no file: it checks every file changed since
               each repo's main branch (committed on the branch, uncommitted
               and untracked), re-extracted in one pass, and prints one
               summary line plus one line per problem. It exits 1 only when a
               problem is a fact and new since the index (an incompatible
               pair, or a call that reaches no route); one that was already
               in the index, rests on a model candidate, or calls through a
               base set at run time is counted on the summary line ("plus N
               unconfirmed") and exits 0. A check that covered none of the
               files it was asked about, or could not run, exits 2 and says
               why, and what to do.
               --all lists the unconfirmed ones too. Five minutes at most
               (CARRICK_CHECK_BUDGET_MS). While it works it says what it is
               doing on stderr, at least every ten seconds; stdout carries
               the answer only. Run it with your tests.
               Several files (`check a.ts b.ts`) are checked the same way:
               the named files, always re-extracted, each repo scanned once,
               the same summary line and exit code as --changed.
               --changed and named files ask the library store the same way
               as --recheck.
    refresh    Download the index Carrick builds in the cloud, with no scan
               on this machine. It updates the copy here when HEAD contains
               the newer commit, or downloads the whole index when there is
               no copy or a repo is missing from it.

On macOS, index and resume keep this machine from idle-sleeping until they
finish, for at most three hours. Closing the lid still sleeps it.
--no-keep-awake or CARRICK_NO_KEEP_AWAKE=1 lets it sleep.

The workspace is a repository or the folder holding its sibling repositories.
Optional carrick-workspace.json overrides add paths with `repos` and remove
names with `exclude`. `touch` and `check` find an index above the file, or
take its workspace from --workspace or CARRICK_WORKSPACE.

Output shape: docs/local-mode-output.md (`--json` prints carrick.check/0, or
carrick.status/0 from `status`)."#;

#[cfg(test)]
#[path = "derive_candidates_tests.rs"]
mod derive_candidates_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every re-extracting `check` asks the library store about the installed
    /// packages (engine `read_from_library_store`, `AskBody::ReadOnly`), so
    /// the help may not claim "nothing on the wire" (carrick-cloud#2884).
    #[test]
    fn help_says_what_a_recheck_sends() {
        assert!(!HELP.contains("nothing on the wire"));
        let flat = HELP.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains(
            "package names, versions, import specifiers and the TypeScript library globals the code uses go on the wire, no source code"
        ));
    }

    fn args(input: &[&str]) -> Vec<String> {
        input.iter().map(|s| s.to_string()).collect()
    }

    /// `--each` is the single-file read per file, and keeps `--recheck`; the
    /// several-file pass is unchanged without it.
    #[test]
    fn each_parses_to_one_read_per_file_and_keeps_the_recheck() {
        assert!(matches!(
            parse(&args(&["check", "--each", "a.ts", "b.ts", "c.ts", "--recheck", "--json"])),
            Some(Ok(LocalCommand::CheckEach { ref files, recheck: true, json: true, .. }))
                if files.len() == 3
        ));
        assert!(matches!(
            parse(&args(&["check", "--each", "a.ts"])),
            Some(Ok(LocalCommand::CheckEach { ref files, recheck: false, .. })) if files.len() == 1
        ));
        assert!(matches!(
            parse(&args(&["check", "a.ts", "b.ts", "--recheck"])),
            Some(Ok(LocalCommand::CheckFiles { .. }))
        ));
        for refused in [
            &["check", "--each"][..],
            &["check", "--each", "a.ts", "--all"][..],
            &["touch", "--each", "a.ts"][..],
        ] {
            assert!(matches!(parse(&args(refused)), Some(Err(_))), "{refused:?}");
        }
    }

    /// carrick#2827: several files are one pass, `--all` belongs to the passes
    /// that quiet their output, and one file stays the single-file read.
    #[test]
    fn several_files_parse_to_one_pass_and_all_is_refused_elsewhere() {
        let several = parse(&args(&["check", "a.ts", "b.ts", "--all", "--recheck"]));
        assert!(matches!(
            several,
            Some(Ok(LocalCommand::CheckFiles { ref files, all: true, .. })) if files.len() == 2
        ));
        assert!(matches!(
            parse(&args(&["check", "a.ts"])),
            Some(Ok(LocalCommand::Check { .. }))
        ));
        assert!(matches!(
            parse(&args(&["check", "--changed", "--all"])),
            Some(Ok(LocalCommand::CheckChanged { all: true, .. }))
        ));
        assert!(matches!(
            parse(&args(&["check", "a.ts", "--all"])),
            Some(Err(_))
        ));
        assert!(matches!(
            parse(&args(&["touch", "a.ts", "--all"])),
            Some(Err(_))
        ));
    }

    #[test]
    fn status_takes_a_workspace_and_the_json_flag() {
        let parsed = parse(&args(&["status", "--json"])).unwrap().unwrap();
        assert_eq!(
            parsed,
            LocalCommand::Status {
                workspace: None,
                json: true,
            }
        );
    }

    /// `derive` states the install a scan would refuse over, so `carrick init`
    /// can hand it to the agent before the first scan is refused for it
    /// (carrick#1489). The rule is the preflight's; this pins that it reaches
    /// the document, and that an installed tree reports nothing.
    #[test]
    fn derive_names_the_install_a_scan_would_refuse_over() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(
            root.join("package.json"),
            r#"{"name":"api","dependencies":{"express":"4"}}"#,
        )
        .unwrap();
        std::fs::write(root.join("package-lock.json"), "{}").unwrap();

        let bare = derive(Some(root), false).unwrap();
        let rows = bare["repos"][0]["not_installed"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(rows.len(), 1, "{bare}");
        assert_eq!(rows[0]["directory"], ".");
        assert_eq!(rows[0]["command"], "npm install");
        assert!(
            rows[0]["service"]
                .as_str()
                .is_some_and(|name| !name.is_empty())
        );

        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        let installed = derive(Some(root), false).unwrap();
        assert_eq!(
            installed["repos"][0]["not_installed"],
            serde_json::json!([]),
            "{installed}"
        );
    }

    #[test]
    fn a_scan_path_is_not_a_local_command() {
        // `carrick .` and `carrick /path/to/repo` are the CI scan and must
        // keep reaching it.
        assert!(parse(&args(&["."])).is_none());
        assert!(parse(&args(&["/repos/api", "--no-cache"])).is_none());
        assert!(parse(&args(&[])).is_none());
    }

    #[test]
    fn touch_reads_a_file_and_the_json_flag() {
        let parsed = parse(&args(&["touch", "src/app.ts", "--json"]))
            .unwrap()
            .unwrap();
        assert_eq!(
            parsed,
            LocalCommand::Touch {
                file: PathBuf::from("src/app.ts"),
                workspace: None,
                json: true,
            }
        );
    }

    #[test]
    fn check_takes_the_workspace_a_hook_passes_it() {
        let parsed = parse(&args(&["check", "src/app.ts", "--workspace", "/w"]))
            .unwrap()
            .unwrap();
        assert_eq!(
            parsed,
            LocalCommand::Check {
                file: PathBuf::from("src/app.ts"),
                workspace: Some(PathBuf::from("/w")),
                json: false,
                recheck: false,
                no_rescan: false,
            }
        );
    }

    /// `--no-rescan` is a question about a re-check: alone it is refused, with
    /// `--recheck` it parses for one file and for `--each`, and the passes
    /// that always re-extract refuse it (B3-R).
    #[test]
    fn no_rescan_belongs_to_a_recheck() {
        assert!(matches!(
            parse(&args(&["check", "a.ts", "--no-rescan"])),
            Some(Err(_))
        ));
        assert!(matches!(
            parse(&args(&["touch", "a.ts", "--recheck", "--no-rescan"])),
            Some(Err(_))
        ));
        assert!(matches!(
            parse(&args(&["check", "--changed", "--recheck", "--no-rescan"])),
            Some(Err(_))
        ));
        assert!(matches!(
            parse(&args(&[
                "check",
                "a.ts",
                "b.ts",
                "--recheck",
                "--no-rescan"
            ])),
            Some(Err(_))
        ));
        assert!(matches!(
            parse(&args(&[
                "check",
                "a.ts",
                "--recheck",
                "--no-rescan",
                "--json"
            ])),
            Some(Ok(LocalCommand::Check {
                recheck: true,
                no_rescan: true,
                ..
            }))
        ));
        assert!(matches!(
            parse(&args(&[
                "check",
                "--each",
                "a.ts",
                "b.ts",
                "--recheck",
                "--no-rescan"
            ])),
            Some(Ok(LocalCommand::CheckEach {
                recheck: true,
                no_rescan: true,
                ..
            }))
        ));
        assert_eq!(
            freshness_of(true, true),
            Freshness::Recheck { rescan: false }
        );
        assert_eq!(
            freshness_of(true, false),
            Freshness::Recheck { rescan: true }
        );
        assert_eq!(freshness_of(false, false), Freshness::Indexed);
    }

    /// `index` and `resume`, the laptop scans, are retired (carrick#5324):
    /// each parses to the one arm that refuses, whatever follows it, so no
    /// flag can make either run.
    #[test]
    fn index_and_resume_parse_to_their_retired_arm_whatever_the_flags() {
        for (name, rest) in [
            ("index", &[][..]),
            (
                "index",
                &["--dispatch", "--detach", "--workspace", "/w"][..],
            ),
            (
                "index",
                &["--infer", "--allow-unprepared", "--no-keep-awake"][..],
            ),
            ("resume", &[][..]),
            ("resume", &["/w", "--verbose"][..]),
        ] {
            let mut typed = vec![name];
            typed.extend_from_slice(rest);
            assert_eq!(
                parse(&args(&typed)).unwrap().unwrap(),
                LocalCommand::Retired {
                    name: if name == "index" { "index" } else { "resume" }
                },
                "{typed:?}"
            );
        }
        assert!(parse(&args(&["__local-index"])).is_none());
    }

    /// `refresh` accepts `--verbose`, because the line a rendered run closes
    /// on tells the reader to type it (carrick#1315).
    #[test]
    fn refresh_accepts_the_log_level_flag() {
        for flag in ["--verbose", "-v"] {
            assert!(
                parse(&args(&["refresh", flag])).unwrap().is_ok(),
                "`carrick refresh {flag}` was refused"
            );
        }
    }

    /// `refresh` reads the hosted index and scans nothing, so `--service`,
    /// which named the one service to re-scan, is gone. `--hosted-only` asked
    /// for the read that is now the whole command, and customers were told to
    /// type it: it parses to plain `refresh` and nothing else takes it
    /// (carrick#5321).
    #[test]
    fn refresh_takes_no_scan_options() {
        assert_eq!(
            parse(&args(&["refresh", "--hosted-only", "--workspace", "/w"]))
                .unwrap()
                .unwrap(),
            LocalCommand::Refresh {
                workspace: Some(PathBuf::from("/w")),
                rows: RowsStep::Inline,
            }
        );
        for name in ["status", "derive"] {
            assert_eq!(
                parse(&args(&[name, "--hosted-only"])).unwrap(),
                Err(format!(
                    "unknown option for `carrick {name}`: --hosted-only"
                ))
            );
        }
        assert_eq!(
            parse(&args(&["refresh"])).unwrap().unwrap(),
            LocalCommand::Refresh {
                workspace: None,
                rows: RowsStep::Inline,
            }
        );
        assert_eq!(
            parse(&args(&["refresh", "--workspace", "/w"]))
                .unwrap()
                .unwrap(),
            LocalCommand::Refresh {
                workspace: Some(PathBuf::from("/w")),
                rows: RowsStep::Inline,
            }
        );
        assert_eq!(
            parse(&args(&["refresh", "--service", "api"])).unwrap(),
            Err("unknown option for `carrick refresh`: --service".to_string())
        );
        assert!(!HELP.contains("--hosted-only"));
    }

    /// The two halves of one hook refresh (carrick#3245): hidden, `refresh`
    /// only, and named nowhere in `--help`.
    #[test]
    fn the_rows_flags_are_hidden_and_belong_to_refresh() {
        for (flag, step) in [
            ("--rows-later", RowsStep::Later),
            ("--rows-only", RowsStep::Only),
        ] {
            assert_eq!(
                parse(&args(&["refresh", "--workspace", "/w", flag]))
                    .unwrap()
                    .unwrap(),
                LocalCommand::Refresh {
                    workspace: Some(PathBuf::from("/w")),
                    rows: step,
                }
            );
            assert!(!HELP.contains(flag));
            assert_eq!(
                parse(&args(&["status", flag])).unwrap(),
                Err(format!("unknown option for `carrick status`: {flag}"))
            );
        }
    }

    #[test]
    fn a_file_is_required_to_touch() {
        let error = parse(&args(&["touch"])).unwrap().unwrap_err();
        assert!(error.contains("needs a file path"), "{error}");
    }
}
