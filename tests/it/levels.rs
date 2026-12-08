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

fn export_of(repo: &std::path::Path) -> Value {
    serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap()
}

/// The links of the health call in `list`, each with the repository its provider is in.
fn health<'a>(export: &'a Value, list: &str) -> Vec<(&'a str, &'a Value)> {
    (export[list].as_array().into_iter().flatten())
        .filter(|l| l["consumer"] == HEALTH)
        .map(|l| {
            let provider = l["provider"].as_str().unwrap();
            let repository = provider.split("::").next().unwrap();
            (repository.rsplit('/').next().unwrap(), l)
        })
        .collect()
}

fn origins(link: &Value) -> Vec<&str> {
    (link["marks"].as_array().unwrap().iter())
        .map(|m| m["origin"].as_str().unwrap())
        .collect()
}

#[test]
fn a_persons_decision_keeps_the_links_marks_and_records_what_it_took_out() {
    let (web, _, _) = chain("levels_person_marks");
    decisions(&web, "chain-web");

    let export = export_of(&web);

    let links = health(&export, "links");
    let [("gateway", chosen)] = links.as_slice() else {
        panic!("{links:?}");
    };
    assert_eq!(chosen["level"], "decided", "{chosen}");
    for origin in ["decision", "match", "name"] {
        assert!(origins(chosen).contains(&origin), "{origin}: {chosen}");
    }
    let out = health(&export, "excluded_links");
    let [("catalog", out)] = out.as_slice() else {
        panic!("{out:?}");
    };
    assert_eq!(export["excluded_links"].as_array().unwrap().len(), 1);
    assert_eq!(out["level"], "ambiguous", "{out}");
    assert_eq!(out["by"], "human", "{out}");
    assert!(!origins(out).contains(&"decision"), "{out}");
}

/// The chain's decisions with the health entry, a person's in the fixture, saved as a model's.
fn health_by_a_model(web: &std::path::Path) {
    decisions(web, "chain-web");
    let path = web.join("meada.decisions.toml");
    let saved = std::fs::read_to_string(&path).unwrap();
    let by_a_model = saved.replace("by = \"human\"", "by = \"a-model\"\np = 0.9");
    assert_ne!(by_a_model, saved);
    std::fs::write(&path, by_a_model).unwrap();
}

#[test]
fn the_open_item_of_a_models_choice_offers_what_the_model_chose() {
    let (web, _, _) = chain("levels_model_candidates");
    health_by_a_model(&web);

    let export = export_of(&web);

    let open = export["open_items"].as_array().unwrap();
    let item = open.iter().find(|i| i["call"] == HEALTH).unwrap();
    assert_eq!(
        item["candidates"],
        serde_json::json!([
            "example.com/chain/catalog::http::GET::/api/health",
            "example.com/chain/gateway::http::GET::/api/health"
        ])
    );
}

#[test]
fn a_models_decision_takes_nothing_out() {
    let (web, _, _) = chain("levels_model_takes_nothing");
    health_by_a_model(&web);

    let export = export_of(&web);

    let mut links = health(&export, "links");
    links.sort_by_key(|(repository, _)| *repository);
    let [("catalog", other), ("gateway", chosen)] = links.as_slice() else {
        panic!("{links:?}");
    };
    assert_eq!(chosen["level"], "suggested", "{chosen}");
    assert_eq!(chosen["by"], "a-model", "{chosen}");
    assert_eq!(chosen["p"], 0.9, "{chosen}");
    assert_eq!(other["level"], "ambiguous", "{other}");
    assert!(export["excluded_links"].is_null(), "{export}");
    let open = export["open_items"].as_array().unwrap();
    assert!(open.iter().any(|i| i["call"] == HEALTH), "{open:?}");
}

#[test]
fn excluded_links_follow_the_order_of_links_and_stay_with_the_repositories_they_touch() {
    let (web, gateway, _) = chain("levels_excluded_order");
    let again = "export function again() {\n  return fetch(\"/api/health\");\n}\n";
    std::fs::write(web.join("src/again.ts"), again).unwrap();
    let first = "example.com/chain/web::src/again.ts::again::fetch#0";
    // A builder's choice takes a link out too, from a consumer that sorts before the calls'.
    std::fs::create_dir_all(web.join(".github/workflows")).unwrap();
    std::fs::write(
        web.join(".github/workflows/build.yml"),
        "jobs:\n  image:\n    steps:\n      - uses: docker/build-push-action@v6\n        \
         with:\n          tags: ghcr.io/chain/svc-${{ matrix.region }}\n",
    )
    .unwrap();
    std::fs::write(
        web.join("compose.yaml"),
        "services:\n  east:\n    image: ghcr.io/chain/svc-east\n  \
         west:\n    image: ghcr.io/chain/svc-west\n",
    )
    .unwrap();
    let builder = "[[decision]]\nkind = \"ambiguous-link\"\n\
         call = \"image-builder::example.com/chain/web::image::ghcr.io/chain/svc-*\"\n\
         target = \"example.com/chain/web::image::ghcr.io/chain/svc-west\"\nby = \"human\"\n";
    // The later call in the order of `links` is decided first.
    let saved: String = [HEALTH, first]
        .map(|call| {
            format!(
                "[[decision]]\nkind = \"ambiguous-link\"\ncall = \"{call}\"\n\
                 target = \"example.com/chain/gateway::http::GET::/api/health\"\n\
                 by = \"human\"\n"
            )
        })
        .concat();
    std::fs::write(web.join("meada.decisions.toml"), saved + builder).unwrap();

    let export = export_of(&web);

    let consumers: Vec<_> = (export["excluded_links"].as_array().unwrap().iter())
        .map(|l| l["consumer"].as_str().unwrap())
        .collect();
    let east = "example.com/chain/web::compose.yaml::services.east";
    assert_eq!(consumers, [east, first, HEALTH]);
    // No entry, from `web` to the catalog or to itself, touches the gateway.
    let export = export_of(&gateway);
    let links = health(&export, "links");
    assert!(
        matches!(links.as_slice(), [("gateway", l)] if l["by"] == "human"),
        "the decision applies in the gateway's view: {links:?}"
    );
    assert!(export["excluded_links"].is_null(), "{export}");
}

#[test]
fn status_counts_the_links_a_persons_decision_took_out() {
    let (web, _, _) = chain("levels_status_taken_out");
    let status = |locale: &str| {
        let (out, err, ok) = crate::common::meada(&web, &["status"], "", |cmd| {
            cmd.env("LANG", locale);
        });
        assert!(ok, "{out}\n{err}");
        out
    };
    // `status` evaluates decisions only once every repository is indexed.
    export_of(&web);
    let english = "links taken out by a person's decision";
    let undecided = status("en_US.UTF-8");
    assert!(!undecided.contains(english), "{undecided}");

    decisions(&web, "chain-web");

    for (locale, line) in [
        ("en_US.UTF-8", format!("{english}: 1")),
        (
            "pt_BR.UTF-8",
            "links retirados pela decisão de uma pessoa: 1".into(),
        ),
        (
            "es_ES.UTF-8",
            "links retirados por la decisión de una persona: 1".into(),
        ),
    ] {
        let out = status(locale);
        assert!(out.lines().any(|l| l == line), "{locale}: {out}");
    }
}

#[test]
fn every_decision_in_a_golden_reads_as_the_rules_say() {
    // What tells two links apart, a decision's mark aside: two image links can share both ends
    // and the contract, and differ in the name their pattern matched.
    fn undecided(link: &Value) -> String {
        let marks: Vec<_> = (link["marks"].as_array().into_iter().flatten())
            .filter(|m| m["origin"] != "decision")
            .collect();
        let ends = ["consumer", "provider", "contract", "root"].map(|k| &link[k]);
        serde_json::json!([ends, marks]).to_string()
    }
    fn chosen(link: &Value) -> Vec<&str> {
        (link["marks"].as_array().into_iter().flatten())
            .filter(|m| m["origin"] == "decision")
            .map(|m| m["variant"].as_str().unwrap())
            .collect()
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut names: Vec<_> = (std::fs::read_dir(&dir).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    let (mut model, mut person, mut taken_out, mut wrong) = (0, 0, 0, Vec::new());
    for name in names {
        let text = std::fs::read_to_string(dir.join(&name)).unwrap();
        let export: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let links = || export["links"].as_array().into_iter().flatten();
        for link in links() {
            let marks = chosen(link);
            let by_person = marks.contains(&"person");
            let by_model = !by_person && marks.contains(&"model");
            model += usize::from(by_model);
            person += usize::from(by_person);
            let level = link["level"].as_str().and_then(Level::parse);
            if link["by"].is_null() != marks.is_empty()
                || (!marks.is_empty() && (link["by"] == "human") != by_person)
                || (by_model && level != Some(Level::Suggested))
                || (by_person && level.is_none_or(|l| l > Level::Decided))
            {
                wrong.push(format!("{name}: {link}"));
            }
        }
        let kept: Vec<_> = links().map(undecided).collect();
        for link in export["excluded_links"].as_array().into_iter().flatten() {
            taken_out += 1;
            if link["by"] != "human" || !chosen(link).is_empty() || kept.contains(&undecided(link))
            {
                wrong.push(format!("{name}, taken out: {link}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(
        model > 0 && person > 0 && taken_out > 0,
        "no golden to read"
    );
}
