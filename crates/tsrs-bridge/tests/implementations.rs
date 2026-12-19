//! The tsrs language service over the bridge's own program: go-to-implementation at a declaration's name.
//! The service takes the checker from the program's pool, whose lock is not reentrant, so each test runs under a
//! time limit: a hold the engine forgot to give up is a hang, and must read as a failure.

use std::collections::HashMap;
use std::fs;
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};
use tsrs_bridge::engine::Engine;

const PORT: &str = "export interface Port {\n  send(event: string): void;\n  send(event: string, body: unknown): void;\n}\n";
const CLASS: &str = "import type { Port } from './port';\nexport class HttpPort implements Port {\n  send(event: string, body?: unknown): void {}\n}\n";
const LITERAL: &str = "import type { Port } from './port';\nfunction send(event: string): void {}\nexport const viaShorthand: Port = { send };\nexport const viaArrow: Port = { send: () => {} };\n";

/// A shadow folder `w/` with `files`.
fn shadow(files: &[(&str, &str)]) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().canonicalize().unwrap().join("w");
    fs::create_dir_all(&w).unwrap();
    for (name, text) in files {
        fs::write(w.join(name), text).unwrap();
    }
    let names: Vec<_> = files.iter().map(|(name, _)| w.join(name)).collect();
    fs::write(
        w.join("tsconfig.json"),
        json!({
            "compilerOptions": { "strict": true, "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "lib": ["esnext"], "types": [], "noEmit": true },
            "files": names,
            "include": [],
        })
        .to_string(),
    )
    .unwrap();
    let w = w.to_str().unwrap().to_string();
    (dir, w)
}

fn within_a_minute(run: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            run();
            let _ = done.send(());
        })
        .unwrap();
    match finished.recv_timeout(Duration::from_secs(60)) {
        Err(mpsc::RecvTimeoutError::Timeout) => {
            panic!("no answer in 60 s: the checker's lock was held twice")
        }
        _ => {
            if let Err(panic) = thread.join() {
                std::panic::resume_unwind(panic);
            }
        }
    }
}

/// The `send` identifier at `nth` in `text`, as the facade sends a node (its full start is after the indent's newline).
fn node(path: &str, text: &str, word: &str, nth: usize) -> Value {
    let at = text.match_indices(word).nth(nth).unwrap().0;
    let full = text[..at].rfind(|c: char| !c.is_whitespace()).unwrap() + 1;
    json!({ "n": [path, full, at + word.len(), "Identifier"] })
}

/// Each answered node as `file:text it spans`, sorted.
fn places(found: &Value, texts: &HashMap<String, String>) -> Vec<String> {
    let mut out: Vec<String> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|loc| {
            let file = loc[0].as_str().unwrap();
            let name = file.rsplit('/').next().unwrap();
            let (start, end) = (
                loc[1].as_u64().unwrap() as usize,
                loc[2].as_u64().unwrap() as usize,
            );
            format!("{name}:{}", texts[name][start..end].trim())
        })
        .collect();
    out.sort();
    out
}

#[test]
fn names_each_implementation_of_an_interface_method_and_not_its_overloads() {
    within_a_minute(|| {
        let files = [
            ("port.ts", PORT),
            ("http.ts", CLASS),
            ("literal.ts", LITERAL),
        ];
        let texts = files
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect();
        let (dir, w) = shadow(&files);
        let mut e = Engine::open(dir.path().to_str().unwrap(), Default::default()).unwrap();
        let port = format!("{w}/port.ts");
        let name = node(&port, PORT, "send", 0);
        // A handle made before the call, and the checker, are still good after it.
        let before = e.call_json("getTypeAtLocation", &json!([name])).unwrap();
        let found = e.call_json("implementations", &json!([name])).unwrap();
        println!("{found}");
        assert_eq!(
            places(&found, &texts),
            ["http.ts:send", "literal.ts:send", "literal.ts:send"],
            "{found}"
        );
        let after = e.call_json("getTypeAtLocation", &json!([name])).unwrap();
        assert_eq!(before, after);
        // Asked again on a later generation, whose class no longer implements the port.
        e.build(HashMap::from([(
            format!("{w}/http.ts"),
            "export class HttpPort {}\n".to_string(),
        )]))
        .unwrap();
        let found = e.call_json("implementations", &json!([name])).unwrap();
        assert_eq!(
            places(&found, &texts),
            ["literal.ts:send", "literal.ts:send"],
            "{found}"
        );
    });
}
