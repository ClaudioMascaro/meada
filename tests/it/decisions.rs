use crate::common;

use std::fs;

use common::{
    TRACK, assert_golden, assert_golden_but_indexed_commit, chain, decisions, fixture_repo,
    without_processes,
};
use meada::engine::{Direction, Engine, Start};

#[test]
fn decisions_link_the_ambiguous_path_and_the_dynamic_url_at_the_level_decided() {
    let (web, _, _) = chain("decided_export");
    decisions(&web, "chain-web");

    let export = Engine::open(&web).unwrap().export().unwrap();

    assert_golden("chain-web.decided.export.json", &without_processes(&export));
}

#[test]
fn legacy_repository_picks_keep_a_uniquely_documented_contract_on_reopen_and_prune() {
    let (web, _, catalog) = chain("decisions_legacy_document");
    for path in ["app/api/health/route.ts", "app/api/events/route.ts"] {
        fs::remove_file(catalog.join(path)).unwrap();
    }
    let document = "openapi: 3.0.3
info: {title: Catalog, version: '1'}
paths:
  /api/health:
    get: {responses: {'200': {description: ok}}}
  /api/events:
    post: {responses: {'202': {description: accepted}}}
";
    fs::write(catalog.join("openapi.yaml"), document).unwrap();
    decisions(&web, "chain-web");
    let path = web.join("meada.decisions.toml");
    let original = fs::read_to_string(&path)
        .unwrap()
        .replace("gateway::http", "catalog::http");
    fs::write(&path, &original).unwrap();
    for _ in 0..2 {
        let export: serde_json::Value =
            serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
        for (call, route, author, probability) in [
            (common::HEALTH, "GET /api/health", "human", None),
            (TRACK, "POST /api/events", "openrouter/jev", Some(0.62)),
        ] {
            let links: Vec<_> = export["links"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|l| l["consumer"] == call)
                .collect();
            assert_eq!(links[0]["document"], links[0]["provider"]);
            assert!(
                matches!(links.as_slice(), [link] if link["level"] == "decided"
                && link["provider"] == format!("example.com/chain/catalog::openapi.yaml::{route}")
                && link["by"] == author
                && link["p"].as_f64() == probability),
                "{links:?}"
            );
            assert!(
                export["open_items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|item| item["call"] != call)
            );
        }
        assert!(
            export["stale_decisions"]
                .as_array()
                .is_none_or(Vec::is_empty)
        );
        let (_, err, ok) = common::meada(&web, &["decide", "--prune"], "", |_| {});
        assert!(ok, "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
}

#[test]
fn a_documentary_pick_stays_on_its_operation_when_a_handler_appears() {
    let (web, _, catalog) = chain("decisions_select_document");
    let source = catalog.join("app/api/health/route.ts");
    let handler = fs::read(&source).unwrap();
    fs::remove_file(&source).unwrap();
    let document = "openapi: 3.0.3\ninfo: {title: Catalog, version: '1'}\npaths:\n  /api/health:\n    get: {responses: {'200': {description: ok}}}\n";
    for file in ["openapi.yaml", "alt.openapi.yaml"] {
        fs::write(catalog.join(file), document).unwrap();
    }
    let operation = "example.com/chain/catalog::openapi.yaml::GET /api/health";
    let target = "example.com/chain/catalog::http::GET::/api/health";
    let items = Engine::open(&web).unwrap().local_items().unwrap();
    let item = items.iter().find(|i| i.id == common::HEALTH).unwrap();
    let sites: Vec<_> = item.candidates.iter().map(|c| c.site.as_str()).collect();
    assert!(
        sites.contains(&"example.com/chain/catalog::alt.openapi.yaml::GET /api/health"),
        "{sites:?}"
    );
    let index = sites.iter().position(|s| *s == operation).unwrap() + 1;
    let graph: serde_json::Value =
        serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
    let offered = graph["open_items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["call"] == common::HEALTH)
        .unwrap();
    assert_eq!(
        offered["candidate_documents"][target],
        serde_json::json!([
            "example.com/chain/catalog::alt.openapi.yaml::GET /api/health",
            operation
        ])
    );
    assert!(
        offered["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == target)
    );
    let (dry, err, ok) = common::meada(
        &web,
        &["decide", "--dry-run", "--item", common::HEALTH],
        &format!("{index}\n"),
        |_| {},
    );
    assert!(
        ok && dry.contains(&format!("document = \"{operation}\"")),
        "{dry} {err}"
    );
    assert!(common::written(&web).is_none());
    let (out, err, ok) = common::meada(
        &web,
        &["decide", "--item", common::HEALTH],
        &format!("{index}\n"),
        |_| {},
    );
    assert!(
        ok && out.contains("documented HTTP contract"),
        "{out}\n{err}"
    );
    let saved = common::written(&web).unwrap();
    let file: toml::Value = toml::from_str(&saved).unwrap();
    let d = &file["decision"][0];
    assert_eq!(d["target"].as_str(), Some(target));
    assert_eq!(d["document"].as_str(), Some(operation));
    assert!(d.get("site").is_none());
    assert_eq!(d["by"].as_str(), Some("human"));
    for invalid in [
        operation.replace("catalog::", "other::"),
        operation.replace("openapi.yaml", "../openapi.yaml"),
        operation.replace("GET /api/health", "GET /api/health?extra"),
        operation.replace("GET", "BREW"),
    ] {
        let mut record = saved.replace(operation, &invalid);
        if invalid.contains("BREW") {
            record = record.replace("::http::GET::", "::http::BREW::");
        }
        fs::write(web.join("meada.decisions.toml"), record).unwrap();
        assert!(Engine::open(&web).is_err(), "{invalid}");
    }
    let both = saved.replace(
        "document = ",
        &format!("site = \"{operation}\"\ndocument = "),
    );
    fs::write(web.join("meada.decisions.toml"), both).unwrap();
    assert!(Engine::open(&web).is_err());
    fs::write(web.join("meada.decisions.toml"), &saved).unwrap();
    let export = || {
        serde_json::from_str::<serde_json::Value>(&Engine::open(&web).unwrap().export().unwrap())
            .unwrap()
    };
    let chosen = |g: &serde_json::Value| {
        g["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["consumer"] == common::HEALTH && l["level"] == "decided")
            .cloned()
            .collect::<Vec<_>>()
    };
    let handler_test = "app/api/health/route.test.ts";
    for add_handler in [false, true] {
        if add_handler {
            fs::write(&source, &handler).unwrap();
            fs::write(
                catalog.join(handler_test),
                "import { GET } from './route'; export function checkHealth() { return GET(); }",
            )
            .unwrap();
        }
        let graph = export();
        assert!(
            matches!(chosen(&graph).as_slice(), [l] if l["provider"] == operation && l["document"] == operation && l["by"] == "human"),
            "{:?}",
            chosen(&graph)
        );
        assert!(
            graph["open_items"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|i| i["call"] != common::HEALTH)
        );
    }
    let trace = Engine::open(&web)
        .unwrap()
        .trace(Start::From(common::HEALTH), Direction::Down, None)
        .unwrap();
    assert!(
        trace.contains("openapi.yaml") && !trace.contains("app/api/health/route.ts"),
        "{trace}"
    );
    let changed = common::of_files(&catalog, &["openapi.yaml"]);
    assert_eq!(
        common::in_repo(&changed, "example.com/chain/web", "src/status.ts").unwrap()["tier"],
        "certain"
    );
    assert!(
        common::in_repo(&changed, "example.com/chain/catalog", handler_test)
            .is_none_or(|row| row["tier"] != "certain")
    );
    let changed = common::of_files(&catalog, &["app/api/health/route.ts"]);
    assert_eq!(
        common::in_repo(&changed, "example.com/chain/catalog", handler_test).unwrap()["tier"],
        "certain"
    );
    assert!(
        common::in_repo(&changed, "example.com/chain/web", "src/status.ts")
            .is_none_or(|r| r["tier"] != "certain")
    );
    common::commit_all(&web, "record the documented choice");
    fs::write(web.join("notes.md"), "Unrelated edit.\n").unwrap();
    let (out, err, ok) = common::meada(
        &web,
        &["decide", "--list", "--changes", "uncommitted"],
        "",
        |_| {},
    );
    assert!(ok && !out.contains(common::HEALTH), "{out} {err}");
    fs::remove_file(catalog.join("openapi.yaml")).unwrap();
    let graph = export();
    assert!(chosen(&graph).is_empty());
    assert_eq!(
        graph["open_items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["call"] == common::HEALTH)
            .count(),
        1
    );
    let (_, err, ok) = common::meada(&web, &["decide", "--prune"], "", |_| {});
    assert!(ok, "{err}");
    assert_eq!(common::written(&web).unwrap(), saved);
}

#[test]
fn a_decision_applies_from_a_peer_that_queries_the_workspace() {
    let (web, _, catalog) = chain("decided_peer");
    decisions(&web, "chain-web");

    let export = Engine::open(&catalog).unwrap().export().unwrap();

    assert_golden(
        "chain-catalog.decided.export.json",
        &without_processes(&export),
    );
}

#[test]
fn trace_crosses_decided_links_into_the_provider_and_the_footer_says_decided() {
    let (web, _, _) = chain("decided_trace");
    decisions(&web, "chain-web");

    let answer = Engine::open(&web)
        .unwrap()
        .trace(Start::From("dashboard"), Direction::Down, None)
        .unwrap();

    assert_golden("chain.decided.trace-down.txt", &answer);
}

#[test]
fn context_shows_a_decided_link_with_its_level_and_reason() {
    let (web, _, _) = chain("decided_context");
    decisions(&web, "chain-web");
    let engine = Engine::open(&web).unwrap();

    for name in ["health", "track"] {
        let answer = engine.context(name, None).unwrap();
        assert_golden(&format!("chain-web.decided.context-{name}.txt"), &answer);
    }
}

fn decisions_error(case: &str, toml: &str) -> String {
    let repo = fixture_repo(case, "ts-basic", Some("https://example.com/acme/web.git"));
    fs::write(repo.join("meada.decisions.toml"), toml).unwrap();
    let error = Engine::open(&repo)
        .err()
        .expect("an invalid meada.decisions.toml fails")
        .to_string();
    error.replace(repo.to_str().unwrap(), "<repo>")
}

#[test]
fn invalid_decisions_errors_name_file_line_and_key() {
    let head = "[[decision]]\nkind = \"dynamic-url\"\ncall = \"a::b::c#0\"\n";
    let tail = "target = \"x/y::http::GET::/z\"\nby = \"human\"\n";
    for (case, toml, expected) in [
        (
            "decisions_unknown",
            format!("{head}{tail}branch = \"main\"\n"),
            "<repo>/meada.decisions.toml:6: `decision.branch` is not a meada.decisions.toml key",
        ),
        (
            "decisions_later",
            "resource = 1\n".to_string(),
            "<repo>/meada.decisions.toml:1: `resource` is not a meada.decisions.toml key",
        ),
        (
            "decisions_kind",
            format!("{}{tail}", head.replace("dynamic-url", "merge")),
            "<repo>/meada.decisions.toml:2: `decision.kind`: is not one of the values it accepts \
             (`ambiguous-link`, `dynamic-url`)",
        ),
        (
            "decisions_missing",
            format!("{head}by = \"human\"\n"),
            "<repo>/meada.decisions.toml:1: `decision.target` is missing",
        ),
        (
            "decisions_human_p",
            format!("{head}{tail}p = 0.5\n"),
            "<repo>/meada.decisions.toml:1: `decision`: `p` is for a model, not for `human`",
        ),
        (
            "decisions_model_without_p",
            format!("{head}{}", tail.replace("human", "some/model")),
            "<repo>/meada.decisions.toml:1: `decision`: `p` is missing for a model",
        ),
        (
            "decisions_p_range",
            format!("{head}{}p = 1.5\n", tail.replace("human", "some/model")),
            "<repo>/meada.decisions.toml:1: `decision`: `p` must be between 0 and 1",
        ),
        (
            "decisions_syntax",
            "[[decision]\nkind = 1\n".to_string(),
            "<repo>/meada.decisions.toml:1: ",
        ),
    ] {
        let error = decisions_error(case, &toml);
        assert!(error.starts_with(expected), "{case}: {error}");
    }
}

#[test]
fn a_decision_that_no_longer_fits_is_ignored() {
    let (web, _, _) = chain("decided_unfit");
    decisions(&web, "chain-web-unfit");

    let export = Engine::open(&web).unwrap().export().unwrap();

    let (core, _) = export.split_once(",\n  \"stale_decisions\"").unwrap();
    assert_golden_but_indexed_commit("chain-web.export.json", &format!("{core}\n}}\n"));
    assert_golden("chain-web.unfit.export.json", &without_processes(&export));
}

#[test]
fn a_decision_of_the_wrong_kind_for_its_call_is_ignored() {
    let (web, _, _) = chain("decided_unfit_kind");
    decisions(&web, "chain-web-unfit-kind");

    let export = Engine::open(&web).unwrap().export().unwrap();

    assert_golden(
        "chain-web.unfit-kind.export.json",
        &without_processes(&export),
    );
}

#[test]
fn a_dynamic_url_decision_to_a_route_that_is_no_candidate_is_stale() {
    let (web, _, _) = chain("decided_dynamic_not_candidate");
    let target = "example.com/chain/catalog::http::GET::/api/health";
    let toml = format!(
        "[[decision]]\nkind = \"dynamic-url\"\ncall = \"{TRACK}\"\n\
         target = \"{target}\"\nby = \"human\"\n"
    );
    fs::write(web.join("meada.decisions.toml"), toml).unwrap();

    let export = Engine::open(&web).unwrap().export().unwrap();

    let export: serde_json::Value = serde_json::from_str(&export).unwrap();
    assert_eq!(
        export["stale_decisions"],
        serde_json::json!([{"call": TRACK, "target": target, "cause": "not-candidate"}])
    );
    let links = export["links"].as_array().unwrap();
    assert!(links.iter().all(|l| l["level"] != "decided"), "{links:?}");
}

#[test]
fn inserting_a_line_above_a_decided_call_leaves_the_decision_applied() {
    let (web, _, _) = chain("decided_insert");
    decisions(&web, "chain-web");
    let status = web.join("src/status.ts");
    let src = fs::read_to_string(&status).unwrap();
    fs::write(&status, format!("// a new first line\n{src}")).unwrap();

    let export = Engine::open(&web).unwrap().export().unwrap();

    let export: serde_json::Value = serde_json::from_str(&export).unwrap();
    let levels: Vec<&str> = (export["links"].as_array().unwrap().iter())
        .map(|l| l["level"].as_str().unwrap())
        .collect();
    assert_eq!(levels.iter().filter(|l| **l == "decided").count(), 2);
    assert!(!levels.contains(&"ambiguous"));
}

#[test]
fn a_changed_decisions_file_is_picked_up_and_exports_what_a_cold_copy_does() {
    let (web, _, _) = chain("decided_edit");
    decisions(&web, "chain-web");
    let before = Engine::open(&web).unwrap().export().unwrap();
    decisions(&web, "chain-web-health");

    let refreshed = Engine::open(&web).unwrap().export().unwrap();

    let (cold, _, _) = chain("decided_edit_cold");
    decisions(&cold, "chain-web-health");
    assert_ne!(refreshed, before);
    assert_eq!(refreshed, Engine::open(&cold).unwrap().export().unwrap());
}

#[test]
fn declaration_and_top_level_choices_survive_unrelated_lines() {
    let (_, api) = common::xlang_java_mirror(
        "decisions_declaration_witness",
        &["app/api/catalog/route.ts"],
    );
    let root = fixture_repo(
        "decisions_file_witness",
        "base-url-mono",
        Some("https://example.com/acme/mono.git"),
    );
    let top = "web/src/top.ts";
    fs::write(root.join(top), "fetch('/run', {method: 'POST'});\n").unwrap();
    for (repo, path, kind) in [
        (
            &api,
            "src/main/java/com/example/api/CatalogClient.java",
            "declaration",
        ),
        (&root, top, "expression"),
    ] {
        let item = Engine::open(repo)
            .unwrap()
            .local_items()
            .unwrap()
            .into_iter()
            .find(|i| i.path == path && i.candidates.len() >= 2)
            .unwrap();
        let selected = item.candidates[1].site.clone();
        let (_, error, ok) = common::meada(repo, &["decide", "--item", &item.id], "2\n", |_| {});
        assert!(ok, "{error}");
        let record: toml::Value = toml::from_str(&common::written(repo).unwrap()).unwrap();
        assert_eq!(
            record["decision"][0]["witness"]["kind"].as_str(),
            Some(kind)
        );
        let file = repo.join(path);
        let source = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("// unrelated line\n{source}")).unwrap();
        let export = || {
            serde_json::from_str::<serde_json::Value>(
                &Engine::open(repo).unwrap().export().unwrap(),
            )
            .unwrap()
        };
        let result = export();
        let links: Vec<_> = result["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["consumer"] == item.id && l["level"] == "decided")
            .collect();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0]["provider"], selected);
        assert_eq!(links[0]["by"], "human");
        if kind == "declaration" {
            fs::write(file, source.replace("/api/catalog", "/api/orders")).unwrap();
            assert!(
                export()["links"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|l| l["consumer"] != item.id || l["level"] != "decided")
            );
        }
    }
}

#[test]
fn a_tracked_legacy_pick_does_not_transfer_to_an_inserted_expression_at_its_id() {
    let (web, _, _) = chain("decisions_legacy_shift");
    decisions(&web, "chain-web");
    common::commit_all(&web, "pin legacy choices");
    let record = web.join("meada.decisions.toml");
    let repicked = fs::read_to_string(&record)
        .unwrap()
        .replace("chain/gateway::http::GET", "chain/catalog::http::GET");
    fs::write(&record, repicked).unwrap();
    common::commit_all(&web, "repick the same call in the catalog");
    let path = web.join("src/status.ts");
    let old = format!(
        "// unrelated edit before the caller\n{}",
        fs::read_to_string(&path).unwrap()
    );
    fs::write(&path, &old).unwrap();
    let before: serde_json::Value =
        serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
    assert!(
        before["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == common::HEALTH
                && l["level"] == "decided"
                && l["provider"].as_str().unwrap().contains("chain/catalog::"))
    );
    assert!(old.contains("return fetch(\"/api/health\")"));
    fs::write(
        &path,
        old.replacen(
            "return fetch(\"/api/health\")",
            "fetch(\"/api/health\", {cache: 'no-store'});\n  return fetch(\"/api/health\")",
            1,
        ),
    )
    .unwrap();
    let saved = fs::read(web.join("meada.decisions.toml")).unwrap();
    for staged in [false, true] {
        let range = if staged {
            common::commit_all(&web, "insert a separate health request");
            "HEAD~1..HEAD"
        } else {
            "uncommitted"
        };
        let (out, err, ok) =
            common::meada(&web, &["decide", "--list", "--changes", range], "", |_| {});
        assert!(ok && out.contains(common::HEALTH), "{out} {err}");
        let doc: serde_json::Value =
            serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
        assert!(
            !doc["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["consumer"] == common::HEALTH && l["level"] == "decided")
        );
        assert_eq!(fs::read(web.join("meada.decisions.toml")).unwrap(), saved);
    }
    let dir = web.parent().unwrap();
    crate::manifest::list(dir, &crate::manifest::CHAIN, false);
    let (_, err, ok) = crate::manifest::run(dir, "index");
    assert!(ok, "{err}");
    let (out, err, status) = crate::manifest::run_export(dir, "example.com/chain/web");
    assert_eq!(status, Some(0), "{err}");
    let mirrored: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(
        !mirrored["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == common::HEALTH && l["level"] == "decided")
    );
}

#[test]
fn a_tracked_inline_route_caller_keeps_its_normalized_scope_in_a_mirror() {
    let (web, _, _) = chain("decisions_inline_history");
    let src = web.join("src/inline.ts");
    let body = "import express from \"express\";\nconst app = express();\napp.get(\"/probe\", () => {\n  return fetch(\"/api/health\");\n});\n";
    fs::write(&src, body).unwrap();
    let call = "example.com/chain/web::src/inline.ts::GET /probe::fetch#0";
    fs::write(web.join("meada.decisions.toml"), format!("[[decision]]\nkind='ambiguous-link'\ncall='{call}'\ntarget='example.com/chain/catalog::http::GET::/api/health'\nby='human'\n")).unwrap();
    common::commit_all(&web, "pin an inline route consumer");
    let dir = web.parent().unwrap();
    crate::manifest::list(dir, &crate::manifest::CHAIN, false);
    for (source, expected) in [
        (format!("// harmless insertion\n{body}"), 1),
        (
            body.replace(
                "return fetch",
                "fetch('/api/health', {cache:'no-store'});\n  return fetch",
            ),
            0,
        ),
    ] {
        fs::write(&src, source).unwrap();
        let (_, err, ok) = crate::manifest::run(dir, "index");
        assert!(ok, "{err}");
        let (mirrored, err, status) = crate::manifest::run_export(dir, "example.com/chain/web");
        assert_eq!(status, Some(0), "{err}");
        for output in [Engine::open(&web).unwrap().export().unwrap(), mirrored] {
            let doc: serde_json::Value = serde_json::from_str(&output).unwrap();
            assert_eq!(
                doc["links"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|l| l["consumer"] == call && l["level"] == "decided")
                    .count(),
                expected
            );
        }
    }
}

#[test]
fn a_missing_historical_blob_keeps_the_legacy_choice_and_names_the_inspection_gap() {
    let (web, _, _) = chain("decisions_partial_history");
    decisions(&web, "chain-web");
    common::commit_all(&web, "record choices");
    let file = "src/status.ts";
    let old = fs::read_to_string(web.join(file)).unwrap();
    fs::write(web.join(file), format!("// current revision\n{old}")).unwrap();
    common::commit_all(&web, "document the calls");
    let parent = web.parent().unwrap();
    let source = parent.join("source");
    fs::create_dir_all(&source).unwrap();
    let origin = source.join("web");
    if origin.exists() {
        fs::remove_dir_all(&origin).unwrap();
    }
    fs::rename(&web, &origin).unwrap();
    common::git(&origin, &["config", "uploadpack.allowFilter", "true"]);
    common::git(
        parent,
        &[
            "clone",
            "-q",
            "--no-local",
            "--filter=blob:none",
            "source/web",
            "chain-web",
        ],
    );
    common::git(&web, &["remote", "rename", "origin", "fixture"]);
    common::git(
        &web,
        &[
            "remote",
            "add",
            "origin",
            "https://example.com/chain/web.git",
        ],
    );
    fs::write(
        web.join(file),
        format!("// local change\n// current revision\n{old}"),
    )
    .unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
    assert!(
        doc["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == common::HEALTH && l["level"] == "decided")
    );
    let (out, err, ok) = common::meada(
        &web,
        &["decide", "--list", "--changes", "uncommitted"],
        "",
        |_| {},
    );
    assert!(
        ok && out
            .lines()
            .any(|s| s.contains(common::HEALTH) && s.contains("inconclusive")),
        "{out} {err}"
    );
}

#[test]
fn a_reference_readers_pick_survives_naming_the_returned_callback() {
    let repo = fixture_repo(
        "decisions_returned_caller",
        "returned-caller",
        Some("https://example.com/acme/jobs.git"),
    );
    let old = "example.com/acme/jobs::factories.ts::make::fetch#0";
    let current = "example.com/acme/jobs::factories.ts::make.GET /jobs::fetch#0";
    let record = repo.join("meada.decisions.toml");
    let legacy = format!(
        "[[decision]]\nkind = \"dynamic-url\"\ncall = \"{old}\"\ntarget = \"example.com/acme/jobs::http::GET::/tasks\"\nby = \"trial-model\"\np = 0.91\n"
    );
    fs::write(&record, &legacy).unwrap();
    common::commit_all(&repo, "Record the reference reader's choice");
    let export = || -> serde_json::Value {
        serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap()
    };
    let run = |args: &[&str], input: &str| {
        let (out, err, ok) = common::meada(&repo, args, input, |_| {});
        assert!(ok, "{err}");
        out
    };
    let source = repo.join("factories.ts");
    let original = fs::read_to_string(&source).unwrap();
    for text in [
        original.clone(),
        format!("// A comment before the factory.\n{original}"),
    ] {
        fs::write(&source, text).unwrap();
        let graph = export();
        let edges: Vec<_> = graph["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["consumer"] == current)
            .collect();
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0]["level"], "decided");
        assert_eq!(edges[0]["by"], "trial-model");
        assert_eq!(edges[0]["p"], 0.91);
        assert!(
            edges[0]["provider"]
                .as_str()
                .unwrap()
                .ends_with("::GET /tasks")
        );
        assert!(run(&["decide", "--list", "--item", current], "").contains("trial-model"));
        let listed = run(&["decide", "--list", "--item", old], "");
        assert!(
            listed.contains("trial-model") && listed.contains(current),
            "{listed}"
        );
        run(&["decide", "--prune"], "");
        assert_eq!(fs::read_to_string(&record).unwrap(), legacy);
    }
    let routes = repo.join("routes.ts");
    let registered = fs::read_to_string(&routes).unwrap();
    fs::write(&source, &original).unwrap();
    fs::write(repo.join("note.md"), "Independent documentation change.\n").unwrap();
    common::git(&repo, &["add", "note.md"]);
    let review = ["decide", "--list", "--changes", "uncommitted"];
    assert!(run(&review, "").is_empty());
    fs::write(&routes, registered.replace("res.json([])", "res.json([2])")).unwrap();
    let changed = run(&review, "");
    assert_eq!(changed.matches(old).count(), 1, "{changed}");
    assert!(
        changed.contains("trial-model") && changed.contains("0.91"),
        "{changed}"
    );
    let affected: serde_json::Value = serde_json::from_str(&run(
        &["trace", "--changes", "uncommitted", "--affected"],
        "",
    ))
    .unwrap();
    assert!(
        affected["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "factories.ts"
                && f["level"] == "decided"
                && f["by"] == "trial-model")
    );
    fs::write(
        &routes,
        format!("{registered}\napp.get('/tasks', (req, res) => res.json([1]));\n"),
    )
    .unwrap();
    let open = export();
    assert_eq!(
        open["open_items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["call"] == current)
            .count(),
        1
    );
    assert!(
        !open["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == current && l["level"] == "decided")
    );
    run(&["decide", "--item", old], "2\n");
    let saved: toml::Value = toml::from_str(&fs::read_to_string(&record).unwrap()).unwrap();
    let rows = saved["decision"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["call"].as_str(), Some(current));
    assert_eq!(rows[0]["by"].as_str(), Some("human"));
    assert!(
        export()["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == current
                && l["provider"] == rows[0]["site"].as_str().unwrap()
                && l["level"] == "decided")
    );
    let both = format!("{}\n{legacy}", fs::read_to_string(&record).unwrap());
    fs::write(&record, &both).unwrap();
    assert!(
        !export()["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == current && l["level"] == "decided")
    );
    run(&["decide", "--prune"], "");
    assert_eq!(fs::read_to_string(&record).unwrap(), both);
    run(&["decide", "--item", current], "1\n");
    let replaced: toml::Value = toml::from_str(&fs::read_to_string(&record).unwrap()).unwrap();
    assert_eq!(replaced["decision"].as_array().unwrap().len(), 1);
}

#[test]
fn a_legacy_factory_ordinal_never_replays_on_an_earlier_inserted_fetch() {
    let repo = fixture_repo(
        "decisions_returned_insert",
        "returned-caller",
        Some("https://example.com/acme/jobs.git"),
    );
    let old = "example.com/acme/jobs::factories.ts::make::fetch#1";
    let current = "example.com/acme/jobs::factories.ts::make.GET /jobs::fetch#0";
    let source = repo.join("factories.ts");
    let original = fs::read_to_string(&source).unwrap().replace(
        "  return async",
        "  fetch(opts.ping + '/tasks');\n  return async",
    );
    fs::write(&source, &original).unwrap();
    let legacy = format!(
        "[[decision]]\nkind = \"dynamic-url\"\ncall = \"{old}\"\ntarget = \"example.com/acme/jobs::http::GET::/tasks\"\nby = \"human\"\n"
    );
    let file = repo.join("meada.decisions.toml");
    fs::write(&file, &legacy).unwrap();
    common::commit_all(&repo, "Record the second expression in the factory");
    let graph = || -> serde_json::Value {
        serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap()
    };
    assert!(
        graph()["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == current && l["level"] == "decided")
    );
    fs::write(
        &source,
        original.replace(
            "    const response",
            "    await fetch(opts.other + '/tasks');\n    const response",
        ),
    )
    .unwrap();
    let changed = graph();
    assert!(
        !changed["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["level"] == "decided")
    );
    assert!(
        changed["open_items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["call"] == current)
    );
    let (_, err, ok) = common::meada(&repo, &["decide", "--prune"], "", |_| {});
    assert!(ok, "{err}");
    assert_eq!(fs::read_to_string(&file).unwrap(), legacy);

    // The newly inserted copy belongs to the factory but takes the callback's old ordinal.
    fs::write(
        &source,
        original.replace(
            "  return async",
            "  fetch(opts.url + '/tasks');\n  return async",
        ),
    )
    .unwrap();
    let duplicated = graph();
    assert!(
        !duplicated["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["level"] == "decided"),
        "{duplicated}"
    );
    let (_, err, ok) = common::meada(&repo, &["decide", "--prune"], "", |_| {});
    assert!(ok, "{err}");
    assert_eq!(fs::read_to_string(file).unwrap(), legacy);
}

#[test]
fn a_witness_and_a_legacy_alias_converging_on_one_shifted_call_require_a_choice() {
    let repo = fixture_repo(
        "decisions_returned_convergence",
        "returned-caller",
        Some("https://example.com/acme/jobs.git"),
    );
    let original_id = "example.com/acme/jobs::factories.ts::make.GET /jobs::fetch#0";
    let destination = "example.com/acme/jobs::factories.ts::make.GET /jobs::fetch#1";
    let (_, err, ok) = common::meada(&repo, &["decide", "--item", original_id], "1\n", |_| {});
    assert!(ok, "{err}");
    let source = repo.join("factories.ts");
    let text = fs::read_to_string(&source).unwrap();
    fs::write(
        &source,
        text.replace(
            "    const response",
            "    await fetch(opts.other + '/tasks');\n    const response",
        ),
    )
    .unwrap();
    let file = repo.join("meada.decisions.toml");
    let both = format!(
        "{}\n[[decision]]\nkind = \"dynamic-url\"\ncall = \"example.com/acme/jobs::factories.ts::make::fetch#1\"\ntarget = \"example.com/acme/jobs::http::GET::/tasks\"\nby = \"old-author\"\np = 0.85\n",
        fs::read_to_string(&file).unwrap()
    );
    fs::write(&file, &both).unwrap();
    common::commit_all(&repo, "Save both formats");
    let graph: serde_json::Value =
        serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
    assert!(
        !graph["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == destination && l["level"] == "decided"),
        "{graph}"
    );
    assert_eq!(
        graph["open_items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["call"] == destination)
            .count(),
        1
    );
    let (_, err, ok) = common::meada(&repo, &["decide", "--prune"], "", |_| {});
    assert!(ok, "{err}");
    assert_eq!(fs::read_to_string(file).unwrap(), both);
}

/// 1.7.0 counted the calls of an object's function with those of the function that builds it. A choice it
/// saved stays on its call, asks again or is left out, and never settles another call.
#[test]
fn a_choice_saved_before_built_functions_were_symbols_never_settles_another_call() {
    const ID: &str = "example.com/acme/jobs::";
    // The witness and the evidence 1.7.0 wrote for each of two calls `fetch(opts.url)` of `make`.
    const WITNESS: &str = "\n[decision.witness]\nkind = \"expression\"\nscope = \"example.com/acme/jobs::make.ts::make\"\ncallee = \"fetch\"\n\
        expression = \"0a0da7329817754c499a587b7f4d2dd21832781438b4b980ad69ab041d463e11\"\n\
        group = \"1a02772fa8562f4c53a84202a4fab7bf15dd1a81cf4c7f8c836d63ca1ab9615b\"\nmatches = 2\n\n\
        [[decision.evidence]]\nsite = \"example.com/acme/jobs::routes.ts::GET /pings\"\nsource = \"de3bc4d7bd670897eaf2de28fb8f2a02ef1574a70fc347f4aebb7f706bf7e2c1\"\n\n\
        [[decision.evidence]]\nsite = \"example.com/acme/jobs::routes.ts::GET /tasks\"\nsource = \"31798188f2d29fd1d2e43dc53d95c858a69ab3b0e2e0d08d2fd1c7ce89396214\"\n\n\
        [[decision.evidence]]\nsite = \"example.com/acme/jobs::routes.ts::GET /users\"\nsource = \"6929c3cb9794ac5f223e3f198477cdf2feaa08aab59d9c5783ff2a1e060d6c06\"\n";
    let routes = "import express from 'express';\nconst app = express();\napp.get('/tasks', (req, res) => res.json([]));\n\
        app.get('/users', (req, res) => res.json([]));\napp.get('/pings', (req, res) => res.json([]));\n";
    let inner = "  const api: Jobs = { async list() { return fetch(opts.url); } }; // inner\n";
    let outer = "  fetch(opts.url); // outer\n";
    let start = "export interface Jobs { list(): Promise<any>; }\nexport function make(opts) {\n";
    // Which calls keep their choice while the source is the same: the first call of `make` today had
    // another place in 1.7.0 when the inner one came before it, and no witness says which it was.
    let cases = [
        (
            "inner first",
            [inner, outer],
            WITNESS,
            vec!["inner /tasks", "outer /users"],
        ),
        (
            "inner first, no witness",
            [inner, outer],
            "",
            vec!["outer /users"],
        ),
        (
            "outer first",
            [outer, inner],
            WITNESS,
            vec!["inner /tasks", "outer /users"],
        ),
        (
            "outer first, no witness",
            [outer, inner],
            "",
            vec!["inner /tasks", "outer /users"],
        ),
    ];
    for (n, (case, calls, witness, kept)) in cases.into_iter().enumerate() {
        let repo =
            std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("decisions_built_{n}"));
        let _ = fs::remove_dir_all(&repo);
        fs::create_dir_all(&repo).unwrap();
        let source = format!("{start}{}  return api;\n}}\n", calls.concat());
        let choices: String = (calls.iter().enumerate())
            .map(|(at, call)| {
                let route = if *call == inner { "/tasks" } else { "/users" };
                // 1.5.0 wrote neither the site nor a witness.
                let site = match witness {
                    "" => String::new(),
                    _ => format!("site = \"{ID}routes.ts::GET {route}\"\n{witness}"),
                };
                format!(
                    "[[decision]]\nkind = \"dynamic-url\"\ncall = \"{ID}make.ts::make::fetch#{at}\"\n\
                     target = \"{ID}http::GET::{route}\"\nby = \"human\"\n\
                     {site}\n"
                )
            })
            .collect();
        let package = "{\"name\": \"jobs\", \"dependencies\": {\"express\": \"4\"}}\n";
        for (path, text) in [
            ("package.json", package),
            ("routes.ts", routes),
            ("make.ts", source.as_str()),
            ("meada.decisions.toml", choices.as_str()),
        ] {
            fs::write(repo.join(path), text).unwrap();
        }
        common::git(&repo, &["-c", "init.defaultBranch=main", "init", "-q"]);
        let origin = "https://example.com/acme/jobs.git";
        common::git(&repo, &["remote", "add", "origin", origin]);
        common::commit_all(&repo, "Record two choices");
        let settled = || -> Vec<String> {
            let export = Engine::open(&repo).unwrap().export().unwrap();
            let export: serde_json::Value = serde_json::from_str(&export).unwrap();
            let text = fs::read_to_string(repo.join("make.ts")).unwrap();
            let links = export["links"].as_array().unwrap().iter();
            let mut found: Vec<String> = links
                .filter(|l| l["level"] == "decided")
                .map(|l| {
                    let calls = export["calls"].as_array().unwrap();
                    let call = calls.iter().find(|c| c["id"] == l["consumer"]).unwrap();
                    let at = call["span"]["start"].as_u64().unwrap() as usize;
                    let line = text[at..].lines().next().unwrap();
                    let route = l["contract"].as_str().unwrap().rsplit("::").next().unwrap();
                    format!("{} {route}", line.rsplit("// ").next().unwrap())
                })
                .collect();
            found.sort();
            found
        };
        assert_eq!(settled(), kept, "{case}");
        // The same words in a new call, where 1.7.0 counted the first one: nobody can tell them apart.
        let copied = source.replace(
            "make(opts) {\n",
            "make(opts) {\n  fetch(opts.url); // new\n",
        );
        fs::write(repo.join("make.ts"), copied).unwrap();
        assert!(settled().is_empty(), "{case}: {:?}", settled());
    }
}
