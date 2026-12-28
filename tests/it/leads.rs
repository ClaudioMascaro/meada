//! Who calls a symbol: the callers in the order an agent needs them, and how many of each level.

use std::fs;
use std::path::PathBuf;

use crate::common::{assert_golden, fixture_repo};
use meada::engine::Engine;

/// `src/a.ts` holds `weak` calls of `get` on a receiver with no type, `src/z.ts` holds `exact`
/// ones, and two classes have a `get`.
fn repo(case: &str, weak: usize, exact: usize) -> PathBuf {
    let repo = fixture_repo(case, "ts-basic", Some("https://example.com/acme/web.git"));
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::write(
        repo.join("src/store.ts"),
        "export class Store {\n  get(key: string) {\n    return key;\n  }\n}\n\n\
         export class Cache {\n  get(key: string) {\n    return key;\n  }\n}\n",
    )
    .unwrap();
    let calls = |n: usize, name: &str, it: &str| -> String {
        (0..n)
            .map(|i| format!("export function {name}{i}({it}) {{\n  return it.get(\"k\");\n}}\n"))
            .collect()
    };
    fs::write(repo.join("src/a.ts"), calls(weak, "weak", "it")).unwrap();
    let exact = calls(exact, "sure", "it: Store");
    fs::write(
        repo.join("src/z.ts"),
        format!("import {{ Store }} from \"./store\";\n{exact}"),
    )
    .unwrap();
    repo
}

fn context(case: &str, weak: usize, exact: usize, budget: Option<usize>) -> String {
    let engine = Engine::open(&repo(case, weak, exact)).unwrap();
    engine.context("src/store.ts::Store.get", budget).unwrap()
}

/// The rows of `callers:`, each as whether it is `exact`.
fn callers(answer: &str) -> Vec<bool> {
    (answer.lines().skip_while(|l| *l != "callers:").skip(1))
        .take_while(|l| l.starts_with("example.com/"))
        .map(|l| !l.ends_with(']'))
        .collect()
}

#[test]
fn a_certain_caller_comes_before_a_weaker_one_of_an_earlier_path() {
    let answer = context("leads_order", 3, 2, None);
    assert_eq!(
        callers(&answer),
        [true, true, false, false, false],
        "{answer}"
    );
    let sure: Vec<_> = (answer.lines())
        .filter(|l| l.contains("src/z.ts"))
        .collect();
    assert!(sure[0].contains("sure0") && sure[1].contains("sure1"));
}

#[test]
fn the_callers_are_counted_by_level_right_before_the_sections() {
    let answer = context("leads_counts", 3, 2, None);
    let lines: Vec<&str> = answer.lines().collect();
    let at = lines.iter().position(|l| *l == "callers:").unwrap();
    assert_eq!(lines[at - 1], "callers by level: 2 exact, 3 ambiguous");
    assert_eq!(lines[at - 2], "  }", "the count follows the code, {answer}");
}

#[test]
fn a_cut_answer_keeps_the_certain_callers_and_the_count_of_all() {
    let answer = context("leads_cut", 200, 4, Some(400));
    let shown = callers(&answer);
    assert_eq!(shown.iter().filter(|exact| **exact).count(), 4, "{answer}");
    assert!(shown.len() < 204 && answer.contains("… cut after"));
    assert!(
        answer.contains("\ncallers by level: 4 exact, 200 ambiguous\n"),
        "{answer}"
    );
}

#[test]
fn a_symbol_with_no_caller_has_no_count() {
    let answer = context("leads_none", 0, 0, None);
    assert!(answer.contains("\ncallers: none\n"), "{answer}");
    assert!(!answer.contains("callers by level"), "{answer}");
}

#[test]
fn the_count_comes_before_the_line_that_says_the_code_is_unavailable() {
    let repo = repo("leads_unavailable", 1, 1);
    let engine = Engine::open(&repo).unwrap();
    engine.context("src/store.ts::Store.get", None).unwrap();
    // Read through an engine that does not refresh, the file on disk is no longer the indexed one.
    let workspace = repo.parent().unwrap();
    let identity = "example.com/acme/web";
    crate::manifest::list(workspace, &[(identity, "ts-basic")], false);
    let (_, err, ok) = crate::manifest::run(workspace, "index");
    assert!(ok, "{err}");
    fs::write(repo.join("src/store.ts"), "// changed\n").unwrap();
    let engine =
        Engine::open_manifest(&workspace.join(crate::manifest::MANIFEST), identity).unwrap();
    let answer = engine.context("src/store.ts::Store.get", None).unwrap();
    let lines: Vec<&str> = answer.lines().collect();
    let at = lines.iter().position(|l| *l == "callers:").unwrap();
    assert!(lines[at - 1].starts_with("index behind"), "{answer}");
    assert!(lines[at - 2].starts_with("callers by level:"), "{answer}");
}

/// Two repositories: `shop` with `src`, and its peer `api`, whose one file is `api`.
fn shop(case: &str, src: &[(&str, &str)], api: &str) -> Engine {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(case);
    let _ = fs::remove_dir_all(&dir);
    for (name, files) in [("shop", src), ("api", &[("src/api.ts", api)][..])] {
        let repo = dir.join(name);
        for (path, text) in files {
            fs::create_dir_all(repo.join(path).parent().unwrap()).unwrap();
            fs::write(repo.join(path), text).unwrap();
        }
        crate::common::git(&repo, &["-c", "init.defaultBranch=main", "init", "-q"]);
        let origin = format!("https://example.com/acme/{name}.git");
        crate::common::git(&repo, &["remote", "add", "origin", &origin]);
    }
    fs::write(
        dir.join("shop/meada.toml"),
        "[[peer]]\nrepo = \"example.com/acme/api\"\npath = \"../api\"\n",
    )
    .unwrap();
    Engine::open(&dir.join("shop")).unwrap()
}

const CART: &str = "export class Cart {\n  save() {}\n  total() {}\n}\n";
const ORDER: &str = "export class Order {\n  save() {}\n}\n";
const CARGO: &str = "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";
const RUST: &str = "pub struct Disk;\npub trait Store {\n    fn keep(&self);\n}\n\
                    impl Store for Disk {\n    fn keep(&self) {}\n}\n";

fn up<'a>(engine: &Engine, from: &'a str) -> (&'a str, String) {
    let start = meada::engine::Start::From(from);
    let answer = engine.trace(start, meada::engine::Direction::Up, None);
    (from, answer.unwrap())
}

#[test]
fn a_member_answers_by_its_own_name_and_by_its_type_in_both_tools() {
    let engine = shop(
        "leads_member",
        &[
            ("src/cart.ts", CART),
            ("Cargo.toml", CARGO),
            ("src/lib.rs", RUST),
        ],
        "",
    );
    for (asked, place) in [
        ("total", "src/cart.ts:3"),
        ("Cart::total", "src/cart.ts:3"),
        ("Disk.keep", "src/lib.rs:6"),
        ("Disk::keep", "src/lib.rs:6"),
        ("src/lib.rs::Disk::keep", "src/lib.rs:6"),
        ("src/lib.rs::Disk.keep", "src/lib.rs:6"),
        ("src/cart.ts::total", "src/cart.ts:3"),
        (
            "example.com/acme/shop::src/cart.ts::Cart::total",
            "src/cart.ts:3",
        ),
    ] {
        let head = format!("example.com/acme/shop {place}");
        let answer = engine.context(asked, None).unwrap();
        assert!(answer.starts_with(&head), "context {asked}: {answer}");
        let (_, answer) = up(&engine, asked);
        assert!(answer.starts_with(&head), "trace {asked}: {answer}");
    }
}

#[test]
fn a_member_several_types_have_lists_each_with_what_to_pass() {
    let engine = shop(
        "leads_several",
        &[("src/cart.ts", CART), ("src/order.ts", ORDER)],
        "",
    );
    let expected = "`save` fits 2 symbols; pass one of:\n\
                    example.com/acme/shop src/cart.ts:2 src/cart.ts::Cart.save\n\
                    example.com/acme/shop src/order.ts:2 src/order.ts::Order.save\n";
    assert_eq!(engine.context("save", None).unwrap(), expected);
    let whole = expected.replace(
        " src/cart.ts::",
        " Cart.save example.com/acme/shop::src/cart.ts::",
    );
    let whole = whole.replace(
        " src/order.ts::",
        " Order.save example.com/acme/shop::src/order.ts::",
    );
    assert_eq!(up(&engine, "save").1, whole);
    let one = engine.context("src/order.ts::Order.save", None).unwrap();
    assert!(one.starts_with("example.com/acme/shop src/order.ts:2"));
}

#[test]
fn a_written_type_is_never_dropped_and_a_path_is_never_widened() {
    let engine = shop("leads_strict", &[("src/cart.ts", CART)], "");
    for asked in [
        "Wrong.save",
        "Wrong::save",
        "src/wrong.ts::save",
        "cart.ts::save",
        "src/cart.ts::Wrong::save",
        "src/wrong.ts::Cart::save",
        "example.com/acme/api::src/cart.ts::Cart::save",
        "src/cart.ts::",
        "save(string)",
        "resave",
        "Cart.",
        ".save",
        "::save",
    ] {
        let none = format!("no symbol matches `{asked}`\n");
        assert_eq!(engine.context(asked, None).unwrap(), none);
        let none = format!("no symbol, route or call site matches `{asked}`\n");
        assert_eq!(up(&engine, asked).1, none);
    }
}

#[test]
fn search_reads_a_type_and_name_as_context_does() {
    let engine = shop(
        "leads_search",
        &[
            ("src/cart.ts", CART),
            ("Cargo.toml", CARGO),
            ("src/lib.rs", RUST),
        ],
        "",
    );
    let total = "example.com/acme/shop src/cart.ts:3 Cart.total\n";
    for asked in ["Cart.total", "Cart::total", "src/cart.ts::Cart::total"] {
        for kind in [None, Some("symbol")] {
            let answer = engine.search(asked, kind, None).unwrap();
            assert_eq!(answer, total, "{asked} {kind:?}");
        }
    }
    let kept = engine.search("Disk::keep", None, None).unwrap();
    let place = "example.com/acme/shop src/lib.rs:6 ";
    assert!(
        kept.starts_with(place) && kept.lines().count() == 1,
        "{kept}"
    );
    for asked in ["Wrong::total", "src/wrong.ts::Cart::total"] {
        let none = format!("no matches for `{asked}`\n");
        assert_eq!(engine.search(asked, Some("symbol"), None).unwrap(), none);
    }
    let none = engine.search("Cart::total", Some("contract"), None);
    assert_eq!(none.unwrap(), "no matches for `Cart::total`\n");
}

#[test]
fn a_name_that_answers_today_in_any_repository_wins_over_a_member() {
    let engine = shop(
        "leads_exact_first",
        &[("src/cart.ts", CART)],
        "export function save() {}\n",
    );
    let answer = engine.context("save", None).unwrap();
    assert!(
        answer.starts_with("example.com/acme/api src/api.ts:1"),
        "{answer}"
    );
    let (_, answer) = up(&engine, "save");
    assert!(
        answer.starts_with("example.com/acme/api src/api.ts:1"),
        "{answer}"
    );
}

#[test]
fn an_infrastructure_address_wins_over_a_member_of_its_name() {
    let engine = shop(
        "leads_address",
        &[
            (
                "src/bucket.ts",
                "export class aws_s3_bucket {\n  logs() {}\n}\n",
            ),
            (
                "infra/main.tf",
                "resource \"aws_s3_bucket\" \"logs\" {\n  bucket = \"logs\"\n}\n",
            ),
        ],
        "",
    );
    // `src/bucket.ts::aws_s3_bucket.logs` has the same name: the symbol is what it names today.
    let answer = engine.context("aws_s3_bucket::logs", None).unwrap();
    assert!(answer.contains(" src/bucket.ts:2"), "{answer}");
    let engine = shop(
        "leads_address_alone",
        &[
            ("src/bucket.ts", "export class Bucket {\n  logs() {}\n}\n"),
            (
                "infra/main.tf",
                "resource \"aws_s3_bucket\" \"logs\" {\n  bucket = \"logs\"\n}\n",
            ),
        ],
        "",
    );
    let answer = engine.context("aws_s3_bucket.logs", None).unwrap();
    assert!(answer.contains(" infra/main.tf:1"), "{answer}");
    let answer = engine.context("logs", None).unwrap();
    assert!(answer.contains(" src/bucket.ts:2"), "{answer}");
}

fn fixture(case: &str, name: &str) -> Engine {
    let origin = format!("https://example.com/acme/{name}.git");
    Engine::open(&fixture_repo(case, name, Some(&origin))).unwrap()
}

fn possible(answer: &str) -> Vec<&str> {
    let rows = answer
        .lines()
        .skip_while(|l| *l != "possible callers:")
        .skip(1);
    (rows.take_while(|l| l.starts_with("example.com/")))
        .map(|l| l.split_once(' ').unwrap().1)
        .collect()
}

fn line<'a>(answer: &'a str, start: &str) -> Option<&'a str> {
    answer.lines().find(|l| l.starts_with(start))
}

#[test]
fn an_unresolved_call_of_the_name_is_a_possible_caller_and_each_site_counts() {
    let engine = fixture("leads_unresolved", "caller-leads-ts");
    let answer = engine.context("runner.open", None).unwrap();
    assert_golden("caller-leads-ts.context-open.txt", &answer);
    // Two calls on one line are two sites, and `reopen` is another name.
    let row = "src/calls.ts:4 through (possible: it.open, links to Runner.open)";
    assert_eq!(possible(&answer), [row, row]);
}

#[test]
fn a_symbol_with_a_linked_caller_has_its_possible_ones_only_counted() {
    for (name, symbol, caller) in [
        ("caller-leads-ts", "runner.idle", "src/calls.ts:12 direct"),
        ("caller-leads-rust", "Pipe.drain", "src/cron.rs:10 run"),
    ] {
        let engine = fixture(&format!("leads_counted_{name}"), name);
        let answer = engine.context(symbol, None).unwrap();
        assert!(answer.contains(caller), "{answer}");
        let count = "leads: 1 possible; none in unread code";
        assert_eq!(line(&answer, "leads:"), Some(count), "{answer}");
        assert_eq!(line(&answer, "possible callers:"), None, "{answer}");
    }
}

#[test]
fn a_call_a_name_match_links_elsewhere_says_where() {
    let engine = fixture("leads_elsewhere", "caller-leads-ts");
    let answer = engine.context("runner.start", None).unwrap();
    assert_golden("caller-leads-ts.context-start.txt", &answer);
    let row = "src/calls.ts:16 weak (possible: it.start, links to Timer.start)";
    assert_eq!(possible(&answer), [row]);
    let answer = engine.context("Timer.start", None).unwrap();
    assert_eq!(
        line(&answer, "leads:"),
        None,
        "it is a caller here: {answer}"
    );
}

#[test]
fn no_caller_never_stands_alone() {
    let engine = fixture("leads_alone", "caller-leads-ts");
    for (symbol, leads) in [
        ("unused", "none in the graph"),
        ("tick", "1 use as a value"),
        // An ambiguous call lists its candidates, and this function is none of them.
        ("runner.close", "none in the graph"),
    ] {
        let answer = engine.context(symbol, None).unwrap();
        let expected = format!("leads: {leads}; none in unread code");
        assert_eq!(line(&answer, "leads:"), Some(&*expected), "{answer}");
        assert!(answer.contains("\ncallers: none\n"), "{answer}");
        assert!(possible(&answer).is_empty(), "{answer}");
    }
}

#[test]
fn a_rust_call_inside_a_macro_has_a_row_of_its_own() {
    let engine = fixture("leads_rust", "caller-leads-rust");
    let answer = engine.context("flush", None).unwrap();
    let one = "leads: none in the graph; 1 in unread code";
    assert_eq!(line(&answer, "leads:"), Some(one), "{answer}");
    assert_golden("caller-leads-rust.context-flush.txt", &answer);
    let answer = engine.context("Pipe.drain", None).unwrap();
    assert_golden("caller-leads-rust.context-drain.txt", &answer);
}

/// `caller-leads-ts` with `n` more calls of `it.open` in `src/many.ts`.
fn many(case: &str, n: usize) -> Engine {
    let origin = Some("https://example.com/acme/caller-leads-ts.git");
    let repo = fixture_repo(case, "caller-leads-ts", origin);
    let calls: String = (0..n).map(|_| "  it.open();\n").collect();
    let text = format!(
        "import {{ Runner }} from \"./runner\";\nexport function many(it: Runner, other: Runner) {{\n  \
         other.open();\n{calls}}}\n"
    );
    fs::write(repo.join("src/many.ts"), text).unwrap();
    Engine::open(&repo).unwrap()
}

#[test]
fn fifty_sites_have_a_line_each_and_fifty_one_a_line_per_file() {
    let budget = Some(100_000);
    let fifty = many("leads_fifty", 47).context("runner.open", budget);
    assert_eq!(possible(&fifty.unwrap()).len(), 50);
    let answer = many("leads_fifty_one", 48)
        .context("runner.open", budget)
        .unwrap();
    assert_golden("caller-leads-ts.context-many.txt", &answer);
    assert_eq!(
        possible(&answer),
        [
            "src/calls.ts: 2 sites, 2 link elsewhere (it.open 2)",
            "src/many.ts: 49 sites, 49 link elsewhere (it.open 48, other.open 1)"
        ]
    );
    let count = "leads: 51 possible; none in unread code";
    assert_eq!(line(&answer, "leads:"), Some(count), "{answer}");
}

#[test]
fn possible_callers_go_first_when_the_budget_cuts_and_their_count_stays() {
    let engine = many("leads_budget", 40);
    let whole = engine.context("runner.open", None).unwrap();
    let before = whole.split("possible callers:").next().unwrap();
    for budget in [before.len() / 4 + 25, before.len() / 4 + 60, 300] {
        let answer = engine.context("runner.open", Some(budget)).unwrap();
        assert!(answer.starts_with(before), "budget {budget}: {answer}");
        assert!(answer.contains("leads: 43 possible;"), "{answer}");
        assert!(answer.contains("… cut after") && answer.len() <= budget * 4);
        assert!(possible(&answer).len() < 43, "{answer}");
    }
}

#[test]
fn a_call_linked_through_a_package_is_no_possible_caller() {
    let answer = fixture("leads_package", "pkg-mono")
        .context("packages/a/src/index.js::add", None)
        .unwrap();
    assert!(answer.contains("\nconsumers:\n"), "{answer}");
    assert!(possible(&answer).is_empty(), "{answer}");
    let consumers = "leads: 2 package consumers; none in unread code";
    assert_eq!(line(&answer, "leads:"), Some(consumers), "{answer}");
}
