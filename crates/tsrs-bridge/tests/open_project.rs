//! T1 (READY-tsrs-infer): the pinned tsrs crates open a two-file project and
//! print the type of one declaration.

use std::fs;

#[test]
fn prints_the_type_of_a_declaration_across_two_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"strict":true,"target":"es2022","module":"esnext","moduleResolution":"bundler","noEmit":true},"files":["a.ts","b.ts"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("a.ts"),
        "export interface Pet { name: string; legs: number }\n",
    )
    .unwrap();
    fs::write(
        root.join("b.ts"),
        "import type { Pet } from './a';\nexport const pets: Pet[] = [];\n",
    )
    .unwrap();
    let cfg = root.join("tsconfig.json");
    let text = tsrs_bridge::type_of_first_declaration(
        cfg.to_str().unwrap(),
        root.join("b.ts").to_str().unwrap(),
    )
    .unwrap();
    assert_eq!(text, "Pet[]");
}

/// The `=` pins in Cargo.toml and the constant must agree, and every tsrs
/// crate must carry the `=` (delete-check: drop one and this fails).
#[test]
fn pin_matches_cargo_toml() {
    let manifest = include_str!("../Cargo.toml");
    let want = format!("\"={}\"", tsrs_bridge::TSRS_VERSION);
    // The `[patch.crates-io]` table points `tsrs_checker` at the vendored copy (T4): that copy's own version is
    // checked below, and the dependency lines before the table carry the pins.
    let lines: Vec<&str> = manifest
        .split("[patch.crates-io]")
        .next()
        .unwrap()
        .lines()
        .filter(|l| l.trim_start().starts_with("tsrs_"))
        .collect();
    assert!(
        lines.len() >= 7,
        "expected the tsrs crates, found {}",
        lines.len()
    );
    for l in lines {
        assert!(
            l.contains(&want),
            "tsrs dependency is not pinned with `=`: {l}"
        );
    }
    // The patched crate is the pinned version's source plus T4's diff, so its version is the pin's.
    let vendored = include_str!("../patches/tsrs_checker/Cargo.toml");
    assert!(
        vendored.contains(&format!("version = \"{}\"", tsrs_bridge::TSRS_VERSION)),
        "patches/tsrs_checker is not the pinned version"
    );
}

#[test]
fn the_addon_names_its_bridge_and_its_pin() {
    assert_eq!(
        tsrs_bridge::addon_version(),
        format!("0.0.0+tsrs.{}", tsrs_bridge::TSRS_VERSION)
    );
}
