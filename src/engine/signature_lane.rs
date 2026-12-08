//! A service's signature inference, asked of a compiler process of its own
//! while the rest of its analysis goes on.
//!
//! Signature inference used to run on the service's own process, between the
//! protocol scans and the payload build, and the analysis waited for it. On a
//! large service it was the biggest single phase, and nothing ran beside it.
//! It needs no other phase's answer, and no other phase needs its answer
//! until the payload is written, so [`start`] asks the same slots, in the same
//! batches and the same order, of a fresh process started from the service's
//! recipe and scope, and [`Lane::join`] takes the answers back at the end of
//! the service's analysis.
//!
//! - The process is always a fresh one, whether it starts at once or has to
//!   wait for memory, so the same commit prints the same text on a busy
//!   machine and an idle one.
//! - It is admitted by the run's memory plan, reserving what the service's
//!   own process does (its heap cap and the overhead): the cap is already
//!   sized by the peak the service's previous generation stored. Its
//!   reservation is memory only; it is not another service in flight.
//! - It never falls back to the service's own process. A service that reaches
//!   its join with the process still waiting for memory is waiting for
//!   memory that only services in the same position could give back, so when
//!   every service in flight is in that position the process is admitted
//!   whatever the budget says ([`Ledger::try_take_beside`]).
//! - A death of the process loses the slots it had not answered, with
//!   today's warning, and is recorded as a type checker's memory death
//!   would be for the service. It never reaches the service's own process.

use crate::engine::service_workers::{Ledger, Plan, ServiceMemory};
use crate::services::type_sidecar::SidecarRecipe;
use crate::signature_pass::SignatureAsk;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tracing::{debug, warn};

/// How often a process waiting to be admitted asks again.
const ADMISSION_POLL: Duration = Duration::from_millis(25);

/// Where and under which plan the process is started.
pub(super) struct Placement {
    /// The service's own process's recipe: its script, deadline, scan root
    /// and heap cap.
    pub recipe: SidecarRecipe,
    /// The root and tsconfig the service's own process was scoped to.
    pub root: PathBuf,
    pub tsconfig: Option<String>,
    pub plan: Plan,
    pub ledger: &'static Ledger,
}

/// What the process answered, and what it cost.
pub(super) struct Answer {
    pub ask: SignatureAsk,
    /// The most memory the process held, in bytes, when it could be read.
    pub peak_bytes: Option<u64>,
}

struct Shared {
    /// The service's analysis has reached its join.
    at_join: AtomicBool,
    /// The service's analysis ended without joining: ask nothing more.
    cancelled: AtomicBool,
}

/// A started lane, to be joined once the service's analysis is done with
/// everything that does not read signatures.
pub(super) struct Lane {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<Answer>>,
}

/// Ask `ask`'s slots of a process of their own, on a thread of its own.
///
/// `None` when the thread could not be started: the slots are then unasked,
/// and the signatures keep what the source says of them.
pub(super) fn start(ask: SignatureAsk, placement: Placement) -> Option<Lane> {
    let shared = Arc::new(Shared {
        at_join: AtomicBool::new(false),
        cancelled: AtomicBool::new(false),
    });
    let carried = crate::current_service::Carried::capture();
    let own = Arc::clone(&shared);
    let thread = std::thread::Builder::new()
        .name("carrick-signatures".to_string())
        .spawn(move || carried.run(|| run(ask, &placement, &own)))
        .map_err(|e| warn!("Signature inference could not start a thread of its own: {e}"))
        .ok()?;
    Some(Lane {
        shared,
        thread: Some(thread),
    })
}

impl Lane {
    /// Wait for the answers: the service's analysis has nothing left to do
    /// without them. `None` when the thread died without one.
    pub(super) fn join(mut self) -> Option<Answer> {
        self.shared.at_join.store(true, Ordering::SeqCst);
        let thread = self.thread.take()?;
        thread
            .join()
            .map_err(|_| warn!("Signature inference ended without an answer"))
            .ok()
    }
}

impl Drop for Lane {
    /// A service that ends before it joins asks nothing more of the process:
    /// it finishes the batch it is in and stops.
    fn drop(&mut self) {
        self.shared.cancelled.store(true, Ordering::SeqCst);
    }
}

/// What a thread that holds a reservation gives back, whichever way it ends.
struct Held {
    ledger: &'static Ledger,
    reservation_mb: u64,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.ledger.give_back_beside(self.reservation_mb);
    }
}

/// The thread's work: wait to be admitted, start the process, ask it, and
/// return what it answered with the slots it did not.
fn run(mut ask: SignatureAsk, placement: &Placement, shared: &Shared) -> Answer {
    let slots = ask.slots();
    let reservation_mb = ServiceMemory::reservation_for_cap(placement.recipe.heap_cap_mb());
    let waited = Instant::now();
    if !admitted(placement, shared, reservation_mb) {
        return Answer {
            ask,
            peak_bytes: None,
        };
    }
    let _held = Held {
        ledger: placement.ledger,
        reservation_mb,
    };
    let admitted_after = waited.elapsed();
    let started = Instant::now();
    let process = match placement
        .recipe
        .spawn_scoped(&placement.root, placement.tsconfig.as_deref())
    {
        Ok(process) => process,
        Err(e) => {
            debug!("A process for signature inference did not start: {e}");
            return Answer {
                ask,
                peak_bytes: None,
            };
        }
    };
    ask.ask(&process, &shared.cancelled);
    let peak_bytes = process.peak_resident_bytes();
    debug!(
        "Signature process: {slots} slot(s) in {:.1}s (admitted after {:.1}s), peak {}, reserved \
         {reservation_mb} MB",
        started.elapsed().as_secs_f64(),
        admitted_after.as_secs_f64(),
        peak_bytes.map_or_else(
            || "unknown".to_string(),
            |bytes| format!("{} MB", bytes / (1024 * 1024))
        ),
    );
    Answer { ask, peak_bytes }
}

/// Wait until the run's plan admits a process reserving `reservation_mb`, or
/// the service's analysis ended without joining. Whether it was admitted.
fn admitted(placement: &Placement, shared: &Shared, reservation_mb: u64) -> bool {
    let ledger = placement.ledger;
    let mut blocked = false;
    let taken = loop {
        if shared.cancelled.load(Ordering::SeqCst) {
            break false;
        }
        // A service at its join with nothing to do but wait is the one case
        // the budget cannot be left to settle: see the module note.
        if shared.at_join.load(Ordering::SeqCst) && !blocked {
            ledger.set_blocked(true);
            blocked = true;
        }
        if ledger.try_take_beside(&placement.plan, reservation_mb) {
            break true;
        }
        std::thread::sleep(ADMISSION_POLL);
    };
    if blocked {
        ledger.set_blocked(false);
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::visitor::{FunctionArgument, FunctionDefinition, FunctionNodeType};
    use std::collections::HashMap;
    use std::path::Path;

    /// A stand-in sidecar: answers `init`, and every `infer` slot with a
    /// text made of its alias; logs each request with its process id. A
    /// `dies` file beside it ends the process on the first `infer` of a
    /// signature slot.
    fn stand_in(dir: &Path) -> PathBuf {
        let script = dir.join("sidecar.js");
        std::fs::write(
            &script,
            r#"
const fs = require('fs');
const path = require('path');
const log = (entry) => fs.appendFileSync(path.join(__dirname, 'log'), JSON.stringify({ pid: process.pid, ...entry }) + '\n');
const write = (frame) => process.stdout.write(JSON.stringify(frame) + '\n');
require('readline').createInterface({ input: process.stdin, terminal: false }).on('line', (line) => {
  const request = JSON.parse(line);
  const request_id = request.request_id;
  if (request.action === 'shutdown') process.exit(0);
  if (request.action === 'init') {
    log({ action: 'init', repo_root: request.repo_root });
    return write({ request_id, status: 'ready' });
  }
  if (request.action === 'infer') {
    const aliases = request.requests.map((r) => r.alias);
    log({ action: 'infer', aliases });
    if (fs.existsSync(path.join(__dirname, 'dies')) && String(aliases[0]).startsWith('__sig')) process.exit(1);
    return write({
      request_id,
      status: 'success',
      inferred_types: request.requests.map((r) => ({
        alias: r.alias,
        type_string: `{ id: string } | { n: number } /* ${r.alias} */`,
        is_explicit: false,
        source_location: { file_path: r.file_path, start_line: 1, end_line: 1 },
        infer_kind: r.infer_kind,
      })),
    });
  }
  write({ request_id, status: 'error', errors: ['not asked of the stand-in'] });
});
"#,
        )
        .unwrap();
        script
    }

    fn recipe_of(script: &Path) -> SidecarRecipe {
        let sidecar = crate::services::TypeSidecar::spawn(script).expect("spawn the stand-in");
        let recipe = sidecar.recipe();
        drop(sidecar);
        recipe
    }

    /// Three functions with an unannotated parameter and return each.
    fn definitions(repo: &Path) -> HashMap<String, FunctionDefinition> {
        ["alpha", "beta", "gamma"]
            .iter()
            .enumerate()
            .map(|(at, name)| {
                let def = FunctionDefinition {
                    name: name.to_string(),
                    file_path: repo.join("src").join(format!("{name}.ts")),
                    node_type: FunctionNodeType::Placeholder,
                    arguments: vec![FunctionArgument {
                        name: "input".to_string(),
                        type_ann: None,
                        type_string: None,
                        is_explicit: false,
                        is_optional: false,
                        has_default: false,
                        default_value: None,
                        is_rest: false,
                    }],
                    body_source: None,
                    is_exported: true,
                    line_number: 3 + at as u32,
                    end_line: 0,
                    intent: None,
                    calls: vec![],
                    tokens: vec![],
                    return_type: None,
                    return_is_explicit: false,
                    signature: None,
                    intent_input_hash: None,
                    dispatch_table: None,
                };
                (name.to_string(), def)
            })
            .collect()
    }

    fn log_of(dir: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(dir.join("log"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn leaked_ledger() -> &'static Ledger {
        Box::leak(Box::new(Ledger::new()))
    }

    #[test]
    fn signature_slots_are_asked_of_a_process_of_their_own() {
        let dir = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let recipe = recipe_of(&stand_in(dir.path()));
        // The service's own process, as a scan starts one.
        let service = super::super::ServiceSidecar::start(
            Some(&recipe),
            repo.path().to_str().unwrap(),
            &Config::default(),
            None,
            &Plan::alone(),
        );
        let own = service.ready().expect("the service's own process").pid();
        let mut defs = definitions(repo.path());
        crate::signature_pass::compose_function_signatures(&mut defs);
        let lane = service.ask_signatures(&Config::default(), repo.path().to_str().unwrap(), &defs);
        service.merge_signatures(lane, &mut defs);

        let log = log_of(dir.path());
        let asked: Vec<&serde_json::Value> = log
            .iter()
            .filter(|entry| entry["action"] == "infer")
            .collect();
        assert!(
            !asked.is_empty(),
            "the slots were asked of somebody: {log:?}"
        );
        for entry in &asked {
            assert_ne!(
                entry["pid"].as_u64().unwrap(),
                u64::from(own),
                "the service's own process was asked a signature slot: {log:?}"
            );
            // A fresh process, initialised to the service's scope first.
            let inits_of_it: Vec<_> = log
                .iter()
                .filter(|other| other["action"] == "init" && other["pid"] == entry["pid"])
                .collect();
            assert_eq!(inits_of_it.len(), 1, "{log:?}");
            assert_eq!(
                Path::new(inits_of_it[0]["repo_root"].as_str().unwrap()),
                std::fs::canonicalize(repo.path()).unwrap()
            );
        }
        // And what it answered is on the definitions, composed.
        for def in defs.values() {
            assert!(
                def.return_type
                    .as_deref()
                    .unwrap()
                    .starts_with("{ id: string }")
            );
            assert!(def.signature.as_deref().unwrap().contains("{ id: string }"));
        }
    }

    #[test]
    fn signature_text_is_the_same_beside_or_queued() {
        let repo = tempfile::tempdir().unwrap();

        // Admitted at once.
        let dir = tempfile::tempdir().unwrap();
        let recipe = recipe_of(&stand_in(dir.path()));
        let mut beside = definitions(repo.path());
        crate::signature_pass::compose_function_signatures(&mut beside);
        let ask = SignatureAsk::of(&beside, repo.path().to_str().unwrap()).unwrap();
        let lane = start(
            ask,
            Placement {
                recipe,
                root: repo.path().to_path_buf(),
                tsconfig: None,
                plan: Plan::alone(),
                ledger: leaked_ledger(),
            },
        )
        .unwrap();
        lane.join().unwrap().ask.merge_into(&mut beside);

        // Held until the service reaches its join: the budget is spent by
        // the one service in flight, so nothing is admitted before.
        let queued_dir = tempfile::tempdir().unwrap();
        let queued_recipe = recipe_of(&stand_in(queued_dir.path()));
        let ledger = leaked_ledger();
        ledger.hold_for_test(10_000);
        let held = ledger.reserved_mb();
        let mut queued = definitions(repo.path());
        crate::signature_pass::compose_function_signatures(&mut queued);
        let ask = SignatureAsk::of(&queued, repo.path().to_str().unwrap()).unwrap();
        let lane = start(
            ask,
            Placement {
                recipe: queued_recipe,
                root: repo.path().to_path_buf(),
                tsconfig: None,
                plan: Plan::with_budget_for_test(10_000),
                ledger,
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(
            log_of(queued_dir.path()).is_empty(),
            "no process was started while the budget was spent"
        );
        lane.join().unwrap().ask.merge_into(&mut queued);
        assert!(
            log_of(queued_dir.path())
                .iter()
                .any(|entry| entry["action"] == "infer"),
            "the process was admitted at the join and asked"
        );
        assert_eq!(ledger.reserved_mb(), held, "what it took was given back");

        for (name, def) in &beside {
            let other = &queued[name];
            assert_eq!(def.signature, other.signature, "{name}");
            assert_eq!(def.return_type, other.return_type, "{name}");
            assert_eq!(
                def.arguments[0].type_string, other.arguments[0].type_string,
                "{name}"
            );
        }
    }

    #[test]
    fn a_dead_signature_process_leaves_the_type_stage_alone() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("dies"), "").unwrap();
        let repo = tempfile::tempdir().unwrap();
        let recipe = recipe_of(&stand_in(dir.path()));
        let service = super::super::ServiceSidecar::start(
            Some(&recipe),
            repo.path().to_str().unwrap(),
            &Config::default(),
            None,
            &Plan::alone(),
        );
        let own = service.ready().expect("the service's own process");
        let mut defs = definitions(repo.path());
        crate::signature_pass::compose_function_signatures(&mut defs);
        let lane = service.ask_signatures(&Config::default(), repo.path().to_str().unwrap(), &defs);
        service.merge_signatures(lane, &mut defs);

        // The slots were lost: the signatures keep what the source says.
        for def in defs.values() {
            assert_eq!(def.return_type, None);
            assert_eq!(def.signature.as_deref(), Some("(input) => unknown"));
        }
        // The service's own process was never asked, and still answers.
        assert!(own.is_ready());
        let later = crate::services::type_sidecar::InferRequestItem {
            member: None,
            result: None,
            file_path: "later.ts".to_string(),
            line_number: 1,
            span_start: None,
            span_end: None,
            expression_text: None,
            expression_line: None,
            infer_kind: crate::services::type_sidecar::InferKind::SignatureReturn,
            alias: Some("later".to_string()),
            param_name: None,
            route_path: None,
            at_registration: false,
            result_unanswered: false,
            through_call: None,
            handler_lines: None,
        };
        assert!(own.infer_types(&[later], None).is_ok());
        let log = log_of(dir.path());
        assert!(
            log.iter()
                .filter(|entry| entry["action"] == "infer" && entry["pid"] == u64::from(own.pid()))
                .all(|entry| entry["aliases"] == serde_json::json!(["later"])),
            "{log:?}"
        );
    }

    #[test]
    fn a_service_with_nothing_unannotated_starts_no_process() {
        let repo = tempfile::tempdir().unwrap();
        let mut defs = definitions(repo.path());
        for def in defs.values_mut() {
            def.return_type = Some("string".to_string());
            def.arguments[0].type_string = Some("number".to_string());
        }
        assert!(SignatureAsk::of(&defs, repo.path().to_str().unwrap()).is_none());
    }
}
