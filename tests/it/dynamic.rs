//! Functions that run without their name at the call: `(value) to start` under `used by:`, and
//! `; candidates:` at the call that runs them.

use std::fs;
use std::path::PathBuf;

use meada::engine::{Direction, Engine, Start};

use crate::common::{assert_golden, git};

const RUN: &str =
    "export function start(check: () => void, opts: any) {\n  check();\n  opts.done();\n}\n";
const CHECKS: &str =
    "export function alive() {}\nexport function ready() {}\nexport function done() {}\n";
const TABLE: &str = "import { alive, ready } from './checks';\n\nexport const handlers = { save: alive, load: ready };\nexport const others = { save: ready };\n";
const BOOT: &str = "import { start } from './run';\nimport { alive, done } from './checks';\n\nexport function boot() {\n  start(alive, { done });\n}\n";
const USE: &str = "import { handlers } from './table';\n\nexport function use(key: string) {\n  handlers['save']();\n  handlers.load();\n  handlers[key]();\n}\n";

fn repo(case: &str, more: &[(&str, &str)]) -> PathBuf {
    let repo = (PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(case)).join("shop");
    let _ = fs::remove_dir_all(repo.parent().unwrap());
    let base = [
        ("package.json", "{\"name\": \"shop\"}\n"),
        ("src/run.ts", RUN),
        ("src/checks.ts", CHECKS),
        ("src/table.ts", TABLE),
        ("src/boot.ts", BOOT),
        ("src/use.ts", USE),
    ];
    for (path, text) in base.iter().chain(more) {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    git(&repo, &["-c", "init.defaultBranch=main", "init", "-q"]);
    let origin = "https://example.com/acme/shop.git";
    git(&repo, &["remote", "add", "origin", origin]);
    repo
}

fn shop(case: &str, more: &[(&str, &str)]) -> Engine {
    Engine::open(&repo(case, more)).unwrap()
}

/// The rows of `section` for `symbol`, each after the repository.
fn rows(engine: &Engine, symbol: &str, section: &str) -> Vec<String> {
    let answer = engine.context(symbol, Some(20_000)).unwrap();
    (answer.lines().skip_while(|l| *l != section).skip(1))
        .map_while(|l| l.strip_prefix("example.com/acme/shop "))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_function_handed_over_says_to_whom_and_the_call_that_runs_it_lists_it() {
    let engine = shop("dynamic_handed", &[]);
    let answer = engine.context("alive", None).unwrap();
    assert_golden("dynamic.context-alive.txt", &answer);
    let used = rows(&engine, "alive", "used by:");
    assert_eq!(
        used,
        [
            "src/boot.ts:5 boot (value) to start",
            "src/table.ts:3 handlers (value)"
        ]
    );
    // What comes after `to` leads to the call.
    let answer = engine.context("start", None).unwrap();
    assert_golden("dynamic.context-start.txt", &answer);
    assert_eq!(
        rows(&engine, "start", "callees:"),
        [
            "src/run.ts:2 (unresolved) check; candidates: alive",
            "src/run.ts:3 (unresolved) opts.done; candidates: done",
        ]
    );
}

#[test]
fn a_written_key_names_its_function_and_a_key_in_a_variable_names_none() {
    let engine = shop("dynamic_key", &[]);
    assert_eq!(
        rows(&engine, "use", "callees:"),
        [
            "src/use.ts:4 (unresolved) (subscript_expression); candidates: alive",
            "src/use.ts:6 (unresolved) (subscript_expression)",
            "src/use.ts:5 (unresolved) handlers.load; candidates: ready",
        ]
    );
}

#[test]
fn two_recipients_in_one_function_and_one_at_the_top_level_have_a_row_each() {
    let more = [(
        "src/more.ts",
        "import { start } from './run';\nimport { ready } from './checks';\n\nfunction again(check: () => void) {\n  check();\n}\n\n\
         export function both() {\n  start(ready, {});\n  again(ready);\n}\n\nstart(ready, {});\n",
    )];
    let engine = shop("dynamic_two", &more);
    let used = rows(&engine, "ready", "used by:");
    let more: Vec<_> = (used.iter())
        .filter(|r| r.starts_with("src/more.ts") && r.contains(" to "))
        .collect();
    assert_eq!(
        more,
        [
            "src/more.ts:9 both (value) to start",
            "src/more.ts:10 both (value) to again",
            "src/more.ts:13 (top level) (value) to start",
        ]
    );
}

#[test]
fn another_position_a_reassigned_or_hidden_parameter_and_a_written_table_give_no_candidate() {
    let more = [
        (
            "src/no.ts",
            "import { alive, ready } from './checks';\nimport { others } from './table';\n\n\
             function second(a: any, check: any) {\n  check();\n}\nfunction moved(check: any) {\n  check = ready;\n  check();\n}\n\
             function hidden(check: any) {\n  const run = (check: any) => check();\n  run(1);\n}\n\
             function looped(check: any, all: any) {\n  for (const check of all) check();\n}\n\
             export function no() {\n  second(alive, 1);\n  moved(alive);\n  hidden(alive);\n  looped(alive, []);\n  others['save']();\n}\n",
        ),
        (
            "src/third.ts",
            "import { others } from './table';\nimport { done } from './checks';\n\nothers.save = done;\n",
        ),
    ];
    let engine = shop("dynamic_none", &more);
    for symbol in ["second", "moved", "hidden", "looped", "no"] {
        let rows = rows(&engine, symbol, "callees:");
        assert!(
            rows.iter().all(|r| !r.contains("candidates")),
            "{symbol}: {rows:?}"
        );
    }
}

#[test]
fn a_name_two_symbols_have_is_printed_with_its_path() {
    let more = [(
        "src/other.ts",
        "export function start() {}\nexport function alive() {}\n",
    )];
    let engine = shop("dynamic_names", &more);
    let used = rows(&engine, "src/checks.ts::alive", "used by:");
    assert!(
        used.contains(&"src/boot.ts:5 boot (value) to src/run.ts::start".to_string()),
        "{used:?}"
    );
    let calls = rows(&engine, "src/run.ts::start", "callees:");
    assert_eq!(
        calls[0],
        "src/run.ts:2 (unresolved) check; candidates: src/checks.ts::alive"
    );
}

#[test]
fn more_candidates_than_twenty_are_counted_and_a_larger_budget_lists_them() {
    let names: Vec<String> = (0..25).map(|i| format!("made{i:02}")).collect();
    let made: String = names
        .iter()
        .map(|n| format!("export function {n}() {{}}\n"))
        .collect();
    let calls: String = names
        .iter()
        .map(|n| format!("start({n}, {{}});\n"))
        .collect();
    let text = format!("import {{ start }} from './run';\n{made}{calls}");
    let engine = shop("dynamic_many", &[("src/many.ts", &text)]);
    let answer = engine.context("start", None).unwrap();
    assert!(answer.contains("made18, +6 more\n"), "{answer}");
    let answer = engine.context("start", Some(20_000)).unwrap();
    assert!(
        answer.contains("made24\n") && !answer.contains(" more\n"),
        "{answer}"
    );
}

fn chain(engine: &Engine, from: &str, direction: Direction) -> Vec<String> {
    let answer = engine
        .trace(Start::From(from), direction, Some(20_000))
        .unwrap();
    (answer.lines())
        .map(|l| l.replace("example.com/acme/shop ", ""))
        .collect()
}

#[test]
fn trace_down_ends_a_branch_at_a_dynamic_call_and_does_not_count_it_as_a_hop() {
    let engine = shop("dynamic_trace", &[]);
    let answer = engine
        .trace(Start::From("boot"), Direction::Down, None)
        .unwrap();
    assert_golden("dynamic.trace-boot.txt", &answer);
    let rows = chain(&engine, "boot", Direction::Down);
    assert_eq!(
        rows[2..4],
        [
            "    src/run.ts:2 (unresolved) check; candidates: alive",
            "    src/run.ts:3 (unresolved) opts.done; candidates: done",
        ]
    );
    assert!(rows[4].starts_with("chain: exact · 0 hops"), "{rows:#?}");
}

#[test]
fn a_holder_that_calls_and_hands_over_the_same_function_shows_its_call_in_trace() {
    let more = [(
        "src/both.ts",
        "import { start } from './run';\nimport { ready } from './checks';\n\n\
         export function both() {\n  start(ready, {});\n  ready();\n}\n",
    )];
    let engine = shop("dynamic_trace_up", &more);
    let rows = chain(&engine, "ready", Direction::Up);
    let both: Vec<_> = rows.iter().filter(|r| r.contains(" both")).collect();
    assert_eq!(both, ["  src/both.ts:6 both"], "{rows:#?}");
}

const RUST_RUN: &str = "pub struct Hooks {\n    pub done: fn() -> u8,\n}\n\n\
    pub fn start(check: fn() -> u8, hooks: Hooks) -> u8 {\n    check() + (hooks.done)()\n}\n\n\
    pub struct Runner;\n\nimpl Runner {\n    pub fn each(&self, act: impl Fn() -> u8) -> u8 {\n        act()\n    }\n}\n";
const RUST_CHECKS: &str = "pub fn alive() -> u8 {\n    1\n}\n\npub fn done() -> u8 {\n    2\n}\n\n\
    pub struct Cart;\n\nimpl Cart {\n    pub fn total() -> u8 {\n        3\n    }\n}\n";

fn rust(case: &str, boot: &str) -> Engine {
    let repo = repo(case, &[]);
    fs::remove_dir_all(repo.join("src")).unwrap();
    fs::remove_file(repo.join("package.json")).unwrap();
    let files = [
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
        ),
        (
            "src/lib.rs",
            "pub mod boot;\npub mod checks;\npub mod run;\n",
        ),
        ("src/run.rs", RUST_RUN),
        ("src/checks.rs", RUST_CHECKS),
        ("src/boot.rs", boot),
    ];
    for (path, text) in files {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    Engine::open(&repo).unwrap()
}

#[test]
fn a_rust_function_handed_over_is_listed_by_position_field_and_past_the_receiver() {
    let engine = rust(
        "dynamic_rust",
        "use crate::checks::{self, Cart, alive};\nuse crate::run::{Hooks, Runner, start};\n\n\
         pub fn boot(r: Runner) -> u8 {\n    start(alive, Hooks { done: checks::done });\n    \
         r.each(alive);\n    Runner::each(&r, Cart::total)\n}\n",
    );
    assert_eq!(
        rows(&engine, "alive", "used by:"),
        [
            "src/boot.rs:5 boot (value) to start",
            "src/boot.rs:6 boot (value) to Runner.each"
        ]
    );
    assert_eq!(
        rows(&engine, "Cart.total", "used by:"),
        ["src/boot.rs:7 boot (value) to Runner.each"]
    );
    let calls = rows(&engine, "start", "callees:");
    assert!(
        calls.contains(&"src/run.rs:6 (unresolved) check; candidates: alive".to_string()),
        "{calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("src/run.rs:6 ") && c.ends_with("; candidates: done")),
        "{calls:?}"
    );
    assert_eq!(
        rows(&engine, "Runner.each", "callees:"),
        ["src/run.rs:13 (unresolved) act; candidates: Cart.total, alive"]
    );
}

#[test]
fn a_rust_local_a_hidden_parameter_and_a_type_are_no_functions_handed_over() {
    let engine = rust(
        "dynamic_rust_none",
        "use crate::checks::{Cart, alive};\n\npub fn hidden(check: fn() -> u8) -> u8 {\n    \
         let check = || check();\n    check()\n}\n\npub fn moved(mut check: fn() -> u8) -> u8 {\n    check = other;\n    check()\n}\n\n\
         pub fn local(before: bool) -> u8 {\n    if let Some(alive) = made(alive) { return hidden(alive); }\n    \
         let done = || 9;\n    moved(done)\n}\n\n\
         pub fn kept() -> Vec<fn() -> u8> {\n    vec![];\n    let all = [alive as fn() -> u8];\n    let _ = Cart;\n    hidden(alive);\n    moved(alive);\n    all.to_vec()\n}\n",
    );
    // The name in the condition of an `if let` is still the function's.
    assert_eq!(
        rows(&engine, "alive", "used by:"),
        [
            "src/boot.rs:14 local (value)",
            "src/boot.rs:21 kept (value)",
            "src/boot.rs:23 kept (value) to hidden",
            "src/boot.rs:24 kept (value) to moved",
        ]
    );
    for symbol in ["Cart", "done"] {
        assert!(rows(&engine, symbol, "used by:").is_empty(), "{symbol}");
    }
    // The closure runs the parameter, and after its `let` the name is the closure's.
    let calls = rows(&engine, "hidden", "callees:");
    let told: Vec<_> = calls.iter().filter(|c| c.contains("candidates")).collect();
    assert_eq!(
        told,
        ["src/boot.rs:4 (unresolved) check; candidates: alive"]
    );
    let calls = rows(&engine, "moved", "callees:");
    assert!(calls.iter().all(|c| !c.contains("candidates")), "{calls:?}");
}

#[test]
fn the_export_lists_both_sides_sorted_and_leaves_them_out_when_there_is_none() {
    let shop = repo("dynamic_export", &[]);
    let export = |repo: &std::path::Path| -> serde_json::Value {
        serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap()
    };
    let all = export(&shop);
    let id = |name: &str| format!("example.com/acme/shop::src/{name}");
    let handed: Vec<_> = (all["handed"].as_array().unwrap().iter())
        .map(|h| {
            ["recipient", "slot", "function", "path"].map(|f| h[f].as_str().unwrap().to_string())
        })
        .collect();
    let row = |to: &str, slot: &str, function: &str, path: &str| {
        [id(to), slot.to_string(), id(function), path.to_string()]
    };
    assert_eq!(
        handed,
        [
            row("run.ts::start", "0", "checks.ts::alive", "src/boot.ts"),
            row("run.ts::start", "1.done", "checks.ts::done", "src/boot.ts"),
            row(
                "table.ts::handlers",
                "load",
                "checks.ts::ready",
                "src/table.ts"
            ),
            row(
                "table.ts::handlers",
                "save",
                "checks.ts::alive",
                "src/table.ts"
            ),
            row(
                "table.ts::others",
                "save",
                "checks.ts::ready",
                "src/table.ts"
            ),
        ]
    );
    assert_eq!(
        all["invoked"].as_array().unwrap().len(),
        4,
        "{:#}",
        all["invoked"]
    );
    // The candidates of a call are the symbols its own name may reach, and none of these.
    let calls = all["calls"].as_array().unwrap();
    assert!(
        calls.iter().all(|c| c.get("candidates").is_none()),
        "{calls:#?}"
    );
    fs::remove_dir_all(shop.join("src")).unwrap();
    fs::create_dir_all(shop.join("src")).unwrap();
    fs::write(shop.join("src/run.ts"), RUN).unwrap();
    let none = export(&shop);
    assert!(none.get("handed").is_none() && none.get("invoked").is_none());
}

#[test]
fn a_thousand_functions_and_a_thousand_calls_of_one_slot_are_not_multiplied() {
    let n = 1000;
    let made: String = (0..n)
        .map(|i| format!("export function made{i}() {{}}\n"))
        .collect();
    let give: String = (0..n).map(|i| format!("run(made{i});\n")).collect();
    let calls = "  check();\n".repeat(n);
    let text = format!("{made}export function run(check: () => void) {{\n{calls}}}\n{give}");
    let engine = shop("dynamic_product", &[("src/many.ts", &text)]);
    engine.context("run", None).unwrap();
    let began = std::time::Instant::now();
    let answer = engine.context("run", Some(50_000)).unwrap();
    assert!(
        answer.contains(", +500 more\n"),
        "{}",
        &answer[answer.len() - 500..]
    );
    assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
}
