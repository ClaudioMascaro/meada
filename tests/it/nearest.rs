//! `trace` under a budget too small for the whole walk: the levels nearest to the start, whole.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use crate::common::{commit_all, fixture_repo};
use meada::engine::{Direction, Engine, Start, with_every_row};

/// A repository whose `src/n.ts` has the function `f<n>` for each `n` below `size`, calling the
/// ones `edges` pairs it with.
fn repo(case: &str, size: usize, edges: &[(usize, usize)]) -> PathBuf {
    let repo = fixture_repo(case, "ts-basic", Some("https://example.com/acme/web.git"));
    let text: String = (0..size)
        .map(|n| {
            let called = edges.iter().filter(|(from, _)| *from == n);
            let body: String = called.map(|(_, to)| format!("  f{to}();\n")).collect();
            format!("export function f{n}() {{\n{body}}}\n")
        })
        .collect();
    fs::write(repo.join("src/n.ts"), text).unwrap();
    repo
}

/// The distance of every function from the nearest of `starts`, against the calls or along them.
fn distances(starts: &[usize], edges: &[(usize, usize)], up: bool) -> BTreeMap<usize, usize> {
    let mut at: BTreeMap<usize, usize> = starts.iter().map(|s| (*s, 0)).collect();
    let mut level: Vec<usize> = starts.to_vec();
    let mut depth = 0;
    while !level.is_empty() {
        depth += 1;
        let mut next = Vec::new();
        for (from, to) in edges {
            let (near, far) = if up { (to, from) } else { (from, to) };
            if level.contains(near) && !at.contains_key(far) {
                at.insert(*far, depth);
                next.push(*far);
            }
        }
        level = next;
    }
    at
}

/// Each row of an answer: its depth and the number of its function.
fn rows(answer: &str) -> Vec<(usize, usize)> {
    (answer.lines().filter(|l| l.contains(" src/n.ts:")))
        .map(|l| {
            let name = l.split(" f").nth(1).unwrap().split(' ').next().unwrap();
            let depth = (l.len() - l.trim_start().len()) / 2;
            (depth, name.parse().unwrap())
        })
        .collect()
}

/// Asks for `start` under every budget up to one the whole walk fits, and checks what each
/// answer that is cut must hold: the reading stops at the levels that fit, and shows what a reading of the
/// whole chain does.
fn sweep(engine: &Engine, start: Start, near: &BTreeMap<usize, usize>, direction: Direction) {
    let whole = engine.trace(start, direction, Some(1_000_000)).unwrap();
    let total = rows(&whole).len();
    let mut deepest = 0;
    let mut cuts = BTreeSet::new();
    for budget in (40..whole.len().div_ceil(4) + 20).step_by(9) {
        let answer = engine.trace(start, direction, Some(budget)).unwrap();
        assert!(answer.len() <= budget * 4, "budget {budget}:\n{answer}");
        let read_whole = with_every_row(|| engine.trace(start, direction, Some(budget)).unwrap());
        assert_eq!(answer, read_whole, "budget {budget}");
        let rows = rows(&answer);
        if !answer.contains("… cut after") {
            assert_eq!(rows.len(), total);
            continue;
        }
        assert!(answer.contains(&format!("cut after {} lines", rows.len())));
        assert!(rows.len() < total, "nothing is left out:\n{answer}");
        assert!(!answer.contains("(depth limit)"), "{answer}");
        let depth = rows.iter().map(|(d, _)| *d).max().unwrap_or(0);
        let shown: BTreeSet<usize> = rows.iter().map(|(_, f)| *f).collect();
        let missing = |depth: usize| {
            (near.iter()).any(|(f, distance)| *distance <= depth && !shown.contains(f))
        };
        if depth > 1 {
            assert!(!missing(depth), "budget {budget}, level {depth}:\n{answer}");
        } else if missing(1) {
            // Only a first level too long for the budget is cut.
            let row = "  example.com/acme/web src/n.ts:000 f00 (see above)\n".len();
            let first = near.values().filter(|d| **d <= 1).count() * row;
            assert!(first + 160 > budget * 4, "budget {budget}:\n{answer}");
        }
        assert!(depth >= deepest || missing(1), "budget {budget}:\n{answer}");
        deepest = deepest.max(depth);
        cuts.insert(depth);
    }
    assert!(cuts.len() >= 3, "the sweep saw levels {cuts:?} alone");
}

/// Forty functions, each calling three others or so, with cycles and paths of many lengths.
fn tangle() -> Vec<(usize, usize)> {
    let mut seed = 7usize;
    let mut next = |below: usize| {
        seed = (seed * 1_103_515_245 + 12_345) % (1 << 31);
        (seed >> 8) % below
    };
    let edges: BTreeSet<_> = (0..90).map(|_| (next(40), next(40))).collect();
    edges.into_iter().filter(|(a, b)| a != b).collect()
}

#[test]
fn a_cut_trace_keeps_whole_levels_nearest_first() {
    let edges = tangle();
    let engine = Engine::open(&repo("nearest_levels", 40, &edges)).unwrap();
    for (direction, up) in [(Direction::Up, true), (Direction::Down, false)] {
        for start in [3, 17] {
            let near = distances(&[start], &edges, up);
            let name = format!("src/n.ts::f{start}");
            sweep(&engine, Start::From(&name), &near, direction);
        }
    }
}

#[test]
fn a_cut_trace_of_the_uncommitted_changes_keeps_the_first_level_of_each() {
    let edges = tangle();
    let repo = repo("nearest_uncommitted", 40, &edges);
    commit_all(&repo, "before");
    let file = repo.join("src/n.ts");
    let text = fs::read_to_string(&file).unwrap();
    let edited = text
        .replace("function f3() {", "function f3() { // edited")
        .replace("function f17() {", "function f17() { // edited");
    fs::write(&file, edited).unwrap();
    let near = distances(&[3, 17], &edges, true);
    let engine = Engine::open(&repo).unwrap();
    sweep(&engine, Start::Uncommitted, &near, Direction::Up);
}

#[test]
fn a_symbol_met_far_and_near_is_walked_from_the_near_one() {
    // f0 is called by f1 and f2, f1 by f2 too, and f2 by f3: f2 is met first under f1.
    let edges = [
        (1, 0),
        (2, 0),
        (2, 1),
        (3, 2),
        (4, 3),
        (5, 4),
        (6, 5),
        (7, 6),
    ];
    let engine = Engine::open(&repo("nearest_twice", 8, &edges)).unwrap();
    let start = Start::From("src/n.ts::f0");
    let answer = engine.trace(start, Direction::Up, Some(105)).unwrap();
    // Under f1 it is a row alone. Walked there, f5 would be one level further than it is.
    let near = [(0, 0), (1, 1), (2, 2), (1, 2), (2, 3), (3, 4), (4, 5)];
    assert_eq!(rows(&answer), near, "{answer}");
    assert!(answer.contains("cut after 7 lines"), "{answer}");
}

#[test]
fn a_first_level_too_long_shows_its_certain_callers() {
    let repo = repo("nearest_first_level", 0, &[]);
    let weak: String = (0..60)
        .map(|n| format!("export function f{n}(it) {{\n  it.get();\n}}\n"))
        .collect();
    fs::write(repo.join("src/n.ts"), weak).unwrap();
    fs::write(
        repo.join("src/store.ts"),
        "export class Store {\n  get() {}\n}\nexport class Cache {\n  get() {}\n}\n\
         export function sure(it: Store) {\n  it.get();\n}\n",
    )
    .unwrap();
    let engine = Engine::open(&repo).unwrap();
    let start = Start::From("src/store.ts::Store.get");
    let answer = engine.trace(start, Direction::Up, Some(300)).unwrap();
    let second = answer.lines().nth(1).unwrap();
    assert!(second.ends_with(" src/store.ts:8 sure"), "{answer}");
    let whole = engine.trace(start, Direction::Up, Some(20_000)).unwrap();
    assert_eq!(rows(&whole).len(), 60, "{whole}");
}

#[test]
fn a_chain_longer_than_the_walk_is_cut_to_the_levels_that_fit() {
    let edges: Vec<_> = (0..299).map(|n| (n, n + 1)).collect();
    let engine = Engine::open(&repo("nearest_chain", 300, &edges)).unwrap();
    let start = Start::From("src/n.ts::f0");
    let answer = engine.trace(start, Direction::Down, None).unwrap();
    let shown = rows(&answer);
    let expected: Vec<_> = (0..shown.len()).map(|n| (n, n)).collect();
    assert!(shown == expected && shown.len() > 40, "{answer}");
    let whole = engine.trace(start, Direction::Down, Some(1_000_000));
    assert!(whole.unwrap().contains("f256 (depth limit)\n"));
}

#[test]
fn a_chain_that_ends_where_the_cut_note_would_not_fit_is_shown_whole() {
    // Chains and cycles of every length around the budget: the last level fits alone, and not beside a note.
    for length in 5..14 {
        let mut edges: Vec<_> = (0..length).map(|n| (n, n + 1)).collect();
        edges.push((length, 0));
        let case = format!("nearest_end_{length}");
        let engine = Engine::open(&repo(&case, length + 1, &edges)).unwrap();
        let start = Start::From("src/n.ts::f0");
        for direction in [Direction::Down, Direction::Up] {
            let whole = engine.trace(start, direction, Some(20_000)).unwrap();
            let budget = whole.len().div_ceil(4);
            for budget in budget - 24..budget + 12 {
                let ask = || engine.trace(start, direction, Some(budget)).unwrap();
                let answer = ask();
                assert_eq!(answer, with_every_row(ask), "budget {budget}");
                assert_eq!(answer.contains("… cut after"), answer != whole);
            }
        }
    }
}
