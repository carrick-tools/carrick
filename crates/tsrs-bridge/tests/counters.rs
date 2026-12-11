//! The engine counts its own use for one session (T3 follow-up): bridge calls per method with their
//! microseconds, and how many handles of an older generation were made again. Counting changes no answer.

use std::collections::HashMap;
use std::fs;

use serde_json::{Value, json};
use tsrs_bridge::engine::Engine;

/// A shadow folder `w/` with two files; returns (folder, `a.ts` path).
fn shadow() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().canonicalize().unwrap().join("w");
    fs::create_dir_all(&w).unwrap();
    let files = json!([w.join("a.ts"), w.join("b.ts")]);
    fs::write(
        w.join("tsconfig.json"),
        json!({
            "compilerOptions": { "strict": true, "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "lib": ["esnext"], "types": [], "noEmit": true },
            "files": files,
            "include": [],
        })
        .to_string(),
    )
    .unwrap();
    fs::write(w.join("a.ts"), "export const x = 1;\n").unwrap();
    fs::write(w.join("b.ts"), "export const y = 'v';\n").unwrap();
    let a = w.join("a.ts").to_str().unwrap().to_string();
    (dir, a)
}

fn count_of(stats: &Value, method: &str) -> u64 {
    stats["methods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["m"] == method)
        .map_or(0, |r| r["count"].as_u64().unwrap())
}

#[test]
fn counts_each_call_by_method_and_splits_property_reads() {
    let (dir, a) = shadow();
    let mut e = Engine::open(dir.path().to_str().unwrap(), Default::default()).unwrap();
    let node = json!({ "n": [a, 12, 14, "Identifier"] });
    let t = e.call_json("getTypeAtLocation", &json!([node])).unwrap();
    e.call_json("getTypeAtLocation", &json!([node])).unwrap();
    e.call_json("@info", &json!([{ "h": t }])).unwrap();
    e.call_json("@prop", &json!([{ "h": t }, "symbol"]))
        .unwrap();
    let s = e.stats_json();
    assert_eq!(count_of(&s, "getTypeAtLocation"), 2, "{s}");
    assert_eq!(count_of(&s, "@info:T"), 1, "{s}");
    assert_eq!(count_of(&s, "@prop:symbol"), 1, "{s}");
    assert_eq!(s["calls"], 4, "{s}");
    // The first getTypeAtLocation made the literal's handle, the second got the same one back.
    assert_eq!(s["handles_new"], 1, "{s}");
    assert_eq!(s["handles_reused"], 1, "{s}");
    assert_eq!(s["reanchors"], 0, "{s}");
    assert_eq!(s["builds"], 1, "{s}");
}

#[test]
fn counts_a_handle_made_again_on_a_later_generation_and_a_failed_one() {
    let (dir, a) = shadow();
    let mut e = Engine::open(dir.path().to_str().unwrap(), Default::default()).unwrap();
    let node = json!({ "n": [a, 12, 14, "Identifier"] });
    let t = e.call_json("getTypeAtLocation", &json!([node])).unwrap();
    // A new generation where only b.ts changed: a.ts's handle is made again once, then answered from the table.
    let b = a.replace("a.ts", "b.ts");
    e.build(HashMap::from([(b, "export const y = 2;\n".to_string())]))
        .unwrap();
    e.call_json("@info", &json!([{ "h": t }])).unwrap();
    e.call_json("@info", &json!([{ "h": t }])).unwrap();
    let s = e.stats_json();
    assert_eq!(s["reanchors"], 1, "{s}");
    assert_eq!(s["reanchor_hits"], 1, "{s}");
    assert_eq!(s["reanchor_failed"], 0, "{s}");
    assert_eq!(s["builds"], 2, "{s}");
    // A generation where a.ts itself changed: the same handle cannot be made again.
    e.build(HashMap::from([(
        a,
        "export const x = 'changed';\n".to_string(),
    )]))
    .unwrap();
    assert!(e.call_json("@info", &json!([{ "h": t }])).is_err());
    assert_eq!(e.stats_json()["reanchor_failed"], 1);
}

#[test]
fn counting_does_not_change_an_answer() {
    let (dir, a) = shadow();
    let mut e = Engine::open(dir.path().to_str().unwrap(), Default::default()).unwrap();
    let node = json!({ "n": [a, 12, 14, "Identifier"] });
    let t = e.call_json("getTypeAtLocation", &json!([node])).unwrap();
    let first = e.call_json("@info", &json!([{ "h": t }])).unwrap();
    let _ = e.stats_json();
    let second = e.call_json("@info", &json!([{ "h": t }])).unwrap();
    assert_eq!(first, second);
    assert_eq!(first["k"], "T");
}

#[test]
fn keeps_recipes_for_the_generation_before_and_drops_older_ones() {
    let (dir, a) = shadow();
    let mut e = Engine::open(dir.path().to_str().unwrap(), Default::default()).unwrap();
    let node = json!({ "n": [a, 12, 14, "Identifier"] });
    let b = a.replace("a.ts", "b.ts");
    let first = e.call_json("getTypeAtLocation", &json!([node])).unwrap();
    let mut last = first.clone();
    for n in 0..6 {
        e.build(HashMap::from([(
            b.clone(),
            format!("export const y = {n};\n"),
        )]))
        .unwrap();
        last = e.call_json("getTypeAtLocation", &json!([node])).unwrap();
    }
    // One handle per generation: only the current and the one before keep a recipe.
    let s = e.stats_json();
    assert_eq!(s["recipes"], 2, "{s}");
    assert!(e.call_json("@info", &json!([{ "h": first }])).is_err());
    assert_eq!(
        e.call_json("@info", &json!([{ "h": last }])).unwrap()["k"],
        "T"
    );
}
