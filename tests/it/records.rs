//! The three records an export may carry: an unread name (`unread`), a consumer in a test file
//! (`test`) and a route taken out (`excluded`).

use std::collections::BTreeSet;
use std::path::Path;

use meada::engine::Engine;
use serde_json::{Value, json};

use crate::common::fixture_repo;

/// An export with one consumer, one provider and one route taken out, each holding its record.
fn export() -> Value {
    json!({
        "format": 1,
        "repository": "example.com/acme/client",
        "files": [],
        "symbols": [],
        "calls": [],
        "providers": [{
            "contract": "channel::kafka",
            "site": "example.com/acme/client::src/worker.ts::publish",
            "marks": [],
            "unread": {"cause": "name-not-read", "count": "not-counted"}
        }],
        "excluded": [{
            "contract": "http::GET::/health",
            "site": "example.com/acme/client::src/__tests__/server.ts::health",
            "marks": [{"origin": "route", "variant": "table", "detail": "express",
                       "at": "src/__tests__/server.ts:12"}],
            "level": "exact",
            "contradiction": "test-file-name",
            "pattern": "__tests__/"
        }],
        "consumers": [{
            "contract": null,
            "site": "example.com/acme/client::src/client.ts::order::fetch#0",
            "via": null,
            "marks": [],
            "unread": {"cause": "parameter", "detail": "baseUrl", "path": "/orders/{}",
                       "whole": true, "count": "none", "unmatched": "no-path"},
            "test": true
        }],
        "links": []
    })
}

/// The export as `meada_core` reads it and writes it back.
fn rewritten(export: &Value) -> Result<Value, String> {
    let parsed = meada_core::export::parse(&export.to_string())?;
    Ok(serde_json::from_str(&parsed.write().unwrap()).unwrap())
}

#[test]
fn an_export_with_the_three_records_is_written_back_as_it_was_read() {
    let export = export();

    assert_eq!(rewritten(&export).unwrap(), export);
}

#[test]
fn each_word_of_the_closed_lists_is_read_and_an_unknown_one_is_refused() {
    let lists: [(&str, &[&str]); 4] = [
        (
            "/consumers/0/unread/cause",
            &[
                "returned-value",
                "parameter",
                "client-base",
                "other-part",
                "name-not-read",
                "pattern-not-supported",
                "composite-action",
                "reusable-checkout",
                "no-checkout",
                "checkout-elsewhere",
                "open-install",
            ],
        ),
        (
            "/consumers/0/unread/count",
            &["no-path-read", "none", "one", "several", "not-counted"],
        ),
        (
            "/consumers/0/unread/unmatched",
            &["no-routes", "no-method", "no-path", "fits-excluded"],
        ),
        (
            "/excluded/0/contradiction",
            &["go-test-file", "test-file-name"],
        ),
    ];
    for (place, words) in lists {
        for word in words {
            let mut with_word = export();
            *with_word.pointer_mut(place).unwrap() = json!(word);

            assert_eq!(rewritten(&with_word).unwrap(), with_word, "{place}: {word}");
        }
    }

    let mut unknown = export();
    *unknown.pointer_mut("/consumers/0/unread/cause").unwrap() = json!("no-such-cause");

    assert!(rewritten(&unknown).is_err());
}

fn exported(root: &std::path::Path) -> Value {
    let engine = Engine::open(root).unwrap();
    serde_json::from_str(&engine.export().unwrap()).unwrap()
}

fn rows<'a>(export: &'a Value, section: &str) -> &'a [Value] {
    export[section].as_array().unwrap()
}

/// The row of `section` whose site ends in `site`. One site may hold a row of each contract.
fn side<'a>(export: &'a Value, section: &str, contract: Option<&str>, site: &str) -> &'a Value {
    let found = rows(export, section).iter().find(|row| {
        row["contract"].as_str() == contract && row["site"].as_str().unwrap().ends_with(site)
    });
    found.unwrap_or_else(|| panic!("no side {contract:?} at {site}"))
}

#[test]
fn a_side_whose_contract_names_no_item_carries_its_cause() {
    let case = "records_unnamed_sides";
    let batches = exported(&fixture_repo(case, "aws-sdk-batches", None));
    let arrows = exported(&fixture_repo(case, "azure-sdk-arrow-bindings", None));

    let unnamed = [
        side(
            &batches,
            "providers",
            Some("channel::eventbridge"),
            "Batches.java::Batches.send()::events.putEvents#0",
        ),
        side(
            &batches,
            "consumers",
            Some("resource::ssm"),
            "Batches.cs::Batches.Read()",
        ),
        side(
            &arrows,
            "consumers",
            Some("channel::servicebus"),
            "worker.js::bare",
        ),
    ];

    for side in unnamed {
        let unread = json!({"cause": "name-not-read", "count": "not-counted"});
        assert_eq!(side["unread"], unread, "{side}");
        assert_eq!(side.get("level"), None, "{side}");
    }
    for export in [&batches, &arrows] {
        let sides = (rows(export, "providers").iter()).chain(rows(export, "consumers"));
        for side in sides.filter(|side| side.get("level").is_some()) {
            assert_eq!(side.get("unread"), None, "{side}");
        }
    }
}

#[test]
fn a_step_with_no_contract_carries_the_word_of_its_cause() {
    let [_, _, app_a, ..] = crate::ci_calls::reproduction("records_unnamed_steps");

    let export = exported(&app_a);

    for (step, cause) in [
        (r#"jobs["no-checkout"].steps[0]"#, "no-checkout"),
        ("jobs.elsewhere.steps[1]", "checkout-elsewhere"),
        (r#"jobs["at-a-path"].steps[2]"#, "checkout-elsewhere"),
    ] {
        let site = format!(".github/workflows/forms.yml::{step}");
        let unread = json!({"cause": cause, "count": "not-counted"});
        assert_eq!(
            side(&export, "consumers", None, &site)["unread"],
            unread,
            "{step}"
        );
    }
}

/// The one consumer with no contract whose site holds `site`.
fn unread_call<'a>(export: &'a Value, site: &str) -> &'a Value {
    let found: Vec<&Value> = (rows(export, "consumers").iter())
        .filter(|c| c["contract"].is_null() && c["site"].as_str().unwrap().contains(site))
        .collect();
    assert_eq!(found.len(), 1, "{site}: {found:#?}");
    found[0]
}

/// The text of `open_items[].limit` that the `unread` of its consumer stands for.
fn limit_text(unread: &Value) -> String {
    let detail = unread["detail"].as_str();
    match (unread["cause"].as_str().unwrap(), detail) {
        ("returned-value", Some(callee)) => format!("base from the return value of {callee}"),
        ("parameter", Some(name)) => format!("base from the parameter {name}"),
        ("client-base", None) => "base of a client Meada did not read".into(),
        ("other-part", None) => "base Meada could not read".into(),
        other => panic!("{other:?} stands for no limit"),
    }
}

#[test]
fn an_unread_call_carries_where_it_stopped_its_path_and_its_count() {
    let case = "records_unread_calls_test_routes";
    let repo = |case: &str, name: &str, origin: &str| fixture_repo(case, name, Some(origin));
    let web = repo(
        case,
        "test-routes-web",
        "https://example.com/test-routes/web.git",
    );
    repo(
        case,
        "test-routes-api",
        "https://example.com/test-routes/api.git",
    );
    let web = exported(&web);
    let kotlin = exported(&repo(
        "records_unread_calls_kotlin",
        "conformance-kotlin",
        "https://example.com/acme/conformance.git",
    ));
    let case = "records_unread_calls_client";
    let client = repo(case, "http-client", "https://example.com/acme/client.git");
    repo(case, "http-api", "https://example.com/acme/api.git");
    repo(case, "http-express", "https://example.com/acme/backend.git");
    let client = exported(&client);

    assert_eq!(
        unread_call(&web, "::client/client.go::")["unread"],
        json!({"cause": "other-part", "path": "/orders", "whole": true, "count": "one"})
    );
    // Field by field: why no route is a candidate is another record of this object.
    let probe = &unread_call(&web, "::client/client_test.go::")["unread"];
    for (field, value) in [
        ("cause", json!("other-part")),
        ("path", json!("/test")),
        ("whole", json!(true)),
        ("count", json!("none")),
    ] {
        assert_eq!(probe[field], value, "{field}: {probe}");
    }
    assert_eq!(
        unread_call(&kotlin, "Qualified.kt::example.declarative.Qualified.a()")["unread"],
        json!({"cause": "client-base", "path": "/a", "whole": true, "count": "several"})
    );
    assert_eq!(
        unread_call(&client, "src/client.ts::dynamic::fetch#0")["unread"],
        json!({"cause": "parameter", "detail": "endpoint", "path": "/", "whole": true,
               "count": "no-path-read"})
    );

    for export in [&web, &kotlin, &client] {
        let items = rows(export, "open_items").iter();
        for item in items.filter(|item| item.get("limit").is_some()) {
            let consumer = unread_call(export, item["call"].as_str().unwrap());
            assert_eq!(item["limit"], limit_text(&consumer["unread"]), "{consumer}");
        }
    }
}

/// Every export golden, by file name: a JSON golden with a `format`, whatever its suffix.
fn export_goldens() -> Vec<(String, Value)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut names: Vec<String> = (std::fs::read_dir(&dir).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    (names.into_iter())
        .filter_map(|name| {
            let text = std::fs::read_to_string(dir.join(&name)).unwrap();
            let export: Value = serde_json::from_str(&text).unwrap();
            export.get("format").is_some().then_some((name, export))
        })
        .collect()
}

/// The causes the `unread` of this side may carry: its contract names the family, and a side with
/// no contract takes it from the origin of its mark.
fn causes_of(side: &Value) -> &'static [&'static str] {
    match side["contract"].as_str() {
        Some(c) if c.starts_with("channel::") || c.starts_with("resource::") => &["name-not-read"],
        Some(c) if c.starts_with("image::") => &["pattern-not-supported"],
        Some(_) => &[],
        None => {
            let origins: BTreeSet<&str> = (side["marks"].as_array().into_iter().flatten())
                .filter_map(|mark| mark["origin"].as_str())
                .collect();
            match origins.into_iter().collect::<Vec<_>>()[..] {
                ["ci-uses"] => &[
                    "composite-action",
                    "reusable-checkout",
                    "no-checkout",
                    "checkout-elsewhere",
                ],
                ["script-install"] => &["open-install"],
                ["call"] => &["returned-value", "parameter", "client-base", "other-part"],
                _ => &[],
            }
        }
    }
}

#[test]
fn every_side_has_a_level_or_an_unread_record_and_never_both() {
    let mut wrong = Vec::new();
    let mut unread = 0;
    for (golden, export) in export_goldens() {
        for section in ["providers", "consumers"] {
            for side in rows(&export, section) {
                let right = match (side.get("level"), side.get("unread")) {
                    (Some(_), None) => true,
                    (None, Some(record)) => {
                        unread += 1;
                        (record["cause"].as_str())
                            .is_some_and(|cause| causes_of(side).contains(&cause))
                    }
                    _ => false,
                };
                if !right {
                    wrong.push(format!("{golden} {section}: {side}"));
                }
            }
        }
        for route in export["excluded"].as_array().into_iter().flatten() {
            if route.get("level").is_none() {
                wrong.push(format!("{golden} excluded: {route}"));
            }
        }
    }

    let first: Vec<&String> = wrong.iter().take(20).collect();
    assert!(wrong.is_empty(), "{} rows, first {first:#?}", wrong.len());
    assert!(unread > 0, "no golden holds an unread side");
}

#[test]
fn the_cause_and_the_text_of_limit_agree_on_every_open_item() {
    let mut limits = 0;
    for (golden, export) in export_goldens() {
        for item in export["open_items"].as_array().into_iter().flatten() {
            let limit = item.get("limit");
            if limit.is_none() && item["kind"] != "dynamic-url" {
                continue;
            }
            let call = item["call"].as_str().unwrap();
            let consumers: Vec<&Value> = (rows(&export, "consumers").iter())
                .filter(|c| c["contract"].is_null() && c["site"] == call)
                .collect();
            assert_eq!(consumers.len(), 1, "{golden} {call}: {consumers:#?}");
            let unread = &consumers[0]["unread"];
            assert!(unread.is_object(), "{golden} {call}: {}", consumers[0]);
            if let Some(limit) = limit {
                assert_eq!(*limit, limit_text(unread), "{golden} {call}");
                limits += 1;
            }
        }
    }

    assert!(limits > 0, "no golden holds an open item with a limit");
}
