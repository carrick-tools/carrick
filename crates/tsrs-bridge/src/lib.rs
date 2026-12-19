//! The bridge from the compiler engine to the tsrs crates.
//!
//! `engine` is the checker surface the sidecar's facade calls (one program
//! over the shadow, generation-tagged handles); the addon exports it to Node.

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc_safe::MiMalloc = mimalloc_safe::MiMalloc;

pub mod definitions;
pub mod engine;
pub mod implementations;

use std::sync::Arc;

use tsrs_ast::{Kind, Node};
use tsrs_checker::TypeFormatFlags;
use tsrs_compiler::{ProgramOptions, new_cached_fs_compiler_host, new_program};
use tsrs_core::P;
use tsrs_core::context::{CheckerLifetime, with_checker_lifetime};
use tsrs_tsoptions::ParseConfigHost;
use tsrs_vfs::FS;

/// The tsrs version every `tsrs_*` dependency is pinned to. The `=` pins in
/// `Cargo.toml` are the source of truth; `pin_matches_cargo_toml` fails when
/// this constant and the manifest drift apart.
pub const TSRS_VERSION: &str = "7.1.0-rc.3";

struct Host {
    fs: Arc<dyn FS>,
    cwd: String,
}

impl ParseConfigHost for Host {
    fn fs(&self) -> &dyn FS {
        &*self.fs
    }
    fn get_current_directory(&self) -> &str {
        &self.cwd
    }
}

fn first_of_kind(root: P<Node>, kind: Kind) -> Option<P<Node>> {
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let mut found = None;
        let mut kids = vec![];
        n.for_each_child(&mut |c: P<Node>| {
            if found.is_none() && c.kind() == kind {
                found = Some(c);
            }
            kids.push(c);
            false
        });
        if found.is_some() {
            return found;
        }
        // Depth first in source order: push in reverse so the first child pops first.
        stack.extend(kids.into_iter().rev());
    }
    None
}

/// Opens the project at `tsconfig_path` on the tsrs crates and returns the
/// checker's `typeToString` of the first variable declaration in `file`.
pub fn type_of_first_declaration(tsconfig_path: &str, file: &str) -> Result<String, String> {
    let cwd = std::path::Path::new(tsconfig_path)
        .parent()
        .and_then(|p| p.to_str())
        .ok_or("tsconfig path has no parent")?
        .to_string();
    let fs: Arc<dyn FS> = Arc::new(tsrs_vfs::bundled::wrap_fs(tsrs_vfs::osvfs::fs()));
    let host = Host {
        fs: fs.clone(),
        cwd: cwd.clone(),
    };
    let ctx = tsrs_compiler::Context::default();
    let (cfg, diags) = tsrs_tsoptions::get_parsed_command_line_of_config_file(
        tsconfig_path,
        None,
        None,
        &host,
        None,
    );
    let cfg = P::new(cfg.ok_or_else(|| format!("tsconfig: {} diagnostics", diags.len()))?);
    let compiler_host = new_cached_fs_compiler_host(
        &cwd,
        fs,
        &tsrs_vfs::bundled::default_lib_path(),
        None,
        None,
        None,
    );
    let program = new_program(&ctx, ProgramOptions::new(cfg, compiler_host))
        .map_err(|_| "program did not build".to_string())?;
    let ctx_api = with_checker_lifetime(&ctx, CheckerLifetime::API);
    let mut handle = program.get_type_checker(&ctx_api);
    let sf = program
        .get_source_file(file)
        .ok_or_else(|| format!("{file} is not in the program"))?;
    let decl =
        first_of_kind(sf.as_node(), Kind::VariableDeclaration).ok_or("no variable declaration")?;
    let checker = &mut handle;
    let ty = checker.get_type_at_location(decl.name().ok_or("declaration has no name")?);
    Ok(checker.type_to_string_ex_exported(ty, None, TypeFormatFlags::NoTruncation, None))
}

/// The version of this bridge's own build, reported next to the tsrs pin so a
/// loaded addon names exactly what it is.
pub const BRIDGE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the loaded addon says it is: `"<bridge version>+tsrs.<tsrs version>"`.
/// The one string the sidecar reports in its init response.
pub fn addon_version() -> String {
    format!("{BRIDGE_VERSION}+tsrs.{TSRS_VERSION}")
}

#[cfg(feature = "addon")]
mod addon {
    use std::cell::RefCell;

    use napi_derive::napi;
    use serde_json::{Value, json};

    use crate::engine::{Engine, Signal, guarded};

    thread_local! {
        // The sidecar calls from its one JS thread: one engine per process. Never dropped at thread exit:
        // tsrs's own thread-locals (its arenas) may already be gone then, and freeing a program without them
        // aborts the process. `close` drops it while they are alive; a process that exits without it lets
        // the operating system take the memory back. Boxed: a library loaded with dlopen gets a small static
        // TLS block on Linux x64, and the engine held inline (616 bytes) took the addon past it ("cannot
        // allocate memory in static TLS block", CI, 10 Dec).
        static ENGINE: std::mem::ManuallyDrop<RefCell<Option<Box<Engine>>>> =
            const { std::mem::ManuallyDrop::new(RefCell::new(None)) };
    }

    fn answer(r: Result<Value, Signal>) -> String {
        match r {
            Ok(v) => json!({ "ok": v }).to_string(),
            Err(Signal(s)) => json!({ "signal": s }).to_string(),
        }
    }

    /// The addon's identity (see [`super::addon_version`]).
    #[napi]
    pub fn version() -> String {
        super::addon_version()
    }

    /// Single-bit flag names and values of the flag enums the facade translates.
    #[napi]
    pub fn flag_table() -> String {
        crate::engine::flag_table().to_string()
    }

    /// Opens the shadow at `shadow_dir` (replacing any open engine): `{"ok": generation}` or `{"signal"}`.
    /// `libs` (JSON: file name -> text) is TypeScript 6's own default library, which the engine reads in place of
    /// a bundled file of the same name that differs from it in more than comments (`Engine::open`).
    #[napi]
    pub fn open(shadow_dir: String, libs: String) -> String {
        ENGINE.with(|e| {
            *e.borrow_mut() = None;
            answer(guarded(|| {
                let libs = serde_json::from_str(&libs).map_err(|_| Signal("arg:libs".into()))?;
                let eng = Engine::open(&shadow_dir, libs)?;
                let g = eng.generation();
                *e.borrow_mut() = Some(Box::new(eng));
                Ok(json!(g))
            }))
        })
    }

    /// A new generation with `overlay` (JSON: shadow path -> text) in place of those files.
    #[napi]
    pub fn rebuild(overlay: String) -> String {
        ENGINE.with(|e| {
            let mut e = e.borrow_mut();
            answer(guarded(|| {
                let eng = e.as_mut().ok_or_else(|| Signal("bridge_not_open".into()))?;
                let ov =
                    serde_json::from_str(&overlay).map_err(|_| Signal("arg:overlay".into()))?;
                eng.build(ov).map(|g| json!(g))
            }))
        })
    }

    /// One checker call: `method` with `args` (JSON list).
    #[napi]
    pub fn call(method: String, args: String) -> String {
        ENGINE.with(|e| {
            let mut e = e.borrow_mut();
            answer(guarded(|| {
                let eng = e.as_mut().ok_or_else(|| Signal("bridge_not_open".into()))?;
                let started = std::time::Instant::now();
                let a: Value =
                    serde_json::from_str(&args).map_err(|_| Signal("arg:json".into()))?;
                let out = eng.call_json(&method, &a);
                eng.note_wrapper_us(started.elapsed().as_micros() as u64);
                out
            }))
        })
    }

    /// The session's counters as JSON (see `Engine::stats_json`); `null` when no engine is open.
    #[napi]
    pub fn stats() -> String {
        ENGINE.with(|e| match e.borrow().as_ref() {
            Some(eng) => eng.stats_json().to_string(),
            None => "null".to_string(),
        })
    }

    /// Drops the engine and frees its program.
    #[napi]
    pub fn close() {
        ENGINE.with(|e| *e.borrow_mut() = None);
    }
}
