//! $0 dry list for the minified-file rule (carrick#5167): every path under
//! `CARRICK_DRY_LIST_ROOT` the rule drops from a root-service walk, one per
//! line, with the count the walk reports. Ignored by default; run it by hand
//! against a tree, never in CI:
//! `CARRICK_DRY_LIST_ROOT=<dir> cargo test --test minified_dry_list -- --ignored --nocapture`

use carrick::file_finder::{is_minified, is_test_source, source_files_below, walk_service_quietly};
use std::path::Path;

#[test]
#[ignore]
fn list_the_minified_files_the_walk_leaves_out() {
    let root = std::env::var("CARRICK_DRY_LIST_ROOT").expect("CARRICK_DRY_LIST_ROOT");
    let ignores = carrick::packages::MANIFEST_SKIP_DIRS;
    let service = carrick::config::Config::default();
    let walk = walk_service_quietly(&root, &service, &ignores);
    let read: std::collections::HashSet<_> = walk.files.iter().collect();
    let mut dropped: Vec<_> = source_files_below(Path::new(&root), &ignores)
        .into_iter()
        .filter(|path| is_minified(path) && !is_test_source(path, Path::new(&root)))
        .collect();
    dropped.sort();
    for path in &dropped {
        assert!(!read.contains(path), "{} was read", path.display());
        println!(
            "DROPPED {}",
            path.strip_prefix(&root).unwrap_or(path).display()
        );
    }
    println!("DROPPED_COUNT {}", dropped.len());
    println!("WALK_MINIFIED {}", walk.minified);
    println!("WALK_READ {}", walk.files.len());
}
