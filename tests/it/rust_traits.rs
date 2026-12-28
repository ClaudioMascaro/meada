//! The level of a link to a method of a trait that takes a type: `impl From<()> for Body` is one of the
//! impls `Body::from` may run, and a macro may write the others.

use std::fs;
use std::path::Path;

use meada::engine::Engine;

use crate::common::git;

const BODY: &str = "pub struct Body;\n\n\
    impl From<()> for Body {\n    fn from(_: ()) -> Self {\n        Body\n    }\n}\n\n\
    macro_rules! from {\n    ($ty:ty) => {\n        impl From<$ty> for Body {\n            fn from(_: $ty) -> Self {\n                Body\n            }\n        }\n    };\n}\n\
    from!(&'static str);\n\n\
    impl Body {\n    pub fn size(&self) -> usize {\n        0\n    }\n}\n\n\
    pub trait Read<'a> {\n    fn read(&self, from: &'a str) -> usize;\n}\n\
    impl<'a> Read<'a> for Body {\n    fn read(&self, _: &'a str) -> usize {\n        1\n    }\n}\n\n\
    pub trait Take<S> {\n    fn take(state: S) -> Body;\n}\n\
    impl<S> Take<S> for Body {\n    fn take(_: S) -> Body {\n        Body\n    }\n}\n\n\
    impl Default for Body {\n    fn default() -> Self {\n        Body\n    }\n}\n";

fn engine(case: &str, uses: &str) -> Engine {
    let repo = Path::new(env!("CARGO_TARGET_TMPDIR")).join(case);
    let _ = fs::remove_dir_all(&repo);
    fs::create_dir_all(repo.join("src")).unwrap();
    let files = [
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
        ),
        ("src/lib.rs", "pub mod body;\npub mod uses;\n"),
        ("src/body.rs", BODY),
        ("src/uses.rs", uses),
    ];
    for (path, text) in files {
        fs::write(repo.join(path), text).unwrap();
    }
    git(&repo, &["-c", "init.defaultBranch=main", "init", "-q"]);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://example.com/acme/shop.git",
        ],
    );
    Engine::open(&repo).unwrap()
}

fn calls(engine: &Engine) -> Vec<(String, String, String)> {
    let export = engine.export().unwrap();
    let export: serde_json::Value = serde_json::from_str(&export).unwrap();
    let last = |id: &serde_json::Value| {
        id.as_str()
            .unwrap_or("")
            .rsplit("::")
            .next()
            .unwrap()
            .to_string()
    };
    (export["calls"].as_array().unwrap().iter())
        .filter(|c| c["span"]["path"] == "src/uses.rs")
        .map(|c| {
            (
                last(&c["id"]),
                last(&c["target"]),
                c["level"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[test]
fn one_impl_of_a_trait_that_takes_a_type_is_inferred_and_keeps_the_type_of_its_result() {
    let engine = engine(
        "rust_trait_type",
        "use crate::body::Body;\n\npub fn made() -> usize {\n    let body = Body::from(\"a\");\n    \
         body.size() + Body::from(\"b\").size()\n}\n\npub fn each(all: Vec<&'static str>) -> Vec<Body> {\n    \
         all.into_iter().map(Body::from).collect()\n}\n",
    );
    let found = calls(&engine);
    let level = |target: &str| -> Vec<&str> {
        let to = found.iter().filter(|(_, t, _)| t == target);
        to.map(|(_, _, level)| level.as_str()).collect()
    };
    assert_eq!(
        level("Body.From.from"),
        ["inferred", "inferred", "inferred"],
        "{found:?}"
    );
    assert_eq!(level("Body.size"), ["exact", "exact"], "{found:?}");
    let answer = engine.context("Body.From.from", None).unwrap();
    let row = "src/uses.rs:4 made [inferred: one of several methods named from]";
    assert!(answer.contains(row), "{answer}");
}

#[test]
fn a_trait_that_takes_no_type_or_only_what_its_impl_leaves_open_stays_exact() {
    let engine = engine(
        "rust_trait_open",
        "use crate::body::{Body, Read, Take};\n\npub fn made(body: Body) -> usize {\n    \
         Body::default();\n    Body::take(1);\n    body.read(\"a\")\n}\n",
    );
    let found = calls(&engine);
    for target in ["Body.Default.default", "Body.Take.take", "Body.Read.read"] {
        let to = found.iter().find(|(_, t, _)| t == target);
        assert_eq!(
            to.map(|(_, _, level)| level.as_str()),
            Some("exact"),
            "{target}: {found:?}"
        );
    }
}
