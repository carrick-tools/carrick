//! The compiler engine's build stamp (carrick#4133).
//!
//! The Node writer and the Rust checker must hash the same inputs to the same
//! value, a stale engine in a source checkout is refused, and an engine that
//! reached the scanner by the customer paths (`CARRICK_SIDECAR_DIR`, next to
//! the binary) is never refused. Needs `node` on PATH.

use carrick::engine_stamp::{self, EngineOrigin, StampVerdict};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// An engine folder as a checkout holds it: inputs, a test the stamp ignores,
/// and a build output and the bundle made from it, with no stamp yet.
fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    for (rel, body) in [
        ("package.json", "{\"name\":\"engine\"}\n"),
        ("package-lock.json", "{\"lockfileVersion\":3}\n"),
        ("tsconfig.json", "{}\n"),
        ("tsconfig.build.json", "{\"extends\":\"./tsconfig.json\"}\n"),
        ("src/index.ts", "export const a = 1;\n"),
        ("src/nested/deep.ts", "export const b = 2;\n"),
        ("src/zeta.ts", "export const c = 3;\n"),
        ("test/index.test.ts", "// ignored by the stamp\n"),
        ("dist/src/index.js", "// built\n"),
        ("dist/engine/dist/src/index.js", "// bundled\n"),
    ] {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    (dir, root)
}

/// The engine a checkout runs: the bundle.
fn entry(root: &Path) -> PathBuf {
    root.join("dist/engine/dist/src/index.js")
}

/// Run the build's stamp writer on `root` and copy the stamp into the bundle,
/// as `npm run build` does.
fn write_stamp(root: &Path) {
    write_unbundled_stamp(root);
    fs::copy(
        root.join("dist/src/engine-stamp.json"),
        root.join("dist/engine/dist/src/engine-stamp.json"),
    )
    .unwrap();
}

/// Run the stamp writer alone: the build the bundle is made from.
fn write_unbundled_stamp(root: &Path) {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/scripts/write-engine-stamp.mjs");
    let status = Command::new("node")
        .arg(script)
        .arg(root)
        .status()
        .expect("node must be on PATH");
    assert!(status.success(), "the stamp writer failed");
}

#[test]
fn node_writer_and_rust_checker_hash_the_same_inputs() {
    let (_dir, root) = fixture();
    write_stamp(&root);
    let written = engine_stamp::read_stamp(&entry(&root)).expect("the writer wrote a stamp");
    assert_eq!(written, engine_stamp::hash_inputs(&root).unwrap());
    assert_eq!(written.len(), 64);
}

#[test]
fn a_test_edit_keeps_the_stamp_and_a_source_edit_changes_it() {
    let (_dir, root) = fixture();
    let before = engine_stamp::hash_inputs(&root).unwrap();
    fs::write(root.join("test/index.test.ts"), "// edited\n").unwrap();
    assert_eq!(before, engine_stamp::hash_inputs(&root).unwrap());
    fs::write(root.join("src/zeta.ts"), "export const c = 4;\n").unwrap();
    assert_ne!(before, engine_stamp::hash_inputs(&root).unwrap());
}

#[test]
fn a_source_checkout_accepts_a_current_build_even_after_a_test_edit() {
    let (_dir, root) = fixture();
    write_stamp(&root);
    fs::write(root.join("test/index.test.ts"), "// edited\n").unwrap();
    assert!(matches!(
        engine_stamp::check(&entry(&root), EngineOrigin::SourceCheckout),
        StampVerdict::Ok { .. }
    ));
}

#[test]
fn a_source_checkout_refuses_a_build_older_than_its_sources() {
    let (_dir, root) = fixture();
    write_stamp(&root);
    fs::write(root.join("src/zeta.ts"), "export const c = 4;\n").unwrap();
    match engine_stamp::check(&entry(&root), EngineOrigin::SourceCheckout) {
        StampVerdict::Refuse(message) => {
            assert!(message.contains("npm run build"), "{message}");
            assert!(message.contains("CARRICK_SIDECAR_DIR"), "{message}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// The bundle is what runs, so its copy of the stamp is what is checked: a
/// build of current sources the bundle was not made again from is stale.
#[test]
fn a_source_checkout_refuses_a_bundle_made_before_its_sources() {
    let (_dir, root) = fixture();
    write_stamp(&root);
    fs::write(root.join("src/zeta.ts"), "export const c = 4;\n").unwrap();
    write_unbundled_stamp(&root);
    match engine_stamp::check(&entry(&root), EngineOrigin::SourceCheckout) {
        StampVerdict::Refuse(message) => assert!(message.contains("does not match"), "{message}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// A checkout runs the engine bundle the packages carry, not the build it is
/// made from, which still reads TypeScript 6 (L9-3).
#[test]
fn a_checkout_runs_the_engine_bundle() {
    if std::env::var_os("CARRICK_SIDECAR_DIR").is_some() {
        eprintln!("Skipping: CARRICK_SIDECAR_DIR names the engine");
        return;
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let bundle = manifest.join("src/sidecar/dist/engine/dist/src/index.js");
    if !bundle.exists() {
        assert!(
            std::env::var_os("CI").is_none(),
            "CI did not build the engine bundle"
        );
        eprintln!("Skipping: run `npm run build` in src/sidecar first");
        return;
    }
    let (found, origin) = engine_stamp::discover_sidecar_path().expect("an engine is found");
    assert_eq!(origin, EngineOrigin::SourceCheckout);
    assert_eq!(found, bundle);
    assert!(
        matches!(engine_stamp::check(&found, origin), StampVerdict::Ok { .. }),
        "the bundle's stamp does not match the sources: run `npm run build` in src/sidecar"
    );
}

#[test]
fn a_source_checkout_refuses_a_build_with_no_stamp() {
    let (_dir, root) = fixture();
    match engine_stamp::check(&entry(&root), EngineOrigin::SourceCheckout) {
        StampVerdict::Refuse(message) => {
            assert!(message.contains("no build stamp"), "{message}");
            assert!(message.contains("npm run build"), "{message}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_source_checkout_without_sources_beside_the_build_is_not_refused() {
    let (_dir, root) = fixture();
    write_stamp(&root);
    fs::remove_dir_all(root.join("src")).unwrap();
    assert!(matches!(
        engine_stamp::check(&entry(&root), EngineOrigin::SourceCheckout),
        StampVerdict::Ok { .. }
    ));
}

#[test]
fn the_customer_paths_never_refuse() {
    for origin in [EngineOrigin::EnvVar, EngineOrigin::NextToBinary] {
        // Sources that no longer match the stamp: still fine.
        let (_dir, root) = fixture();
        write_stamp(&root);
        fs::write(root.join("src/zeta.ts"), "export const c = 4;\n").unwrap();
        assert!(
            matches!(
                engine_stamp::check(&entry(&root), origin),
                StampVerdict::Ok { .. }
            ),
            "{origin:?} refused a stale stamp"
        );

        // No stamp at all: a warning, not a refusal.
        let (_dir, root) = fixture();
        match engine_stamp::check(&entry(&root), origin) {
            StampVerdict::Warn(message) => assert!(message.contains("no build stamp"), "{message}"),
            other => panic!("{origin:?}: expected a warning, got {other:?}"),
        }

        // No sources next to the build (an install): fine.
        let (_dir, root) = fixture();
        write_stamp(&root);
        fs::remove_dir_all(root.join("src")).unwrap();
        assert!(matches!(
            engine_stamp::check(&entry(&root), origin),
            StampVerdict::Ok { .. }
        ));
    }
}

/// The build stamp is a file the build writes into dist/src, which both
/// packagings copy whole.
#[test]
fn the_build_script_runs_the_stamp_writer() {
    let package =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sidecar/package.json"))
            .unwrap();
    assert!(package.contains("scripts/write-engine-stamp.mjs"));
}

/// Every Rust test runs the engine bundle (L9-3): no Rust file names the
/// build the bundle is made from as the engine to run. That build still
/// reads TypeScript 6, so a test that named it would pass on the wrong
/// compiler.
#[test]
fn no_rust_code_names_the_unbundled_engine() {
    // Reads two of the build's modules and TypeScript 6 as its answer key, and
    // runs no engine.
    let modules_not_engine = ["tests/module_resolution_parity_test.rs"];
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let unbundled = ["src/sidecar", "/dist/src"].concat();
    let names = [
        format!("\"{unbundled}/index.js\""),
        format!("\"{unbundled}/tsq-main.js\""),
        format!("\"{unbundled}\""),
        "(\"src/sidecar\")".to_string(),
    ];
    let mut found = Vec::new();
    let mut stack = vec![manifest.join("src"), manifest.join("tests")];
    while let Some(dir) = stack.pop() {
        if dir == manifest.join("src").join("sidecar") {
            continue;
        }
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && !modules_not_engine
                    .iter()
                    .any(|allowed| path.ends_with(allowed))
            {
                let text = fs::read_to_string(&path).unwrap();
                for (n, line) in text.lines().enumerate() {
                    if names.iter().any(|name| line.contains(name.as_str())) {
                        found.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
                    }
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "name the bundle (src/sidecar/dist/engine) instead:\n{}",
        found.join("\n")
    );
}
