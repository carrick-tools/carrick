//! The compiler tools a model reads source with (`carrick __tsq <repo root>`):
//! go to definition, find references and the type at a quoted expression.
//!
//! One JSON request per stdin line, one JSON answer per stdout line, in order;
//! the process stays up until stdin closes. The answerer is the engine's own
//! project loader (`src/sidecar/src/tsq.ts`), so a name resolves here exactly
//! as it does when the engine reads a type. This command only starts it.

use std::path::Path;
use std::process::{Command, Stdio};

/// The internal command name.
pub const COMMAND: &str = "__tsq";

/// The engine's entry for these tools, beside the engine's own entry.
const ENTRY: &str = "tsq-main.js";

/// Run [`COMMAND`] with the arguments after it. Exit 2 for a usage error or
/// a missing engine, otherwise the engine's own exit code.
pub fn run(args: &[String], sidecar: Option<&Path>) -> i32 {
    let [root] = args else {
        crate::errln!("usage: carrick {COMMAND} <repo root>");
        return 2;
    };
    let Some(entry) = sidecar.and_then(Path::parent).map(|dir| dir.join(ENTRY)) else {
        crate::errln!("carrick {COMMAND}: the compiler engine was not found");
        return 2;
    };
    match Command::new("node")
        .arg(&entry)
        .arg(root)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            crate::errln!("carrick {COMMAND}: could not start the compiler engine: {e}");
            1
        }
    }
}
