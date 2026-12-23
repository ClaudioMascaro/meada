//! Who calls a symbol: the callers in the order an agent needs them, and how many of each level.

use std::fs;
use std::path::PathBuf;

use crate::common::fixture_repo;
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
