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
    /// Scan every repo the workspace lists, and build the index.
    ///
    /// This is the inferred scan: Carrick Cloud classifies what the
    /// deterministic passes could not, and the result is uploaded. There is no
    /// facts-only form of it — the only product is the inferred index, and a
    /// pass that states less has no user (carrick#1008). It is refused
    /// outright until every repo in the workspace has a `carrick.json`,
    /// because the one paid scan runs against a config someone has read (see
    /// [`inference_refusal`]). `refresh` still runs no model, but it is the
    /// session-start hook's command and no first-run copy names it
    /// (cloud#832).
    Index {
        workspace: Option<PathBuf>,
        /// Run the build in the background, and answer at once with its id.
        ///
        /// The ruled first run has an agent run `carrick index`, and a first
        /// paid scan of a mid-sized monorepo takes about fifteen
        /// minutes — longer than the two-minute default and the ten-minute cap
        /// of the shell an agent runs it through (carrick#992). Detached, the
        /// scan outlives that shell, its output lands in
        /// `.carrick/scan-<id>.log`, and `carrick status` says where it is.
        detach: bool,
        /// Build every prompt, hand them to Carrick Cloud as one job, and
        /// return without an index (carrick#1229).
        ///
        /// A first index of a large monorepo is thousands of model calls, and
        /// every one of them has to survive on this machine: a closed laptop
        /// or a dropped connection loses the run. Handed over, the analysis
        /// happens whether or not this machine is on, and `carrick resume`
        /// collects it. Composes with `--detach`: the work before the hand-off
        /// is still a few minutes of parsing.
        dispatch: bool,
        /// Scan a checkout that is not prepared instead of refusing it
        /// (carrick#1254): dependencies uninstalled, or a config mapping
        /// pointing at a directory that is not on the tree.
        allow_unprepared: bool,
    },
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
    /// Collect a dispatched job's analysis and finish the index.
    ///
    /// Reads the answers, rebuilds each file's prompt locally and takes the
    /// answer whose id matches the body it just built. A file that changed
    /// since the hand-off simply has no match and is analysed now, which is
    /// why this works at a later commit, on a dirty tree and on a machine that
    /// never ran the dispatch.
    Resume { workspace: Option<PathBuf> },
    /// Put the hosted index on this machine, scanning nothing (carrick#5321).
    /// Moves this machine's copy to the cloud's newer one when HEAD holds its
    /// commit; reads the hosted index in whole when there is no copy to move,
    /// or the copy is missing a repo ([`needs_hosted_read`]).
    Refresh { workspace: Option<PathBuf> },
    /// The whole index from a facts-only scan of the working tree. Hidden and
    /// refused unless [`crate::internal_scan::ENV`] is set: the offline tests build the
    /// read model their checks run against with it. No customer command
    /// builds an index on this machine (carrick#5321).
    LocalIndex { workspace: Option<PathBuf> },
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
    /// Whether this command writes anything. The two that do are the two that
    /// log; the read-only pair stays silent so a hook's output is the answer
    /// and nothing else.
    pub fn writes(&self) -> bool {
        matches!(
            self,
            LocalCommand::Index { .. }
                | LocalCommand::Refresh { .. }
                | LocalCommand::Resume { .. }
                | LocalCommand::LocalIndex { .. }
        )
    }

    /// The name this command is refused under when it scans a repository and
    /// [`crate::internal_scan::allowed`] says no, or None when it scans
    /// nothing. `index` (with or without `--dispatch`), `resume` and the
    /// hidden `__local-index` scan; `refresh` downloads, and `check` and
    /// `touch` are edit-time checks, which stay (carrick#5321).
    pub fn scan_name(&self) -> Option<&'static str> {
        match self {
            LocalCommand::Index { .. } => Some("index"),
            LocalCommand::Resume { .. } => Some("resume"),
            LocalCommand::LocalIndex { .. } => Some(LOCAL_INDEX),
            _ => None,
        }
    }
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

/// The hidden subcommand that builds a facts-only index from the working tree
/// ([`LocalCommand::LocalIndex`]). Named nowhere a person reads.
pub const LOCAL_INDEX: &str = "__local-index";

fn parse_local_index(rest: &[String]) -> Result<LocalCommand, String> {
    let mut workspace: Option<PathBuf> = None;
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
            crate::keep_awake::OFF_FLAG | "--verbose" | "-v" => {}
            other => {
                return Err(format!(
                    "unknown option for `carrick {LOCAL_INDEX}`: {other}"
                ));
            }
        }
        index += 1;
    }
    Ok(LocalCommand::LocalIndex { workspace })
}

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
    if name == LOCAL_INDEX {
        return Some(parse_local_index(&args[1..]));
    }
    if !LOCAL_COMMANDS.contains(&name) {
        return None;
    }
    Some(parse_command(name, &args[1..]))
}

fn parse_command(name: &str, rest: &[String]) -> Result<LocalCommand, String> {
    let mut workspace: Option<PathBuf> = None;
    let mut json = false;
    let mut detach = false;
    let mut dispatch = false;
    let mut recheck = false;
    let mut no_rescan = false;
    let mut changed = false;
    let mut all = false;
    let mut each = false;
    let mut allow_unprepared = false;
    let mut no_keep_awake = false;
    let mut candidates = false;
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
            "--recheck" => recheck = true,
            "--no-rescan" => no_rescan = true,
            "--changed" => changed = true,
            "--all" => all = true,
            "--each" => each = true,
            // Removed in carrick#1008, and refused by name for one release
            // (carrick#1011): `carrick index` IS the inferred scan now.
            // Accepting the flag and ignoring it would hand a scaffold that
            // still types it a run it cannot tell apart from the old one.
            "--infer" => {
                return Err(
                    "`--infer` is gone: `carrick index` is the inferred scan itself. Run \
                     `carrick index`, with `--detach` when the shell may time out first."
                        .to_string(),
                );
            }
            "--detach" => detach = true,
            "--dispatch" => dispatch = true,
            // The log level, which is global: `main` reads it off the argument
            // list for every command, the scan path included, and it decides
            // what the terminal layer shows rather than what this command
            // does. Named here so the parser accepts it — a run told to type
            // `carrick index --verbose` for the full report must not be
            // answered with "unknown option" (carrick#1315).
            "--verbose" | "-v" => {}
            crate::preflight::ALLOW_FLAG => allow_unprepared = true,
            // Global in the same way: `main` reads it off the argument list
            // and records it for the process. Noted here so it can be refused
            // on a command that scans nothing (carrick#1889).
            crate::keep_awake::OFF_FLAG => no_keep_awake = true,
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

    // A hook-driven command that accepted `--detach` and ran in the foreground
    // anyway would be a promise nobody kept.
    if detach && name != "index" {
        return Err(format!("unknown option for `carrick {name}`: --detach"));
    }
    // `refresh` asks no model, so it has no prompts to hand over, and `resume`
    // is the other end of a hand-off that has already happened.
    if dispatch && name != "index" {
        return Err(format!("unknown option for `carrick {name}`: --dispatch"));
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
    // `index` is the only command that asks the model about this tree, so it
    // is the only one an unprepared tree is refused for, and the only one with
    // anything to override.
    if allow_unprepared && name != "index" {
        return Err(format!(
            "unknown option for `carrick {name}`: {}",
            crate::preflight::ALLOW_FLAG
        ));
    }
    // The builds that scan are the commands that keep the machine awake, so
    // they are the ones with anything to turn off. `refresh` scans nothing.
    if no_keep_awake && !matches!(name, "index" | "resume") {
        return Err(format!(
            "unknown option for `carrick {name}`: {}",
            crate::keep_awake::OFF_FLAG
        ));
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
        "index" => {
            // `carrick index <dir>` reads the same as `--workspace <dir>`;
            // both name the folder holding the repos.
            if workspace.is_none()
                && let Some(first) = positional.first()
            {
                workspace = Some(PathBuf::from(first));
            }
            Ok(LocalCommand::Index {
                workspace,
                detach,
                dispatch,
                allow_unprepared,
            })
        }
        "refresh" => Ok(LocalCommand::Refresh { workspace }),
        "resume" => {
            if workspace.is_none()
                && let Some(first) = positional.first()
            {
                workspace = Some(PathBuf::from(first));
            }
            Ok(LocalCommand::Resume { workspace })
        }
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
        LocalCommand::Index {
            workspace,
            detach: true,
            dispatch,
            allow_unprepared,
        } => match start_detached(workspace.as_deref(), dispatch, allow_unprepared) {
            Ok(()) => 0,
            Err(message) => {
                crate::errln!("carrick index: {message}");
                1
            }
        },
        // Always inferred: the index a developer reads is the one the model
        // classified, and a facts-only form of this command had no user
        // (carrick#1008). `refresh` is the pass that runs no model.
        LocalCommand::Index {
            workspace,
            dispatch,
            allow_unprepared,
            ..
        } => {
            // Recorded before the check reads it, and handed to every scan
            // this build spawns by `scan_command` (carrick#1254).
            crate::preflight::allow(allow_unprepared);
            let pass = if dispatch {
                super::index::Pass::Dispatch
            } else {
                super::index::Pass::Infer
            };
            match build(workspace.as_deref(), &pass) {
                Ok(()) => 0,
                Err(message) => {
                    crate::errln!("carrick index: {message}");
                    1
                }
            }
        }
        LocalCommand::Resume { workspace } => match resume(workspace.as_deref()) {
            Ok(()) => 0,
            Err(message) => {
                crate::errln!("carrick resume: {message}");
                1
            }
        },
        LocalCommand::Refresh { workspace } => refresh(workspace.as_deref()),
        LocalCommand::LocalIndex { workspace } => {
            match build(workspace.as_deref(), &super::index::Pass::Facts) {
                Ok(()) => 0,
                Err(message) => {
                    crate::errln!("carrick {LOCAL_INDEX}: {message}");
                    1
                }
            }
        }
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
///
/// A scan may be running while this is asked — that is the ordinary case a
/// minute after `carrick index --detach`, and the only surface that
/// can say so (carrick#992). It is reported first, and before the index is
/// read at all: the first detached scan of a workspace is answering the very
/// question "is anything happening", and at that moment there is no index.
fn status(root: Option<&Path>, json: bool) -> i32 {
    let Some(root) = super::workspace::locate(root, None) else {
        return report(
            ReadFailure::detailed(ReadError::NotIndexed, no_index_here(root, &[])),
            json,
            super::contract::STATUS_SCHEMA,
        );
    };
    let index_dir = root.join(super::workspace::INDEX_DIR);
    let scans = super::scan_state::read_all(&index_dir);
    // Read beside the scans and before the index, for the same reason: a run
    // killed before it wrote an index still uploaded the repos it got through,
    // and a reader parsing `--json` is answered about those either way
    // (carrick#995).
    let last_scan =
        crate::scan_spend::RunSpend::read(&super::workspace::last_scan_file(&index_dir));
    // The one network read any read-only command makes, and only when this
    // workspace handed an analysis over: without it the answer to "is anything
    // happening" is "no index here", which is exactly wrong while the work
    // that builds it is running somewhere else (carrick#1229).
    let analysing = analysing_lines(&index_dir);
    match super::query::status(&root) {
        Ok(mut output) => {
            output.running_scans = scans;
            output.last_scan = last_scan;
            output.analysing = analysing.clone();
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
            // No index yet, or one this binary cannot read — and possibly a
            // scan building it as we speak. The scan is the answer to "what is
            // happening"; the error is the answer to "what is there". A reader
            // that asked for JSON gets both in the body and nothing else on
            // stdout: one line of prose in front of it is an unparseable
            // answer.
            if !json {
                for line in super::scan_state::status_lines(&scans, &index_dir) {
                    crate::outln!("{line}");
                }
                for line in &analysing {
                    crate::outln!("{line}");
                }
            }
            // `status` takes no file and cannot be told to run a scan that is
            // already running: the refusal is rewritten here rather than in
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
                    no_index_here(Some(&root), &scans)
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
            report_with_scans(
                error,
                json,
                super::contract::STATUS_SCHEMA,
                scans,
                last_scan,
                analysing,
                kept_back,
            )
        }
    }
}

/// What Carrick Cloud is analysing for this workspace, in a line each.
///
/// Empty — and silent, and offline — unless a job is recorded here. A job that
/// is ready and has been sitting uncollected is the case this exists for: the
/// answers do not expire for months, so the risk is nobody being told, not
/// anything being lost.
fn analysing_lines(index_dir: &Path) -> Vec<String> {
    let jobs = super::jobs::read(index_dir);
    if jobs.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for (job, status) in jobs.iter().zip(super::jobs::ask(&jobs)) {
        lines.push(match status {
            Err(error) => format!(
                "Carrick Cloud is analysing {}, and this machine could not ask how far it has \
                 got ({error}).",
                job.repo
            ),
            // A stopped job usually holds the answers of every pass that
            // finished, and `carrick resume` is what collects them. Reported
            // as "run resume" rather than as a death, so nobody re-dispatches
            // a repo whose analysis is most of the way done (carrick#1319).
            Ok(status) if status.state == "cancelled" => cancelled_line(&job.repo),
            Ok(status) if status.has_failed() && status.answered > 0 => {
                stopped_with_answers_line(&job.repo, &status)
            }
            Ok(status) if status.has_failed() => stopped_line(&job.repo),
            Ok(status) if status.is_ready() => {
                let waited = super::jobs::since(&job.submitted_at)
                    .map(|ago| format!(" It was handed over {ago} ago."))
                    .unwrap_or_default();
                // Only when the cloud said one. An expiry this machine
                // invented would be a deadline nobody set.
                let until = status
                    .expires_at
                    .as_deref()
                    .and_then(super::jobs::until)
                    .map(|left| format!(" It stays available for another {left}."))
                    .unwrap_or_default();
                format!(
                    "The analysis of {} is ready and nothing has collected it.{waited}{until} \
                     Run `carrick resume` to build the index.",
                    job.repo
                )
            }
            Ok(status) => waiting_line(job, &status),
        });
    }
    lines
}

/// `index`, `refresh` and `resume`: scan, join, write, and print the map.
///
/// An inferring pass makes each repo's scan a laptop scan: the model
/// classifies what the deterministic passes could not, the result is uploaded,
/// and the same payload is written to this build's cache directory so the read
/// model comes from the run that produced it (carrick#956 §8.3). `index`
/// always infers; `refresh` never does, which is the whole difference between
/// them.
/// `carrick refresh` over an existing copy: a line on stderr per repo saying whether
/// this machine's copy of its hosted index moved or was kept, or one line when
/// nothing moved. Exit 0 unless there is no
/// workspace: a move that did not happen leaves the index as it was, which is
/// not a failure.
fn refresh(root: Option<&Path>) -> i32 {
    let workspace = match resolve_root(root).and_then(|root| Workspace::load(&root)) {
        Ok(workspace) => workspace,
        Err(message) => {
            crate::errln!("carrick refresh: {message}");
            return 1;
        }
    };
    if !needs_hosted_read(&workspace) {
        return forward(&workspace);
    }
    match build(Some(&workspace.root), &super::index::Pass::Hosted) {
        Ok(()) => 0,
        Err(message) => {
            crate::errln!("carrick refresh: {message}");
            1
        }
    }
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

fn build(root: Option<&Path>, pass: &super::index::Pass) -> Result<(), String> {
    let workspace = Workspace::load(&resolve_root(root)?)?;
    let infer = pass.infers();
    // Before anything is printed about a scan that is not going to happen.
    if infer && let Some(refusal) = inference_refusal(&workspace.repos) {
        return Err(refusal);
    }
    // And before the first repo's scan spends anything on a tree whose types
    // would be `any` (carrick#1254). Every repo is checked here rather than
    // one at a time in the scans, so a workspace is refused whole instead of
    // spending on repo one and refusing repo two. Not on `resume`: the model
    // has already answered for this tree, and refusing to collect those
    // answers would strand the hand-off rather than save anything.
    if infer && !matches!(pass, super::index::Pass::Resume(_)) {
        unprepared_refusal(&workspace)?;
    }
    // The paid build records where it is, so `carrick status` can answer for
    // it and a scan that is killed leaves evidence rather than silence
    // (carrick#992). Detached or not: a user who runs `carrick index` in one
    // terminal and asks `carrick status` in another was told to start the
    // scan that was already running (carrick#1132). `refresh` records nothing;
    // it is the session-start hook's build and pays for nothing.
    if infer {
        super::scan_state::begin(
            &workspace.index_dir(),
            &super::scan_state::scan_id(),
            &workspace.root,
            infer,
        );
    }
    let outcome = build_workspace(&workspace, pass);
    // An index has just been written, so every record of a scan that is over
    // describes an older world — including the failed one a re-run was ordered
    // because of, which `carrick status` was still leading with (carrick#1023
    // item 13). Before this build's own record is finished, so that record
    // survives for the poll the scaffold tells an agent to run.
    //
    // Only the paid pass sweeps. `refresh` runs from the session-start hook,
    // and a hook that fires when an editor opens must not be the thing that
    // erases the only account of why a paid scan failed.
    if infer && outcome.is_ok() {
        super::scan_state::forget_superseded(&workspace.index_dir());
    }
    if infer {
        super::scan_state::finish(outcome.as_ref().err().map(String::as_str));
    }
    outcome
}

/// `resume`: collect what Carrick Cloud analysed, and finish the index.
///
/// One job per repo. A job that is still running is reported and left alone; a
/// job that is ready is downloaded and the repo is scanned again with its
/// answers in hand, which is an ordinary scan whose model stage is mostly
/// already answered. Files that changed since the hand-off have no matching
/// answer and are analysed now — that is the join working, not a fallback.
fn resume(root: Option<&Path>) -> Result<(), String> {
    let workspace = Workspace::load(&resolve_root(root)?)?;
    let index_dir = workspace.index_dir();
    let mut jobs = super::jobs::read(&index_dir);
    // A repo with no record here that the cloud is analysing anyway: ask it,
    // and write the record back (carrick#1320). `.carrick/jobs.json` is the
    // only local handle on a job, and the three ways it goes missing — a
    // cleared `.carrick`, a resume on a second machine, a fresh clone — are
    // exactly the ways a dispatch is used.
    let unrecorded = unrecorded_repos(&workspace, &jobs);
    if !unrecorded.is_empty() {
        let names: Vec<String> = unrecorded.iter().map(|(_, name)| name.clone()).collect();
        let (recovered, lines) = recovered_jobs(&unrecorded, super::jobs::ask_by_repo(&names));
        for line in &lines {
            crate::outln!("{line}");
        }
        for job in recovered {
            // Written back before anything is collected, so a resume that dies
            // here leaves a workspace that can be resumed again — and so
            // `carrick status` can answer for the job too.
            super::jobs::record(&index_dir, job.clone())?;
            jobs.push(job);
        }
    }
    if jobs.is_empty() {
        crate::outln!(
            "Nothing from this workspace is being analysed. `carrick index` builds the index \
             here, and `carrick index --dispatch` hands the analysis to Carrick Cloud."
        );
        return Ok(());
    }

    // Every repo of the workspace that is not waiting on an unfinished job,
    // because this build writes the whole index: the ones with answers to
    // collect, and the ones that were never handed over.
    let mut resuming: std::collections::BTreeMap<PathBuf, super::index::Resumption> = workspace
        .repos
        .iter()
        .filter(|repo| {
            !jobs
                .iter()
                .any(|job| Path::new(&job.path) == repo.as_path())
        })
        .map(|repo| {
            (
                repo.clone(),
                super::index::Resumption {
                    answers: None,
                    superseded: false,
                },
            )
        })
        .collect();
    let answers_dir = index_dir.join("jobs");
    let collection = collect_jobs(&jobs, &workspace.repos, &mut super::jobs::ask, &mut |job| {
        super::jobs::download(job, &answers_dir)
    });
    for line in &collection.lines {
        crate::outln!("{line}");
    }
    resuming.extend(collection.resuming);
    // Nothing more is coming for these and there was nothing in them to
    // collect, so the record goes now: it has been reported once, and leaving
    // it would make every later `carrick status` repeat a job nobody can act
    // on (carrick#1319).
    if !collection.stopped.is_empty() {
        super::jobs::forget(&index_dir, &collection.stopped)?;
    }
    // Nothing was collected: every job is still running, and a build now would
    // write an index missing the repos they cover.
    if collection.collected.is_empty() {
        return Ok(());
    }

    build(Some(&workspace.root), &super::index::Pass::Resume(resuming))?;
    // Only once the index is written. A resume that died half way through
    // leaves the job where it was, so running it again collects the same
    // answers rather than asking for them all over again.
    super::jobs::forget(&index_dir, &collection.collected)?;
    for id in &collection.collected {
        let _ = std::fs::remove_file(
            index_dir
                .join("jobs")
                .join(format!("answers-{id}.ndjson.gz")),
        );
    }
    Ok(())
}

/// What a resume decided about the jobs this workspace recorded.
#[derive(Default)]
struct Collection {
    /// What to say, one job at a time, in the order they were recorded.
    lines: Vec<String>,
    /// The repos this build scans with answers in hand.
    resuming: std::collections::BTreeMap<PathBuf, super::index::Resumption>,
    /// The jobs whose answers this build is about to replay. Forgotten once
    /// the index is written, so a resume that dies half way through can be run
    /// again.
    collected: Vec<String>,
    /// The jobs nothing more is coming for that held nothing to collect.
    /// Forgotten as soon as they are reported: there is no index to wait for.
    stopped: Vec<String>,
}

/// What one read of a job's status came to. A failed read is that job's
/// answer, not the command's: a laptop with no network still says what it
/// knows about the others.
type JobStatusResult = Result<super::jobs::JobStatus, String>;

/// Decide what to do about each recorded job, given what the cloud said about
/// it and a way to fetch its answers.
///
/// Separated from `resume` so the decision can be driven with a stub rather
/// than a network: the case it exists for is a job the cloud calls `failed`,
/// which is exactly the one no live test can arrange (carrick#1319).
///
/// A stopped job is COLLECTED before it is reported. The cloud serves the
/// answers of a job in any state but queued, running and cancelled, and a
/// driver that stopped half way through has already written every part it
/// finished — abandoning them would throw away work the analysis already did,
/// and the answers are the whole reason the job was handed over.
///
/// A job whose repo this workspace no longer holds is a named skip. The build
/// scans the workspace's repos and nothing else, so collecting one of those
/// would download the answers, scan nothing, and then forget the record —
/// leaving the cloud row with no local handle at all (carrick#1320).
fn collect_jobs(
    jobs: &[super::jobs::Job],
    repos: &[PathBuf],
    ask: &mut dyn FnMut(&[super::jobs::Job]) -> Vec<JobStatusResult>,
    download: &mut dyn FnMut(&super::jobs::Job) -> Result<Option<super::jobs::Collected>, String>,
) -> Collection {
    let mut collection = Collection::default();
    let mut here = Vec::new();
    for job in jobs {
        if repos
            .iter()
            .any(|repo| repo.as_path() == Path::new(&job.path))
        {
            here.push(job.clone());
        } else {
            collection.lines.push(moved_repo_line(job));
        }
    }
    let statuses = ask(&here);
    for (job, status) in here.iter().zip(statuses) {
        let status = match status {
            Ok(status) => status,
            Err(error) => {
                collection
                    .lines
                    .push(format!("Could not ask about {}: {error}", job.repo));
                continue;
            }
        };
        // Somebody's decision, and the cloud refuses to serve its answers, so
        // there is nothing to fetch and nothing to keep the record for.
        if status.state == "cancelled" {
            collection.lines.push(cancelled_line(&job.repo));
            collection.stopped.push(job.job_id.clone());
            continue;
        }
        if !status.has_failed() && !status.is_ready() {
            collection.lines.push(waiting_line(job, &status));
            continue;
        }
        if status.failure_reason.as_deref() == Some("driver_stopped") {
            tracing::debug!("Job {} stopped being worked on", job.job_id);
        }
        match download(job) {
            Ok(Some(ready)) => {
                collection.lines.push(if status.has_failed() {
                    // Said as a count, because the rest of the repo is
                    // analysed by the build this is about to start: a resume
                    // of a stopped job finishes here rather than in the cloud.
                    format!(
                        "Carrick Cloud stopped analysing {} before it finished. Collected the {} \
                         file(s) it answered; the rest are analysed here.",
                        job.repo, ready.rows
                    )
                } else {
                    // The cloud decides this, not the laptop: a stored index
                    // row carries no commit, and nothing in a check-or-upload
                    // response says when one landed or what wrote it
                    // (carrick-cloud#1006). So the message says what moved and
                    // never which commit.
                    format!(
                        "Collected the analysis of {} ({} file(s)).",
                        job.repo, ready.rows
                    )
                });
                if ready.superseded {
                    collection
                        .lines
                        .push(superseded_line(&job.repo, ready.superseded_by.as_deref()));
                }
                collection.resuming.insert(
                    PathBuf::from(&job.path),
                    super::index::Resumption {
                        answers: Some(ready.answers),
                        superseded: ready.superseded,
                    },
                );
                collection.collected.push(job.job_id.clone());
            }
            // The cloud answered, and the job holds nothing.
            Ok(None) => {
                if status.has_failed() {
                    collection.lines.push(stopped_line(&job.repo));
                    collection.stopped.push(job.job_id.clone());
                } else {
                    collection.lines.push(format!(
                        "Could not collect the analysis of {}: Carrick Cloud did not say where \
                         this job's answers are.",
                        job.repo
                    ));
                }
            }
            // This machine could not ask, which says nothing about the job.
            // The record stays: it is the only handle on answers that may well
            // be there.
            Err(error) => collection.lines.push(format!(
                "Could not collect the analysis of {}: {error}",
                job.repo
            )),
        }
    }
    collection
}

/// The repos of this workspace that could be waiting on a job nobody here has
/// a record of.
///
/// Two filters, and the second is the load-bearing one. The cloud's repo -> job
/// pointer is written by a dispatch and cleared by nothing — it falls to its
/// own TTL a fortnight later — so a repo whose answers were collected here
/// still points at that job. Gating on "this workspace has no index row for
/// the repo" is what keeps a finished resume from recovering, re-collecting
/// and rebuilding the same job on every later run; and it is true of all three
/// ways the record goes missing, because each of them loses the index with it.
///
/// Named by the git remote, which is the only identity a laptop can offer the
/// cloud. A repo whose origin names no `owner/repo` cannot be asked about.
fn unrecorded_repos(workspace: &Workspace, jobs: &[super::jobs::Job]) -> Vec<(PathBuf, String)> {
    let indexed: std::collections::HashSet<PathBuf> =
        super::read_model::LocalIndex::read(&workspace.index_file())
            .map(|index| {
                index
                    .repos
                    .iter()
                    .map(|repo| PathBuf::from(&repo.path))
                    .collect()
            })
            .unwrap_or_default();
    workspace
        .repos
        .iter()
        .filter(|repo| {
            !jobs
                .iter()
                .any(|job| Path::new(&job.path) == repo.as_path())
        })
        .filter(|repo| !indexed.contains(repo.as_path()))
        .filter_map(|repo| crate::git_state::remote_name(repo).map(|name| (repo.clone(), name)))
        .collect()
}

/// Rebuild the records the cloud can still answer for.
///
/// Everything `.carrick/jobs.json` holds is in the status body except the
/// path, and the path is this machine's own — so a job the cloud names is a
/// record this machine can write and then resume in the ordinary way.
fn recovered_jobs(
    repos: &[(PathBuf, String)],
    answers: Vec<Result<Option<super::jobs::JobStatus>, String>>,
) -> (Vec<super::jobs::Job>, Vec<String>) {
    let mut jobs = Vec::new();
    let mut lines = Vec::new();
    // One line per distinct failure rather than one per repo: a signed-out
    // machine fails identically for every repo of the workspace, and five
    // copies of one sentence say nothing the first did not.
    let mut failures: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for ((path, name), answer) in repos.iter().zip(answers) {
        match answer {
            Ok(Some(status)) => {
                let Some(job_id) = status.job_id.clone() else {
                    continue;
                };
                // A job that is over and holds nothing is not worth a record.
                // The pointer outlives the job it names, so recovering one
                // would write a record, report it, collect nothing, forget it
                // — and do the same again on the next resume, for the
                // fortnight the pointer lives. A stopped job that DID answer
                // is the case this exists for: it is carrick#1319 seen from a
                // machine that has no record.
                if status.state == "cancelled" || (status.has_failed() && status.answered == 0) {
                    continue;
                }
                let repo = status.repo.clone().unwrap_or_else(|| name.clone());
                lines.push(format!(
                    "Carrick Cloud has an analysis of {repo} that this workspace had no record \
                     of. Recorded it here."
                ));
                jobs.push(super::jobs::Job {
                    repo,
                    path: path.to_string_lossy().into_owned(),
                    job_id,
                    commit: status.commit.clone().unwrap_or_default(),
                    analyze_rows: status.total_rows,
                    submitted_at: status.created_at.clone().unwrap_or_default(),
                });
            }
            // Nothing is being analysed for this repo, which is the ordinary
            // answer and says nothing worth a line.
            Ok(None) => {}
            Err(error) => failures.entry(error).or_default().push(name.clone()),
        }
    }
    for (error, repos) in failures {
        lines.push(format!(
            "Could not ask Carrick Cloud about {}: {error}",
            repos.join(", ")
        ));
    }
    (jobs, lines)
}

/// What a resume says about a job it cannot finish here.
///
/// The build scans the workspace's repos, so a job dispatched from a checkout
/// this workspace no longer lists has nothing to be replayed into. Named and
/// left alone: its record is the only local handle on the cloud row, and
/// collecting it would have spent the answers on a build that scanned nothing
/// (carrick#1320).
fn moved_repo_line(job: &super::jobs::Job) -> String {
    format!(
        "The analysis of {} was handed over from {}, which is not a repo of this workspace. \
         Leaving it alone; resume it where that checkout is.",
        job.repo, job.path
    )
}

/// What a resume says when the index it is finishing is not the one the cloud
/// should serve.
///
/// The local read model is still worth writing — it is what `carrick check`
/// answers from — and it is not durable against the next `carrick refresh`,
/// which brings down the newer one. Both halves are said, and neither claims a
/// commit: the cloud decided this from the job's start time and what wrote the
/// row, and index rows carry no commit at all.
fn superseded_line(repo: &str, by: Option<&str>) -> String {
    let who = match by {
        Some(source) if !source.is_empty() => format!("A {source} index of {repo} landed"),
        _ => format!("{repo} was indexed again"),
    };
    format!(
        "{who} while this analysis ran. Finishing it here so `carrick check` can answer now; \
         `carrick refresh` will bring down the newer index."
    )
}

/// What `status` and `resume` say about a job that stopped with nothing in it.
///
/// The move is to hand it over again, not to index the repo here: whoever
/// dispatched did so because this machine could not stay awake for the
/// analysis, and `carrick index` is the one thing they cannot do
/// (carrick#1319).
fn stopped_line(repo: &str) -> String {
    format!(
        "Carrick Cloud stopped analysing {repo} and answered nothing. Run `carrick index \
         --dispatch` to hand it over again."
    )
}

/// What `status` says about a job that stopped part way through: how much of
/// it is sitting there, and the command that collects it.
fn stopped_with_answers_line(repo: &str, status: &super::jobs::JobStatus) -> String {
    let of = if status.total_rows > 0 {
        format!(" of {}", status.total_rows)
    } else {
        String::new()
    };
    format!(
        "Carrick Cloud stopped analysing {repo} after {}{of} files. Run `carrick resume` to \
         collect them and finish the index.",
        status.answered
    )
}

/// A job somebody cancelled. Both moves are open — it was a decision, not a
/// failure — and the cloud serves nothing for it either way.
fn cancelled_line(repo: &str) -> String {
    format!(
        "The analysis of {repo} was cancelled. Run `carrick index --dispatch` to hand it over \
         again, or `carrick index` to index it here."
    )
}

/// What `resume` and `status` say about a job that is still being analysed.
///
/// How far and how long, and nothing else: the wait is the only thing the
/// person in front of the terminal can act on.
fn waiting_line(job: &super::jobs::Job, status: &super::jobs::JobStatus) -> String {
    let progress = match (status.percent(), status.total_rows) {
        (Some(percent), total) if total > 0 => {
            format!(" — {percent}% ({} of {} files)", status.answered, total)
        }
        (Some(percent), _) => format!(" — {percent}%"),
        _ => String::new(),
    };
    format!(
        "Carrick Cloud is still analysing {}{progress}. Run `carrick resume` when it is done.",
        job.repo
    )
}

/// A signal is ending the build this process is running: close its scan
/// record with the signal as the reason (carrick#1132). The listener is the
/// binary's, beside the scan path's own; a build that records no scan has
/// nothing to close.
pub fn interrupted(signal: &str) {
    super::scan_state::interrupted(signal);
}

/// Pass a signal on to the scan this build is waiting on (carrick#1379).
///
/// Here for the same reason [`interrupted`] is: `main` races the build against
/// the signal, and this is the build's side of what the race then has to do.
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

/// The build itself: say what is about to happen, do it, print the map.
fn build_workspace(workspace: &Workspace, pass: &super::index::Pass) -> Result<(), String> {
    let infer = pass.infers();
    if let Some(proposal) = &workspace.parent_proposal {
        crate::errln!("carrick: {}", proposal.description());
    }
    let reads_hosted = matches!(pass, super::index::Pass::Hosted);
    crate::errln!(
        "carrick: {} {} repos ({}): {}",
        if reads_hosted {
            "reading the hosted index for"
        } else {
            "indexing"
        },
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

    // The build is going to run, and this process waits on every scan in it:
    // hold the machine awake until this function is left, and say so
    // (carrick#1889). One hold for the whole build, because the scans it
    // starts are told the build holds for them (`index::scan_command`). On
    // stdout, ahead of the first phase, for the reason the line below is: it
    // is the one stream a renderer shows as it stands. `keep_awake` has why
    // the hold cannot outlive this process when the drop is never reached.
    // A hosted read scans nothing and runs one join: nothing to hold for.
    let _awake = (!reads_hosted).then(|| crate::keep_awake::begin(|line| crate::outln!("{line}")));

    if infer {
        crate::errln!(
            "carrick: this scan asks Carrick Cloud to classify what the deterministic passes \
             could not, and uploads the result. It runs the analysis; later scans read it."
        );
        // The last thing said before the wait: how big this tree is and how
        // long the last read of it took (carrick#1452). On stdout, because a
        // build's stderr is kept for a failure and shown for nothing else —
        // this is the line the renderer says at the top of the run.
        crate::outln!(
            "{}",
            crate::scan_timing::tree_line(
                crate::scan_timing::LastRead::read(&workspace.last_read_file()).as_ref()
            )
        );
    }
    let outcome = match super::index::run(workspace, pass)? {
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
        // Handed over: there is no index yet and no map to print. What there is
        // is one line per repo saying who is analysing it and how to collect it
        // (carrick#1229).
        super::index::Built::Dispatched {
            jobs,
            not_dispatched,
        } => {
            super::scan_state::dispatched(&jobs);
            for line in dispatched_lines(&jobs) {
                crate::outln!("{line}");
            }
            for (repo, reason) in &not_dispatched {
                crate::outln!("{}", kept_here_line(repo, *reason));
            }
            report_dispatch_summary(&jobs, &not_dispatched);
            return Ok(());
        }
    };
    // Asked to dispatch, handed nothing over, and built the index here. The
    // common outcome of `--dispatch` once a repo has been scanned once, and
    // the one that used to be told apart from a broken flag by nothing at all
    // (carrick#1251).
    for (repo, reason) in &outcome.not_dispatched {
        crate::errln!("carrick: {}", indexed_here_line(repo, *reason));
    }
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
    // What the wait was made of, kept where the next build reads it. Only the
    // inferred full-workspace pass: a refresh asks no model, and a resume
    // scans the repos whose answers came back and not the rest, so either
    // would leave the next `carrick index` quoting a time for work it is not
    // about to do (carrick#1452).
    if pass.measures_the_tree() && outcome.timing.measured() {
        crate::scan_timing::LastRead::write(&outcome.timing, &workspace.last_read_file());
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
        next: outcome.pending.clone(),
        // The same three figures the next build's opening line is read from,
        // so what a reader is told at the end is what they are quoted at the
        // start (carrick#1452).
        timing: outcome.timing.measured().then_some(outcome.timing),
    }
}

/// The same statement for a build that handed its analysis over: no counts,
/// because it indexed nothing, and the next step is collecting the job.
fn report_dispatch_summary(
    jobs: &[crate::analysis_job::Dispatched],
    not_dispatched: &[(String, crate::progress::NotDispatched)],
) {
    let mut next = dispatched_lines(jobs);
    next.extend(
        not_dispatched
            .iter()
            .map(|(repo, reason)| kept_here_line(repo, *reason)),
    );
    crate::progress::report_summary(&crate::progress::Summary {
        services: Vec::new(),
        elapsed_secs: 0.0,
        next,
        // Nothing was indexed here, so there is no wait to attribute.
        timing: None,
    });
}

/// What a `--dispatch` build says when it returns.
///
/// Who is doing the work and where the index will come from. No estimate of
/// how long: the cloud states none, and one invented here would be a promise
/// nobody made. `carrick status` answers it from the job itself.
fn dispatched_lines(jobs: &[crate::analysis_job::Dispatched]) -> Vec<String> {
    let mut lines = Vec::new();
    for job in jobs {
        lines.push(format!(
            "Carrick Cloud is analysing {} ({} file(s)).",
            job.repo, job.analyze_rows
        ));
    }
    lines.push(
        "This machine does not have to stay on. `carrick status` says how far it has got, and          `carrick resume` builds the index when it is done."
            .to_string(),
    );
    lines
}

/// What a `--dispatch` build says about a repo it handed nothing over for,
/// when the build indexed anyway (carrick#1251).
///
/// A warm cache is the normal state of every scan after the first, so this is
/// the line `--dispatch` prints most often. It names the repo, says why
/// nothing was handed over, and says where the index came from — the three
/// facts that tell this apart from a flag that was ignored or misspelled.
fn indexed_here_line(repo: &str, reason: crate::progress::NotDispatched) -> String {
    format!(
        "nothing was handed to Carrick Cloud for {repo}: {}. The index was built here.",
        reason.reason()
    )
}

/// The same fact about a repo in a build where some OTHER repo was handed
/// over. This build writes no index, so this repo's scan is thrown away with
/// it and `carrick resume` scans it again alongside the answers it collects.
fn kept_here_line(repo: &str, reason: crate::progress::NotDispatched) -> String {
    format!(
        "Nothing was handed over for {repo}: {}. `carrick resume` indexes it with the rest.",
        reason.reason()
    )
}

/// `index --detach`: start the build in its own session and answer at once.
///
/// Everything that can refuse this build refuses it HERE, in the process the
/// user is watching: an unreadable workspace and a repo with no `carrick.json`
/// are answers, and an answer nobody reads because it went to a log file is
/// not one. What goes to the log is the scan.
///
/// The child is put in a session of its own, so that killing the shell that
/// started it — which is what an agent's tool timeout does — does not take the
/// scan with it. That is the whole point of the flag (carrick#992).
fn start_detached(
    root: Option<&Path>,
    dispatch: bool,
    allow_unprepared: bool,
) -> Result<(), String> {
    let workspace = Workspace::load(&resolve_root(root)?)?;
    if let Some(refusal) = inference_refusal(&workspace.repos) {
        return Err(refusal);
    }
    crate::preflight::allow(allow_unprepared);
    unprepared_refusal(&workspace)?;
    let index_dir = workspace.index_dir();
    std::fs::create_dir_all(&index_dir).map_err(|e| format!("{}: {e}", index_dir.display()))?;
    super::workspace::write_self_ignore(&index_dir)
        .map_err(|e| format!("could not write the .carrick/.gitignore: {e}"))?;

    // The child inherits this run's id below, and records itself under its
    // head, so the id printed here is the one `carrick status` will name.
    let scan_id = super::scan_state::scan_id();
    let log = super::scan_state::log_file(&index_dir, &scan_id);
    let handle = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let exe = std::env::current_exe()
        .map_err(|e| format!("could not find the carrick binary to run the scan with: {e}"))?;

    // The build this starts is the process that keeps the machine awake: it is
    // the one still running when this command has answered, and a helper
    // started here would be tied to a pid that is about to exit. This command
    // is the one being read, though, so it says the line and tells the build
    // it has (carrick#1889).
    let keeps_awake = crate::keep_awake::planned();

    let mut command = std::process::Command::new(exe);
    command.args(detached_args(
        dispatch,
        allow_unprepared,
        crate::keep_awake::off_by_flag(),
    ));
    if keeps_awake {
        command.env(crate::keep_awake::SAID_ENV, "1");
    } else {
        command.env_remove(crate::keep_awake::SAID_ENV);
    }
    command
        .arg("--workspace")
        .arg(&workspace.root)
        // One run id across the parent, the detached build and every scan it
        // drives, and the log says which of them is writing (carrick#997). It
        // is also what the child's scan id is taken from.
        .env(crate::logging::RUN_ID_ENV, crate::logging::run_id())
        .env(
            crate::logging::RUN_PHASE_ENV,
            format!("detached build {scan_id}"),
        )
        // Everything this child prints goes into a log file that nothing
        // renders, so it is asked for text rather than terminal control
        // sequences (carrick#1023 item 6).
        .env("NO_COLOR", "1")
        .env_remove("FORCE_COLOR")
        .env_remove("CLICOLOR_FORCE")
        // And nothing is rendering it either: a detached build's parent has
        // already answered and exited. Inherited, the marker request would put
        // progress JSON in the log file this child writes, which is a log
        // `carrick status` and a person both read (carrick#1315).
        .env_remove(crate::progress::PROGRESS_ENV)
        .stdin(std::process::Stdio::null())
        .stdout(
            handle
                .try_clone()
                .map_err(|e| format!("could not write to {}: {e}", log.display()))?,
        )
        .stderr(handle);
    detach_process(&mut command);

    let child = command
        .spawn()
        .map_err(|e| format!("could not start the scan: {e}"))?;
    crate::outln!(
        "scan {scan_id} started in the background (pid {}).",
        child.id()
    );
    crate::outln!("  watch it:  tail -f {}", log.display());
    crate::outln!(
        "  or:        carrick status --workspace {}",
        workspace.root.display()
    );
    crate::outln!(
        "The scan keeps running after this shell closes. `carrick status` names the service it \
         is on, how far through it is, and how long it has been running."
    );
    if keeps_awake {
        crate::outln!("{}", crate::keep_awake::LINE);
    }
    Ok(())
}

/// What the detached build is started with, ahead of its workspace: the
/// command, and every flag of this one that decides what the build does.
///
/// Apart from the spawn so a test reads it back. A flag dropped here is a
/// build that silently does something other than what was typed.
fn detached_args(dispatch: bool, allow_unprepared: bool, no_keep_awake: bool) -> Vec<&'static str> {
    let mut args = vec!["index"];
    // The two compose: the hand-off happens after this machine has parsed
    // every file and asked the type sidecar, which on a large monorepo is
    // itself longer than an agent's shell will wait (carrick#1229).
    if dispatch {
        args.push("--dispatch");
    }
    // The refusal this process just passed is the detached build's too, and it
    // re-runs this command from scratch (carrick#1254).
    if allow_unprepared {
        args.push(crate::preflight::ALLOW_FLAG);
    }
    // A flag is not inherited the way the variable is, and the build is the
    // process that would hold (carrick#1889).
    if no_keep_awake {
        args.push(crate::keep_awake::OFF_FLAG);
    }
    args
}

/// Put the child in a session (Unix) or a process group (Windows) of its own.
///
/// A tool that times out kills its process GROUP, and a child that shares one
/// with the shell dies with it — with the cloud's in-flight slot for that repo
/// held until its TTL and nothing uploaded.
#[cfg(unix)]
fn detach_process(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `setsid` is async-signal-safe and is called in the child between
    // fork and exec, which is the only place this closure runs.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
}

#[cfg(windows)]
fn detach_process(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    // DETACHED_PROCESS: no console of its own, and none inherited.
    // CREATE_NEW_PROCESS_GROUP: a Ctrl-C in the starting console is not
    // delivered to it.
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

/// Why this workspace may not be indexed yet, if it may not.
///
/// `carrick index` is the paid scan and it is meant to run once, so it runs
/// against a configuration that is stated rather than one a structural pass
/// guessed (ruling in carrick-cloud#799). The config a customer's index is
/// built under is the one Carrick holds for the project, and the cloud runner
/// writes it into its own clone before it scans; `carrick init` writes none
/// and nobody is asked to (carrick#3361). So a repo here without one is a repo
/// whose index Carrick builds, and the refusal says how to read that index
/// rather than how to write a config. Our own harnesses run this command over
/// trees that carry their config.
///
/// It names the credential too, and nothing else. It used to point at a
/// facts-only pass as a rehearsal; there is no such step in the flow
/// (carrick#1008, cloud#832), so offering one here would invent a first run.
fn inference_refusal(repos: &[PathBuf]) -> Option<String> {
    let missing: Vec<&PathBuf> = repos
        .iter()
        .filter(|repo| std::fs::symlink_metadata(repo.join("carrick.json")).is_err())
        .collect();
    if missing.is_empty() {
        return None;
    }
    let named = missing
        .iter()
        .take(5)
        .map(|repo| repo.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let rest = missing.len().saturating_sub(5);
    Some(format!(
        "no carrick.json in {named}{}, and carrick index scans only a repo that has one. \
         Carrick builds the index for your repos itself \
         (https://docs.carrick.tools/building-the-index): run carrick login if this machine \
         is not signed in, then carrick refresh to read that index onto this machine.",
        if rest > 0 {
            format!(" and {rest} more")
        } else {
            String::new()
        }
    ))
}

/// Why this workspace is not worth scanning yet, if it is not: a service whose
/// dependencies are not installed, or one whose config maps a specifier to a
/// directory that is not on the tree (carrick#1254).
///
/// A repo whose `carrick.json` cannot be read is skipped rather than reported
/// here — the scan of that repo says so itself, in the sentence that is about
/// the config rather than about the tree.
fn unprepared_refusal(workspace: &Workspace) -> Result<(), String> {
    let mut found = Vec::new();
    for repo in &workspace.repos {
        let Ok(derivation) = crate::service_derivation::resolve(repo) else {
            continue;
        };
        let mut rows = crate::preflight::unprepared(repo, &derivation.services);
        if workspace.repos.len() > 1 {
            let label = super::index::repo_label(repo);
            for row in &mut rows {
                row.in_repo(&label);
            }
        }
        found.extend(rows);
    }
    match crate::preflight::refusal(found) {
        Some(message) => Err(message),
        None => Ok(()),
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
    // And what that time was made of, for the raw stream and `--verbose`. The
    // rendered run reads the same three figures off the summary marker
    // (carrick#1452).
    if outcome.timing.measured() {
        crate::outln!("  {}", crate::scan_timing::split_line(&outcome.timing));
    }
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
/// `check`, which take a file; this command takes none, and a workspace with a
/// scan in flight would be told to start the scan that is already running —
/// which is what a first paid run reads a minute after starting it
/// (carrick#1023 item 1). The scan's own line is printed above this one, so
/// the sentence points at it rather than repeating its id.
fn no_index_here(root: Option<&Path>, scans: &[super::scan_state::ScanState]) -> String {
    if scans.iter().any(|scan| scan.is_running()) {
        return "no index in this workspace yet: the scan above is still building it. Ask again \
                when it says it finished."
            .to_string();
    }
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
    report_with_scans(
        failure,
        json,
        schema,
        Vec::new(),
        None,
        Vec::new(),
        Vec::new(),
    )
}

/// The same, carrying any scan that is building the thing the caller asked
/// for: "there is no index" and "one is being built right now" are different
/// answers, and a reader that only gets the first will start a second scan.
fn report_with_scans(
    failure: ReadFailure,
    json: bool,
    schema: &str,
    scans: Vec<super::scan_state::ScanState>,
    last_scan: Option<crate::scan_spend::RunSpend>,
    analysing: Vec<String>,
    kept_back: Vec<super::hosted::KeptRepo>,
) -> i32 {
    // One sentence, on stderr and on the wire: the surfaces that read the JSON
    // body could not say what the terminal says until this carried it
    // (carrick#1009).
    crate::errln!("carrick: {}", failure.message());
    if json {
        let mut body = ErrorOutput::new(&failure, schema)
            .with_scans(scans)
            .with_last_scan(last_scan);
        body.analysing = analysing;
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
    carrick index   [--workspace <dir>] [--detach] [--dispatch] [--allow-unprepared]
    carrick resume  [--workspace <dir>]
    carrick status  [--workspace <dir>] [--json]
    carrick touch   <file> [--workspace <dir>] [--json]
    carrick check   <file> [--workspace <dir>] [--json] [--recheck [--no-rescan]]
    carrick check   <file> <file>... [--workspace <dir>] [--json] [--all]
    carrick check   --each <file>... [--workspace <dir>] [--json] [--recheck [--no-rescan]]
    carrick check   --changed [--workspace <dir>] [--json] [--all]
    carrick refresh [--workspace <dir>]

    derive     Print the workspace and service proposal without writing files.
    --detach on `index` starts the build in the background and answers at once
    with a scan id. Its output goes to <workspace>/.carrick/scan-<id>.log and
    `carrick status` names the service it is on, how far through it is and how
    long it has been running. Use it when the shell running the command has a
    timeout shorter than the scan: a first scan of a mid-sized monorepo takes
    about fifteen minutes.

    index      Detect repositories, apply optional workspace overrides and
               write <dir>/.carrick/. Carrick Cloud classifies what the
               deterministic passes could not and the result is uploaded. It
               needs a carrick.json in every repo, which it refuses without,
               and a machine `carrick login` has signed in. It also refuses a
               checkout that is not prepared — a service whose dependencies are
               not installed, or whose config maps a specifier to a directory
               that is not there — because the types through either are `any`.
               --allow-unprepared scans it anyway.
    --dispatch on `index` builds every prompt, hands them to Carrick Cloud as
    one job and returns without an index. The analysis then runs whether or not
    this machine is on. A first index of a large monorepo is thousands of model
    calls, and a closed laptop otherwise loses the run. Compose it with --detach
    when even the parsing before the hand-off is longer than the shell will wait.

    resume     Collect a dispatched analysis and finish the index. Each file's
               prompt is rebuilt here and the answer with the same content is
               taken, so a file that changed since the hand-off is simply
               analysed now, and a job can be collected at a later commit, on a
               dirty tree, or on another machine holding the same repository.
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

    /// A `--dispatch` run that handed nothing over says so, and says where the
    /// index came from instead. The sentences are pinned because the defect
    /// was their absence: a warm cache is the normal state of every scan after
    /// the first, so this is what `--dispatch` prints most of the time
    /// (carrick#1251).
    #[test]
    fn a_dispatch_that_handed_nothing_over_says_so() {
        use crate::progress::NotDispatched;

        assert_eq!(
            indexed_here_line("api", NotDispatched::NothingToAnalyse),
            "nothing was handed to Carrick Cloud for api: nothing in it needed the analyzer. The \
             index was built here."
        );
        assert_eq!(
            indexed_here_line("api", NotDispatched::CloudDeclined),
            "nothing was handed to Carrick Cloud for api: Carrick Cloud is not running analysis \
             jobs yet. The index was built here."
        );
        // The same repo in a build where another repo WAS handed over: this
        // build writes no index at all, so it must not claim one.
        assert_eq!(
            kept_here_line("web", NotDispatched::NothingToAnalyse),
            "Nothing was handed over for web: nothing in it needed the analyzer. `carrick resume` \
             indexes it with the rest."
        );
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

    fn dispatched_job(repo: &str, id: &str) -> crate::local_mode::jobs::Job {
        crate::local_mode::jobs::Job {
            repo: repo.to_string(),
            path: format!("/w/{repo}"),
            job_id: id.to_string(),
            commit: "abc1234".to_string(),
            analyze_rows: 1017,
            submitted_at: "2026-09-17T21:00:00Z".to_string(),
        }
    }

    /// The deployed body of a job whose driver stopped renewing, with the
    /// answers of the passes that did finish sitting behind it.
    fn stopped_status() -> crate::local_mode::jobs::JobStatus {
        serde_json::from_value(serde_json::json!({
            "state": "failed", "failure_reason": "driver_stopped",
            "answered": 192, "total_rows": 1017
        }))
        .unwrap()
    }

    /// The workspace `dispatched_job` belongs to.
    fn workspace_repos() -> Vec<PathBuf> {
        vec![PathBuf::from("/w/owner/api")]
    }

    fn collected(rows: usize) -> crate::local_mode::jobs::Collected {
        crate::local_mode::jobs::Collected {
            answers: PathBuf::from("/w/.carrick/jobs/answers-j1.ndjson.gz"),
            rows,
            superseded: false,
            superseded_by: None,
        }
    }

    /// A job the cloud gave up on is still worth asking for.
    ///
    /// The incident: a driver killed at the Lambda limit left 192 of 1017
    /// files answered and stored, and every read of that job — `status` and
    /// `resume` both — reported the death without ever calling
    /// `analysis-job-answers`, which serves a job in any state but queued,
    /// running and cancelled. The rows were reachable the whole time
    /// (carrick#1319).
    #[test]
    fn a_stopped_job_is_collected_before_it_is_reported() {
        let job = dispatched_job("owner/api", "j1");
        let mut asked = 0;
        let collection = collect_jobs(
            std::slice::from_ref(&job),
            &workspace_repos(),
            &mut |_| vec![Ok(stopped_status())],
            &mut |_| {
                asked += 1;
                Ok(Some(collected(192)))
            },
        );
        assert_eq!(asked, 1, "the answers of a stopped job are asked for");
        assert_eq!(collection.collected, vec!["j1".to_string()]);
        assert_eq!(
            collection
                .resuming
                .get(Path::new("/w/owner/api"))
                .and_then(|resumption| resumption.answers.clone()),
            Some(PathBuf::from("/w/.carrick/jobs/answers-j1.ndjson.gz")),
            "the build replays what the stopped job did answer"
        );
        assert!(
            collection.stopped.is_empty(),
            "a collected job is forgotten after the index is written, not before"
        );
        assert!(
            collection.lines[0].contains("Collected the 192 file(s)"),
            "{:?}",
            collection.lines
        );
    }

    /// And when there is genuinely nothing in it, the record goes.
    ///
    /// `jobs::forget` ran only for collected jobs, so a job nobody could act
    /// on was repeated by every later `carrick status` for the fortnight the
    /// cloud row lives.
    #[test]
    fn a_stopped_job_holding_nothing_is_forgotten() {
        let job = dispatched_job("owner/api", "j1");
        let collection = collect_jobs(
            std::slice::from_ref(&job),
            &workspace_repos(),
            &mut |_| vec![Ok(stopped_status())],
            &mut |_| Ok(None),
        );
        assert_eq!(collection.stopped, vec!["j1".to_string()]);
        assert!(collection.collected.is_empty());
        assert!(collection.resuming.is_empty());
    }

    /// A machine that could not ask keeps its record.
    ///
    /// The discriminator is whether the CLOUD answered: `Ok(None)` is a job
    /// that holds nothing, and an error is a laptop on a train. Forgetting on
    /// either would drop the only local handle on answers that are there.
    #[test]
    fn a_stopped_job_this_machine_could_not_reach_keeps_its_record() {
        let job = dispatched_job("owner/api", "j1");
        let collection = collect_jobs(
            std::slice::from_ref(&job),
            &workspace_repos(),
            &mut |_| vec![Ok(stopped_status())],
            &mut |_| Err("Could not reach Carrick Cloud".to_string()),
        );
        assert!(collection.stopped.is_empty(), "{:?}", collection.lines);
        assert!(collection.collected.is_empty());
    }

    /// A job dispatched from a checkout this workspace no longer holds is
    /// named, not collected.
    ///
    /// The build scans the workspace's repos and nothing else, so the old path
    /// downloaded the answers, scanned nothing, returned `Ok`, and then forgot
    /// the record — spending the one local handle on the cloud row on a build
    /// that replayed none of it (carrick#1320).
    #[test]
    fn a_job_whose_repo_left_the_workspace_is_named_not_collected() {
        let job = dispatched_job("owner/api", "j1");
        let mut asked = Vec::new();
        let mut downloads = 0;
        let collection = collect_jobs(
            std::slice::from_ref(&job),
            // The workspace moved on: this path is not one of its repos.
            &[PathBuf::from("/w/owner/web")],
            &mut |jobs| {
                asked.push(jobs.len());
                jobs.iter().map(|_| Ok(stopped_status())).collect()
            },
            &mut |_| {
                downloads += 1;
                Ok(Some(collected(192)))
            },
        );
        assert_eq!(
            asked,
            vec![0],
            "a job with nowhere to land is not asked about"
        );
        assert_eq!(downloads, 0, "and its answers are not spent");
        assert!(collection.collected.is_empty());
        assert!(
            collection.stopped.is_empty(),
            "its record is left alone: the cloud row has no other local handle"
        );
        assert!(
            collection.lines[0].contains("/w/owner/api")
                && collection.lines[0].contains("not a repo of this workspace"),
            "{:?}",
            collection.lines
        );
    }

    /// A workspace that lost `.carrick/jobs.json` can still find its job.
    ///
    /// `analysis-job-status` takes `{ repo }` and follows the cloud's own
    /// repo -> job pointer, and its body names the job — so everything the
    /// record held but the path comes back, and the path is this machine's.
    /// Without this, a cleared `.carrick`, a second machine or a fresh clone
    /// read as "nothing from this workspace is being analysed" while the cloud
    /// held the answers (carrick#1320).
    #[test]
    fn a_lost_record_is_rebuilt_from_what_the_cloud_holds() {
        let repos = vec![
            (PathBuf::from("/w/api"), "owner/api".to_string()),
            (PathBuf::from("/w/web"), "owner/web".to_string()),
            (PathBuf::from("/w/jobs"), "owner/jobs".to_string()),
            (PathBuf::from("/w/old"), "owner/old".to_string()),
        ];
        // A job that is over and answered nothing. Its pointer outlives it, so
        // recovering it would write a record, collect nothing, forget it, and
        // do the same on every resume for the fortnight the pointer lives.
        let dead: crate::local_mode::jobs::JobStatus = serde_json::from_value(
            serde_json::json!({"state": "failed", "failure_reason": "driver_stopped",
                "job_id": "job_dead", "repo": "owner/old", "answered": 0, "total_rows": 12}),
        )
        .unwrap();
        let running: crate::local_mode::jobs::JobStatus = serde_json::from_value(
            serde_json::json!({"state": "running", "job_id": "job_abc", "repo": "owner/api",
                "commit": "abc1234", "total_rows": 1017, "answered": 400,
                "created_at": "2026-09-17T21:00:00Z"}),
        )
        .unwrap();
        let (jobs, lines) = recovered_jobs(
            &repos,
            vec![
                Ok(Some(running)),
                // The ordinary answer for a repo nobody dispatched.
                Ok(None),
                Err("Could not reach Carrick Cloud".to_string()),
                Ok(Some(dead)),
            ],
        );
        assert_eq!(jobs.len(), 1, "{jobs:?}");
        let recovered = &jobs[0];
        assert_eq!(recovered.job_id, "job_abc");
        assert_eq!(recovered.repo, "owner/api");
        assert_eq!(
            recovered.path, "/w/api",
            "the path is this machine's, not the cloud's"
        );
        assert_eq!(recovered.commit, "abc1234");
        assert_eq!(recovered.analyze_rows, 1017);
        assert_eq!(recovered.submitted_at, "2026-09-17T21:00:00Z");
        assert!(
            lines.iter().any(|line| line.contains("owner/api")),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("owner/web")),
            "a repo nothing is being analysed for says nothing: {lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|line| line.contains("owner/jobs") && line.contains("Could not reach")),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("owner/old")),
            "a job that is over and answered nothing is not recovered: {lines:?}"
        );
    }

    /// Which repos the recovery read asks about at all.
    ///
    /// The cloud's repo -> job pointer is written by a dispatch and cleared by
    /// nothing, so "ask about every repo with no record" would recover, re-
    /// collect and rebuild the same job on every run after a successful
    /// resume. The gate is the local index row, and it is true of all three
    /// ways the record goes missing (carrick#1320).
    #[test]
    fn only_a_repo_this_workspace_never_indexed_is_asked_about_by_name() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        for name in ["api", "web"] {
            let repo = root.join(name);
            std::fs::create_dir_all(&repo).unwrap();
            for args in [
                vec!["init", "-q"],
                vec![
                    "remote",
                    "add",
                    "origin",
                    &format!("https://github.com/owner/{name}.git"),
                ],
            ] {
                assert!(
                    std::process::Command::new("git")
                        .arg("-C")
                        .arg(&repo)
                        .args(&args)
                        .env_remove("GIT_DIR")
                        .env_remove("GIT_WORK_TREE")
                        .output()
                        .unwrap()
                        .status
                        .success()
                );
            }
        }
        std::fs::write(
            root.join(super::super::workspace::WORKSPACE_FILE),
            r#"{"repos": ["api", "web"]}"#,
        )
        .unwrap();
        let workspace = Workspace::load(root).unwrap();
        assert_eq!(workspace.repos.len(), 2);

        // Nothing recorded and nothing indexed: both are worth asking about,
        // under the names the cloud knows them by.
        let asked: Vec<String> = unrecorded_repos(&workspace, &[])
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(asked, vec!["owner/api", "owner/web"]);

        // One of them has an index row here, so its job was collected and its
        // pointer is stale.
        std::fs::create_dir_all(workspace.index_dir()).unwrap();
        std::fs::write(
            workspace.index_file(),
            serde_json::json!({
                "version": super::super::read_model::READ_MODEL_VERSION,
                "scanner_version": "0.3.81", "indexed_at": "2026-09-18T09:00:00Z",
                "repos": [{"path": workspace.repos[0], "name": "api",
                    "services": [], "files": {}}]
            })
            .to_string(),
        )
        .unwrap();
        let asked: Vec<String> = unrecorded_repos(&workspace, &[])
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(asked, vec!["owner/web"]);

        // And a repo that already has a record is asked about through it.
        let mut job = dispatched_job("owner/web", "j1");
        job.path = workspace.repos[1].to_string_lossy().into_owned();
        assert!(unrecorded_repos(&workspace, &[job]).is_empty());
    }

    /// One sentence per failure, not one per repo: a signed-out machine fails
    /// identically for every repo of the workspace.
    #[test]
    fn one_failure_is_reported_once_however_many_repos_share_it() {
        let repos: Vec<(PathBuf, String)> = ["api", "web", "jobs"]
            .iter()
            .map(|name| (PathBuf::from(format!("/w/{name}")), format!("owner/{name}")))
            .collect();
        let signed_out = "this machine is not signed in to Carrick Cloud. Run carrick login.";
        let (jobs, lines) = recovered_jobs(
            &repos,
            repos.iter().map(|_| Err(signed_out.to_string())).collect(),
        );
        assert!(jobs.is_empty());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains("owner/api, owner/web, owner/jobs"),
            "the repos are named in the order the workspace lists them: {lines:?}"
        );
    }

    /// What a stopped job's lines tell the reader to do.
    ///
    /// Never `carrick index` on its own: whoever dispatched did it because
    /// this machine could not run the analysis, so an instruction to index
    /// here is an instruction they cannot follow (carrick#1319).
    #[test]
    fn a_stopped_job_is_told_how_to_resume_it_not_to_index_here() {
        let with_answers = stopped_with_answers_line("owner/api", &stopped_status());
        assert!(
            with_answers.contains("192 of 1017 files") && with_answers.contains("`carrick resume`"),
            "{with_answers}"
        );
        assert!(
            stopped_line("owner/api").contains("`carrick index --dispatch`"),
            "a job with nothing in it is handed over again"
        );
        for line in [with_answers, stopped_line("owner/api")] {
            assert!(
                !line.contains("Run `carrick index` to index it here"),
                "{line}"
            );
        }
        // Cancelling was a decision, so both moves are offered.
        let cancelled = cancelled_line("owner/api");
        assert!(
            cancelled.contains("`carrick index --dispatch`")
                && cancelled.contains("`carrick index`"),
            "{cancelled}"
        );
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

    /// The paid scan runs once, so it runs against a config someone has read.
    /// A repo without a config is named, and the refusal says what to do
    /// instead (carrick-cloud#799). Since
    /// carrick#1008 this is `carrick index`'s own refusal, not a flag's.
    #[test]
    fn the_index_is_refused_until_every_repo_has_a_config() {
        let workspace = tempfile::tempdir().unwrap();
        let configured = workspace.path().join("api");
        let bare = workspace.path().join("web");
        std::fs::create_dir_all(&configured).unwrap();
        std::fs::create_dir_all(&bare).unwrap();
        std::fs::write(configured.join("carrick.json"), "{}").unwrap();

        assert_eq!(inference_refusal(std::slice::from_ref(&configured)), None);
        let refusal = inference_refusal(&[configured.clone(), bare.clone()]).unwrap();
        assert!(
            refusal.contains(&bare.display().to_string()),
            "the repo without a config is named: {refusal}"
        );
        assert!(
            !refusal.contains(&configured.display().to_string()),
            "the configured repo is not: {refusal}"
        );
        assert!(refusal.contains("carrick index"), "{refusal}");
        // The config comes only from Carrick (carrick#3361): nobody is told
        // to write one, and there is no proposal to write it from. What the
        // reader can do instead is read the index Carrick built.
        assert!(!refusal.contains("proposal"), "{refusal}");
        assert!(!refusal.to_lowercase().contains("write one"), "{refusal}");
        assert!(refusal.contains("carrick login"), "{refusal}");
        assert!(refusal.contains("carrick refresh"), "{refusal}");
        // No agent prompt is printed by `carrick init` any more; the page that
        // gives the manual steps is named instead (carrick#3300).
        assert!(!refusal.contains("prompt"), "{refusal}");
        assert!(
            refusal.contains("https://docs.carrick.tools/building-the-index"),
            "{refusal}"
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

    /// A long list of unconfigured repos is a folder someone pointed at, not a
    /// screen of paths.
    #[test]
    fn the_refusal_caps_the_repos_it_names() {
        let workspace = tempfile::tempdir().unwrap();
        let repos: Vec<PathBuf> = (0..8)
            .map(|n| workspace.path().join(format!("r{n}")))
            .collect();
        let refusal = inference_refusal(&repos).unwrap();
        assert!(refusal.contains("and 3 more"), "{refusal}");
        // The path segment, not the bare name: the temp dir's random name can
        // itself contain "r7".
        assert!(
            !refusal.contains(&repos[7].display().to_string()),
            "{refusal}"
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

    #[test]
    fn index_takes_the_workspace_as_a_positional_too() {
        let parsed = parse(&args(&["index", "/w"])).unwrap().unwrap();
        assert_eq!(
            parsed,
            LocalCommand::Index {
                workspace: Some(PathBuf::from("/w")),
                detach: false,
                dispatch: false,
                allow_unprepared: false,
            }
        );
    }

    /// `--infer` is gone, and it is refused by name rather than ignored: a
    /// scaffold or a transcript that still types it asked for something this
    /// binary no longer distinguishes, and silence would read as agreement
    /// (carrick#1008). Delete this with the flag's last release (carrick#1011).
    #[test]
    fn the_removed_infer_flag_is_refused_by_name() {
        for command in ["index", "refresh"] {
            let error = parse(&args(&[command, "--infer"])).unwrap().unwrap_err();
            assert!(
                error.contains("`--infer` is gone"),
                "the flag is named as removed, not as unknown: {error}"
            );
            assert!(
                error.contains("carrick index"),
                "and the command that replaces it is named: {error}"
            );
            assert!(
                !error.contains("carrick refresh"),
                "and no first-run copy sends anyone to the pass that runs no \
                 model (cloud#832): {error}"
            );
        }
    }

    /// Every writing command accepts `--verbose`, because the line a rendered
    /// run closes on tells the reader to type it (carrick#1315).
    #[test]
    fn the_writing_commands_accept_the_log_level_flag() {
        for command in ["index", "refresh", "resume"] {
            for flag in ["--verbose", "-v"] {
                assert!(
                    parse(&args(&[command, flag])).unwrap().is_ok(),
                    "`carrick {command} {flag}` was refused"
                );
            }
        }
    }

    /// The flag the ruled first run needs, on the one command that can take
    /// minutes. `refresh` runs from a hook and has no shell to outlive, so it
    /// refuses the flag rather than accepting it and running in the foreground
    /// (carrick#992).
    #[test]
    fn a_scan_can_be_detached_from_the_shell_that_starts_it() {
        assert_eq!(
            parse(&args(&["index", "/w", "--detach"])).unwrap().unwrap(),
            LocalCommand::Index {
                workspace: Some(PathBuf::from("/w")),
                detach: true,
                dispatch: false,
                allow_unprepared: false,
            }
        );
        assert_eq!(
            parse(&args(&["index", "--detach"])).unwrap().unwrap(),
            LocalCommand::Index {
                workspace: None,
                detach: true,
                dispatch: false,
                allow_unprepared: false,
            }
        );
        assert_eq!(
            parse(&args(&["refresh", "--detach"])).unwrap(),
            Err("unknown option for `carrick refresh`: --detach".to_string())
        );
        assert_eq!(
            parse(&args(&["status", "--detach"])).unwrap(),
            Err("unknown option for `carrick status`: --detach".to_string())
        );
    }

    /// The builds that scan take the flag that lets the machine sleep, and
    /// the command each one parses to is the command it was without it: the
    /// flag is the process's, read by `main`. A command that scans nothing has
    /// nothing to turn off and refuses it (carrick#1889), `refresh` included
    /// since it reads the hosted index only (carrick#5321).
    #[test]
    fn the_builds_take_the_flag_that_lets_the_machine_sleep() {
        let off = crate::keep_awake::OFF_FLAG;
        for name in ["index", "resume"] {
            assert_eq!(
                parse(&args(&[name, off])).unwrap(),
                parse(&args(&[name])).unwrap(),
                "`carrick {name} {off}`"
            );
            assert!(parse(&args(&[name, off])).unwrap().is_ok());
        }
        for name in ["status", "derive", "refresh"] {
            assert_eq!(
                parse(&args(&[name, off])).unwrap(),
                Err(format!("unknown option for `carrick {name}`: {off}"))
            );
        }
        for name in ["check", "touch"] {
            assert_eq!(
                parse(&args(&[name, "src/a.ts", off])).unwrap(),
                Err(format!("unknown option for `carrick {name}`: {off}"))
            );
        }
    }

    /// A detached build is started with every flag that decides what it does,
    /// and the one that lets the machine sleep is among them: the build is the
    /// process that would hold, and a flag is not inherited (carrick#1889).
    #[test]
    fn a_detached_build_is_handed_the_flags_it_was_typed_with() {
        assert_eq!(detached_args(false, false, false), ["index"]);
        assert_eq!(
            detached_args(true, true, true),
            [
                "index",
                "--dispatch",
                crate::preflight::ALLOW_FLAG,
                crate::keep_awake::OFF_FLAG
            ]
        );
        assert_eq!(
            detached_args(false, false, true),
            ["index", crate::keep_awake::OFF_FLAG]
        );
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
                workspace: Some(PathBuf::from("/w"))
            }
        );
        for name in ["index", "status", "resume"] {
            assert_eq!(
                parse(&args(&[name, "--hosted-only"])).unwrap(),
                Err(format!(
                    "unknown option for `carrick {name}`: --hosted-only"
                ))
            );
        }
        assert_eq!(
            parse(&args(&["refresh"])).unwrap().unwrap(),
            LocalCommand::Refresh { workspace: None }
        );
        assert_eq!(
            parse(&args(&["refresh", "--workspace", "/w"]))
                .unwrap()
                .unwrap(),
            LocalCommand::Refresh {
                workspace: Some(PathBuf::from("/w"))
            }
        );
        assert_eq!(
            parse(&args(&["refresh", "--service", "api"])).unwrap(),
            Err("unknown option for `carrick refresh`: --service".to_string())
        );
        assert!(!HELP.contains("--hosted-only"));
    }

    /// The facts-only build the offline tests use is a hidden name, never in
    /// the list `--help` is held to (carrick#5321).
    #[test]
    fn the_local_index_build_is_hidden() {
        assert!(!LOCAL_COMMANDS.contains(&LOCAL_INDEX));
        assert_eq!(
            parse(&args(&[LOCAL_INDEX, "--workspace", "/w"]))
                .unwrap()
                .unwrap(),
            LocalCommand::LocalIndex {
                workspace: Some(PathBuf::from("/w"))
            }
        );
    }

    #[test]
    fn a_file_is_required_to_touch() {
        let error = parse(&args(&["touch"])).unwrap().unwrap_err();
        assert!(error.contains("needs a file path"), "{error}");
    }
}
