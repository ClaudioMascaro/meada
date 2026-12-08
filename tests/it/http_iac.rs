use crate::common::{assert_golden, fixture_repo};
use meada::engine::{Direction, Engine, Start};
use std::path::PathBuf;

fn workspace(case: &str) -> (PathBuf, PathBuf, PathBuf) {
    let repo = |fixture, name| {
        fixture_repo(
            case,
            fixture,
            Some(&format!("https://example.com/http-iac/{name}.git")),
        )
    };
    (
        repo("http-iac-client", "client"),
        repo("http-iac-deploy", "deploy"),
        repo("http-iac-server", "server"),
    )
}

#[test]
fn http_base_urls_follow_services_and_ingress_to_the_running_repository() {
    let (client, _, _) = workspace("http_iac_routes");
    let engine = Engine::open(&client).unwrap();
    let exported = engine.export().unwrap();
    let data: serde_json::Value = serde_json::from_str(&exported).unwrap();
    let links = data["links"].as_array().unwrap();
    assert!(links.iter().any(|l| {
        l["consumer"]
            .as_str()
            .is_some_and(|c| c.contains("::directOrders::"))
            && l["level"] == "exact"
            && l["provider"] == "example.com/http-iac/server::app/orders/route.ts::GET"
    }));
    assert_eq!(links.len(), 4, "{links:#?}");
    for link in links
        .iter()
        .filter(|l| l["contract"].as_str().unwrap().starts_with("http::"))
    {
        assert_eq!(
            link["provider"],
            "example.com/http-iac/server::app/orders/route.ts::GET"
        );
        let direct = link["consumer"]
            .as_str()
            .unwrap()
            .contains("::directOrders::");
        assert_eq!(link["level"], if direct { "exact" } else { "inferred" });
        if !direct {
            assert!(
                link["reason"]
                    .as_str()
                    .unwrap()
                    .contains("Service/shop/orders"),
                "{link}"
            );
        }
    }
    let context = engine.context("workloadOrders", None).unwrap();
    assert!(
        context.contains("inferred") && context.contains("Service/shop/orders"),
        "{context}"
    );
    let trace = engine
        .trace(Start::From("publicOrders"), Direction::Down, None)
        .unwrap();
    assert!(
        trace.contains("Ingress.networking.k8s.io/shop/orders"),
        "{trace}"
    );
    assert_golden("http-iac-client.export.json", &exported);
    assert_golden("http-iac-client.context.txt", &context);
    assert_golden("http-iac-client.trace.txt", &trace);
}

fn links(client: &std::path::Path) -> Vec<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(&Engine::open(client).unwrap().export().unwrap())
        .unwrap()["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["contract"].as_str().unwrap().starts_with("http::"))
        .cloned()
        .collect()
}

#[test]
fn a_second_ingress_to_no_service_leaves_the_route_through_the_first_ambiguous() {
    let (client, deploy, _) = workspace("http_iac_second_ingress");
    let path = deploy.join("workloads.yaml");
    let legacy = "---\napiVersion: networking.k8s.io/v1\nkind: Ingress\nmetadata: {name: legacy, namespace: shop}\nspec:\n  rules:\n    - host: shop.example.com\n      http:\n        paths:\n          - path: /store\n            pathType: Prefix\n            backend:\n              service: {name: absent, port: {number: 8080}}\n";
    let original = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, original + legacy).unwrap();
    let exported = Engine::open(&client).unwrap().export().unwrap();
    let data: serde_json::Value = serde_json::from_str(&exported).unwrap();
    let public: Vec<_> = (data["links"].as_array().unwrap().iter())
        .filter(|l| l["consumer"].as_str().unwrap().contains("::publicOrders::"))
        .collect();
    assert_eq!(public.len(), 1, "{public:?}");
    assert_eq!(public[0]["level"], "ambiguous", "{public:?}");
    assert_eq!(public[0]["contract"], "http::GET::/store/orders");
    assert_golden("http-iac.second-ingress.export.json", &exported);
}

#[test]
fn a_workload_base_no_service_names_links_by_host_and_says_the_workload_completed_it() {
    let (client, deploy, _) = workspace("http_iac_completed_base");
    let path = deploy.join("workloads.yaml");
    let source = std::fs::read_to_string(&path).unwrap().replace(
        "value: 'http://orders:8080'",
        "value: 'https://orders.example.com'",
    );
    std::fs::write(&path, source).unwrap();
    let exported = Engine::open(&client).unwrap().export().unwrap();
    let data: serde_json::Value = serde_json::from_str(&exported).unwrap();
    let workload: Vec<_> = (data["links"].as_array().unwrap().iter())
        .filter(|l| {
            l["consumer"]
                .as_str()
                .unwrap()
                .contains("::workloadOrders::")
        })
        .collect();
    assert_eq!(workload.len(), 1, "{workload:?}");
    assert_eq!(workload[0]["level"], "inferred", "{workload:?}");
    assert!(
        (workload[0]["reason"].as_str().unwrap())
            .starts_with("host orders.example.com is served by"),
        "{workload:?}"
    );
    assert_golden("http-iac.completed-base.export.json", &exported);
}

#[test]
fn ingress_rewrites_unknown_backends_and_longer_unread_mounts_do_not_guess() {
    let (client, deploy, _) = workspace("http_iac_unread");
    let path = deploy.join("workloads.yaml");
    let original = std::fs::read_to_string(&path).unwrap();
    for (name, source) in [
        ("rewrite", original.replace("metadata: {name: orders, namespace: shop}\nspec:\n  rules:", "metadata:\n  name: orders\n  namespace: shop\n  annotations: {nginx.ingress.kubernetes.io/rewrite-target: /}\nspec:\n  rules:")),
        ("unknown backend", original.replace("service: {name: orders, port:", "service: {name: absent, port:")),
        ("unsupported path type", original.replace("pathType: Prefix", "pathType: ImplementationSpecific")),
        ("longer unread rule", format!("{original}\n          - path: /store/orders\n            pathType: Prefix\n            backend:\n              service: {{name: absent, port: {{number: 8080}}}}\n")),
    ] {
        std::fs::write(&path, source).unwrap();
        let found = links(&client);
        assert_eq!(found.len(), 2, "{name}: {found:#?}");
        assert!(found.iter().all(|l| !l["consumer"].as_str().unwrap().contains("::publicOrders::")), "{name}: {found:#?}");
    }
    std::fs::write(
        &path,
        original.replace("            pathType: Prefix\n", ""),
    )
    .unwrap();
    assert_eq!(links(&client).len(), 2);
}

#[test]
fn compose_names_use_the_callers_network_and_safe_build_path() {
    let (client, deploy, _) = workspace("http_iac_compose");
    std::fs::remove_file(deploy.join("workloads.yaml")).unwrap();
    for dir in ["caller", "inventory", "outside"] {
        std::fs::create_dir(client.join(dir)).unwrap();
    }
    std::fs::write(
        client.join("caller/client.ts"),
        "export function inventory() { return fetch(`${process.env.LOCAL_URL}/stock`); }\n",
    )
    .unwrap();
    let provider = "import express from 'express';\nconst app = express();\napp.get('/stock', (req, res) => res.json({ok: true}));\n";
    for dir in ["inventory", "outside"] {
        std::fs::write(client.join(format!("{dir}/server.ts")), provider).unwrap();
    }
    let compose = "services:\n  caller:\n    build: ./caller\n    environment:\n      LOCAL_URL: http://inventory.api_v2:7000\n  inventory.API_v2:\n    build: ./inventory\n";
    std::fs::write(client.join("compose.yaml"), compose).unwrap();
    let found = links(&client);
    let local = found
        .iter()
        .find(|l| l["consumer"].as_str().unwrap().contains("::inventory::"))
        .unwrap();
    assert_eq!(
        local["provider"], "example.com/http-iac/client::inventory/server.ts::GET /stock",
        "{found:#?}"
    );
    assert_eq!(local["level"], "inferred");
    assert!(
        local["reason"]
            .as_str()
            .unwrap()
            .contains("services.inventory.API_v2")
    );
    std::fs::write(
        client.join("compose.yaml"),
        compose.replace(
            "    build: ./inventory",
            "    build: ./inventory\n    networks: [isolated]",
        ),
    )
    .unwrap();
    assert!(
        links(&client)
            .iter()
            .all(|l| !l["consumer"].as_str().unwrap().contains("::inventory::"))
    );
}

#[test]
fn service_selection_keeps_every_label_namespace_and_evaluation_root() {
    let (client, deploy, _) = workspace("http_iac_scope");
    let source = std::fs::read_to_string(deploy.join("workloads.yaml")).unwrap();
    let workload = source
        .split("---\n")
        .find(|s| s.contains("name: orders, namespace: shop") && s.contains("kind: Deployment"))
        .unwrap();
    std::fs::write(
        deploy.join("workloads.yaml"),
        source.replace(
            "selector: {app: orders}",
            "selector: {app: orders, stage: production}",
        ) + "\n---\n"
            + &workload
                .replace("namespace: shop", "namespace: elsewhere")
                .replace("app: orders}", "app: orders, stage: production}"),
    )
    .unwrap();
    let found = links(&client);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0]["consumer"]
            .as_str()
            .unwrap()
            .contains("::directOrders::")
    );
    std::fs::create_dir(deploy.join("unrelated")).unwrap();
    std::fs::write(
        deploy.join("unrelated/server.yaml"),
        workload.replace("app: orders}", "app: orders, stage: production}"),
    )
    .unwrap();
    assert_eq!(links(&client).len(), 1);
}

#[test]
fn http_infrastructure_queries_match_full_reads_of_the_same_workspace() {
    use meada::engine::with_every_row;
    let (client, _, server) = workspace("http_iac_equivalence");
    for root in [&client, &server] {
        let engine = Engine::open(root).unwrap();
        for symbol in ["workloadOrders", "publicOrders", "http::GET::/orders"] {
            let query = || engine.context(symbol, Some(100_000)).unwrap();
            assert_eq!(query(), with_every_row(query), "context {symbol}");
        }
        for (start, direction) in [
            ("publicOrders", Direction::Down),
            ("http::GET::/orders", Direction::Up),
        ] {
            let query = || {
                engine
                    .trace(Start::From(start), direction, Some(100_000))
                    .unwrap()
            };
            assert_eq!(query(), with_every_row(query), "trace {start}");
        }
        let query = || {
            engine
                .search("orders", Some("route"), Some(100_000))
                .unwrap()
        };
        assert_eq!(query(), with_every_row(query), "route search");
    }
}

#[test]
fn changing_an_independent_sidecar_image_does_not_reopen_a_handler_choice() {
    use crate::common::{git, meada};
    let (client, deploy, server) = workspace("http_iac_sidecar_choice");
    let workflow = server.join(".github/workflows/build.yml");
    let mut builds = std::fs::read_to_string(&workflow).unwrap();
    for image in ["helper", "utility"] {
        builds.push_str(&format!("      - uses: docker/build-push-action@v6\n        with:\n          tags: ghcr.io/http-iac/{image}:v1\n"));
    }
    std::fs::write(workflow, builds).unwrap();
    std::fs::write(server.join("meada.toml"), "[serve]\nhosts = ['orders']\n").unwrap();
    std::fs::write(server.join("second.ts"), "import express from 'express'; const app = express(); app.get('/orders', (req,res)=>res.json({}));\n").unwrap();
    std::fs::write(
        client.join("internal.ts"),
        "export function listOrders() {return fetch('http://orders/orders');}\n",
    )
    .unwrap();
    let path = deploy.join("workloads.yaml");
    let source = std::fs::read_to_string(&path).unwrap().replace("ghcr.io/http-iac/server:v1", "ghcr.io/http-iac/server:v1\n          ports: [{containerPort: 3000}]\n        - name: telemetry\n          image: ghcr.io/http-iac/helper:v1\n          ports: [{containerPort: 9090}]");
    std::fs::write(&path, &source).unwrap();
    for root in [&client, &deploy, &server] {
        git(root, &["add", "."]);
        git(
            root,
            &["commit", "-qm", "add the independent telemetry image"],
        );
    }
    let id = "example.com/http-iac/client::internal.ts::listOrders::fetch#0";
    let site = "example.com/http-iac/server::app/orders/route.ts::GET";
    let (prompt, err, ok) = meada(&client, &["decide", "--item", id], "1\n", |_| {});
    assert!(ok && prompt.contains(site), "{prompt} {err}");
    let saved = client.join("meada.decisions.toml");
    let before = std::fs::read(&saved).unwrap();
    for image in ["http-iac/utility", "external/telemetry", "http-iac/server"] {
        std::fs::write(&path, source.replace("http-iac/helper", image)).unwrap();
        let rows = links(&client);
        let matching = rows
            .iter()
            .filter(|l| l["consumer"] == id)
            .collect::<Vec<_>>();
        assert_eq!(matching.len(), 1, "{matching:?}");
        assert_eq!(matching[0]["level"], "exact");
        assert_eq!(matching[0]["provider"], site);
        assert_eq!(matching[0]["by"], "human");
        let (review, err, ok) = meada(
            &deploy,
            &["decide", "--list", "--changes", "uncommitted"],
            "",
            |_| {},
        );
        assert!(ok && !review.contains(id), "{review} {err}");
        assert_eq!(std::fs::read(&saved).unwrap(), before);
    }
}

#[test]
fn an_express_factory_exposes_only_its_proven_returned_handler() {
    use crate::common::meada;
    let (client, _, server) = workspace("http_factory_handler");
    std::fs::create_dir(server.join("factories")).unwrap();
    std::fs::write(
        server.join("factories/index.ts"),
        "export { make } from './list';\n",
    )
    .unwrap();
    let implementation = server.join("factories/list.ts");
    let source = "export function make(opts) { const label = opts.value; return async (req, res) => res.json(label); }\n";
    std::fs::write(&implementation, source).unwrap();
    std::fs::write(server.join("routes.ts"), "import express from 'express'; import * as factories from './factories'; const app = express(); app.get('/orders', factories.make({value: 'active'}));\n").unwrap();
    let id = "example.com/http-iac/client::client.ts::workloadOrders::fetch#0";
    let site = "example.com/http-iac/server::factories/list.ts::make.GET /orders";
    let list = || {
        let (output, error, ok) = meada(&client, &["decide", "--list", "--item", id], "", |_| {});
        assert!(ok, "{error}");
        output
    };
    let offers = list();
    assert!(offers.contains(site) && offers.contains("2)"), "{offers}");
    let (_, error, ok) = meada(&client, &["decide", "--item", id], "2\n", |_| {});
    assert!(ok, "{error}");
    let rows = links(&client);
    let picked = rows
        .iter()
        .filter(|l| l["consumer"] == id)
        .collect::<Vec<_>>();
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0]["provider"], site);
    assert_eq!(picked[0]["level"], "decided");
    let saved = client.join("meada.decisions.toml");
    let original = std::fs::read(&saved).unwrap();
    for unsupported in [
        source.replace("export function", "export async function"),
        source.replace(
            "const label",
            "if (opts.redirect) return opts.handler; const label",
        ),
        source.replace("return async", "if (label) return async"),
    ] {
        std::fs::write(&implementation, unsupported).unwrap();
        let engine = Engine::open(&client).unwrap();
        let items = engine.open_items().unwrap();
        let mut reopened = items.iter().filter(|item| item.id == id);
        let item = reopened.next().unwrap();
        assert!(reopened.next().is_none());
        assert_eq!(item.candidates.len(), 1);
        assert_eq!(
            item.candidates[0].site,
            "example.com/http-iac/server::app/orders/route.ts::GET"
        );
        assert!(
            !links(&client)
                .iter()
                .any(|l| l["consumer"] == id && !l["by"].is_null())
        );
        assert_eq!(std::fs::read(&saved).unwrap(), original);
    }
}

#[test]
fn a_valid_runner_decision_selects_the_repository_used_by_http() {
    use crate::common::git;
    let (client, deploy, server) = workspace("http_iac_runner_choice");
    let other = client.parent().unwrap().join("other");
    let _ = std::fs::remove_dir_all(&other);
    std::fs::create_dir_all(&other).unwrap();
    std::fs::create_dir_all(other.join(".github/workflows")).unwrap();
    std::fs::copy(
        server.join(".github/workflows/build.yml"),
        other.join(".github/workflows/build.yml"),
    )
    .unwrap();
    std::fs::write(
        other.join("meada.toml"),
        "[[peer]]\nrepo = 'example.com/http-iac/client'\n",
    )
    .unwrap();
    git(&other, &["init", "-q"]);
    git(
        &other,
        &[
            "remote",
            "add",
            "origin",
            "https://example.com/http-iac/other.git",
        ],
    );
    git(&other, &["add", "."]);
    git(&other, &["commit", "-qm", "second literal builder"]);
    let before = links(&client);
    assert_eq!(before.len(), 1, "{before:#?}");
    assert!(
        before[0]["consumer"]
            .as_str()
            .unwrap()
            .contains("::directOrders::")
    );
    let engine = Engine::open(&deploy).unwrap();
    let items = engine.open_items().unwrap();
    let item = items
        .iter()
        .find(|i| i.id.contains("Deployment.apps/shop/orders::image::"))
        .unwrap();
    assert_eq!(item.candidates.len(), 2);
    std::fs::write(deploy.join("meada.decisions.toml"), format!(
        "[[decision]]\nkind = 'ambiguous-link'\ncall = {}\ntarget = 'example.com/http-iac/server::image::ghcr.io/http-iac/server'\nby = 'human'\n",
        serde_json::to_string(&item.id).unwrap()
    )).unwrap();
    let selected: serde_json::Value =
        serde_json::from_str(&Engine::open(&deploy).unwrap().export().unwrap()).unwrap();
    assert!(selected.get("stale_decisions").is_none(), "{selected}");
    assert!(
        selected["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["by"] == "human" && l["level"] == "exact" && l["provider"] == "example.com/http-iac/server::.github/workflows/build.yml::jobs.image.steps[0]")
    );
    let after = links(&client);
    assert_eq!(after.len(), 3, "{after:#?}");
    assert!(
        after
            .iter()
            .all(|l| l["provider"] == "example.com/http-iac/server::app/orders/route.ts::GET")
    );
    let context = Engine::open(&client)
        .unwrap()
        .context("workloadOrders", None)
        .unwrap();
    assert!(context.contains("Service/shop/orders"), "{context}");
    let query = || {
        Engine::open(&client)
            .unwrap()
            .context("publicOrders", None)
            .unwrap()
    };
    assert_eq!(query(), meada::engine::with_every_row(query));
    std::fs::remove_file(deploy.join("meada.decisions.toml")).unwrap();
    assert_eq!(links(&client), before);
}

#[test]
fn an_unread_environment_base_blocks_guessing_and_an_explicit_override_wins() {
    let (client, deploy, _) = workspace("http_iac_unread_environment");
    let source = std::fs::read_to_string(deploy.join("workloads.yaml")).unwrap();
    std::fs::write(
        client.join("secret.ts"),
        "export function secretOrders() { return fetch(`${process.env.HIDDEN_URL}/orders`); }\n",
    )
    .unwrap();
    let changed = source.replace(
        "          env:\n",
        "          envFrom:\n            - secretRef: {name: missing}\n          env:\n",
    );
    std::fs::write(deploy.join("workloads.yaml"), &changed).unwrap();
    let found = links(&client);
    assert_eq!(found.len(), 3, "{found:#?}");
    assert!(
        found
            .iter()
            .all(|l| !l["consumer"].as_str().unwrap().contains("::secretOrders::"))
    );
    std::fs::write(
        deploy.join("workloads.yaml"),
        changed.replace(
            "          env:\n",
            "          env:\n            - {name: HIDDEN_URL, value: 'http://orders:8080'}\n",
        ),
    )
    .unwrap();
    let found = links(&client);
    assert_eq!(found.len(), 4, "{found:#?}");
    assert!(
        found
            .iter()
            .find(|l| l["consumer"].as_str().unwrap().contains("::secretOrders::"))
            .unwrap()["reason"]
            .as_str()
            .unwrap()
            .contains("Service/shop/orders")
    );
}

#[test]
fn duplicate_service_addresses_do_not_choose_the_first_selector() {
    let (client, deploy, _) = workspace("http_iac_duplicate_service");
    let source = std::fs::read_to_string(deploy.join("workloads.yaml")).unwrap();
    std::fs::write(deploy.join("workloads.yaml"), source + "\n---\napiVersion: v1\nkind: Service\nmetadata: {name: orders, namespace: shop}\nspec: {selector: {app: other}}\n").unwrap();
    let found = links(&client);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0]["consumer"]
            .as_str()
            .unwrap()
            .contains("::directOrders::")
    );
}

#[test]
fn ingress_alias_expansion_is_bounded_before_long_paths_are_repeated() {
    let (client, deploy, server) = workspace("http_iac_alias_budget");
    let mut routes = "import express from 'express';\nconst app = express();\n".to_string();
    for i in 0..3 {
        routes.push_str(&format!(
            "app.get('/{}-{i}', (req, res) => res.json({{ok: true}}));\n",
            "x".repeat(100_000)
        ));
    }
    std::fs::write(server.join("long.ts"), routes).unwrap();
    let source = std::fs::read_to_string(deploy.join("workloads.yaml")).unwrap();
    let mut paths = String::new();
    for i in 0..63 {
        paths.push_str(&format!("          - path: /other-{i}\n            pathType: Prefix\n            backend:\n              service: {{name: orders, port: {{number: 8080}}}}\n"));
    }
    std::fs::write(deploy.join("workloads.yaml"), source + &paths).unwrap();
    let start = std::time::Instant::now();
    let data: serde_json::Value =
        serde_json::from_str(&Engine::open(&server).unwrap().export().unwrap()).unwrap();
    assert_eq!(
        data["providers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["contract"].as_str().unwrap().starts_with("http::"))
            .count(),
        4,
        "all long source routes are present"
    );
    let found = links(&client);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(
        found
            .iter()
            .all(|l| !l["consumer"].as_str().unwrap().contains("::publicOrders::"))
    );
    assert!(
        start.elapsed() < std::time::Duration::from_secs(15),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn http_routing_waits_for_the_image_kinds_builder_pattern_choice() {
    let (client, deploy, server) = workspace("http_iac_builder_pattern");
    std::fs::write(server.join(".github/workflows/build.yml"), "jobs:\n  publish:\n    steps:\n      - uses: docker/build-push-action@v6\n        with:\n          tags: ghcr.io/http-iac/server-${{ matrix.region }}\n").unwrap();
    let source = std::fs::read_to_string(deploy.join("workloads.yaml")).unwrap();
    std::fs::write(deploy.join("workloads.yaml"), source.replace("ghcr.io/http-iac/server:v1", "ghcr.io/http-iac/server-east") + "\n---\napiVersion: v1\nkind: Pod\nmetadata: {name: unrelated, namespace: shop}\nspec:\n  containers: [{name: main, image: ghcr.io/http-iac/server-west}]\n").unwrap();
    let before = links(&client);
    assert_eq!(before.len(), 1, "{before:#?}");
    let engine = Engine::open(&server).unwrap();
    let items = engine.open_items().unwrap();
    let item = items
        .iter()
        .find(|i| i.id.starts_with("image-builder::"))
        .unwrap();
    assert_eq!(item.candidates.len(), 2);
    let chosen = item
        .candidates
        .iter()
        .find(|c| c.contract.ends_with("server-east"))
        .unwrap();
    std::fs::write(
        server.join("meada.decisions.toml"),
        format!(
            "[[decision]]\nkind = 'ambiguous-link'\ncall = {}\ntarget = {}\nby = 'human'\n",
            serde_json::to_string(&item.id).unwrap(),
            serde_json::to_string(&format!("{}::{}", chosen.repository, chosen.contract)).unwrap()
        ),
    )
    .unwrap();
    let found = links(&client);
    assert_eq!(found.len(), 3, "{found:#?}");
    assert!(
        found
            .iter()
            .all(|l| l["provider"] == "example.com/http-iac/server::app/orders/route.ts::GET")
    );
    let query = || {
        Engine::open(&client)
            .unwrap()
            .context("publicOrders", None)
            .unwrap()
    };
    let answer = query();
    assert!(answer.contains("Service/shop/orders"), "{answer}");
    assert_eq!(answer, meada::engine::with_every_row(query));
    std::fs::remove_file(server.join("meada.decisions.toml")).unwrap();
    assert_eq!(links(&client), before);
}

#[test]
fn a_declared_host_keeps_its_link_when_no_service_or_ingress_reaches_code() {
    let (client, deploy, server) = workspace("http_iac_declared_hosts");
    std::fs::write(
        server.join("meada.toml"),
        "[serve]\nhosts = [\"orders.example.com\", \"orders\"]\n",
    )
    .unwrap();
    std::fs::write(
        client.join("internal.ts"),
        "export function internalOrders() {\n  return fetch('http://orders/orders');\n}\n",
    )
    .unwrap();
    let source = std::fs::read_to_string(deploy.join("workloads.yaml")).unwrap();
    std::fs::write(
        deploy.join("workloads.yaml"),
        source.replace("selector: {app: orders}", "selector: {app: retired}")
            + "---\napiVersion: networking.k8s.io/v1\nkind: Ingress\nmetadata: {name: direct, namespace: shop}\nspec:\n  rules:\n    - host: orders.example.com\n      http:\n        paths:\n          - path: /\n            pathType: ImplementationSpecific\n            backend:\n              service: {name: orders, port: {number: 8080}}\n",
    )
    .unwrap();
    let found = links(&client);
    for (name, host) in [
        ("internalOrders", "orders"),
        ("directOrders", "orders.example.com"),
    ] {
        let link = found
            .iter()
            .find(|l| {
                l["consumer"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("::{name}::"))
            })
            .unwrap_or_else(|| panic!("{name}: {found:#?}"));
        assert_eq!(link["level"], "exact", "{link}");
        assert!(
            link["reason"]
                .as_str()
                .unwrap()
                .starts_with(&format!("host {host} is served by")),
            "{link}"
        );
    }
}

#[test]
fn overlays_repeating_one_route_to_one_provider_leave_it_inferred() {
    let (client, deploy, _) = workspace("http_iac_overlays");
    std::fs::create_dir(deploy.join("base")).unwrap();
    std::fs::rename(
        deploy.join("workloads.yaml"),
        deploy.join("base/workloads.yaml"),
    )
    .unwrap();
    std::fs::write(
        deploy.join("base/kustomization.yaml"),
        "resources:\n  - workloads.yaml\n",
    )
    .unwrap();
    for stage in ["dev", "prod"] {
        let dir = deploy.join("overlays").join(stage);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("kustomization.yaml"),
            format!("namespace: shop-{stage}\nresources:\n  - ../../base\n"),
        )
        .unwrap();
    }
    let public = |found: &[serde_json::Value]| {
        let public = (found.iter())
            .filter(|l| l["consumer"].as_str().unwrap().contains("::publicOrders::"))
            .collect::<Vec<_>>();
        assert_eq!(public.len(), 1, "{found:#?}");
        public[0]["level"].as_str().unwrap().to_string()
    };
    let found = links(&client);
    assert_eq!(found.len(), 3, "{found:#?}");
    assert_eq!(public(&found), "inferred");
    let path = deploy.join("base/workloads.yaml");
    let source = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{source}          - path: /store/(.*)\n            pathType: Prefix\n            backend:\n              service: {{name: orders, port: {{number: 8080}}}}\n")).unwrap();
    assert_eq!(public(&links(&client)), "ambiguous");
}

#[test]
fn a_root_host_does_not_claim_another_units_handler_on_ordinary_fallback() {
    let repo = fixture_repo(
        "http_iac_ordinary_host_scope",
        "base-url-mono",
        Some("https://example.com/acme/mono.git"),
    );
    std::fs::write(
        repo.join("meada.toml"),
        "[serve]\nhosts = [\"b.example.com\"]\n",
    )
    .unwrap();
    let literal = || {
        links(&repo)
            .into_iter()
            .filter(|l| l["consumer"].as_str().unwrap().contains("::literalHost::"))
            .collect::<Vec<_>>()
    };
    assert!(literal().iter().all(|l| l["level"] != "exact"));
    std::fs::write(repo.join("openapi.yaml"), "openapi: 3.0.0\nservers:\n  - url: https://b.example.com\npaths:\n  /run:\n    post:\n      responses:\n        '200': {description: ok}\n").unwrap();
    assert!(literal().iter().all(|l| l["level"] != "exact"));
}

#[test]
fn an_unscoped_host_cannot_jump_between_independent_route_roots() {
    let repo = fixture_repo(
        "http_iac_unscoped_units",
        "ts-basic",
        Some("https://example.com/acme/mono.git"),
    );
    std::fs::create_dir(repo.join("services")).unwrap();
    std::fs::write(
        repo.join("package.json"),
        "{\"name\":\"service-workspace\",\"private\":true}",
    )
    .unwrap();
    for dir in ["services/unit-a", "services/unit-b"] {
        std::fs::create_dir(repo.join(dir)).unwrap();
    }
    std::fs::write(repo.join("services/unit-a/server.ts"),"import express from 'express';\nconst app=express();\napp.get('/health',(req,res)=>res.end());\n").unwrap();
    std::fs::write(repo.join("services/unit-b/server.ts"),"import express from 'express';\nconst app=express();\napp.get('/orders',(req,res)=>res.end());\n").unwrap();
    std::fs::write(
        repo.join("services/unit-a/client.ts"),
        "export function localOrders(){ return fetch('https://unit.example.test/orders'); }\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("meada.toml"),
        "[serve]\nhosts=['unit.example.test']\n",
    )
    .unwrap();
    std::fs::write(repo.join("services/unit-a/openapi.yaml"),"openapi: 3.0.0\nservers:\n  - url: https://unit.example.test\npaths:\n  /orders:\n    get:\n      responses:\n        '200': {description: ok}\n").unwrap();
    let found = links(&repo);
    assert!(
        found.iter().all(|l| !l["consumer"]
            .as_str()
            .is_some_and(|s| s.contains("::localOrders::"))
            || l["level"] != "exact"),
        "{found:?}"
    );
}

#[test]
fn two_express_applications_in_one_serving_unit_do_not_share_the_declared_host() {
    let repo = fixture_repo(
        "http_iac_shared_express_file",
        "ts-basic",
        Some("https://example.com/acme/mono.git"),
    );
    std::fs::write(
        repo.join("meada.toml"),
        "[serve]\nhosts=['shop.example.test']\n",
    )
    .unwrap();
    let file = repo.join("server.ts");
    let source = "import express from 'express';\nconst shop=express();\nshop.get('/orders',(req,res)=>res.end());\n";
    std::fs::write(&file, source).unwrap();
    std::fs::write(
        repo.join("client.ts"),
        "export function orders(){return fetch('https://shop.example.test/orders');}\n",
    )
    .unwrap();
    let exact = || {
        links(&repo).iter().any(|l| {
            l["consumer"]
                .as_str()
                .is_some_and(|s| s.contains("::orders::fetch"))
                && l["level"] == "exact"
        })
    };
    assert!(exact());
    std::fs::write(
        &file,
        format!(
            "{source}\nconst billing=express();\nbilling.get('/billing',(req,res)=>res.end());\n"
        ),
    )
    .unwrap();
    assert!(!exact());
    std::fs::write(
        repo.join("client.ts"),
        "export function orders(){return fetch('https://shop.example.test/billing');}\n",
    )
    .unwrap();
    assert!(!exact());
    std::fs::write(&file, source).unwrap();
    std::fs::write(repo.join("billing.ts"),"import express from 'express';\nconst billing=express();\nbilling.get('/billing',(req,res)=>res.end());\n").unwrap();
    assert!(!exact());
}
