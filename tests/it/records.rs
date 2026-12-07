//! The three records an export may carry: an unread name (`unread`), a consumer in a test file
//! (`test`) and a route taken out (`excluded`).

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
