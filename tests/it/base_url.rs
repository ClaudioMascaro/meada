use std::path::{Path, PathBuf};

use crate::common::fixture_repo;
use meada::engine::Engine;
use serde_json::Value;

const MONO: &str = "example.com/acme/mono";

fn mono(case: &str) -> PathBuf {
    let repo = fixture_repo(
        case,
        "base-url-mono",
        Some("https://example.com/acme/mono.git"),
    );
    std::fs::remove_file(repo.join("docker-compose.yml")).unwrap();
    std::fs::remove_file(repo.join(".github/workflows/chart.yml")).unwrap();
    repo
}

fn deployed(case: &str) -> PathBuf {
    let repo = mono(case);
    std::fs::write(
        repo.join("docker-compose.yml"),
        include_str!("../fixtures/base-url-mono/docker-compose.yml"),
    )
    .unwrap();
    repo
}

fn with_peer(case: &str) -> PathBuf {
    fixture_repo(
        case,
        "base-url-peer",
        Some("https://example.com/acme/peer.git"),
    );
    let repo = mono(case);
    let declared = std::fs::read_to_string(repo.join("meada.toml")).unwrap();
    let peer = "\n[[peer]]\nrepo = \"example.com/acme/peer\"\n";
    std::fs::write(repo.join("meada.toml"), declared + peer).unwrap();
    repo
}

fn links(repo: &Path) -> Vec<Value> {
    let exported = Engine::open(repo).unwrap().export().unwrap();
    let data: Value = serde_json::from_str(&exported).unwrap();
    let links = data["links"].as_array().unwrap().iter();
    links
        .filter(|l| l["contract"].as_str().unwrap().starts_with("http::"))
        .cloned()
        .collect()
}

/// The whole export, kept as a golden: the rule the test names is in it.
fn golden(name: &str, repo: &Path) {
    let export = Engine::open(repo).unwrap().export().unwrap();
    crate::common::assert_golden(name, &crate::common::without_processes(&export));
}

fn of<'a>(links: &'a [Value], site: &str) -> Vec<&'a Value> {
    let site = format!("::{site}::");
    let consumer = |l: &&Value| l["consumer"].as_str().unwrap().contains(&site);
    links.iter().filter(consumer).collect()
}

fn shown(links: &[&Value]) -> Vec<(String, String, String)> {
    let text = |v: &Value| v.as_str().unwrap().to_string();
    let row = |l: &&Value| (text(&l["level"]), text(&l["provider"]), text(&l["reason"]));
    links.iter().map(row).collect()
}

fn declared(reason: &str) -> (String, String, String) {
    (
        "declared".into(),
        format!("{MONO}::svc-b/routes.go::Routes.run"),
        format!("{reason}, declared for svc-b/ in meada.toml; served by {MONO}"),
    )
}

#[test]
fn a_declared_variable_links_only_inside_its_directory() {
    let repo = mono("base_url_dir");
    let found = links(&repo);
    assert_eq!(
        shown(&of(&found, "web/src/api.ts::runJob")),
        [declared("base URL from B_URL")],
        "{found:#?}"
    );
    golden("base-url.declared.export.json", &repo);
}

#[test]
fn without_the_declaration_the_link_is_what_it_was() {
    let repo = deployed("base_url_undeclared");
    std::fs::remove_file(repo.join("meada.toml")).unwrap();
    let found = links(&repo);
    let run = shown(&of(&found, "web/src/api.ts::runJob"));
    assert_eq!(run.len(), 1, "{found:#?}");
    assert_eq!(run[0].0, "inferred");
    assert_eq!(run[0].1, format!("{MONO}::svc-c/main.go::run"));
    assert!(run[0].2.starts_with("Compose service"), "{run:?}");
    assert!(found.iter().all(|l| l["level"] != "declared"), "{found:#?}");
    golden("base-url.compose-service.export.json", &repo);
}

#[test]
fn a_directory_is_not_a_prefix_of_another() {
    let found = links(&mono("base_url_prefix"));
    assert_eq!(of(&found, "web/src/api.ts::status"), Vec::<&Value>::new());
}

#[test]
fn a_declared_variable_keeps_the_proxy_endpoint_in_its_reason() {
    let found = links(&mono("base_url_proxy"));
    assert_eq!(
        shown(&of(&found, "web/src/front.ts::viaProxy")),
        [declared(
            "base URL from B_URL through the proxy endpoint /b"
        )],
        "{found:#?}"
    );
}

#[test]
fn conflicting_declaration_and_compose_offer_both_handlers() {
    let repo = deployed("base_url_compose");
    let compose = std::fs::read_to_string(repo.join("docker-compose.yml")).unwrap();
    assert!(compose.contains("B_URL: http://svc-c:8080"));
    let found = links(&repo);
    let rows = shown(&of(&found, "web/src/api.ts::runJob"));
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0].0, "ambiguous");
    assert_eq!(rows[0].1, format!("{MONO}::svc-b/routes.go::Routes.run"));
    assert!(rows[0].2.contains("declared for svc-b/"));
    assert_eq!(rows[1].0, "ambiguous");
    assert_eq!(rows[1].1, format!("{MONO}::svc-c/main.go::run"));
    assert!(rows[1].2.contains("Compose service"));
    golden("base-url.declared-and-compose.export.json", &repo);
}

#[test]
fn two_workloads_that_reach_two_routes_leave_both_ambiguous() {
    let repo = fixture_repo(
        "base_url_two_workloads",
        "base-url-mono",
        Some("https://example.com/acme/mono.git"),
    );
    std::fs::remove_file(repo.join("meada.toml")).unwrap();
    std::fs::remove_file(repo.join(".github/workflows/chart.yml")).unwrap();
    let compose = "services:\n  web:\n    build: ./web\n    environment:\n      B_URL: http://svc-c:8080\n  \
                   web-next:\n    build: ./web\n    environment:\n      B_URL: http://svc-b:8080/api\n  \
                   svc-b:\n    build: ./svc-b\n  svc-c:\n    build: ./svc-c\n";
    std::fs::write(repo.join("docker-compose.yml"), compose).unwrap();
    let routes = repo.join("svc-b/routes.go");
    let text = std::fs::read_to_string(&routes).unwrap();
    let run = "g.POST(\"/run\", r.run)";
    assert!(text.contains(run));
    let both = format!("{run}\n\tg.POST(\"/api/run\", r.run)");
    std::fs::write(&routes, text.replace(run, &both)).unwrap();
    let found = links(&repo);
    let mut rows: Vec<_> = (of(&found, "web/src/api.ts::runJob").into_iter())
        .map(|l| {
            (
                l["level"].as_str().unwrap(),
                l["contract"].as_str().unwrap(),
            )
        })
        .collect();
    rows.sort();
    assert_eq!(
        rows,
        [
            ("ambiguous", "http::POST::/api/run"),
            ("ambiguous", "http::POST::/run")
        ],
        "{found:#?}"
    );
    golden("base-url.two-workloads.export.json", &repo);
}

#[test]
fn a_saved_compose_handler_replays_after_a_clean_reopen() {
    let repo = deployed("base_url_saved_site");
    let id = format!("{MONO}::web/src/api.ts::runJob::fetch#0");
    let target = format!("{MONO}::http::POST::/run");
    let selected = format!("{MONO}::svc-c/main.go::run");
    let path = repo.join("meada.decisions.toml");
    std::fs::write(&path, format!(
        "[[decision]]\nkind = \"ambiguous-link\"\ncall = \"{id}\"\ntarget = \"{target}\"\nby = \"test-model\"\np = 0.95\n"
    )).unwrap();
    let exported =
        || serde_json::from_str::<Value>(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
    let before = exported();
    let item = before["open_items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["call"] == id)
        .unwrap();
    assert_eq!(item["candidates"], serde_json::json!([target]));
    assert_eq!(
        item["candidate_sites"][&target],
        serde_json::json!([format!("{MONO}::svc-b/routes.go::Routes.run"), selected])
    );
    assert!(
        before["links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["consumer"] != id || l["by"].is_null())
    );
    let (prompt, err, ok) = crate::common::meada(&repo, &["decide", "--item", &id], "2\n", |_| {});
    assert!(ok, "{err}");
    assert!(
        prompt.contains(&selected) && prompt.contains("Compose service"),
        "{prompt}"
    );
    let bytes = std::fs::read_to_string(&path).unwrap();
    let record: toml::Value = toml::from_str(&bytes).unwrap();
    assert_eq!(
        record["decision"][0]["site"].as_str(),
        Some(selected.as_str())
    );
    let after = exported();
    let edges: Vec<_> = after["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["consumer"] == id)
        .collect();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["provider"], selected);
    assert_eq!(edges[0]["level"], "decided");
    assert_eq!(edges[0]["by"], "human");
    assert!(edges[0].get("p").is_none());
    assert!(
        after["open_items"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|i| i["call"] != id)
    );
    assert_eq!(bytes, std::fs::read_to_string(path).unwrap());
}

fn run_pick(repo: &Path, id: &str, input: &str) -> String {
    let (out, err, ok) = crate::common::meada(repo, &["decide", "--item", id], input, |_| {});
    assert!(ok, "{out}\n{err}");
    out
}

fn decided_at(repo: &Path, id: &str) -> Vec<String> {
    links(repo)
        .into_iter()
        .filter(|l| l["consumer"] == id && !l["by"].is_null())
        .map(|l| l["provider"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn moving_a_handler_preserves_the_pick_until_an_independent_redirect() {
    let repo = deployed("base_url_move_redirect");
    let call = format!("{MONO}::web/src/api.ts::runJob::fetch#0");
    let path = repo.join("meada.decisions.toml");
    run_pick(&repo, &call, "2\n");
    let chosen = std::fs::read_to_string(&path)
        .unwrap()
        .replace("by = \"human\"", "by = \"model-id\"\np = 0.89");
    std::fs::write(&path, &chosen).unwrap();
    std::fs::rename(repo.join("svc-c/main.go"), repo.join("svc-c/moved.go")).unwrap();
    assert!(decided_at(&repo, &call).is_empty());
    run_pick(&repo, &call, "s\n");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), chosen);
    run_pick(&repo, &call, "m 2\nyes\n");
    let moved = format!("{MONO}::svc-c/moved.go::run");
    let transferred = links(&repo);
    let edge = transferred
        .iter()
        .find(|l| l["consumer"] == call && !l["by"].is_null())
        .unwrap();
    assert_eq!(edge["provider"], moved);
    assert_eq!(edge["by"], "model-id");
    assert_eq!(edge["p"], 0.89);
    let bytes = std::fs::read(&path).unwrap();
    crate::common::commit_all(&repo, "move handler");
    let compose = repo.join("docker-compose.yml");
    let content = std::fs::read_to_string(&compose).unwrap();
    std::fs::write(
        &compose,
        content.replace("build: ./svc-c", "build: ./svc-b"),
    )
    .unwrap();
    for staged in [false, true] {
        if staged {
            crate::common::git(&repo, &["add", "docker-compose.yml"]);
        }
        assert!(decided_at(&repo, &call).is_empty());
        let (out, err, ok) = crate::common::meada(
            &repo,
            &["decide", "--list", "--changes", "uncommitted"],
            "",
            |_| {},
        );
        assert!(
            ok && out.contains(&call) && out.contains("model-id"),
            "{out}\n{err}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    run_pick(&repo, &call, "1\n");
    assert_eq!(
        decided_at(&repo, &call),
        [format!("{MONO}::svc-b/routes.go::Routes.run")]
    );
    crate::common::commit_all(&repo, "confirm redirect");
    std::fs::write(repo.join("notes.txt"), "unrelated\n").unwrap();
    let (out, err, ok) = crate::common::meada(
        &repo,
        &["decide", "--list", "--changes", "uncommitted"],
        "",
        |_| {},
    );
    assert!(ok && !out.contains(&call), "{out}\n{err}");
}

#[test]
fn two_displaced_calls_reconcile_together_without_assigning_the_new_expression() {
    let repo = deployed("base_url_displaced_calls");
    let source = repo.join("web/src/api.ts");
    let text = std::fs::read_to_string(&source).unwrap();
    let expr = text
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("return ")
                .and_then(|e| e.strip_suffix(';'))
        })
        .unwrap();
    let other = expr.replace("method:", "cache: 'reload', method:");
    let third = expr.replace("method:", "cache: 'default', method:");
    let pair = text.replace(
        &format!("return {expr};"),
        &format!("{expr};\n  return {other};"),
    );
    assert_ne!(pair, text);
    std::fs::write(&source, &pair).unwrap();
    let id = |n| format!("{MONO}::web/src/api.ts::runJob::fetch#{n}");
    let handler = |n| {
        if n == 1 {
            format!("{MONO}::svc-b/routes.go::Routes.run")
        } else {
            format!("{MONO}::svc-c/main.go::run")
        }
    };
    run_pick(&repo, &id(0), "1\n");
    run_pick(&repo, &id(1), "2\n");
    let file = repo.join("meada.decisions.toml");
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(
        &source,
        pair.replacen(expr, &format!("{third};\n  {expr}"), 1),
    )
    .unwrap();
    assert!(decided_at(&repo, &id(0)).is_empty());
    assert_eq!(decided_at(&repo, &id(1)), [handler(1)]);
    assert_eq!(decided_at(&repo, &id(2)), [handler(2)]);
    let prompt = run_pick(&repo, &id(0), "s\n");
    assert!(
        prompt.contains(&id(2)) && prompt.contains(&other),
        "{prompt}"
    );
    assert_eq!(bytes, std::fs::read(&file).unwrap());
    run_pick(&repo, &id(0), "yes\n");
    run_pick(&repo, &id(0), "2\n");
    for (n, pick) in [(0, 2), (1, 1), (2, 2)] {
        assert_eq!(decided_at(&repo, &id(n)), [handler(pick)]);
    }
    let now = std::fs::read_to_string(&source).unwrap();
    std::fs::write(
        &source,
        now.replacen(expr, &format!("{expr};\n  {expr}"), 1),
    )
    .unwrap();
    assert!(decided_at(&repo, &id(1)).is_empty());
    assert!(decided_at(&repo, &id(2)).is_empty());
}

#[test]
fn the_declaration_wins_over_a_peer_naming_the_same_variable() {
    let repo = mono("base_url_over_peer");
    let declared_only = std::fs::read_to_string(repo.join("meada.toml")).unwrap();
    let peer = "\n[[peer]]\nrepo = \"github.com/acme/other\"\nbase_url_env = [\"B_URL\"]\n";
    std::fs::write(repo.join("meada.toml"), declared_only + peer).unwrap();
    let found = links(&repo);
    assert_eq!(
        shown(&of(&found, "web/src/api.ts::runJob")),
        [declared("base URL from B_URL")]
    );
}

#[test]
fn a_literal_host_keeps_its_rule() {
    let found = links(&mono("base_url_literal"));
    assert_eq!(
        of(&found, "web/src/api.ts::literalHost"),
        Vec::<&Value>::new()
    );
}

#[test]
fn a_declared_gateway_match_stays_inferred() {
    let repo = mono("base_url_gateway");
    let declared_only = std::fs::read_to_string(repo.join("meada.toml")).unwrap();
    std::fs::write(
        repo.join("meada.toml"),
        format!("[serve]\nprefix = \"/api\"\n\n{declared_only}"),
    )
    .unwrap();
    let found = links(&repo);
    assert_eq!(
        shown(&of(&found, "web/src/api.ts::gatewayRun")),
        [(
            "inferred".into(),
            format!("{MONO}::svc-b/routes.go::Routes.run"),
            "gateway prefix /api".into()
        )],
        "{found:#?}"
    );
}

#[test]
fn a_declaration_reaches_only_its_own_repository() {
    let declared = links(&with_peer("base_url_own_declared"));
    let repo = with_peer("base_url_own_undeclared");
    let text = std::fs::read_to_string(repo.join("meada.toml")).unwrap();
    let declaration = "[[base_url]]\nenv = [\"B_URL\", \"B_BASE_URL\"]\ndir = \"svc-b\"\n";
    let peer_only = text.replace(declaration, "");
    assert_ne!(peer_only, text);
    std::fs::write(repo.join("meada.toml"), peer_only).unwrap();
    let undeclared = links(&repo);
    let peer_run = "src/peer.ts::peerRun";
    assert!(!of(&undeclared, peer_run).is_empty(), "{undeclared:#?}");
    assert_eq!(
        shown(&of(&declared, peer_run)),
        shown(&of(&undeclared, peer_run))
    );
}

#[test]
fn a_relative_url_in_a_package_that_serves_it_links_there() {
    let found = links(&mono("base_url_relative"));
    let test = shown(&of(&found, "svc-b/router_test.go::TestRun"));
    assert_eq!(test.len(), 1, "{found:#?}");
    assert_eq!(test[0].0, "inferred");
    assert_eq!(test[0].1, format!("{MONO}::svc-b/routes.go::Routes.run"));
    assert!(!test[0].2.contains("providers fit"), "{test:?}");
}

#[test]
fn a_relative_url_its_package_does_not_serve_keeps_every_fit() {
    let found = links(&mono("base_url_relative_web"));
    let web = shown(&of(&found, "web/src/client.ts::relativeRun"));
    let providers: Vec<&str> = web.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(
        providers,
        [
            format!("{MONO}::svc-b/routes.go::Routes.run"),
            format!("{MONO}::svc-c/main.go::run")
        ],
        "{found:#?}"
    );
    assert!(web.iter().all(|(level, ..)| level == "ambiguous"));
}

#[test]
fn a_relative_url_drops_other_repositories_too() {
    let found = links(&with_peer("base_url_relative_peer"));
    assert!(
        found.iter().any(|l| l["provider"]
            .as_str()
            .unwrap()
            .starts_with("example.com/acme/peer::")),
        "{found:#?}"
    );
    let test = shown(&of(&found, "svc-b/router_test.go::TestRun"));
    let providers: Vec<&str> = test.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(
        providers,
        [format!("{MONO}::svc-b/routes.go::Routes.run")],
        "{found:#?}"
    );
}

#[test]
fn the_go_client_links_each_route_declared() {
    let found = links(&mono("base_url_go_client"));
    let reason =
        format!("base URL from B_BASE_URL, declared for svc-b/ in meada.toml; served by {MONO}");
    let at = |site: &str, provider: &str| {
        let row = (
            "declared".to_string(),
            format!("{MONO}::{provider}"),
            reason.clone(),
        );
        assert_eq!(shown(&of(&found, site)), [row], "{found:#?}");
    };
    at(
        "svc-a/client/client.go::Client.Run",
        "svc-b/routes.go::Routes.run",
    );
    at(
        "svc-a/client/client.go::Client.Cancel",
        "svc-b/routes.go::Routes.cancel",
    );
}

#[test]
fn without_the_declaration_the_go_client_is_not_declared() {
    let repo = mono("base_url_go_undeclared");
    std::fs::remove_file(repo.join("meada.toml")).unwrap();
    let found = links(&repo);
    let run = shown(&of(&found, "svc-a/client/client.go::Client.Run"));
    let providers: Vec<&str> = run.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(
        providers,
        [
            format!("{MONO}::svc-b/routes.go::Routes.run"),
            format!("{MONO}::svc-c/main.go::run")
        ],
        "{found:#?}"
    );
    for (level, _, reason) in &run {
        assert_eq!(level, "ambiguous");
        let why = "2 providers fit; base URL from B_BASE_URL, no peer's base_url_env; ";
        assert!(reason.starts_with(why), "{reason}");
    }
    let cancel = shown(&of(&found, "svc-a/client/client.go::Client.Cancel"));
    assert_eq!(cancel.len(), 1, "{found:#?}");
    assert_eq!(cancel[0].0, "inferred");
    assert_eq!(
        cancel[0].1,
        format!("{MONO}::svc-b/routes.go::Routes.cancel")
    );
}

#[test]
fn a_request_struct_change_reaches_both_consumers() {
    let repo = mono("base_url_lock");
    let file = repo.join("svc-b/svc/types.go");
    let text = std::fs::read_to_string(&file).unwrap();
    let renamed = text.replace("`json:\"name\"`", "`json:\"job\"`");
    assert_ne!(renamed, text);
    std::fs::write(&file, renamed).unwrap();
    crate::common::git(&repo, &["add", "-A"]);
    crate::common::git(&repo, &["commit", "-q", "-m", "rename"]);
    let changes = meada::engine::Changes::Range {
        base: "HEAD~1",
        head: "HEAD",
    };
    let answer = Engine::open(&repo).unwrap().affected(changes).unwrap();
    let answer = serde_json::to_value(answer).unwrap();
    for path in ["svc-a/client/client.go", "web/src/api.ts"] {
        let entry = (answer["files"].as_array().into_iter().flatten())
            .find(|f| f["path"] == path)
            .unwrap_or_else(|| panic!("{path}: {answer:#}"));
        let certain = ["exact", "declared"].contains(&entry["level"].as_str().unwrap());
        assert!(certain, "{path}: {entry}");
    }
}

const CLIENT_TEST: &str = r#"package client

import "net/http"

func newTestClient() *Client { return New("http://127.0.0.1:8080") }

func probe(c *Client) { _, _ = http.Post(c.base+"/run", "application/json", nil) }
"#;

fn assert_no_base(found: &[Value], site: &str) {
    assert_eq!(shown(&of(found, site)), [], "{site}");
}

#[test]
fn a_test_helper_does_not_feed_the_client_base() {
    let repo = mono("base_url_test_helper");
    std::fs::write(repo.join("svc-a/client/client_test.go"), CLIENT_TEST).unwrap();
    let found = links(&repo);
    let reason =
        format!("base URL from B_BASE_URL, declared for svc-b/ in meada.toml; served by {MONO}");
    for (site, provider) in [
        ("svc-a/client/client.go::Client.Run", "Routes.run"),
        ("svc-a/client/client.go::Client.Cancel", "Routes.cancel"),
    ] {
        let row = (
            "declared".to_string(),
            format!("{MONO}::svc-b/routes.go::{provider}"),
            reason.clone(),
        );
        assert_eq!(shown(&of(&found, site)), [row], "{found:#?}");
    }
}

#[test]
fn a_field_only_test_files_construct_stays_unknown() {
    let repo = mono("base_url_test_only");
    std::fs::remove_file(repo.join("svc-a/main.go")).unwrap();
    let helper = r#"package client

import "example.com/mono/svc-a/config"

func newClient() *Client {
	cfg, _ := config.Load()
	return New(cfg.B.BaseURL)
}
"#;
    std::fs::write(repo.join("svc-a/client/client_test.go"), helper).unwrap();
    let found = links(&repo);
    assert_no_base(&found, "svc-a/client/client.go::Client.Run");
    assert_no_base(&found, "svc-a/client/client.go::Client.Cancel");
}

#[test]
fn a_read_inside_a_test_file_keeps_every_caller() {
    let repo = mono("base_url_test_read");
    std::fs::write(repo.join("svc-a/client/client_test.go"), CLIENT_TEST).unwrap();
    let found = links(&repo);
    assert_no_base(&found, "svc-a/client/client_test.go::probe");
}

#[test]
fn a_declared_link_never_leaves_its_repository() {
    let repo = with_peer("base_url_peer_dir");
    let peer = repo.parent().unwrap().join("base-url-peer");
    crate::common::git(&peer, &["mv", "api", "svc-b"]);
    crate::common::git(&peer, &["commit", "-q", "-m", "svc-b"]);
    let found = links(&repo);
    let in_peer = |l: &Value| {
        let provider = l["provider"].as_str().unwrap();
        provider.starts_with("example.com/acme/peer::svc-b/")
    };
    assert!(found.iter().any(in_peer), "{found:#?}");
    assert_eq!(
        shown(&of(&found, "web/src/api.ts::runJob")),
        [declared("base URL from B_URL")],
        "{found:#?}"
    );
}

#[test]
fn a_variable_base_url_keeps_every_fit_its_own_package_serves_too() {
    let repo = mono("base_url_variable_own");
    let caller = r#"package main

import (
	"net/http"
	"os"
)

func callRun() { _, _ = http.Post(os.Getenv("RUN_URL")+"/run", "application/json", nil) }
"#;
    std::fs::write(repo.join("svc-b/caller.go"), caller).unwrap();
    let found = links(&repo);
    let run = shown(&of(&found, "svc-b/caller.go::callRun"));
    let providers: Vec<&str> = run.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(
        providers,
        [
            format!("{MONO}::svc-b/routes.go::Routes.run"),
            format!("{MONO}::svc-c/main.go::run")
        ],
        "{found:#?}"
    );
    for (level, _, reason) in &run {
        assert_eq!(level, "ambiguous");
        let why = "2 providers fit; base URL from RUN_URL, no peer's base_url_env; ";
        assert!(reason.starts_with(why), "{reason}");
    }
}

const OTHER_TEST: &str = r#"package main

import "testing"

type other struct{ base string }

func TestOther(t *testing.T) {
	o := &other{}
	o.base = "http://127.0.0.1:1"
	_ = o
}
"#;

fn assert_client_declared(found: &[Value]) {
    let reason =
        format!("base URL from B_BASE_URL, declared for svc-b/ in meada.toml; served by {MONO}");
    for (site, provider) in [
        ("svc-a/client/client.go::Client.Run", "Routes.run"),
        ("svc-a/client/client.go::Client.Cancel", "Routes.cancel"),
    ] {
        let row = (
            "declared".to_string(),
            format!("{MONO}::svc-b/routes.go::{provider}"),
            reason.clone(),
        );
        assert_eq!(shown(&of(found, site)), [row], "{found:#?}");
    }
}

#[test]
fn a_test_file_write_elsewhere_does_not_cancel_the_client_base() {
    let repo = mono("base_url_test_write");
    std::fs::write(repo.join("svc-b/other_test.go"), OTHER_TEST).unwrap();
    assert_client_declared(&links(&repo));
}

#[test]
fn a_test_file_write_still_cancels_a_read_in_a_test_file() {
    let repo = mono("base_url_test_write_read");
    std::fs::write(repo.join("svc-b/other_test.go"), OTHER_TEST).unwrap();
    let probe = r#"package client

import "net/http"

func probe(c *Client) { _, _ = http.Post(c.base+"/run", "application/json", nil) }
"#;
    std::fs::write(repo.join("svc-a/client/probe_test.go"), probe).unwrap();
    let found = links(&repo);
    assert_no_base(&found, "svc-a/client/probe_test.go::probe");
}

#[test]
fn a_function_local_type_elsewhere_does_not_cancel_the_client_base() {
    let repo = mono("base_url_local_type");
    let local = "package main\n\nfunc local() {\n\ttype pair struct{ a, b string }\n\t_ = pair{\"x\", \"y\"}\n}\n";
    std::fs::write(repo.join("svc-b/local.go"), local).unwrap();
    assert_client_declared(&links(&repo));
}

#[test]
fn a_literal_of_a_type_that_binds_to_nothing_keeps_the_base_unknown() {
    for (case, ty) in [
        ("base_url_unbound_qualified", "missing.Pair"),
        ("base_url_unbound", "Missing"),
    ] {
        let repo = mono(case);
        let unbound = format!("package main\n\nfunc unbound() {{ _ = {ty}{{\"x\", \"y\"}} }}\n");
        std::fs::write(repo.join("svc-b/unbound.go"), unbound).unwrap();
        let found = links(&repo);
        assert_no_base(&found, "svc-a/client/client.go::Client.Run");
        assert_no_base(&found, "svc-a/client/client.go::Client.Cancel");
    }
}

fn assert_shadowed_client_has_no_base(case: &str, body: &str) {
    let repo = mono(case);
    let source = format!("package client\n\nfunc other() {{ {body} }}\n");
    std::fs::write(repo.join("svc-a/client/other.go"), source).unwrap();
    let found = links(&repo);
    assert_no_base(&found, "svc-a/client/client.go::Client.Run");
    assert_no_base(&found, "svc-a/client/client.go::Client.Cancel");
}

#[test]
fn a_local_name_declared_later_keeps_the_package_literal() {
    let repo = mono("base_url_shadow_later");
    let file = repo.join("svc-a/client/client.go");
    let client = std::fs::read_to_string(&file).unwrap();
    let other = r#"func other() { _ = Client{"http://x", nil}; var Client struct{}; _ = Client }"#;
    std::fs::write(file, client + "\n" + other).unwrap();
    let found = links(&repo);
    assert_no_base(&found, "svc-a/client/client.go::Client.Run");
    assert_no_base(&found, "svc-a/client/client.go::Client.Cancel");
}

#[test]
fn a_local_name_in_a_sibling_block_keeps_the_package_literal() {
    assert_shadowed_client_has_no_base(
        "base_url_shadow_sibling",
        r#"{ var Client struct{}; _ = Client }; { _ = Client{"http://x", nil} }"#,
    );
}

#[test]
fn the_tagged_field_competes_with_the_positional_initializer() {
    let repo = mono("base_url_initializer_control");
    let src = r#"package main

import "net/http"

type client struct{ baseURL string }
func New(c Config) *client { return &client{baseURL: c.BaseURL} }
func (c *client) send() { _, _ = http.Post(c.baseURL+"/run", "application/json", nil) }
"#;
    let config = "package main\ntype Config struct{ BaseURL string `env:\"A\"` }\n";
    std::fs::write(repo.join("svc-b/config.go"), config).unwrap();
    let manifest = repo.join("meada.toml");
    let manifest_text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        manifest,
        manifest_text + "\n[[base_url]]\nenv = [\"A\"]\ndir = \"svc-b\"\n",
    )
    .unwrap();
    let site = "svc-b/local.go::client.send";
    let file = repo.join("svc-b/local.go");
    std::fs::write(&file, src).unwrap();
    assert_eq!(
        shown(&of(&links(&repo), site)),
        [declared("base URL from A")]
    );
    let other = "func other() { client := client{\"http://x\"}; _ = client }\n";
    std::fs::write(file, src.to_owned() + other).unwrap();
    assert_no_base(&links(&repo), site);
}

#[test]
fn a_local_name_in_a_nested_initializer_keeps_the_package_literal() {
    assert_shadowed_client_has_no_base(
        "base_url_shadow_nested",
        r#"{ Client := Client{"http://x", nil}; _ = Client }"#,
    );
}

#[test]
fn a_local_name_can_hide_a_dot_imported_type() {
    let repo = mono("base_url_shadow_dot_import");
    let source = r#"package client
import . "image"
func other() { { Point := Point{1, 2}; _ = Point } }
"#;
    std::fs::write(repo.join("svc-a/client/other.go"), source).unwrap();
    assert_no_base(&links(&repo), "svc-a/client/client.go::Client.Run");
}

#[test]
fn a_positional_literal_with_several_type_definitions_keeps_the_base_unknown() {
    let repo = mono("base_url_several_types");
    for (file, tag) in [("first.go", "variant"), ("second.go", "!variant")] {
        let source = format!("// +build {tag}\n\npackage main\ntype pair struct {{ n int }}\n");
        std::fs::write(repo.join("svc-b").join(file), source).unwrap();
    }
    let literal = "package main\nfunc other() { _ = pair{1} }\n";
    std::fs::write(repo.join("svc-b/other.go"), literal).unwrap();
    assert_no_base(&links(&repo), "svc-a/client/client.go::Client.Run");
}

#[test]
fn a_qualified_literal_with_a_local_head_keeps_the_base_unknown() {
    let repo = mono("base_url_local_qualifier");
    let source = r#"package main
import "image"
func other() { { var image struct{}; _ = image }; _ = image.Point{1, 2} }
"#;
    std::fs::write(repo.join("svc-b/other.go"), source).unwrap();
    assert_no_base(&links(&repo), "svc-a/client/client.go::Client.Run");
}

#[test]
fn a_test_file_write_still_counts_for_a_resty_request_field() {
    let repo = mono("base_url_test_request_write");
    let source = r#"package client
import (
    "os"
    "github.com/go-resty/resty/v2"
)
type sender struct { req *resty.Request }
func newSender() *sender { return &sender{req: resty.New().SetBaseURL(os.Getenv("B_URL")).R()} }
func (s *sender) send() { _, _ = s.req.Post("/run") }
"#;
    std::fs::write(repo.join("svc-a/client/sender.go"), source).unwrap();
    let site = "svc-a/client/sender.go::sender.send";
    assert_eq!(
        shown(&of(&links(&repo), site)),
        [declared("base URL from B_URL")]
    );

    let write = "package client\nfunc clear(s *sender) { s.req = nil }\n";
    std::fs::write(repo.join("svc-a/client/sender_test.go"), write).unwrap();
    assert_no_base(&links(&repo), site);
}

#[test]
fn a_test_struct_literal_does_not_supply_a_production_http_base() {
    let repo = mono("base_url_test_struct_literal");
    let src = r#"package client
import "net/http"
type sender struct { endpoint string }
func (s *sender) send() { http.Post(s.endpoint + "/run", "application/json", nil) }
"#;
    let sample = r#"package client
import "os"
func sample() *sender { return &sender{endpoint: os.Getenv("B_URL")} }
"#;
    std::fs::write(repo.join("svc-a/client/sender.go"), src).unwrap();
    let site = "svc-a/client/sender.go::sender.send";
    let before = shown(&of(&links(&repo), site));
    std::fs::write(repo.join("svc-a/client/sender_test.go"), sample).unwrap();
    assert_eq!(shown(&of(&links(&repo), site)), before);
}

#[test]
fn a_test_struct_literal_does_not_supply_a_production_request_client() {
    let repo = mono("base_url_test_request_literal");
    let src = r#"package client
import "github.com/go-resty/resty/v2"
type sender struct { req *resty.Request }
func (s *sender) send() { s.req.Post("/run") }
"#;
    let sample = r#"package client
import (
    "os"
    "github.com/go-resty/resty/v2"
)
func sample() *sender { return &sender{req: resty.New().SetBaseURL(os.Getenv("B_URL")).R()} }
"#;
    std::fs::write(repo.join("svc-a/client/sender.go"), src).unwrap();
    let site = "svc-a/client/sender.go::sender.send";
    let before = shown(&of(&links(&repo), site));
    std::fs::write(repo.join("svc-a/client/sender_test.go"), sample).unwrap();
    assert_eq!(shown(&of(&links(&repo), site)), before);
}

#[test]
fn a_quoted_deployment_rename_discovers_one_review_item_in_both_diff_modes() {
    let repo = deployed("base_url_quoted_diff");
    let call = format!("{MONO}::web/src/api.ts::runJob::fetch#0");
    let file = repo.join("meada.decisions.toml");
    run_pick(&repo, &call, "2\n");
    let bytes = std::fs::read(&file).unwrap();
    crate::common::commit_all(&repo, "pin decision before redirect");
    let observe = || {
        let engine = Engine::open(&repo).unwrap();
        let items = engine.local_items().unwrap();
        let actionable = items
            .iter()
            .filter(|i| i.id == call && !i.candidates.is_empty())
            .map(|i| i.id.clone())
            .collect::<std::collections::BTreeSet<_>>();
        let report = engine.local_decisions().unwrap();
        (
            actionable,
            items
                .iter()
                .filter(|i| i.id == call && i.candidates.is_empty())
                .count(),
            report.stale.iter().filter(|d| d.call == call).count(),
            report.waiting.iter().filter(|d| d.call == call).count(),
        )
    };
    let mut last = observe().0;
    assert!(last.is_empty());
    let original = repo.join("docker-compose.yml");
    let dir = repo.join("deployment\t\"copy");
    std::fs::create_dir(&dir).unwrap();
    let relocated = dir.join("docker-compose.yml");
    let source = std::fs::read_to_string(&original).unwrap();
    std::fs::rename(&original, &relocated).unwrap();
    std::fs::write(
        &relocated,
        source
            .replace("./web", "../web")
            .replace("./svc-c", "../svc-b"),
    )
    .unwrap();
    assert!(repo.join("svc-c/main.go").is_file());
    let discover = |range: &str| {
        let (out, err, ok) =
            crate::common::meada(&repo, &["decide", "--list", "--changes", range], "", |_| {});
        assert!(ok && out.contains(&call), "{out}\n{err}");
        out.lines().filter(|l| l.contains(&call)).count()
    };
    let mut counts = Vec::new();
    let mut observations = Vec::new();
    for (range, skip) in [
        ("uncommitted", true),
        ("uncommitted", false),
        ("HEAD~1..HEAD", false),
    ] {
        if range != "uncommitted" {
            crate::common::commit_all(&repo, "relocate deployment");
        }
        assert_eq!(discover(range), 1);
        let (current, gaps, stale, waiting) = observe();
        assert_eq!(current.len(), 1);
        assert!(decided_at(&repo, &call).is_empty());
        let mut skipped = std::collections::BTreeSet::new();
        if skip {
            let prompt = run_pick(&repo, &call, "s\n");
            assert!(prompt.contains(&call));
            skipped.insert(call.clone());
        }
        let count = (
            current.difference(&last).count(),
            current.intersection(&last).count(),
            skipped.len(),
        );
        observations.push(serde_json::json!({"new":count.0,"repeated":count.1,"skipped":count.2,"explicit_skips":skipped,"actionable":current,"without_candidates":gaps,"stale":stale,"waiting":waiting}));
        counts.push(count);
        last = current;
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }
    assert_eq!(counts, [(1, 0, 1), (0, 1, 0), (0, 1, 0)]);
    let e = Engine::open(&repo).unwrap();
    let report = e.local_decisions().unwrap();
    let corpus = e.local_items().unwrap();
    std::fs::write(Path::new(env!("CARGO_TARGET_TMPDIR")).join("provider-review-trial.json"),serde_json::to_vec_pretty(&serde_json::json!({
        "observations":observations,
        "corpus":{"stale":report.stale.len(),"waiting":report.waiting.len(),"without_candidates":corpus.iter().filter(|i|i.candidates.is_empty()).count(),"open":corpus.len()}
    })).unwrap()).unwrap();
}

#[test]
fn a_move_chain_requires_one_successor_and_an_absent_source_at_every_hop() {
    let repo = deployed("base_url_move_chain");
    let call = format!("{MONO}::web/src/api.ts::runJob::fetch#0");
    let file = repo.join("meada.decisions.toml");
    run_pick(&repo, &call, "2\n");
    let saved = std::fs::read_to_string(&file).unwrap();
    let original = repo.join("svc-c/main.go");
    let moved = repo.join("svc-c/end.go");
    std::fs::rename(&original, &moved).unwrap();
    let site = |base: &str| format!("{MONO}::svc-c/{base}.go::run");
    let movement = |from: &str, to: &str| {
        format!(
            "\n[[move]]\ntarget = \"{MONO}::http::POST::/run\"\nfrom = \"{}\"\nto = \"{}\"\n",
            site(from),
            site(to)
        )
    };
    let first = movement("main", "middle");
    let second = movement("middle", "end");
    for (moves, expected) in [
        (format!("{first}{second}"), vec![site("end")]),
        (
            format!("{first}{second}{}", movement("main", "other")),
            vec![],
        ),
        (format!("{first}{}", movement("middle", "main")), vec![]),
        (movement("main", "missing"), vec![]),
    ] {
        let text = format!("{saved}{moves}");
        std::fs::write(&file, &text).unwrap();
        assert_eq!(decided_at(&repo, &call), expected);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
    std::fs::copy(&moved, &original).unwrap();
    std::fs::write(&file, format!("{saved}{first}{second}")).unwrap();
    assert!(decided_at(&repo, &call).is_empty());
    std::fs::write(&original, "package main\nfunc run() {}\n").unwrap();
    assert!(decided_at(&repo, &call).is_empty());
}

#[test]
fn a_deployment_prefix_and_a_direct_alias_share_one_handler_and_request() {
    let repo = deployed("base_url_same_handler_prefix");
    for (path, old, new) in [
        ("meada.toml", r#"dir = "svc-b""#, r#"dir = "svc-c""#),
        ("docker-compose.yml", "svc-c:8080", "svc-c:8080/v2"),
        (
            "svc-c/main.go",
            r#"r.POST("/run", run)"#,
            "r.POST(\"/run\", run)\n\tr.POST(\"/v2/run\", run)",
        ),
    ] {
        let file = repo.join(path);
        let src = std::fs::read_to_string(&file).unwrap();
        assert_eq!(src.matches(old).count(), 1);
        std::fs::write(file, src.replace(old, new)).unwrap();
    }
    let graph: Value =
        serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
    let call = format!("{MONO}::web/src/api.ts::runJob::fetch#0");
    let rows = |name: &str, field: &str| -> Vec<&Value> {
        graph[name]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r[field] == call)
            .collect()
    };
    let edges = rows("links", "consumer");
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert_eq!(edges[0]["provider"], format!("{MONO}::svc-c/main.go::run"));
    assert_eq!(edges[0]["contract"], "http::POST::/run");
    assert_eq!(edges[0]["level"], "declared");
    let why = edges[0]["reason"].as_str().unwrap();
    assert!(
        why.contains("Compose service") && why.contains("meada.toml"),
        "{why}"
    );
    assert!(rows("open_items", "call").is_empty());
    let requests = rows("consumers", "site");
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["contract"], edges[0]["contract"]);
}

#[test]
fn two_deployments_and_a_direct_alias_offer_one_choice_between_the_handlers() {
    let repo = deployed("base_url_three_sources");
    let compose = repo.join("docker-compose.yml");
    let mut file = std::fs::read_to_string(&compose).unwrap();
    file.push_str("  web-alias:\n    build: ./web\n    environment:\n      B_URL: http://svc-b:8080/v2\n  svc-b:\n    build: ./svc-b\n");
    std::fs::write(compose, file).unwrap();
    let router = repo.join("svc-b/routes.go");
    let route = r#"g.POST("/run", r.run)"#;
    let code = std::fs::read_to_string(&router).unwrap();
    assert!(code.contains(route));
    std::fs::write(
        router,
        code.replace(route, &format!("{route}\n\tg.POST(\"/v2/run\", r.run)")),
    )
    .unwrap();
    let export: Value =
        serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
    let call = format!("{MONO}::web/src/api.ts::runJob::fetch#0");
    let links: Vec<_> = export["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["consumer"] == call)
        .collect();
    assert_eq!(links.len(), 2, "{links:?}");
    assert!(
        links
            .iter()
            .all(|l| l["contract"] == "http::POST::/run" && l["level"] == "ambiguous")
    );
    let b = format!("{MONO}::svc-b/routes.go::Routes.run");
    let c = format!("{MONO}::svc-c/main.go::run");
    let why = links.iter().find(|l| l["provider"] == b).unwrap()["reason"]
        .as_str()
        .unwrap();
    assert!(
        why.contains("Compose service") && why.contains("meada.toml"),
        "{why}"
    );
    assert_eq!(
        export["consumers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["site"] == call)
            .count(),
        1
    );
    let items: Vec<_> = export["open_items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["call"] == call)
        .collect();
    assert_eq!(items.len(), 1, "{items:?}");
    let target = format!("{MONO}::http::POST::/run");
    assert_eq!(
        items[0]["candidate_sites"][target],
        serde_json::json!([b, c])
    );
}

#[test]
fn a_deployment_prefix_competes_with_the_direct_directory_for_the_same_call() {
    let repo = deployed("base_url_prefix_conflict");
    let call = format!("{MONO}::web/src/api.ts::runJob::fetch#0");
    let rewrite = |path: &str, old: &str, new: &str| {
        let f = repo.join(path);
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.contains(old));
        std::fs::write(f, text.replace(old, new)).unwrap();
    };
    rewrite("docker-compose.yml", "svc-c:8080", "svc-c:8080/v2");
    rewrite("svc-c/main.go", "/run", "/v2/run");
    let has_sources = |offer: &str| {
        offer.contains(
            "svc-b/routes.go::Routes.run] base URL from B_URL, declared for svc-b/ in meada.toml",
        ) && offer.contains(
            "svc-c/main.go::run] Compose service example.com/acme/mono::docker-compose.yml",
        )
    };
    let (prompt, err, ok) =
        crate::common::meada(&repo, &["decide", "--item", &call, "--list"], "", |cmd| {
            cmd.env("LANG", "en");
        });
    assert!(ok && has_sources(&prompt), "{prompt} {err}");
    for protocol in ["chat", "decisions"] {
        let (preview, err, ok) = crate::common::meada(
            &repo,
            &["decide", "--item", &call, "--decider", "--show-request"],
            "",
            |cmd| {
                cmd.env("LANG", "en")
                    .env("MEADA_DECIDER_PROTOCOL", protocol)
                    .env("MEADA_DECIDER_URL", "http://127.0.0.1:1/v1")
                    .env("MEADA_DECIDER_MODEL", "fixture")
                    .env("MEADA_DECIDER_KEY", "fixture");
            },
        );
        assert!(ok && has_sources(&preview), "{preview} {err}");
    }
    let items = Engine::open(&repo).unwrap().local_items().unwrap();
    let matching: Vec<_> = items.iter().filter(|i| i.id == call).collect();
    assert_eq!(matching.len(), 1);
    assert_eq!(matching[0].candidates.len(), 2);
    // Each pick reads what its link rests on: a base URL declared in `meada.toml`, or one a
    // deployment file gives, under the person's floor.
    for (input, site, level) in [
        ("1\n", "svc-b/routes.go::Routes.run", "declared"),
        ("2\n", "svc-c/main.go::run", "decided"),
    ] {
        run_pick(&repo, &call, input);
        let linked: Vec<_> = links(&repo)
            .into_iter()
            .filter(|l| l["consumer"] == call)
            .collect();
        assert_eq!(linked.len(), 1, "{linked:?}");
        assert_eq!(linked[0]["level"], level);
        assert_eq!(linked[0]["provider"], format!("{MONO}::{site}"));
    }
}

#[test]
fn an_edited_expression_can_be_confirmed_and_an_incomplete_record_never_transfers() {
    let repo = deployed("base_url_fresh_expression");
    let call = format!("{MONO}::web/src/api.ts::runJob::fetch#0");
    let file = repo.join("meada.decisions.toml");
    run_pick(&repo, &call, "2\n");
    let code = repo.join("web/src/api.ts");
    let src = std::fs::read_to_string(&code).unwrap();
    std::fs::write(
        &code,
        src.replacen("method: 'POST'", "method: 'POST', cache: 'no-store'", 1),
    )
    .unwrap();
    assert!(decided_at(&repo, &call).is_empty());
    run_pick(&repo, &call, "1\n");
    assert_eq!(
        decided_at(&repo, &call),
        [format!("{MONO}::svc-b/routes.go::Routes.run")]
    );
    let saved = std::fs::read_to_string(&file).unwrap();
    let incomplete = saved.split("[decision.witness]").next().unwrap();
    std::fs::write(&file, incomplete).unwrap();
    assert!(decided_at(&repo, &call).is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), incomplete);
}

mod chart_pair {
    use super::*;
    use std::fs;

    const SHOP: &str = "services/shop/client.go::Orders";
    const STACK: &str = "charts/shop-stack";

    fn setup(case: &str, fixture: &str) -> PathBuf {
        fixture_repo(case, fixture, Some("https://example.com/acme/mono.git"))
    }
    fn put(repo: &Path, file: &str, text: &str) {
        let path = repo.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn edit(repo: &Path, file: &str, old: &str, new: &str) {
        let path = repo.join(file);
        let s = fs::read_to_string(&path).unwrap();
        assert!(s.contains(old), "{file}: {old}");
        fs::write(path, s.replace(old, new)).unwrap();
    }
    fn remove_table(repo: &Path, key: &str) {
        let path = repo.join("meada.toml");
        let mut cfg: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(cfg.remove(key).is_some(), "{key}");
        fs::write(path, toml::to_string(&cfg).unwrap()).unwrap();
    }
    fn one(repo: &Path, call: &str, provider: &str) -> Value {
        let found = links(repo);
        let rows = of(&found, call);
        assert_eq!(rows.len(), 1, "{rows:#?}");
        assert_eq!(rows[0]["level"], "declared", "{rows:#?}");
        assert_eq!(
            rows[0]["provider"],
            format!("{MONO}::{provider}"),
            "{rows:#?}"
        );
        rows[0].clone()
    }
    fn same_as_without_host(repo: &Path, call: &str) {
        let export: Value =
            serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap();
        let site = format!("::{call}::");
        assert!(
            export["consumers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["site"].as_str().unwrap().contains(&site)
                    && c["via"].as_str().is_some_and(|v| v.starts_with("env:"))),
            "missing variable-bearing consumer {call}"
        );
        let found = shown(&of(&links(repo), call));
        remove_table(repo, "helm_host");
        assert_eq!(found, shown(&of(&links(repo), call)));
    }

    #[test]
    fn a_host_pairs_with_the_images_of_its_own_dependency() {
        let repo = setup("chart_pair_scope", "helm-umbrella");
        let edge = one(&repo, SHOP, "services/orders/routes.go::orders");
        let reason = edge["reason"].as_str().unwrap();
        for detail in [
            "ORDERS_URL",
            STACK,
            "orders.example.com",
            "registry.example.com/acme/orders",
        ] {
            assert!(reason.contains(detail), "{reason}");
        }
        assert!(!reason.contains("acme/jobs"), "{reason}");
        // A root host with no root image must consider both dependency images.
        for env in ["stg", "prd"] {
            let path = format!("{STACK}/values-{env}.yaml");
            let yaml = fs::read_to_string(repo.join(&path)).unwrap();
            let lines: Vec<_> = yaml
                .lines()
                .skip(1)
                .map(|line| line.strip_prefix("  ").unwrap())
                .collect();
            put(&repo, &path, &(lines.join("\n") + "\n"));
        }
        // The base enables ingress under api. Enable the root host that now lists it.
        let path = format!("{STACK}/values.yaml");
        let mut base = fs::read_to_string(repo.join(&path)).unwrap();
        base.push_str("\ningress: {enabled: true}\n");
        put(&repo, &path, &base);
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn a_hyphenated_alias_pairs_with_its_own_image() {
        let repo = setup("chart_pair_hyphen", "helm-umbrella");
        edit(
            &repo,
            &format!("{STACK}/Chart.yaml"),
            "alias: api",
            "alias: orders-api",
        );
        for file in ["values.yaml", "values-stg.yaml", "values-prd.yaml"] {
            edit(&repo, &format!("{STACK}/{file}"), "api:", "orders-api:");
        }
        one(&repo, SHOP, "services/orders/routes.go::orders");
    }

    #[test]
    fn a_library_chart_never_supplies_an_independent_host_or_environment() {
        for chart in ["api", "web"] {
            let repo = setup(&format!("chart_pair_library_{chart}"), "pair-no-infra");
            one(&repo, "web/client.ts::items", "api/routes.go::orders");
            let manifest = format!("charts/{chart}/Chart.yaml");
            let text = fs::read_to_string(repo.join(&manifest)).unwrap();
            put(&repo, &manifest, &format!("{text}\ntype: library\n"));
            let edges = links(&repo);
            assert!(
                of(&edges, "web/client.ts::items")
                    .iter()
                    .all(|l| l["level"] != "declared"),
                "{chart}: {edges:?}"
            );
        }
    }

    #[test]
    fn dropping_a_rival_at_the_runner_ceiling_cannot_prove_the_other_handler() {
        use std::fmt::Write;
        let repo = setup("chart_pair_capped_images", "pair-no-infra");
        let path = "charts/api/values.yaml";
        let owner = "web/client.ts::items";
        one(&repo, owner, "api/routes.go::orders");
        let base = fs::read_to_string(repo.join(path)).unwrap();
        let prefix = format!("{base}\n{}:\n", "z".repeat(800));
        let rival = "  zz: {image: {repository: ghcr.io/acme/api}}\n";
        let mut text = prefix.clone();
        for i in 0..3200 {
            writeln!(
                text,
                "  svc{i:04}: {{image: {{repository: no-local-builder}}}}"
            )
            .unwrap();
        }
        for values in [prefix + rival, text + rival] {
            put(&repo, path, &values);
            let edges = links(&repo);
            assert!(
                of(&edges, owner).iter().all(|l| l["level"] != "declared"),
                "{edges:?}"
            );
        }
        edit(&repo, "api/routes.go", "GET /api/items", "GET /items");
        let config = fs::read_to_string(repo.join("meada.toml")).unwrap();
        put(
            &repo,
            "meada.toml",
            &format!("{config}\n[[base_url]]\nenv = [\"API_URL\"]\ndir = \"api\"\n"),
        );
        let direct = one(&repo, owner, "api/routes.go::orders");
        assert!(direct["reason"].as_str().unwrap().contains("meada.toml"));
    }

    #[test]
    fn a_path_in_the_value_without_other_infrastructure() {
        let repo = setup("chart_pair_prefix_only", "pair-no-infra");
        for unrelated in [false, true] {
            if unrelated {
                put(
                    &repo,
                    "compose.yaml",
                    "services:\n  unrelated:\n    image: nginx:1\n",
                );
            }
            let edge = one(&repo, "web/client.ts::items", "api/routes.go::orders");
            assert_eq!(edge["contract"], "http::GET::/api/items");
            let reason = edge["reason"].as_str().unwrap();
            assert!(
                reason.contains("charts/api") && reason.contains("API_URL"),
                "{reason}"
            );
            assert!(
                !reason.contains("Compose") && !reason.contains("Kubernetes"),
                "{reason}"
            );
            if !unrelated {
                golden("chart-pair.declared.export.json", &repo);
            }
        }
    }

    #[test]
    fn the_chart_prefix_is_joined_once_before_matching_the_provider_scope() {
        let repo = setup("chart_pair_provider_prefix", "helm-umbrella");
        for (env, host) in [
            ("stg", "orders.stg.example.com"),
            ("prd", "orders.example.com"),
        ] {
            let p = format!("charts/shop/values-{env}.yaml");
            edit(&repo, &p, host, &format!("{host}/api"));
        }
        assert!(of(&links(&repo), SHOP).is_empty());
        edit(
            &repo,
            "services/orders/routes.go",
            "/orders/{id}",
            "/api/orders/{id}",
        );
        let e = one(&repo, SHOP, "services/orders/routes.go::orders");
        assert!(
            e["contract"]
                .as_str()
                .unwrap()
                .starts_with("http::GET::/api/orders/")
        );
    }

    #[test]
    fn a_preview_file_without_the_variable_is_left_out() {
        let repo = setup("chart_pair_omit_preview", "helm-umbrella");
        put(
            &repo,
            "charts/shop/values-preview.yaml",
            "env: {OTHER_URL: https://preview.example.com}\n",
        );
        one(&repo, SHOP, "services/orders/routes.go::orders");
    }

    #[test]
    fn a_values_only_chart_gives_its_value_in_every_environment() {
        let repo = setup("chart_pair_values_only", "helm-umbrella");
        for env in ["prd", "stg"] {
            fs::remove_file(repo.join(format!("charts/shop/values-{env}.yaml"))).unwrap();
        }
        let values = "charts/shop/values.yaml";
        let mut base = fs::read_to_string(repo.join(values)).unwrap();
        base.push_str("\nenv: {ORDERS_URL: https://orders.example.com}\n");
        put(&repo, values, &base);
        edit(
            &repo,
            &format!("{STACK}/values-stg.yaml"),
            "orders.stg.example.com",
            "orders.example.com",
        );
        one(&repo, SHOP, "services/orders/routes.go::orders");
    }

    fn chain_refusal(suite: &str, case: &str) -> PathBuf {
        let repo = setup(&format!("chart_pair_{suite}_chain_{case}"), "helm-umbrella");
        match case {
            "helm_image" => remove_table(&repo, "helm_image"),
            "no_image" => edit(
                &repo,
                &format!("{STACK}/values.yaml"),
                "  image: {repository: acme/orders}\n",
                "",
            ),
            "no_builder" => edit(
                &repo,
                ".github/workflows/build.yml",
                "image_name: acme/orders",
                "image_name: acme/other",
            ),
            "no_input" => edit(
                &repo,
                ".github/workflows/build.yml",
                "image_name: acme/orders",
                "other: acme/orders",
            ),
            "no_file" => fs::remove_file(repo.join("services/orders/Dockerfile")).unwrap(),
            "two_packages" => edit(
                &repo,
                ".github/workflows/build.yml",
                "image_name: acme/jobs",
                "image_name: acme/orders",
            ),
            _ => unreachable!(),
        }
        repo
    }

    #[test]
    fn without_helm_image_the_chart_runs_but_the_call_keeps_todays_answer() {
        let repo = chain_refusal("link", "helm_image");
        let export: Value =
            serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
        assert!(
            export["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["level"] == "inferred"
                    && l["consumer"]
                        .as_str()
                        .is_some_and(|s| s.contains("charts/shop-stack/")
                            && s.ends_with("api.image.repository"))),
            "missing inferred chart image link"
        );
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn a_host_whose_scope_has_no_image_keeps_todays_answer() {
        let repo = chain_refusal("link", "no_image");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn an_image_with_no_builder_keeps_todays_answer() {
        let repo = chain_refusal("link", "no_builder");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn an_absent_image_input_keeps_todays_answer() {
        let repo = chain_refusal("link", "no_input");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn a_missing_dockerfile_keeps_todays_answer() {
        let repo = chain_refusal("link", "no_file");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn two_jobs_in_separate_packages_keep_todays_answer() {
        let repo = chain_refusal("link", "two_packages");
        same_as_without_host(&repo, SHOP);
    }

    fn environment_refusal(suite: &str, case: &str) -> PathBuf {
        let repo = setup(&format!("chart_pair_{suite}_env_{case}"), "helm-umbrella");
        let prod = format!("{STACK}/values-prd.yaml");
        match case {
            "missing_prd" => fs::remove_file(repo.join(&prod)).unwrap(),
            "unlisted" => edit(
                &repo,
                "charts/shop/values-prd.yaml",
                "orders.example.com",
                "unknown.example.com",
            ),
            "disabled" => edit(
                &repo,
                &format!("{STACK}/values.yaml"),
                "enabled: true",
                "enabled: false",
            ),
            "template" => edit(&repo, &prod, "orders.example.com", "'{{ .Values.host }}'"),
            "duplicate" | "different_chart" => {
                put(
                    &repo,
                    "charts/jobs/Chart.yaml",
                    "apiVersion: v2\nname: jobs\nversion: 0.1.0\n",
                );
                put(
                    &repo,
                    "charts/jobs/values.yaml",
                    "image: {repository: registry.example.com/acme/jobs}\ningress: {enabled: true, hosts: [{host: orders.example.com}]}\n",
                );
                if case == "different_chart" {
                    edit(&repo, &prod, "orders.example.com", "unused.example.com");
                } else {
                    edit(&repo, "charts/jobs/values.yaml", "acme/jobs", "acme/orders");
                }
            }
            "different_host" | "different_path" | "command" => {
                put(
                    &repo,
                    "charts/other/Chart.yaml",
                    "apiVersion: v2\nname: other\nversion: 0.1.0\n",
                );
                let value = match case {
                    "different_host" => "https://other.example.com",
                    "different_path" => "https://orders.example.com/other",
                    _ => "$(ORDERS_HOST)",
                };
                put(
                    &repo,
                    "charts/other/values-prd.yaml",
                    &format!("env: {{ORDERS_URL: '{value}'}}\n"),
                );
            }
            "file_name" => fs::rename(
                repo.join(&prod),
                repo.join(format!("{STACK}/values-production.yaml")),
            )
            .unwrap(),
            _ => unreachable!(),
        }
        repo
    }

    #[test]
    fn a_provider_lacking_prd_keeps_todays_answer() {
        let repo = environment_refusal("link", "missing_prd");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn a_prd_value_no_chart_lists_keeps_todays_answer() {
        let repo = environment_refusal("link", "unlisted");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn a_disabled_ingress_keeps_todays_answer() {
        let repo = environment_refusal("link", "disabled");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn a_templated_host_keeps_todays_answer() {
        let repo = environment_refusal("link", "template");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn two_charts_listing_the_host_keep_todays_answer() {
        let repo = environment_refusal("link", "duplicate");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn charts_that_disagree_on_a_host_keep_todays_answer() {
        let repo = environment_refusal("link", "different_host");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn charts_that_disagree_on_a_path_keep_todays_answer() {
        let repo = environment_refusal("link", "different_path");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn environments_pointing_at_different_directories_keep_todays_answer() {
        let repo = environment_refusal("link", "different_chart");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn a_consumer_value_with_a_command_substitution_keeps_todays_answer() {
        let repo = environment_refusal("link", "command");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn environments_match_by_file_name_only() {
        let repo = environment_refusal("link", "file_name");
        same_as_without_host(&repo, SHOP);
    }

    #[test]
    fn the_dockerfiles_for_a_chart_image_must_resolve_to_one_package() {
        let repo = setup("chart_pair_one_package", "image-one-package");
        one(
            &repo,
            "apps/client/client.go::Orders",
            "svc/main.go::orders",
        );
        let repo = setup("chart_pair_two_packages", "image-two-packages");
        for package in ["a", "b"] {
            put(
                &repo,
                &format!("apps/{package}/src/routes.js"),
                "import express from 'express';\nconst app = express();\napp.get('/orders/:id', function order(req, res) { res.end(); });\napp.listen(3000);\n",
            );
        }
        assert_eq!(of(&links(&repo), "apps/client/client.go::Orders").len(), 2);
        same_as_without_host(&repo, "apps/client/client.go::Orders");
    }

    #[test]
    fn workload_values_must_agree_with_the_chart_pair() {
        for (case, value, pairs) in [
            ("agrees", "https://orders.example.com", true),
            ("other", "https://other.example.com", false),
            ("prefix", "https://orders.example.com/other", false),
        ] {
            let repo = setup(&format!("chart_pair_workload_{case}"), "helm-umbrella");
            put(
                &repo,
                "deployment.yaml",
                &format!(
                    "apiVersion: apps/v1\nkind: Deployment\nmetadata: {{name: shop}}\nspec:\n  template:\n    spec:\n      containers:\n        - name: shop\n          image: registry.example.com/acme/shop\n          env:\n            - name: ORDERS_URL\n              value: {value}\n"
                ),
            );
            if pairs {
                one(&repo, SHOP, "services/orders/routes.go::orders");
            } else {
                same_as_without_host(&repo, SHOP);
            }
        }
    }
    #[test]
    fn a_peer_naming_the_variable_keeps_todays_answer() {
        let repo = setup("chart_pair_named_peer", "helm-umbrella");
        let file = repo.join("meada.toml");
        let mut cfg = fs::read_to_string(&file).unwrap();
        cfg.push_str("\n[[peer]]\nrepo = 'example.com/acme/peer'\nbase_url_env = ['ORDERS_URL']\n");
        fs::write(file, cfg).unwrap();
        same_as_without_host(&repo, SHOP);
    }
    #[test]
    fn the_pairing_stays_inside_the_repository() {
        let case = "chart_pair_repo_scope";
        let peer = fixture_repo(
            case,
            "base-url-peer",
            Some("https://example.com/acme/peer.git"),
        );
        let handler = include_str!("../fixtures/image-one-package/svc/main.go");
        put(&peer, "orders/routes.go", handler);
        put(
            &peer,
            "orders/go.mod",
            "module example.com/acme/peer/orders\n\ngo 1.22\n",
        );
        let repo = setup(case, "helm-umbrella");
        let cfg = fs::read_to_string(repo.join("meada.toml")).unwrap();
        fs::write(
            repo.join("meada.toml"),
            cfg + "\n[[peer]]\nrepo = 'example.com/acme/peer'\n",
        )
        .unwrap();
        one(&repo, SHOP, "services/orders/routes.go::orders");
    }
    #[test]
    fn a_template_matching_two_registry_names_keeps_todays_answer() {
        let repo = setup("chart_pair_multi_registry", "image-multi-registry");
        same_as_without_host(&repo, "apps/web/client.go::Orders");
    }

    #[test]
    fn each_unpaired_variable_is_named_with_its_cause() {
        fn lines(repo: &Path, variable: &str) -> Vec<String> {
            let prefix = format!("Base URL {variable}:");
            Engine::open(repo)
                .unwrap()
                .status_report()
                .unwrap()
                .1
                .into_iter()
                .flatten()
                .filter(|l| l.starts_with(&prefix))
                .collect()
        }
        fn cause(repo: &Path, fields: &[&str]) {
            let status = lines(repo, "ORDERS_URL");
            assert_eq!(status.len(), 1, "{status:?}");
            for field in fields {
                assert!(status[0].contains(field), "{field}: {status:?}");
            }
        }
        for (scene, fields) in [
            ("different_host", vec!["disagree", "prd"]),
            ("different_path", vec!["disagree", "prd"]),
            ("command", vec!["disagree", "prd"]),
            ("unlisted", vec!["unknown.example.com", "prd"]),
            (
                "duplicate",
                vec!["prd", "orders.example.com", "charts/jobs", STACK],
            ),
            ("different_chart", vec!["services/jobs", "services/orders"]),
        ] {
            cause(&environment_refusal("status", scene), &fields);
        }
        let repo = environment_refusal("status", "missing_prd");
        edit(
            &repo,
            "charts/shop/values-prd.yaml",
            "orders.example.com",
            "orders.stg.example.com",
        );
        cause(&repo, &["prd", STACK]);

        for (scene, fields) in [
            ("helm_image", vec!["helm_image", "acme/orders"]),
            ("no_image", vec![STACK, "api"]),
            ("no_builder", vec!["provider directory", "acme/orders"]),
            ("no_input", vec!["provider directory", "acme/orders"]),
            ("no_file", vec!["provider directory", "acme/orders"]),
            ("two_packages", vec!["services/jobs", "services/orders"]),
        ] {
            cause(&chain_refusal("status", scene), &fields);
        }

        let repo = setup("chart_pair_status_no_host", "helm-umbrella");
        for env in ["stg", "prd"] {
            put(
                &repo,
                &format!("charts/shop/values-{env}.yaml"),
                "env: {ORDERS_URL: '$(HOST)'}\n",
            );
        }
        cause(&repo, &["no literal host"]);
        for (locale, expected) in [
            (
                "pt_BR.UTF-8",
                "URL base ORDERS_URL: os valores do chart não fornecem host literal",
            ),
            (
                "es_ES.UTF-8",
                "URL base ORDERS_URL: los valores del chart carecen de un host literal",
            ),
        ] {
            let (out, err, ok) = crate::common::meada(&repo, &["status"], "", |cmd| {
                cmd.env("LANG", locale);
            });
            assert!(ok && out.contains(expected), "{locale}: {out} {err}");
        }
        let repo = setup("chart_pair_status_peer", "helm-umbrella");
        let path = repo.join("meada.toml");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(
            &path,
            text + "\n[[peer]]\nrepo='example.com/acme/peer'\nbase_url_env=['ORDERS_URL']\n",
        )
        .unwrap();
        cause(&repo, &["base_url_env"]);
        let repo = setup("chart_pair_status_workload", "helm-umbrella");
        put(
            &repo,
            "deployment.yaml",
            "apiVersion: apps/v1\nkind: Deployment\nmetadata: {name: shop}\nspec:\n  template:\n    spec:\n      containers:\n        - name: shop\n          image: registry.example.com/acme/shop\n          env:\n            - {name: ORDERS_URL, value: 'https://other.example.com'}\n",
        );
        cause(&repo, &["workload"]);
        let repo = setup("chart_pair_status_unread_var", "helm-umbrella");
        for env in ["stg", "prd"] {
            edit(
                &repo,
                &format!("charts/shop/values-{env}.yaml"),
                "ORDERS_URL",
                "UNUSED_URL",
            );
        }
        assert!(lines(&repo, "ORDERS_URL").is_empty());
        assert!(lines(&repo, "UNUSED_URL").is_empty());
        let repo = setup(
            "chart_pair_status_uncertain_builder",
            "image-multi-registry",
        );
        let status = lines(&repo, "SHOP_URL");
        assert_eq!(status.len(), 1, "{status:?}");
        assert!(
            status[0].contains("builder") && status[0].contains("acme/shop"),
            "{status:?}"
        );
    }
}

mod chart_decisions {
    use super::*;
    use std::fs;
    const CALL: &str = "example.com/acme/mono::web/src/api.ts::runJob::fetch#0";
    const B: &str = "example.com/acme/mono::svc-b/routes.go::Routes.run";
    const C: &str = "example.com/acme/mono::svc-c/main.go::run";
    const VALUES: &str = "charts/service/values.yaml";
    fn setup(case: &str, prepared: bool) -> PathBuf {
        let repo = fixture_repo(
            case,
            "base-url-mono",
            Some("https://example.com/acme/mono.git"),
        );
        fs::remove_file(repo.join("docker-compose.yml")).unwrap();
        if prepared {
            fs::write(repo.join("extra.yaml"),"apiVersion: v1\nkind: Service\nmetadata: {name: unrelated}\nspec:\n  selector: {app: other}\n  ports: [{port: 8000, targetPort: 8000}]\n").unwrap();
        }
        repo
    }
    fn capture(repo: &Path) -> (Vec<Value>, Vec<Value>) {
        let e: Value =
            serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap();
        (
            e["links"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["consumer"] == CALL)
                .cloned()
                .collect(),
            e["open_items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["call"] == CALL)
                .cloned()
                .collect(),
        )
    }
    fn no_direct(repo: &Path) {
        let p = repo.join("meada.toml");
        let mut cfg: toml::Table = toml::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        assert!(cfg.remove("base_url").is_some());
        fs::write(p, toml::to_string(&cfg).unwrap()).unwrap();
    }
    fn replace(repo: &Path, path: &str, old: &str, new: &str) {
        let p = repo.join(path);
        let s = fs::read_to_string(&p).unwrap();
        assert_eq!(s.matches(old).count(), 1, "{path}");
        fs::write(p, s.replace(old, new)).unwrap();
    }
    fn chosen(repo: &Path, site: &str) {
        let (edges, items) = capture(repo);
        assert!(items.is_empty(), "{items:?}");
        assert_eq!(edges.len(), 1, "{edges:?}");
        assert_eq!(edges[0]["provider"], site);
        assert_eq!(edges[0]["level"], "declared");
        assert_eq!(edges[0]["by"], "human");
    }
    fn review(repo: &Path, mode: &str) -> Vec<String> {
        let (out, err, ok) =
            crate::common::meada(repo, &["decide", "--list", "--changes", mode], "", |_| {});
        assert!(ok, "{out}\n{err}");
        out.lines()
            .filter(|line| line.contains(CALL))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn chart_only_evidence_requires_its_chart_and_builder() {
        for remove in [VALUES, ".github/workflows/chart.yml"] {
            let case = if remove == VALUES {
                "chart_source_removed"
            } else {
                "chart_build_removed"
            };
            let repo = setup(case, false);
            no_direct(&repo);
            let (edges, items) = capture(&repo);
            assert!(items.is_empty());
            assert_eq!(edges.len(), 1, "{edges:?}");
            assert_eq!(edges[0]["provider"], C);
            assert_eq!(edges[0]["level"], "declared");
            assert!(
                edges[0]["reason"]
                    .as_str()
                    .unwrap()
                    .contains("charts/service")
            );
            fs::remove_file(repo.join(remove)).unwrap();
            let (edges, _) = capture(&repo);
            assert!(
                edges.iter().all(|e| e["level"] != "declared"
                    && !e["reason"].as_str().unwrap().contains("charts/service")),
                "{edges:?}"
            );
        }
    }

    #[test]
    fn an_unmatched_chart_prefix_preserves_the_original_direct_request() {
        let repo = setup("chart_unmatched_prefix", false);
        replace(
            &repo,
            "charts/web/values.yaml",
            "https://service.example.com",
            "https://service.example.com/v1",
        );
        let (edges, items) = capture(&repo);
        assert_eq!(edges.len(), 1, "{edges:?}");
        assert_eq!(edges[0]["provider"], B);
        assert_eq!(edges[0]["contract"], "http::POST::/run");
        assert_eq!(edges[0]["level"], "declared");
        assert!(items.is_empty(), "{items:?}");
        let e: Value =
            serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
        let requests: Vec<_> = e["consumers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["site"] == CALL)
            .map(|r| r["contract"].as_str().unwrap())
            .collect();
        assert_eq!(requests, ["http::POST::/run"]);
    }

    #[test]
    fn two_registrations_of_the_same_handler_preserve_one_choice_and_both_sources() {
        let repo = setup("chart_same_handler_alias", false);
        replace(
            &repo,
            VALUES,
            "ghcr.io/acme/service-c",
            "ghcr.io/acme/service-b",
        );
        replace(
            &repo,
            "charts/web/values.yaml",
            "https://service.example.com",
            "https://service.example.com/v1",
        );
        replace(
            &repo,
            "svc-b/routes.go",
            "g.POST(\"/run\", r.run)",
            "g.POST(\"/run\", r.run)\n\tg.POST(\"/v1/run\", r.run)",
        );
        let (edges, items) = capture(&repo);
        assert_eq!(edges.len(), 1, "{edges:?}");
        assert_eq!(edges[0]["provider"], B);
        assert_eq!(edges[0]["level"], "declared");
        let why = edges[0]["reason"].as_str().unwrap();
        assert!(
            why.contains("meada.toml") && why.contains("charts/service"),
            "{why}"
        );
        assert!(items.is_empty(), "{items:?}");
    }

    #[test]
    fn agreeing_direct_and_chart_sources_share_one_declared_handler() {
        let repo = setup("chart_agrees", false);
        replace(&repo, "meada.toml", "dir = \"svc-b\"", "dir = \"svc-c\"");
        let (edges, items) = capture(&repo);
        assert!(items.is_empty());
        assert_eq!(edges.len(), 1, "{edges:?}");
        assert_eq!(edges[0]["provider"], C);
        assert_eq!(edges[0]["level"], "declared");
        let reason = edges[0]["reason"].as_str().unwrap();
        assert!(
            reason.contains("declared for svc-c/") && reason.contains("charts/service"),
            "{reason}"
        );
        fs::remove_file(repo.join(".github/workflows/chart.yml")).unwrap();
        let (direct, items) = capture(&repo);
        assert!(items.is_empty());
        assert_eq!(direct.len(), 1);
        assert_eq!(direct[0]["provider"], C);
        assert_eq!(direct[0]["level"], "declared");
        assert!(
            !direct[0]["reason"]
                .as_str()
                .unwrap()
                .contains("charts/service")
        );
    }

    #[test]
    fn picking_either_helm_conflict_candidate_reopens_at_the_original_site_and_author() {
        let target = format!("{MONO}::http::POST::/run");
        for (index, site) in [(1, B), (2, C)] {
            let repo = setup(&format!("chart_human_{index}"), false);
            fs::write(repo.join("web/src/picked.ts"), "import { runJob } from './api';\nexport function runPicked() { return runJob(); }\n").unwrap();
            assert!(!repo.join("docker-compose.yml").exists());
            let (edges, items) = capture(&repo);
            assert_eq!(items.len(), 1, "{items:?}");
            assert_eq!(
                items[0]["candidate_sites"][&target],
                serde_json::json!([B, C])
            );
            assert_eq!(edges.len(), 2, "{edges:?}");
            assert!(edges.iter().all(|e| e["level"] == "ambiguous"));
            let chart = edges.iter().find(|e| e["provider"] == C).unwrap();
            assert!(chart["reason"].as_str().unwrap().contains("charts/service"));
            run_pick(&repo, CALL, "s\n");
            assert_eq!(capture(&repo).1, items);
            let prompt = run_pick(&repo, CALL, &format!("{index}\n"));
            assert!(prompt.contains(B) && prompt.contains(C), "{prompt}");
            let saved = fs::read_to_string(repo.join("meada.decisions.toml")).unwrap();
            let file: toml::Value = toml::from_str(&saved).unwrap();
            assert_eq!(file["decision"][0]["by"].as_str(), Some("human"));
            assert_eq!(file["decision"][0]["site"].as_str(), Some(site));
            chosen(&repo, site);
            let handler_path = if site == B {
                "svc-b/routes.go"
            } else {
                "svc-c/main.go"
            };
            let predict = || crate::common::of_files(&repo, &[handler_path]);
            let prediction = predict();
            assert_eq!(prediction, meada::engine::with_every_row(predict));
            let (stdout, stderr, ok) = crate::common::meada(
                &repo,
                &["trace", "--files", handler_path, "--affected"],
                "",
                |_| {},
            );
            assert!(ok, "{stderr}");
            assert_eq!(serde_json::from_str::<Value>(&stdout).unwrap(), prediction);
            let picked = crate::common::in_repo(&prediction, MONO, "web/src/picked.ts").unwrap();
            assert_eq!(picked["tier"], "certain", "{picked}");
        }
    }

    // One CI call can publish two images from different inputs.
    #[test]
    fn overlapping_builder_declarations_keep_each_images_source() {
        for reverse in [false, true] {
            let repo = setup(&format!("chart_overlap_{reverse}"), false);
            no_direct(&repo);
            let workflow = repo.join(".github/workflows/chart.yml");
            let source = fs::read_to_string(&workflow).unwrap();
            fs::write(
                &workflow,
                source.replace("ghcr.io/acme/service-", "ghcr.io/acme/unused-"),
            )
            .unwrap();
            fs::write(
                repo.join(".github/workflows/release.yml"),
                "name: build\njobs:\n  release:\n    uses: acme/build@v1\n",
            )
            .unwrap();
            let manifest = repo.join("meada.toml");
            let mut config = fs::read_to_string(&manifest).unwrap();
            let mut builds = [
                ("jobs.*", "svc-b", "service-b"),
                ("jobs.release", "svc-c", "service-c"),
            ];
            if reverse {
                builds.reverse();
            }
            for (at, dir, image) in builds {
                config.push_str(&format!(
                    r#"
[[builder]]
at = "{at}"
callee = "uses"
calls = "acme/build"
inputs = "with"
image = "ghcr.io/acme/{image}"
context = "{dir}"
dockerfile = "{dir}/Dockerfile.helm"
"#
                ));
            }
            fs::write(manifest, config).unwrap();
            for (old, new, expected) in
                [("service-c", "service-b", B), ("service-b", "service-c", C)]
            {
                replace(&repo, VALUES, old, new);
                let (edges, items) = capture(&repo);
                assert!(items.is_empty(), "{items:?}");
                assert_eq!(edges.len(), 1, "{edges:?}");
                assert_eq!(edges[0]["provider"], expected, "reverse={reverse}");
                assert_eq!(edges[0]["level"], "declared");
                let export: Value =
                    serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
                let runner = format!("{MONO}::{VALUES}::app.image.repository");
                let paths: Vec<_> = export["executions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|row| row["workload"] == runner)
                    .map(|row| row["path"].as_str().unwrap())
                    .collect();
                let (directory, handler) = if expected == B {
                    ("svc-b/", "svc-b/routes.go")
                } else {
                    ("svc-c/", "svc-c/main.go")
                };
                assert!(paths.contains(&handler), "{paths:?}");
                assert!(paths.iter().all(|p| p.starts_with(directory)), "{paths:?}");
            }
            replace(
                &repo,
                "meada.toml",
                "ghcr.io/acme/service-b",
                "ghcr.io/acme/service-c",
            );
            assert!(
                capture(&repo)
                    .0
                    .iter()
                    .all(|edge| edge["level"] != "declared")
            );
            let export: Value =
                serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
            let runner = format!("{MONO}::{VALUES}::app.image.repository");
            let rows: Vec<_> = export["executions"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["workload"] == runner)
                .collect();
            for file in ["svc-b/routes.go", "svc-c/main.go"] {
                assert!(rows.iter().any(|r| r["path"] == file), "{rows:?}");
            }
            assert!(rows.iter().all(|r| r["level"] == "inferred"), "{rows:?}");
        }
    }

    #[test]
    fn moving_a_repository_level_builder_reopens_the_saved_choice() {
        let repo = setup("chart_moved_ci_call", false);
        let workflow = repo.join(".github/workflows/chart.yml");
        let source = fs::read_to_string(&workflow).unwrap();
        // The native workflow still supplies the client image.
        fs::write(
            &workflow,
            source.replace("ghcr.io/acme/service-c", "ghcr.io/acme/unused"),
        )
        .unwrap();
        let manifest = repo.join("meada.toml");
        let mut config = fs::read_to_string(&manifest).unwrap();
        config.push_str(
            r#"
[[builder]]
files = "ci/*.yml"
at = "include[*]"
callee = "component"
calls = "acme/build"
inputs = "inputs"
image = "{image}"
context = "{context}"
dockerfile = "{dockerfile}"
"#,
        );
        fs::write(manifest, config).unwrap();
        let dir = repo.join("ci");
        fs::create_dir(&dir).unwrap();
        let build = dir.join("build.yml");
        fs::write(&build, "include:\n  - component: acme/build@v1\n    inputs: {image: ghcr.io/acme/service-c, context: svc-c, dockerfile: svc-c/Dockerfile.helm}\n").unwrap();
        let (_, items) = capture(&repo);
        assert_eq!(items.len(), 1);
        run_pick(&repo, CALL, "2\n");
        chosen(&repo, C);
        crate::common::commit_all(&repo, "save handler");
        let saved = fs::read(repo.join("meada.decisions.toml")).unwrap();
        fs::rename(build, dir.join("release.yml")).unwrap();
        let (edges, items) = capture(&repo);
        assert_eq!(items.len(), 1, "{edges:?}");
        for mode in ["uncommitted", "HEAD~1..HEAD"] {
            if mode != "uncommitted" {
                crate::common::commit_all(&repo, "move build call");
            }
            let lines = review(&repo, mode);
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(lines[0].contains("human"), "{lines:?}");
            assert_eq!(fs::read(repo.join("meada.decisions.toml")).unwrap(), saved);
        }
    }

    #[test]
    fn a_chart_redirect_reviews_the_saved_call_once_and_keeps_its_author() {
        for prepared in [false, true] {
            let repo = setup(&format!("chart_redirect_{prepared}"), prepared);
            run_pick(&repo, CALL, "2\n");
            chosen(&repo, C);
            crate::common::commit_all(&repo, "record handler");
            let saved = fs::read(repo.join("meada.decisions.toml")).unwrap();
            let p = repo.join(VALUES);
            let chart = fs::read_to_string(&p).unwrap();
            fs::write(&p, chart + "\nunrelated: true\n").unwrap();
            chosen(&repo, C);
            assert!(review(&repo, "uncommitted").is_empty());
            crate::common::commit_all(&repo, "edit unrelated value");
            chosen(&repo, C);
            assert!(review(&repo, "HEAD~1..HEAD").is_empty());
            replace(
                &repo,
                VALUES,
                "ghcr.io/acme/service-c",
                "ghcr.io/acme/service-b",
            );
            assert!(repo.join("svc-b/routes.go").is_file() && repo.join("svc-c/main.go").is_file());
            for mode in ["uncommitted", "HEAD~1..HEAD"] {
                if mode != "uncommitted" {
                    crate::common::commit_all(&repo, "redirect chart");
                }
                let (edges, items) = capture(&repo);
                assert!(edges.iter().all(|e| e["by"].is_null()), "{edges:?}");
                assert!(edges.iter().any(|e| e["provider"] == B), "{edges:?}");
                assert_eq!(items.len(), 1, "{items:?}");
                let lines = review(&repo, mode);
                assert_eq!(lines.len(), 1, "{lines:?}");
                assert!(lines[0].contains("human"), "{lines:?}");
                assert!(
                    lines[0].contains("eligible handlers or routing evidence changed"),
                    "{lines:?}"
                );
                assert_eq!(fs::read(repo.join("meada.decisions.toml")).unwrap(), saved);
            }
        }
    }
}
