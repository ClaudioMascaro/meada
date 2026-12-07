//! The three records an export may carry: an unread name (`unread`), a consumer in a test file
//! (`test`) and a route taken out (`excluded`).

use serde_json::{Value, json};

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
