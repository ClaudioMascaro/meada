use crate::common;
use crate::manifest::{MANIFEST, list};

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

    let consumers: Vec<(&str, Option<&str>, Option<bool>)> = web_export["consumers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let site = c["site"].as_str().unwrap();
            let site = site.strip_prefix("example.com/test-routes/web::").unwrap();
            let test = c.get("test").map(|t| t.as_bool().unwrap());
            (site, c["contract"].as_str(), test)
        })
        .collect();
    assert_eq!(
        consumers,
        [
            ("client/client.go::Client.Orders::http.Get#0", None, None),
            (
                "client/client_test.go::Client.probe::http.Get#0",
                None,
                Some(true)
            ),
            (
                "src/orders.ts::listOrders::fetch#0",
                Some("http::GET::/orders"),
                None
            ),
        ]
    );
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
    let status = |web: &Path| -> String {
        Engine::open(web).unwrap().export().unwrap();
        meada::engine::status(web).unwrap()
    };
    let repositories = |web_path: &str, under_web: &str| {
        format!(
            "workspace: 2 repositories\n\
             example.com/test-routes/web ({web_path}) indexed, 4 files\n\
             {under_web}\
             example.com/test-routes/api (../test-routes-api) indexed, 2 files\n"
        )
    };
    let hint = "  wrong conclusion? report it: \
                https://github.com/ClaudioMascaro/meada/issues/new?template=inference.yml\n";
    let line = "routes taken out as test code: 3 (go-test-file: 2, test-file-name: 1)\n";

    assert_eq!(status(&web), repositories(".", hint) + line);
    assert_eq!(status(&kept_web), repositories(".", ""));

    let dir = web.parent().unwrap();
    let listed = [
        ("example.com/test-routes/web", "test-routes-web"),
        ("example.com/test-routes/api", "test-routes-api"),
    ];
    list(dir, &listed, false);
    let manifest = dir.join(MANIFEST);
    let problems = meada::engine::index_workspace(&manifest).unwrap();
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(
        meada::engine::status_workspace(&manifest).unwrap(),
        repositories("../test-routes-web", hint) + line
    );
}
