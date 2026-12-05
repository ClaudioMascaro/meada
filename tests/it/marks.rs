//! The reach of the marks: every pair is in an export golden, and each place that calls
//! `Link::contest` has a golden named for it. Goldens alone count, so this runs with no network.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use meada_core::marks::Pair;
use serde_json::Value;

fn goldens() -> Vec<(String, Value)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut names: Vec<String> = (fs::read_dir(&dir).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".export.json"))
        .collect();
    names.sort();
    (names.into_iter())
        .map(|n| {
            let text = fs::read_to_string(dir.join(&n)).unwrap();
            let export = serde_json::from_str(&text).unwrap_or(Value::Null);
            (n, export)
        })
        .collect()
}

fn pairs(value: &Value, out: &mut BTreeSet<Pair>) {
    match value {
        Value::Object(map) => {
            for mark in map
                .get("marks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let (Some(origin), Some(variant)) =
                    (mark["origin"].as_str(), mark["variant"].as_str())
                else {
                    continue;
                };
                out.extend(Pair::of(origin, variant));
            }
            map.values().for_each(|v| pairs(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| pairs(v, out)),
        _ => {}
    }
}

#[test]
fn every_pair_is_in_an_export_golden() {
    let mut found = BTreeSet::new();
    for (_, export) in goldens() {
        pairs(&export, &mut found);
    }
    let missing: Vec<String> = (Pair::ALL.iter())
        .filter(|p| !found.contains(p))
        .map(|p| format!("{}/{}", p.origin(), p.variant()))
        .collect();
    assert!(missing.is_empty(), "no export golden holds: {missing:?}");
}

/// Each place that calls `Link::contest`, the golden that reaches it, and what its reason says
/// there: the golden holds a link at `ambiguous` of that kind whose reason has those words.
const CONTESTED: &[(&str, &str, &str, &str)] = &[
    ("match_routes", "chain-catalog", "http::", "providers fit"),
    ("settle", "http-iac.second-ingress", "http::", "Ingress"),
    (
        "collapse",
        "base-url.declared-and-compose",
        "http::",
        "Compose service",
    ),
    (
        "compare",
        "base-url.two-workloads",
        "http::",
        "Compose service",
    ),
    (
        "an image runner with no builder chosen",
        "patterns.image.open",
        "image::",
        "multiple literal runner names",
    ),
    (
        "an image with several builder repositories",
        "images.two-builders",
        "image::",
        "multiple builder repositories",
    ),
    (
        "a dependency several providers fit",
        "pkg-uv-sources",
        "package::",
        "providers fit",
    ),
    (
        "a computed coordinate",
        "swift-pkg-app",
        "package::",
        "computed dependency",
    ),
    (
        "an import with several targets",
        "pkg-shared",
        "package::",
        "; import main",
    ),
    (
        "a console script several packages declare",
        "ci-programs.workflows",
        "package::",
        "packages declare it",
    ),
];

#[test]
fn every_place_that_contests_a_link_has_a_golden() {
    let goldens: std::collections::BTreeMap<String, Value> = goldens().into_iter().collect();
    for (place, golden, kind, words) in CONTESTED {
        let export = &goldens[&format!("{golden}.export.json")];
        let reached = (export["links"].as_array().into_iter().flatten()).any(|l| {
            l["level"] == "ambiguous"
                && l["contract"].as_str().is_some_and(|c| c.starts_with(kind))
                && l["reason"].as_str().is_some_and(|r| r.contains(words))
        });
        assert!(
            reached,
            "{place}: {golden} holds no ambiguous {kind} link saying {words:?}"
        );
    }
}
