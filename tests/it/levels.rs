//! The six levels, and what a decision's mark does to the level of a link.

use crate::common::{HEALTH, TRACK, chain, decisions};
use meada::engine::Engine;
use meada_core::export::{Level, Link, Reading};
use meada_core::marks::{Chosen, Ends, Pair, link_level};
use serde_json::Value;

fn read(pairs: &[Pair]) -> Vec<Reading> {
    pairs.iter().map(|p| p.read("", "")).collect()
}

fn ends(provider: Level, consumer: Level) -> Ends {
    Ends {
        provider: Some(provider),
        consumer: Some(consumer),
    }
}

fn level(pairs: &[Pair], ends: Ends) -> &'static str {
    link_level(&read(pairs), ends).name()
}

#[test]
fn the_six_words_parse_in_their_order() {
    let words = [
        "exact",
        "declared",
        "decided",
        "inferred",
        "suggested",
        "ambiguous",
    ];

    let levels = words.map(|w| Level::parse(w).unwrap_or_else(|| panic!("`{w}` is no level")));

    assert_eq!(levels.map(Level::name), words);
    assert!(levels.windows(2).all(|w| w[0] < w[1]), "{levels:?}");
}

#[test]
fn a_models_mark_reads_suggested_whatever_else_the_link_carries() {
    let marks = [Pair::DecisionModel, Pair::HostLiteral, Pair::NameEqual];

    let got = level(&marks, ends(Level::Exact, Level::Exact));

    assert_eq!(got, "suggested");
}

#[test]
fn a_persons_mark_is_a_floor_and_no_bound() {
    let exact = ends(Level::Exact, Level::Exact);
    assert_eq!(
        level(&[Pair::DecisionPerson, Pair::NameEqual], exact),
        "exact"
    );

    let weak = ends(Level::Inferred, Level::Exact);
    let marks = [Pair::DecisionPerson, Pair::MatchPathOnly, Pair::NameEqual];
    assert_eq!(level(&marks, weak), "decided");

    // A model's mark beside a person's changes nothing.
    let both = [Pair::DecisionPerson, Pair::DecisionModel, Pair::NameEqual];
    assert_eq!(level(&both, exact), "exact");
}

#[test]
fn a_link_whose_only_mark_is_a_decisions_reads_that_mark() {
    let weak = ends(Level::Inferred, Level::Exact);

    assert_eq!(level(&[Pair::DecisionPerson], weak), "decided");
    assert_eq!(level(&[Pair::DecisionModel], weak), "suggested");
}

#[test]
fn a_decision_computes_the_level_again_even_on_a_contested_link() {
    let exact = ends(Level::Exact, Level::Exact);
    let marks = read(&[Pair::NameEqual]);
    let mut link = Link::read("c".into(), "p".into(), "k".into(), marks, exact, "r".into());
    link.contest();
    assert_eq!(link.chosen(), None);

    link.decide(Pair::DecisionModel.read("a-model", "c"), exact);

    assert_eq!(link.level.name(), "suggested");
    assert_eq!(link.chosen(), Some(Chosen::Model));
    assert_eq!(link.marks[0].origin, "decision", "{:?}", link.marks);

    // A person's mark wins over the model's.
    link.decide(Pair::DecisionPerson.read("human", "c"), exact);

    assert_eq!(link.level.name(), "exact");
    assert_eq!(link.chosen(), Some(Chosen::Person));
}

#[test]
fn context_explains_a_link_a_model_chose() {
    let (web, _, _) = chain("levels_model_context");
    decisions(&web, "chain-web");
    let engine = Engine::open(&web).unwrap();

    let answer = engine.context("track", None).unwrap();
    assert!(
        answer
            .lines()
            .any(|l| l.contains("suggested") && l.contains("openrouter/jev")),
        "{answer}"
    );

    // A person's choice closes the item, a model's does not.
    let export: Value = serde_json::from_str(&engine.export().unwrap()).unwrap();
    let open = export["open_items"].as_array().unwrap();
    assert!(open.iter().any(|i| i["call"] == TRACK), "{open:?}");
    assert!(open.iter().all(|i| i["call"] != HEALTH), "{open:?}");
}
