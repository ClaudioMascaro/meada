//! What `context` says of the code that no graph holds: `unread code:` and its part of `leads:`.

use std::fs;
use std::path::PathBuf;

use meada::engine::Engine;

use crate::common::{assert_golden, git};

const RUST: [(&str, &str); 2] = [
    (
        "Cargo.toml",
        "[package]\nname = \"shop\"\nversion = \"1.0.0\"\nedition = \"2024\"\n[features]\nextra = []\n",
    ),
    ("src/lib.rs", "pub mod cart;\npub mod calls;\n"),
];
const CART: &str = "pub struct Cart;\n\nimpl Cart {\n    pub fn new() -> Cart {\n        Cart\n    }\n    \
                    pub fn total(&self) -> u8 {\n        1\n    }\n}\n\npub fn all() -> u8 {\n    2\n}\n";

fn repo(case: &str, files: &[(&str, &str)]) -> PathBuf {
    let repo = (PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(case)).join("shop");
    let _ = fs::remove_dir_all(repo.parent().unwrap());
    for (path, text) in files {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    git(&repo, &["-c", "init.defaultBranch=main", "init", "-q"]);
    let origin = "https://example.com/acme/shop.git";
    git(&repo, &["remote", "add", "origin", origin]);
    repo
}

/// A crate with `Cart` and `all` in `src/cart.rs`, `calls` in `src/calls.rs` and the files of `more`.
fn shop(case: &str, calls: &str, more: &[(&str, &str)]) -> Engine {
    let mut files = RUST.to_vec();
    files.extend([("src/cart.rs", CART), ("src/calls.rs", calls)]);
    files.extend(more);
    Engine::open(&repo(case, &files)).unwrap()
}

/// The words of `leads:` and the rows of `unread code:`, each after the repository.
fn unread(engine: &Engine, symbol: &str) -> (String, Vec<String>) {
    let answer = engine.context(symbol, Some(20_000)).unwrap();
    let leads = answer.lines().find_map(|l| l.strip_prefix("leads: "));
    let rows = (answer.lines().skip_while(|l| *l != "unread code:").skip(1))
        .map_while(|l| l.strip_prefix("example.com/acme/shop "));
    (
        leads.unwrap_or_default().to_string(),
        rows.map(str::to_string).collect(),
    )
}

#[test]
fn a_call_in_a_macro_has_a_row_with_its_line_its_function_and_its_form() {
    let calls = "use crate::cart;\n\npub fn list() -> Vec<u8> {\n    vec![1, cart::all()]\n}\n";
    let (leads, rows) = unread(&shop("unread_macro", calls, &[]), "all");
    assert_eq!(leads, "none in the graph; 1 in unread code");
    assert_eq!(rows, ["src/calls.rs:4 list (macro: cart::all)"]);
}

#[test]
fn a_name_in_a_comment_a_string_or_another_function_is_no_place() {
    let calls = "pub fn list() -> String {\n    // vec![all()]\n    format!(\"all() {}\", 1 /* all() */)\n}\n\
                 pub fn near() -> Vec<u8> {\n    let all = || 3;\n    vec![all()]\n}\n\
                 pub fn far(c: &Vec<u8>) -> Vec<bool> {\n    vec![c.iter().all(|x| *x > 1)]\n}\n";
    let more = [(
        "tests/own.rs",
        "fn by(all: fn() -> u8) {\n    all();\n}\n\nfn all() -> u8 {\n    3\n}\n\n#[test]\nfn own() {\n    assert_eq!(all(), 3);\n}\n",
    )];
    let (leads, rows) = unread(&shop("unread_other", calls, &more), "all");
    assert_eq!(leads, "none in the graph; none in unread code");
    assert!(rows.is_empty(), "{rows:?}");
}

#[test]
fn a_method_is_told_from_one_of_another_type() {
    let calls = "use crate::cart::Cart;\n\npub fn list() -> Vec<u8> {\n    \
                 println!(\"{:?}\", (Vec::<u8>::new(), String::new()));\n    \
                 vec![Cart::new().total()]\n}\n";
    let engine = shop("unread_method", calls, &[]);
    let (_, rows) = unread(&engine, "Cart.new");
    assert_eq!(rows, ["src/calls.rs:5 list (macro: Cart::new)"]);
    let (_, rows) = unread(&engine, "Cart.total");
    assert_eq!(rows, ["src/calls.rs:5 list (macro: .total)"]);
}

#[test]
fn code_left_out_of_the_build_an_attribute_and_a_file_outside_the_graph_have_rows() {
    let calls = "use crate::cart::all;\n\n#[cfg(feature = \"extra\")]\npub fn extra() -> u8 {\n    all()\n}\n\n\
                 pub struct Conf {\n    #[serde(default = \"crate::cart::all\")]\n    pub a: u8,\n}\n\n\
                 pub fn group() -> u8 {\n    (all)()\n}\n";
    let more = [(
        "tests/it.rs",
        "use shop::cart::all;\n\n#[test]\nfn it_is_two() {\n    let two = all();\n}\n",
    )];
    let (leads, rows) = unread(&shop("unread_kinds", calls, &more), "all");
    assert_eq!(leads, "none in the graph; 4 in unread code");
    assert_eq!(
        rows,
        [
            "src/calls.rs:5 (top level) (cfg: all)",
            "src/calls.rs:9 Conf (attribute: cart::all)",
            "src/calls.rs:14 group (callee: all)",
            "tests/it.rs:5 it_is_two (outside the graph: all)",
        ]
    );
}

#[test]
fn beside_a_linked_caller_only_a_place_that_names_the_symbol_has_a_row() {
    let calls = "use crate::cart::{all, Cart};\n\npub fn direct(c: Cart) -> u8 {\n    \
                 let made: Cart = Cart::new();\n    all() + made.total()\n}\n\n\
                 pub fn list(c: Cart) -> Vec<u8> {\n    vec![all(), c.total(), Cart::total(&c)]\n}\n\n\
                 pub struct Conf {\n    #[serde(default = \"all\")]\n    pub a: u8,\n}\n";
    let engine = shop("unread_called", calls, &[]);
    let (leads, rows) = unread(&engine, "all");
    assert_eq!(leads, "2 in unread code");
    assert_eq!(
        rows,
        [
            "src/calls.rs:9 list (macro: all)",
            "src/calls.rs:13 Conf (attribute: all)",
        ]
    );
    let (leads, rows) = unread(&engine, "Cart.total");
    assert_eq!(leads, "2 in unread code");
    assert_eq!(rows, ["src/calls.rs:9 list (macro: Cart::total)"]);
}

#[test]
fn more_than_fifty_places_have_a_line_per_file_and_go_first_when_the_budget_cuts() {
    let calls = format!(
        "use crate::cart::all;\n\npub fn list() -> Vec<u8> {{\n    vec![{}]\n}}\n",
        "all(), ".repeat(51)
    );
    let more = [(
        "tests/it.rs",
        "use shop::cart::all;\n\n#[test]\nfn it_is_two() {\n    let two = all();\n}\n",
    )];
    let engine = shop("unread_many", &calls, &more);
    let (leads, rows) = unread(&engine, "all");
    assert_eq!(leads, "none in the graph; 52 in unread code");
    assert_eq!(
        rows,
        [
            "src/calls.rs: 51 places (macro: all 51)",
            "tests/it.rs: 1 place (outside the graph: all 1)",
        ]
    );
    let whole = engine.context("all", Some(20_000)).unwrap();
    assert_golden("unread-many.context-all.txt", &whole);
    let cut = (1..200)
        .map(|budget| engine.context("all", Some(budget)).unwrap())
        .filter(|answer| answer != &whole && answer.contains("\ncallees: none\n"));
    for answer in cut {
        assert!(
            answer.contains("leads: none in the graph; 52 in unread code\n"),
            "{answer}"
        );
    }
}

#[test]
fn a_language_that_records_nothing_is_searched_by_its_text_without_a_caller() {
    let files = [
        (
            "shop/cart.py",
            "def total():\n    return 1\n\n\ndef used():\n    return 2\n",
        ),
        (
            "shop/calls.py",
            "from .cart import used\n\n\ndef run():\n    # total() is told here, and used() too\n    \
             total_all(1)\n    return used()\n",
        ),
        ("notes.md", "total()\n"),
    ];
    let engine = Engine::open(&repo("unread_text", &files)).unwrap();
    let (leads, rows) = unread(&engine, "total");
    assert_eq!(leads, "none in the graph; 1 in unread code");
    assert_eq!(rows, ["shop/calls.py:5 run (text: total)"]);
    let (leads, rows) = unread(&engine, "used");
    assert_eq!((leads.as_str(), rows.len()), ("", 0));
}

#[test]
fn a_typescript_call_whose_name_the_graph_loses_has_a_row() {
    let files = [
        ("package.json", "{\"name\": \"shop\"}\n"),
        ("src/cart.ts", "export function total() {\n  return 1;\n}\n"),
        (
            "src/calls.ts",
            "import { total } from \"./cart\";\n\nexport function run() {\n  // total()\n  return (total as any)();\n}\n",
        ),
    ];
    let engine = Engine::open(&repo("unread_ts", &files)).unwrap();
    let (leads, rows) = unread(&engine, "total");
    assert!(leads.ends_with("; 1 in unread code"), "{leads}");
    assert_eq!(rows, ["src/calls.ts:5 run (callee: total)"]);
}

#[test]
fn a_file_changed_or_deleted_since_it_was_indexed_is_counted_as_not_searched() {
    let calls = "use crate::cart::all;\n\npub fn list() -> Vec<u8> {\n    vec![all()]\n}\n";
    let mut files = RUST.to_vec();
    let it = "use shop::cart::all;\n\n#[test]\nfn it_is_two() {\n    let two = all();\n}\n";
    files.extend([
        ("src/cart.rs", CART),
        ("src/calls.rs", calls),
        ("tests/it.rs", it),
    ]);
    let repo = repo("unread_changed", &files);
    let workspace = repo.parent().unwrap();
    let identity = "example.com/acme/shop";
    crate::manifest::list(workspace, &[(identity, "shop")], false);
    let (_, err, ok) = crate::manifest::run(workspace, "index");
    assert!(ok, "{err}");
    let open = || Engine::open_manifest(&workspace.join(crate::manifest::MANIFEST), identity);
    let (leads, rows) = unread(&open().unwrap(), "all");
    assert_eq!(
        (leads.as_str(), rows.len()),
        ("none in the graph; 2 in unread code", 2)
    );
    // The engine of a manifest does not refresh, so the index keeps the files as they were.
    fs::write(repo.join("src/calls.rs"), format!("\n\n{calls}")).unwrap();
    let (leads, rows) = unread(&open().unwrap(), "all");
    assert_eq!(
        leads,
        "none in the graph; 1 in unread code; 1 file not searched"
    );
    assert_eq!(rows, ["tests/it.rs:5 it_is_two (outside the graph: all)"]);
    fs::remove_file(repo.join("tests/it.rs")).unwrap();
    let (leads, rows) = unread(&open().unwrap(), "all");
    assert_eq!(
        leads,
        "none in the graph; none in unread code; 2 files not searched"
    );
    assert!(rows.is_empty(), "{rows:?}");
}
