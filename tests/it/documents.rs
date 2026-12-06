use crate::common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{assert_golden, documented_chain, fixture_repo, git, without_processes};
use meada::engine::{self, Direction, Engine, Start};

#[test]
fn document_routes_are_providers_and_merge_with_code_routes() {
    let (web, gateway, _) = documented_chain("documents_export");

    for (repo, name) in [(gateway, "gateway"), (web, "web")] {
        let export = Engine::open(&repo).unwrap().export().unwrap();
        assert_golden(
            &format!("chain-documents-{name}.export.json"),
            &without_processes(&export),
        );
    }
}

#[test]
fn trace_from_web_stops_at_a_documented_only_route() {
    let (web, _, _) = documented_chain("documents_trace");

    let answer = Engine::open(&web)
        .unwrap()
        .trace(Start::From("shipment"), Direction::Down, None)
        .unwrap();

    assert_golden("chain-documents.trace-shipment.txt", &answer);
}

#[test]
fn search_names_the_document_of_a_documented_only_route() {
    let (web, _, _) = documented_chain("documents_search");

    let answer = Engine::open(&web)
        .unwrap()
        .search("shipments", Some("route"), None)
        .unwrap();

    assert_golden("chain-documents.search-shipments.txt", &answer);
}

#[test]
fn context_on_a_merged_route_shows_its_handler_and_documented_fields() {
    let (_, gateway, _) = documented_chain("documents_context");

    let answer = Engine::open(&gateway)
        .unwrap()
        .context("example.com/chain/gateway::src/orders.ts::listOrders", None)
        .unwrap();

    assert_golden("chain-documents.context-orders.txt", &answer);
}

#[test]
fn response_schemas_are_exported_as_shapes() {
    let repo = fixture_repo(
        "documents_shapes_export",
        "documents-shapes",
        Some("https://example.com/documents/shapes.git"),
    );

    let export = Engine::open(&repo).unwrap().export().unwrap();

    assert_golden("documents-shapes.export.json", &without_processes(&export));
}

#[test]
fn status_reports_external_references() {
    let repo = fixture_repo(
        "documents_shapes_status",
        "documents-shapes",
        Some("https://example.com/documents/shapes.git"),
    );
    Engine::open(&repo).unwrap().refresh().unwrap();

    assert_golden(
        "documents-shapes.status.txt",
        &engine::status(&repo).unwrap(),
    );
}

#[test]
fn status_reports_the_documents_it_ignored() {
    let (_, gateway, _) = documented_chain("documents_status");
    Engine::open(&gateway).unwrap().refresh().unwrap();

    assert_golden(
        "chain-documents.status.txt",
        &engine::status(&gateway).unwrap(),
    );
}

fn link_of(web: &std::path::Path, function: &str) -> Option<(String, String)> {
    let export = Engine::open(web).unwrap().export().unwrap();
    let export: serde_json::Value = serde_json::from_str(&export).unwrap();
    let links = export["links"].as_array().unwrap();
    let link = links.iter().find(|l| {
        let consumer = l["consumer"].as_str().unwrap();
        consumer.contains(&format!("::{function}::"))
    })?;
    Some((
        link["level"].as_str().unwrap().into(),
        link["reason"].as_str().unwrap().into(),
    ))
}

#[test]
fn servers_urls_add_hosts_and_server_paths() {
    let (web, _, _) = documented_chain("documents_servers");
    let link = |function| link_of(&web, function);
    let inferred = |reason: &str| Some(("inferred".to_string(), reason.to_string()));

    assert_eq!(link("edgeShipment"), inferred("gateway prefix /gw"));
    assert_eq!(link("euShipment"), inferred("gateway prefix /v3"));
    assert_eq!(
        link("relativeShipment"),
        inferred("gateway prefix /relative/base")
    );
    assert_eq!(link("unsetShipment"), None);
}

#[test]
fn listed_documents_are_read_even_when_ignored_or_oddly_named() {
    let (_, gateway, _) = documented_chain("documents_listed");

    let export = Engine::open(&gateway).unwrap().export().unwrap();

    let export: serde_json::Value = serde_json::from_str(&export).unwrap();
    let strings = |key: &str, field: &str| -> Vec<String> {
        let items = export[key].as_array().unwrap();
        items
            .iter()
            .map(|i| i[field].as_str().unwrap().to_string())
            .collect()
    };
    let documents = strings("documents", "path");
    assert!(documents.contains(&"generated/openapi.yaml".into()));
    assert!(documents.contains(&"docs/api-contract.yaml".into()));
    assert!(!documents.contains(&"docs/missing.yaml".into()));
    let providers = strings("providers", "contract");
    assert!(providers.contains(&"http::GET::/api/generated".into()));
    assert!(providers.contains(&"http::GET::/api/carriers".into()));
}

#[test]
fn search_finds_a_document_by_path_or_title() {
    let (web, gateway, _) = documented_chain("documents_find");
    let engine = Engine::open(&gateway).unwrap();

    let by = |query: &str| engine.search(query, Some("document"), None).unwrap();

    assert_golden(
        "chain-documents.search-document-path.txt",
        &by("orders.openapi"),
    );
    assert_golden("chain-documents.search-document-title.txt", &by("CARRIERS"));
    assert_eq!(by("nothing"), "no matches for `nothing`\n");
    let answer = Engine::open(&web)
        .unwrap()
        .search("openapi", Some("document"), None)
        .unwrap();
    assert!(answer.contains("chain/gateway openapi.yaml"), "{answer}");
    assert!(!answer.contains("vendor"), "{answer}");
}

fn repo(case: &str, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(case).join(name);
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    git(&dir, &["-c", "init.defaultBranch=main", "init", "-q"]);
    let origin = format!("https://example.com/acme/{name}.git");
    git(&dir, &["remote", "add", "origin", &origin]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "fixture"]);
    dir
}

fn client(case: &str, paths: &[&str]) -> PathBuf {
    let calls: String = (paths.iter().enumerate())
        .map(|(n, path)| format!("export const call{n} = () => fetch(\"{path}\");\n"))
        .collect();
    let toml = "[[peer]]\nrepo = \"example.com/acme/shop\"\n";
    repo(
        case,
        "client",
        &[("meada.toml", toml), ("src/client.ts", &calls)],
    )
}

fn openapi(servers: &[&str], paths: &[&str]) -> String {
    let servers: String = servers.iter().map(|s| format!("  - url: {s}\n")).collect();
    let paths: String = paths
        .iter()
        .map(|p| format!("  {p}:\n    get: {{}}\n"))
        .collect();
    let servers = match servers.is_empty() {
        true => String::new(),
        false => format!("servers:\n{servers}"),
    };
    format!("openapi: 3.1.0\n{servers}paths:\n{paths}")
}

#[test]
fn a_documentary_choice_uses_the_server_of_its_own_operation() {
    let (web, gateway, catalog) = crate::common::chain("document_choice_gateway");
    let client = web.join("src/document.ts");
    fs::write(client, "export function load() { return fetch('/a/orders'); }\nexport function crossed() { return fetch('https://alpha.example/b/orders'); }\n").unwrap();
    let server = gateway.join("src/server.ts");
    let mut source = fs::read_to_string(&server).unwrap();
    source.push_str("\napp.get('/a/orders', (_req,res) => res.send('ok'));\n");
    fs::write(server, source).unwrap();
    fs::write(
        gateway.join("public.openapi.yaml"),
        openapi(&["https://alpha.example/b"], &["/orders"]),
    )
    .unwrap();
    let first = catalog.join("a.openapi.yaml");
    let second = catalog.join("b.openapi.yaml");
    fs::write(
        &first,
        openapi(
            &["https://alpha.example/a", "https://beta.example/b"],
            &["/orders"],
        ),
    )
    .unwrap();
    fs::write(&second, openapi(&["https://beta.example/b"], &["/orders"])).unwrap();
    let call = "example.com/chain/web::src/document.ts::load::fetch#0";
    let a = "example.com/chain/catalog::a.openapi.yaml::GET /orders";
    let b = "example.com/chain/catalog::b.openapi.yaml::GET /orders";
    let offers = || {
        Engine::open(&web)
            .unwrap()
            .local_items()
            .unwrap()
            .into_iter()
            .find(|i| i.id == call)
            .unwrap()
            .candidates
            .into_iter()
            .map(|c| c.site)
            .collect::<Vec<_>>()
    };
    let crossed_call = "example.com/chain/web::src/document.ts::crossed::fetch#0";
    let graph: serde_json::Value =
        serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
    let links: Vec<_> = graph["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["consumer"] == crossed_call)
        .collect();
    assert!(
        matches!(links.as_slice(), [l] if l["provider"] == "example.com/chain/gateway::public.openapi.yaml::GET /orders" && l["level"] == "inferred")
    );
    assert!(
        graph["open_items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["call"] != crossed_call)
    );
    fs::write(
        gateway.join("second.openapi.yaml"),
        openapi(&["https://alpha.example/b"], &["/orders"]),
    )
    .unwrap();
    let crossed = Engine::open(&web)
        .unwrap()
        .local_items()
        .unwrap()
        .into_iter()
        .find(|i| i.id.contains("::crossed::"))
        .unwrap();
    assert!(
        crossed
            .candidates
            .iter()
            .all(|c| c.repository != "example.com/chain/catalog")
    );
    assert!(
        crossed
            .candidates
            .iter()
            .any(|c| c.site.ends_with("::public.openapi.yaml::GET /orders"))
    );
    let before = offers();
    assert!(
        before.iter().any(|s| s == a) && !before.iter().any(|s| s == b),
        "{before:?}"
    );
    let pick = before.iter().position(|s| s == a).unwrap() + 1;
    let (_, err, ok) = crate::common::meada(
        &web,
        &["decide", "--item", call],
        &format!("{pick}\n"),
        |_| {},
    );
    assert!(ok, "{err}");
    let original = crate::common::written(&web).unwrap();
    fs::write(&first, openapi(&["https://alpha.example/b"], &["/orders"])).unwrap();
    fs::write(&second, openapi(&["https://alpha.example/a"], &["/orders"])).unwrap();
    let after = offers();
    assert!(
        !after.iter().any(|s| s == a) && after.iter().any(|s| s == b),
        "{after:?}"
    );
    let g: serde_json::Value =
        serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
    assert!(
        g["links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["consumer"] != call || l["level"] != "decided")
    );
    let (_, err, ok) = crate::common::meada(&web, &["decide", "--prune"], "", |_| {});
    assert!(ok, "{err}");
    assert_eq!(crate::common::written(&web).unwrap(), original);
}

#[test]
fn an_operation_server_overrides_its_path_and_root_and_reopens_the_original_pick() {
    let (web, gateway, catalog) = crate::common::chain("document_servers_override");
    fs::write(
        web.join("src/call.ts"),
        "export function call() { return fetch('https://alpha.example/v1/orders'); }",
    )
    .unwrap();
    let path = catalog.join("openapi.yaml");
    let baseline = openapi(&["https://alpha.example/v1"], &["/orders"]);
    fs::write(&path, &baseline).unwrap();
    fs::write(gateway.join("openapi.yaml"), &baseline).unwrap();
    let call = "example.com/chain/web::src/call.ts::call::fetch#0";
    let (_, err, ok) = crate::common::meada(&web, &["decide", "--item", call], "1\n", |_| {});
    assert!(ok, "{err}");
    let record = crate::common::written(&web).unwrap();
    let doc = "example.com/chain/catalog::openapi.yaml::GET /orders";
    assert!(record.contains(doc), "{record}");
    let links = || {
        let graph: serde_json::Value =
            serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
        graph["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["consumer"] == call && l["level"] == "decided")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(matches!(links().as_slice(),[l] if l["document"] == doc));
    let sibling = catalog.join("sibling");
    fs::create_dir_all(&sibling).unwrap();
    fs::write(
        sibling.join("package.json"),
        r#"{"name":"sibling","version":"1.0.0"}"#,
    )
    .unwrap();
    fs::write(sibling.join("server.ts"), "import express from 'express'; const app = express(); app.get('/orders', (_req, res) => res.send('ok'));").unwrap();
    assert!(matches!(links().as_slice(),[l] if l["document"] == doc));
    for replacement in [
        "servers: [{url: https://beta.example/v2}]\n    get: {}",
        "servers: [{url: https://alpha.example/v1}]\n    get: {servers: [{url: https://beta.example/v2}]}",
    ] {
        fs::write(&path, baseline.replace("get: {}", replacement)).unwrap();
        assert!(links().is_empty());
        let item = Engine::open(&web)
            .unwrap()
            .local_items()
            .unwrap()
            .into_iter()
            .find(|i| i.id == call)
            .unwrap();
        assert!(item.candidates.iter().all(|c| c.site != doc));
        let (_, err, ok) = crate::common::meada(&web, &["decide", "--prune"], "", |_| {});
        assert!(ok, "{err}");
        assert_eq!(crate::common::written(&web).unwrap(), record);
        fs::write(&path, &baseline).unwrap();
        assert!(matches!(links().as_slice(),[l] if l["document"] == doc));
    }
}

#[test]
fn a_known_host_can_choose_a_second_document_hidden_by_an_unrelated_service() {
    let (web, gateway, catalog) = crate::common::chain("document_hidden_host");
    fs::write(
        web.join("src/call.ts"),
        "export function call() { return fetch('https://right.example/orders'); }",
    )
    .unwrap();
    let call = "example.com/chain/web::src/call.ts::call::fetch#0";
    fs::write(
        gateway.join("openapi.yaml"),
        openapi(&["https://right.example"], &["/orders"]),
    )
    .unwrap();
    for (left, right) in [("a", "z"), ("z", "a")] {
        for (service, host) in [(left, "left.example"), (right, "right.example")] {
            let dir = catalog.join(service);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("package.json"),
                format!(r#"{{"name":"{service}","version":"1.0.0"}}"#),
            )
            .unwrap();
            fs::write(
                dir.join("openapi.yaml"),
                openapi(&[&format!("https://{host}")], &["/orders"]),
            )
            .unwrap();
        }
        let expected = format!("example.com/chain/catalog::{right}/openapi.yaml::GET /orders");
        let wrong = format!("example.com/chain/catalog::{left}/openapi.yaml::GET /orders");
        let file = web.join("meada.decisions.toml");
        let legacy = format!(
            "[[decision]]\nkind = \"ambiguous-link\"\ncall = \"{call}\"\ntarget = \"example.com/chain/catalog::http::GET::/orders\"\nby = \"human\"\n"
        );
        fs::write(&file, &legacy).unwrap();
        let graph: serde_json::Value =
            serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
        assert!(
            graph["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["consumer"] == call && l["document"] == expected && l["by"] == "human")
        );
        let (_, err, ok) = crate::common::meada(&web, &["decide", "--prune"], "", |_| {});
        assert!(ok, "{err}");
        assert_eq!(fs::read_to_string(&file).unwrap(), legacy);
        fs::remove_file(&file).unwrap();
        let picks = Engine::open(&web)
            .unwrap()
            .local_items()
            .unwrap()
            .into_iter()
            .find(|i| i.id == call)
            .unwrap()
            .candidates;
        assert!(picks.iter().all(|c| c.site != wrong));
        let pick = picks.iter().position(|c| c.site == expected).unwrap() + 1;
        let (_, err, ok) = crate::common::meada(
            &web,
            &["decide", "--item", call],
            &format!("{pick}\n"),
            |_| {},
        );
        assert!(ok, "{err}");
        let graph: serde_json::Value =
            serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
        assert!(
            graph["links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["consumer"] == call && l["document"] == expected && l["by"] == "human")
        );
        fs::remove_file(web.join("meada.decisions.toml")).unwrap();
    }
}

#[test]
fn losing_a_named_base_reopens_a_document_even_when_its_path_still_matches() {
    let (web, gateway, catalog) = crate::common::chain("document_peer_binding");
    let config = web.join("meada.toml");
    let original = fs::read_to_string(&config).unwrap();
    fs::write(&config,original.replace("GATEWAY_URL","SERVICE_URL") + "\n[[peer]]\nrepo = \"example.com/chain/catalog\"\nbase_url_env = [\"SERVICE_URL\"]\n").unwrap();
    fs::write(
        web.join("src/call.ts"),
        "export function call() { return fetch(process.env.SERVICE_URL + '/orders'); }",
    )
    .unwrap();
    for repo in [&catalog, &gateway] {
        fs::write(repo.join("openapi.yaml"), openapi(&[], &["/orders"])).unwrap();
    }
    let call = "example.com/chain/web::src/call.ts::call::fetch#0";
    let (_, err, ok) = crate::common::meada(&web, &["decide", "--item", call], "1\n", |_| {});
    assert!(ok, "{err}");
    let file = crate::common::written(&web).unwrap();
    assert!(file.contains("catalog::openapi.yaml::GET /orders"));
    fs::write(config, original).unwrap();
    let g: serde_json::Value =
        serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
    assert!(
        g["links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["consumer"] != call || l["level"] != "decided")
    );
    assert!(
        g["open_items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["call"] == call)
    );
    assert_eq!(crate::common::written(&web).unwrap(), file);
}

#[test]
fn losing_one_of_two_documented_operations_reopens_with_the_other_one() {
    let (web, _, catalog) = crate::common::chain("document_reopened_sibling");
    let call = "example.com/chain/web::src/call.ts::call::fetch#0";
    fs::write(
        web.join("src/call.ts"),
        "export function call() { return fetch('https://right.example/orders'); }",
    )
    .unwrap();
    for name in ["a", "z"] {
        let dir = catalog.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("package.json"),
            format!(r#"{{"name":"{name}","version":"1.0.0"}}"#),
        )
        .unwrap();
        fs::write(
            dir.join("openapi.yaml"),
            openapi(&["https://right.example"], &["/orders"]),
        )
        .unwrap();
    }
    let candidates = |call: &str| {
        Engine::open(&web)
            .unwrap()
            .local_item(call)
            .unwrap()
            .unwrap()
            .candidates
            .into_iter()
            .map(|c| c.site)
            .collect::<Vec<_>>()
    };
    let pick = |call: &str| {
        let (_, err, ok) = crate::common::meada(&web, &["decide", "--item", call], "1\n", |_| {});
        assert!(ok, "{err}");
    };
    let a = "example.com/chain/catalog::a/openapi.yaml::GET /orders";
    let z = "example.com/chain/catalog::z/openapi.yaml::GET /orders";
    assert_eq!(candidates(call), [a, z]);
    pick(call);
    let record = crate::common::written(&web).unwrap();
    assert!(record.contains(a));
    fs::write(
        catalog.join("a/openapi.yaml"),
        openapi(&["https://wrong.example"], &["/orders"]),
    )
    .unwrap();
    assert_eq!(candidates(call), [z]);
    fs::write(
        web.join("src/call.ts"),
        "export function call() { fetch('/ping'); return fetch('https://right.example/orders'); }",
    )
    .unwrap();
    let call = "example.com/chain/web::src/call.ts::call::fetch#1";
    assert_eq!(candidates(call), [z]);
    let graph = || {
        serde_json::from_str::<serde_json::Value>(&Engine::open(&web).unwrap().export().unwrap())
            .unwrap()
    };
    let before = graph();
    let item = before["open_items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["call"] == call)
        .unwrap();
    assert_eq!(
        item["candidate_documents"]["example.com/chain/catalog::http::GET::/orders"],
        serde_json::json!([z])
    );
    let decided = |g: &serde_json::Value| {
        g["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["consumer"] == call && l["level"] == "decided")
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(decided(&before).is_empty());
    let (_, err, ok) = crate::common::meada(&web, &["decide", "--prune"], "", |_| {});
    assert!(ok, "{err}");
    assert_eq!(crate::common::written(&web).unwrap(), record);
    let (out, err, ok) = crate::common::meada(&web, &["decide", "--item", call], "yes\n", |_| {});
    assert!(
        ok && out.contains("fetch#0") && out.contains("fetch#1"),
        "{out} {err}"
    );
    assert_eq!(candidates(call), [z]);
    pick(call);
    let updated: toml::Value = toml::from_str(&crate::common::written(&web).unwrap()).unwrap();
    assert!(
        matches!(updated["decision"].as_array().unwrap().as_slice(), [row] if row["call"].as_str() == Some(call))
    );
    assert!(
        matches!(decided(&graph()).as_slice(), [l] if l["document"] == z && l["by"] == "human")
    );
}

#[test]
fn a_documented_only_route_served_at_the_serve_prefix_keeps_its_gateway() {
    let case = "document_serve_prefix";
    let shop = repo(
        case,
        "shop",
        &[
            ("meada.toml", "[serve]\nprefix = \"/api\"\n"),
            ("openapi.yaml", &openapi(&["/api"], &["/orders"])),
        ],
    );
    let export: serde_json::Value =
        serde_json::from_str(&Engine::open(&shop).unwrap().export().unwrap()).unwrap();
    let provider = (export["providers"].as_array().unwrap().iter())
        .find(|p| p["contract"] == "http::GET::/orders")
        .unwrap();
    assert_eq!(provider["gateway"], "/api/orders", "{provider}");
    let web = client(case, &["/api/orders"]);
    assert_eq!(
        link_of(&web, "call0"),
        Some(("inferred".into(), "gateway prefix /api".into()))
    );
}

#[test]
fn a_document_attests_a_code_handler_only_at_its_complete_server_url() {
    let case = "document_handler_public_url";
    let shop = repo(
        case,
        "shop",
        &[
            ("meada.toml", "[serve]\n"),
            (
                "src/openapi.yaml",
                &openapi(&["https://right.example/v1"], &["/orders"]),
            ),
            (
                "sibling/package.json",
                r#"{"name":"sibling","version":"1.0.0"}"#,
            ),
            (
                "sibling/server.ts",
                "import express from 'express';\nconst app = express();\napp.get('/v1/orders', (_req, res) => res.send('ok'));\n",
            ),
            (
                "sibling/openapi.yaml",
                &openapi(&["https://wrong.example"], &["/v1/orders"]),
            ),
            (
                "src/server.ts",
                "import express from 'express';\nconst app = express();\napp.get('/orders', (_req, res) => res.send('ok'));\n",
            ),
        ],
    );
    let web = client(
        case,
        &[
            "https://right.example/orders",
            "https://right.example/v1/orders",
        ],
    );
    assert_eq!(link_of(&web, "call0"), None);
    assert_eq!(
        link_of(&web, "call1"),
        Some(("inferred".into(), "gateway prefix /v1".into()))
    );
    let graph: serde_json::Value =
        serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
    let right: Vec<_> = graph["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["consumer"].as_str().unwrap().contains("::call1::"))
        .collect();
    assert!(
        matches!(right.as_slice(), [l] if l["provider"] == "example.com/acme/shop::src/server.ts::GET /orders")
    );
    fs::write(
        shop.join("meada.toml"),
        "[serve]\nhosts = [\"right.example\"]\n",
    )
    .unwrap();
    assert_eq!(link_of(&web, "call0").map(|l| l.0), Some("exact".into()));
}

#[test]
fn a_workload_redirect_reopens_a_document_but_adding_its_handler_preserves_it() {
    documentary_redirect("document_workload_redirect", false);
}

#[test]
fn a_chart_redirect_reopens_a_document_but_adding_its_handler_preserves_it() {
    documentary_redirect("document_chart_redirect", true);
}

fn documentary_redirect(case: &str, chart: bool) {
    let mono = fixture_repo(
        case,
        "base-url-mono",
        Some("https://example.com/acme/mono.git"),
    );
    let manifest = mono.join("docker-compose.yml");
    let compose = fs::read_to_string(&manifest).unwrap();
    fs::remove_file(&manifest).unwrap();
    let charts = fs::read_to_string(mono.join("meada.toml")).unwrap();
    let charts = &charts[charts.find("[[helm_image]]").unwrap()..];
    fs::write(
        mono.join("meada.toml"),
        "[[peer]]\nrepo = \"example.com/acme/description\"\n",
    )
    .unwrap();
    let doc = |host: &str| {
        format!("openapi: 3.1.0\nservers: [{{url: {host}}}]\npaths:\n  /run:\n    post: {{}}\n")
    };
    let peer = repo(
        case,
        "description",
        &[
            ("meada.toml", "[serve]\n"),
            ("openapi.yaml", &doc("https://other.example")),
        ],
    );
    let call = "example.com/acme/mono::web/src/api.ts::runJob::fetch#0";
    let operation = "example.com/acme/description::openapi.yaml::POST /run";
    let picker = |args: &[&str], input: &str| {
        let (out, err, ok) = crate::common::meada(&mono, args, input, |_| {});
        assert!(ok, "{out}\n{err}");
        out
    };
    let select_document = || {
        let options = picker(&["decide", "--list", "--item", call], "");
        let number = options
            .lines()
            .filter_map(|l| l.trim().split_once(") "))
            .find(|(_, label)| label.contains(operation))
            .unwrap_or_else(|| panic!("{options}"))
            .0;
        picker(&["decide", "--item", call], &format!("{number}\n"));
    };
    let links = || {
        let g: serde_json::Value =
            serde_json::from_str(&Engine::open(&mono).unwrap().export().unwrap()).unwrap();
        g["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["consumer"] == call)
            .cloned()
            .collect::<Vec<_>>()
    };
    select_document();
    assert!(matches!(links().as_slice(),[l] if l["document"] == operation));
    let saved = crate::common::written(&mono).unwrap();
    git(
        &mono,
        &[
            "add",
            "--",
            "meada.toml",
            "meada.decisions.toml",
            "docker-compose.yml",
        ],
    );
    git(&mono, &["commit", "-qm", "Record documentary choice"]);
    let (url, level) = if chart {
        let config = mono.join("meada.toml");
        let peers = fs::read_to_string(&config).unwrap();
        let values = mono.join("charts/web/values.yaml");
        let raw = fs::read_to_string(&values).unwrap();
        assert_eq!(raw.matches("https://service.example.com").count(), 1);
        fs::write(
            values,
            raw.replace(
                "https://service.example.com",
                "https://service.example.com:8443",
            ),
        )
        .unwrap();
        fs::write(config, format!("{peers}\n{charts}")).unwrap();
        ("https://service.example.com:8443", "declared")
    } else {
        fs::write(&manifest, compose).unwrap();
        ("http://svc-c:8080", "inferred")
    };
    assert!(
        matches!(links().as_slice(), [l] if l["provider"] == "example.com/acme/mono::svc-c/main.go::run" && l["level"] == level)
    );
    assert_eq!(
        picker(&["decide", "--list", "--changes", "uncommitted"], "")
            .matches(call)
            .count(),
        1
    );
    let open = Engine::open(&mono).unwrap().local_items().unwrap();
    let item = open.iter().find(|i| i.id == call).unwrap();
    assert!(item.candidates.iter().all(|c| c.site != operation));
    picker(&["decide", "--prune"], "");
    assert_eq!(crate::common::written(&mono).unwrap(), saved);
    if chart {
        fs::write(
            peer.join("openapi.yaml"),
            doc("https://service.example.com:9443"),
        )
        .unwrap();
        let open = Engine::open(&mono).unwrap().local_items().unwrap();
        assert!(
            open.iter()
                .find(|i| i.id == call)
                .unwrap()
                .candidates
                .iter()
                .all(|c| c.site != operation)
        );
    }
    fs::write(peer.join("openapi.yaml"), doc(url)).unwrap();
    select_document();
    let url_file = if chart {
        mono.join("charts/web/values.yaml")
    } else {
        manifest.clone()
    };
    let raw = fs::read_to_string(&url_file).unwrap();
    assert_eq!(raw.matches(url).count(), 1);
    fs::write(
        &url_file,
        raw.replace(
            url,
            if chart {
                "https://SERVICE.EXAMPLE.COM:8443"
            } else {
                "http://SVC-C:8080"
            },
        ),
    )
    .unwrap();
    assert!(matches!(links().as_slice(), [l] if l["document"] == operation));
    fs::write(peer.join("server.ts"),"import express from 'express';\nconst app = express();\napp.post('/run', (_req, res) => res.send('ok'));\n").unwrap();
    assert!(matches!(links().as_slice(), [l] if l["document"] == operation && l["by"] == "human"));
    let saved = crate::common::written(&mono).unwrap();
    fs::write(
        &url_file,
        raw.replace(
            url,
            if chart {
                "https://service.example.com:9443"
            } else {
                "http://svc-c:8081"
            },
        ),
    )
    .unwrap();
    assert!(links().iter().all(|l| l["level"] != "decided"));
    picker(&["decide", "--prune"], "");
    assert_eq!(crate::common::written(&mono).unwrap(), saved);
}

#[test]
fn a_root_strip_keeps_the_documented_url_of_a_sibling_service_in_the_picker() {
    let (web, gateway, catalog) = crate::common::chain("document_sibling_strip");
    fs::write(
        web.join("src/call.ts"),
        "export function call() { return fetch('https://right.example/v1/internal/orders'); }",
    )
    .unwrap();
    let call = "example.com/chain/web::src/call.ts::call::fetch#0";
    fs::create_dir_all(catalog.join("sibling")).unwrap();
    fs::write(
        catalog.join("sibling/package.json"),
        r#"{"name":"sibling","version":"1.0.0"}"#,
    )
    .unwrap();
    fs::write(
        catalog.join("sibling/openapi.yaml"),
        openapi(&["https://right.example/v1"], &["/internal/orders"]),
    )
    .unwrap();
    fs::write(
        gateway.join("openapi.yaml"),
        openapi(&["https://right.example"], &["/v1/internal/orders"]),
    )
    .unwrap();
    let selected = "example.com/chain/catalog::sibling/openapi.yaml::GET /internal/orders";
    let write = || {
        let item = Engine::open(&web)
            .unwrap()
            .local_items()
            .unwrap()
            .into_iter()
            .find(|i| i.id == call)
            .unwrap();
        assert_eq!(item.candidates.len(), 2);
        let pick = item
            .candidates
            .iter()
            .position(|c| c.site == selected)
            .unwrap()
            + 1;
        let (_, err, ok) = crate::common::meada(
            &web,
            &["decide", "--item", call],
            &format!("{pick}\n"),
            |_| {},
        );
        assert!(ok, "{err}");
    };
    write();
    let conf = catalog.join("meada.toml");
    fs::write(
        &conf,
        fs::read_to_string(&conf)
            .unwrap()
            .replace("[serve]", "[serve]\nstrip = \"/internal\""),
    )
    .unwrap();
    let g: serde_json::Value =
        serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
    assert!(
        g["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["consumer"] == call && l["document"] == selected)
    );
    let record = crate::common::written(&web).unwrap();
    fs::remove_file(web.join("meada.decisions.toml")).unwrap();
    write();
    assert_eq!(crate::common::written(&web).unwrap(), record);
}

#[test]
fn a_document_only_inherits_gateway_configuration_from_its_own_unit() {
    let (web, gateway, catalog) = crate::common::chain("document_gateway_unit");
    fs::write(
        web.join("src/call.ts"),
        "export function call() { return fetch('/shop/orders'); }",
    )
    .unwrap();
    let conf = catalog.join("meada.toml");
    fs::write(
        &conf,
        fs::read_to_string(&conf)
            .unwrap()
            .replace("[serve]", "[serve]\nprefix = \"/shop\""),
    )
    .unwrap();
    fs::write(
        gateway.join("openapi.yaml"),
        openapi(&[], &["/shop/orders"]),
    )
    .unwrap();
    let sibling = catalog.join("sibling");
    fs::create_dir_all(&sibling).unwrap();
    fs::write(
        sibling.join("package.json"),
        r#"{"name":"sibling","version":"1.0.0"}"#,
    )
    .unwrap();
    fs::write(sibling.join("openapi.yaml"), openapi(&[], &["/orders"])).unwrap();
    let call = "example.com/chain/web::src/call.ts::call::fetch#0";
    let catalog_offers = || {
        Engine::open(&web)
            .unwrap()
            .local_items()
            .unwrap()
            .into_iter()
            .filter(|i| i.id == call)
            .flat_map(|i| i.candidates)
            .filter(|c| c.repository == "example.com/chain/catalog")
            .map(|c| c.site)
            .collect::<Vec<_>>()
    };
    assert!(catalog_offers().is_empty());
    fs::rename(sibling.join("openapi.yaml"), catalog.join("openapi.yaml")).unwrap();
    assert_eq!(
        catalog_offers(),
        ["example.com/chain/catalog::openapi.yaml::GET /orders"]
    );
}

#[test]
fn each_document_gives_its_own_gateway_forms() {
    let case = "documents_gateway_forms";
    let a = openapi(&["/edge"], &["/v1/items", "/v1/a-only", "/v1/orders"]);
    let b = openapi(&[], &["/v1/items", "/v1/b-only"]);
    let route = "export async function GET() {\n  return Response.json({});\n}\n";
    repo(
        case,
        "shop",
        &[
            (
                "meada.toml",
                "[serve]\nprefix = \"/shop\"\nstrip = \"/v1\"\n",
            ),
            ("a.openapi.yaml", &a),
            ("b.openapi.yaml", &b),
            ("app/v1/orders/route.ts", route),
        ],
    );
    let paths = [
        "/edge/items",
        "/shop/items",
        "/edge/a-only",
        "/shop/a-only",
        "/shop/b-only",
        "/edge/b-only",
        "/shop/orders",
        "/edge/orders",
    ];
    let client = client(case, &paths);

    let link = |n: usize| link_of(&client, &format!("call{n}"));

    let inferred = |reason: &str| Some(("inferred".to_string(), reason.to_string()));
    let edge = inferred("gateway prefix /edge, gateway strip /v1");
    let shop = inferred("gateway prefix /shop, gateway strip /v1");
    assert_eq!(link(0), edge);
    assert_eq!(link(1), shop);
    assert_eq!(link(2), edge);
    assert_eq!(link(3), None);
    assert_eq!(link(4), shop);
    assert_eq!(link(5), None);
    assert_eq!(link(6), shop);
    assert_eq!(link(7), edge);
}

#[test]
fn a_refresh_by_an_engine_opened_before_a_serve_edit_keeps_the_edited_documents() {
    let shop = repo(
        "documents_serve_edit",
        "shop",
        &[
            ("meada.toml", "[serve]\n"),
            ("spec/contract.yaml", &openapi(&[], &["/listed"])),
        ],
    );
    let older = Engine::open(&shop).unwrap();
    let edited = "[serve]\ndocuments = [\"spec/contract.yaml\"]\n";
    fs::write(shop.join("meada.toml"), edited).unwrap();
    let newer = Engine::open(&shop).unwrap();

    newer.refresh().unwrap();
    older.refresh().unwrap();

    let db = rusqlite::Connection::open(shop.join(".meada/index.db")).unwrap();
    let listed = "SELECT count(*) FROM documents WHERE path = 'spec/contract.yaml'";
    assert_eq!(db.query_row(listed, [], |r| r.get::<_, i64>(0)).unwrap(), 1);
}

#[test]
fn documents_alone_make_a_serve_table_and_unlisted_ignored_ones_stay_out() {
    let case = "documents_listed_only";
    let shop = repo(
        case,
        "shop",
        &[
            (
                "meada.toml",
                "[serve]\ndocuments = [\"spec/contract.yaml\"]\n",
            ),
            (".gitignore", "build/\nspec/\n"),
            ("spec/contract.yaml", &openapi(&[], &["/listed"])),
            ("build/openapi.yaml", &openapi(&[], &["/ignored"])),
        ],
    );

    let export = Engine::open(&shop).unwrap().export().unwrap();

    assert!(export.contains("http::GET::/listed"), "{export}");
    assert!(!export.contains("/ignored"), "{export}");
    assert!(!export.contains("build/openapi.yaml"), "{export}");
}

#[cfg(unix)]
#[test]
fn a_listed_document_behind_a_symlink_is_not_read() {
    use std::os::unix::fs::symlink;

    let case = "documents_symlink";
    let outside = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(case)
        .join("outside");
    let _ = fs::remove_dir_all(&outside);
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("openapi.yaml"), openapi(&[], &["/secret"])).unwrap();
    let toml = "[serve]\ndocuments = [\"linked.yaml\", \"dir/openapi.yaml\"]\n";
    let shop = repo(case, "shop", &[("meada.toml", toml)]);
    symlink(outside.join("openapi.yaml"), shop.join("linked.yaml")).unwrap();
    symlink(&outside, shop.join("dir")).unwrap();

    let export = Engine::open(&shop).unwrap().export().unwrap();
    let status = engine::status(&shop).unwrap();

    assert!(!export.contains("/secret"), "{export}");
    for path in ["linked.yaml", "dir/openapi.yaml"] {
        let line = format!("{path}: listed in `serve.documents`, not found");
        assert!(status.contains(&line), "{status}");
    }
}

#[test]
fn context_on_a_route_shows_its_providers_and_documented_fields() {
    let (_, gateway, _) = documented_chain("documents_context_route");
    let engine = Engine::open(&gateway).unwrap();

    let context = |route: &str| engine.context(route, None).unwrap();

    assert_golden(
        "chain-documents.context-route-shipments.txt",
        &context("http::GET::/api/shipments/{}"),
    );
    assert_golden(
        "chain-documents.context-route-orders.txt",
        &context("http::GET::/api/orders"),
    );
    assert_eq!(
        context("http::GET::/api/nothing"),
        "no http matches `http::GET::/api/nothing`\n"
    );
}
