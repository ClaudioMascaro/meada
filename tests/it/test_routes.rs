use crate::common;

use std::fs;
use std::path::{Path, PathBuf};

use common::fixture_repo;
use meada::engine::Engine;
use serde_json::Value;

fn pair(case: &str) -> (PathBuf, PathBuf) {
    (
        fixture_repo(
            case,
            "test-routes-web",
            Some("https://example.com/test-routes/web.git"),
        ),
        fixture_repo(
            case,
            "test-routes-api",
            Some("https://example.com/test-routes/api.git"),
        ),
    )
}

fn export(repo: &Path) -> Value {
    serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap()
}

fn routes(export: &Value) -> Vec<&str> {
    let providers = export["providers"].as_array().unwrap();
    let http = providers
        .iter()
        .filter(|p| p["contract"].as_str().unwrap().starts_with("http::"));
    http.map(|p| p["site"].as_str().unwrap()).collect()
}

#[test]
fn routes_a_test_registers_are_no_providers_and_the_calls_reach_only_the_real_server() {
    let (web, api) = pair("test_routes_default");

    let (web_export, api_export) = (export(&web), export(&api));

    assert_eq!(routes(&web_export), Vec::<&str>::new());
    assert_eq!(
        routes(&api_export),
        ["example.com/test-routes/api::main.go::main.GET /orders"]
    );
    let links = web_export["links"].as_array().unwrap();
    assert_eq!(links.len(), 1);
    for link in links {
        assert_eq!(
            link["provider"],
            "example.com/test-routes/api::main.go::main.GET /orders"
        );
        assert_eq!(link["level"], "inferred");
        assert!(
            link["reason"]
                .as_str()
                .unwrap()
                .contains("the only repository serving it")
        );
    }
    let items = Engine::open(&web).unwrap().open_items().unwrap();
    let candidates: Vec<&str> = (items.iter())
        .flat_map(|i| i.candidates.iter().map(|c| c.site.as_str()))
        .collect();
    assert_eq!(
        candidates,
        ["example.com/test-routes/api::main.go::main.GET /orders"]
    );
    let entries = |e: &Value| -> Vec<String> {
        let processes = e["processes"].as_array().into_iter().flatten();
        processes
            .filter(|p| p["kind"] == "route")
            .map(|p| p["entry_point"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(entries(&web_export), Vec::<String>::new());
    assert_eq!(
        entries(&api_export),
        ["example.com/test-routes/api::main.go::main.GET /orders::http::GET::/orders"]
    );
}

#[test]
fn test_code_is_still_indexed() {
    let (web, _) = pair("test_routes_indexed");

    let found = Engine::open(&web)
        .unwrap()
        .search("stubUpstream", None, None)
        .unwrap();

    assert!(found.contains("client/client_test.go"), "{found}");
    assert!(found.contains("stubUpstream"), "{found}");
}

#[test]
fn test_routes_keeps_them_as_providers() {
    let (web, api) = pair("test_routes_kept");
    keep_test_routes(&web, &api);

    let (web_export, api_export) = (export(&web), export(&api));

    assert_eq!(
        routes(&web_export),
        [
            "example.com/test-routes/web::client/client_test.go::stubUpstream.GET /orders",
            "example.com/test-routes/web::src/orders.test.ts::buildApp.GET /orders",
        ]
    );
    assert_eq!(
        routes(&api_export),
        [
            "example.com/test-routes/api::main.go::main.GET /orders",
            "example.com/test-routes/api::main_test.go::TestMain.GET /test",
        ]
    );
}

fn keep_test_routes(web: &Path, api: &Path) {
    fs::write(api.join("meada.toml"), "test_routes = true\n").unwrap();
    fs::write(
        web.join("meada.toml"),
        "test_routes = true\n\n[[peer]]\nrepo = \"example.com/test-routes/api\"\n",
    )
    .unwrap();
}

#[test]
fn routes_taken_out_are_listed_with_their_contradiction_and_pattern() {
    let (web, api) = pair("test_routes_excluded");
    let (kept_web, kept_api) = pair("test_routes_excluded_kept");
    keep_test_routes(&kept_web, &kept_api);

    let (go, named) = (("go-test-file", "_test.go"), ("test-file-name", ".test."));
    let cases = [
        (
            export(&web),
            export(&kept_web),
            vec![
                ("web::client/client_test.go::stubUpstream.GET /orders", go),
                ("web::src/orders.test.ts::buildApp.GET /orders", named),
            ],
        ),
        (
            export(&api),
            export(&kept_api),
            vec![("api::main_test.go::TestMain.GET /test", go)],
        ),
    ];
    for (taken_out, kept, expected) in cases {
        assert!(kept.get("excluded").is_none(), "{kept}");
        let entries = taken_out["excluded"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(entries.len(), expected.len(), "{taken_out}");
        for (mut entry, (site, (contradiction, pattern))) in entries.into_iter().zip(expected) {
            let fields = entry.as_object_mut().unwrap();
            assert_eq!(fields.remove("contradiction").unwrap(), contradiction);
            assert_eq!(fields.remove("pattern").unwrap(), pattern);
            assert_eq!(entry["site"], format!("example.com/test-routes/{site}"));
            let row = (kept["providers"].as_array().unwrap().iter())
                .find(|p| p["site"] == entry["site"] && p["contract"] == entry["contract"]);
            assert_eq!(Some(&entry), row);
        }
    }
}

#[test]
fn a_consumer_in_a_test_file_is_marked_and_no_other_is() {
    let (web, _) = pair("test_routes_marked");

    let web_export = export(&web);

    let consumers = web_export["consumers"].as_array().unwrap();
    let in_file = |file: &str| -> Vec<&Value> {
        let prefix = format!("example.com/test-routes/web::{file}::");
        let found: Vec<&Value> = (consumers.iter())
            .filter(|c| c["site"].as_str().unwrap().starts_with(&prefix))
            .collect();
        assert!(!found.is_empty(), "{file}: {consumers:#?}");
        found
    };
    for consumer in in_file("client/client_test.go") {
        assert!(consumer["contract"].is_null(), "{consumers:#?}");
        assert_eq!(consumer["test"], true, "{consumers:#?}");
    }
    for file in ["client/client.go", "src/orders.ts"] {
        for consumer in in_file(file) {
            assert!(consumer.get("test").is_none(), "{consumers:#?}");
        }
    }
}

#[test]
fn a_call_that_fits_only_a_route_taken_out_reads_fits_excluded() {
    let (web, _) = pair("test_routes_fits_excluded");
    let (kept_web, kept_api) = pair("test_routes_fits_excluded_kept");
    keep_test_routes(&kept_web, &kept_api);
    let probe = |export: &Value| -> Value {
        let consumers = export["consumers"].as_array().unwrap();
        let found = consumers.iter().find(|c| {
            c["site"]
                .as_str()
                .unwrap()
                .contains("client/client_test.go")
        });
        found.unwrap()["unread"].clone()
    };

    let (taken_out, kept) = (probe(&export(&web)), probe(&export(&kept_web)));

    assert_eq!(taken_out["count"], "none", "{taken_out}");
    assert_eq!(taken_out["unmatched"], "fits-excluded", "{taken_out}");
    let items = Engine::open(&web).unwrap().open_items().unwrap();
    let item = items.iter().find(|i| i.path == "client/client_test.go");
    assert_eq!(
        item.unwrap().cause.as_deref(),
        Some(
            "the path read fits only a route taken out as test code. Set test_routes = true on \
             its repository to keep it"
        )
    );
    assert_eq!(kept["count"], "one", "{kept}");
    assert!(kept.get("unmatched").is_none(), "{kept}");
}

#[test]
fn status_counts_the_routes_taken_out_by_contradiction() {
    let (web, _) = pair("test_routes_status");
    let (kept_web, kept_api) = pair("test_routes_status_kept");
    keep_test_routes(&kept_web, &kept_api);
    let taken_out = |web: &Path| -> Vec<String> {
        Engine::open(web).unwrap().export().unwrap();
        let status = meada::engine::status(web).unwrap();
        (status.lines().filter(|l| l.contains("taken out")))
            .map(str::to_string)
            .collect()
    };

    assert_eq!(
        taken_out(&web),
        ["routes taken out as test code: 3 (go-test-file: 2, test-file-name: 1)"]
    );
    assert_eq!(taken_out(&kept_web), Vec::<String>::new());
}
