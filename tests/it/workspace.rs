use crate::common;

use std::fs;
use std::path::PathBuf;

use common::{assert_golden, fixture_repo, without_processes};
use meada::engine::{self, Engine};

fn web_and_api(case: &str) -> (PathBuf, PathBuf) {
    (
        fixture_repo(case, "http-web", Some("git@example.com:acme/web.git")),
        fixture_repo(case, "http-api", Some("https://example.com/acme/api.git")),
    )
}

#[test]
fn consumer_export_links_fetch_calls_to_peer_routes() {
    let (web, _) = web_and_api("http_consumer_export");

    let export = Engine::open(&web).unwrap().export().unwrap();

    assert_golden("http-web.export.json", &without_processes(&export));
}

#[test]
fn provider_export_shows_links_from_sibling_consumers() {
    let (_, api) = web_and_api("http_provider_export");

    let export = Engine::open(&api).unwrap().export().unwrap();

    assert_golden("http-api.export.json", &without_processes(&export));
}

#[test]
fn search_finds_contracts_across_the_workspace() {
    let (web, _) = web_and_api("http_search");
    let engine = Engine::open(&web).unwrap();

    assert_golden(
        "http-web.search-contract.txt",
        &engine
            .search("HTTP::GET::/api/users", Some("contract"), None)
            .unwrap(),
    );
}

#[test]
fn search_finds_symbols_across_the_workspace() {
    let (web, _) = web_and_api("http_search_symbols");
    let engine = Engine::open(&web).unwrap();

    assert_golden(
        "http-web.search-symbol.txt",
        &engine.search("query", Some("symbol"), None).unwrap(),
    );
}

#[test]
fn search_ranks_a_route_path_against_the_path_of_each_contract() {
    let (web, _) = web_and_api("http_search_route");
    let engine = Engine::open(&web).unwrap();

    assert_golden(
        "http-web.search-route.txt",
        &engine.search("/api/users", Some("route"), None).unwrap(),
    );
}

#[test]
fn search_rejects_an_unknown_kind_naming_the_valid_ones() {
    let (web, _) = web_and_api("http_search_kind");
    let engine = Engine::open(&web).unwrap();

    let error = engine.search("users", Some("file"), None).unwrap_err();

    assert_eq!(
        error.to_string(),
        "`kind` takes `symbol`, `contract`, `route`, `resource`, `channel`, `image`, `alert`, `document`, `package`, `ci`, `drift`, `community`, `process`, `duplicate`, `value`, `iac`, `ambiguous` or `unresolved`, not `file`"
    );
}

#[test]
fn context_opens_a_symbol_of_a_peer() {
    let (web, _) = web_and_api("http_context_peer");
    let engine = Engine::open(&web).unwrap();

    assert_golden(
        "http-web.context-peer.txt",
        &engine.context("lib/db.ts::query", None).unwrap(),
    );
}

#[test]
fn status_lists_the_workspace_index_states_and_missing_peers() {
    let (web, api) = web_and_api("http_status");

    assert_golden(
        "http-web.status-unindexed.txt",
        &engine::status(&web).unwrap(),
    );
    Engine::open(&web).unwrap().refresh().unwrap();
    assert_golden("http-web.status.txt", &engine::status(&web).unwrap());
    assert_eq!(
        common::git(&api, &["status", "--porcelain", "--ignored"]),
        "!! .meada/\n"
    );
}

#[test]
fn a_peer_without_remote_is_found_by_its_path_hint() {
    let web = fixture_repo("path_hint_web", "http-web", None);
    fixture_repo("path_hint_api", "http-api", None);
    fs::write(
        web.join("meada.toml"),
        "[[peer]]\nrepo = \"local/http-api\"\npath = \"../../path_hint_api/http-api\"\n",
    )
    .unwrap();

    assert_eq!(
        engine::status(&web).unwrap(),
        "workspace: 2 repositories\nlocal/http-web (.) not indexed\nlocal/http-api (../../path_hint_api/http-api) not indexed\ndecisions and other workspace lines not evaluated: not every repository is indexed at this version; run meada index\n"
    );
}

#[test]
fn a_peer_without_remote_is_not_found_among_siblings() {
    let case = "local_sibling";
    let web = fixture_repo(case, "http-web", None);
    fixture_repo(case, "http-api", None);
    fs::write(
        web.join("meada.toml"),
        "[[peer]]\nrepo = \"local/http-api\"\n",
    )
    .unwrap();

    assert_eq!(
        engine::status(&web).unwrap(),
        "workspace: 1 repository\nlocal/http-web (.) not indexed\ndecisions and other workspace lines not evaluated: not every repository is indexed at this version; run meada index\nmissing peer: local/http-api, named by local/http-web\n"
    );
}

fn config_error(case: &str, toml: &str) -> String {
    let repo = fixture_repo(case, "ts-basic", Some("https://example.com/acme/web.git"));
    fs::write(repo.join("meada.toml"), toml).unwrap();
    let error = Engine::open(&repo)
        .err()
        .expect("an invalid meada.toml fails")
        .to_string();
    error.replace(repo.to_str().unwrap(), "<repo>")
}

#[test]
fn invalid_config_errors_name_file_line_and_key() {
    for (case, toml, expected) in [
        (
            "config_serve_key",
            "[serve]\nhosts = [\"api.example.com\"]\ndomains = [\"openapi.yaml\"]\n",
            "<repo>/meada.toml:3: `serve.domains` is not a meada.toml key",
        ),
        (
            "config_documents_absolute",
            "[serve]\ndocuments = [\"docs/api.yaml\", \"/etc/api.yaml\"]\n",
            "<repo>/meada.toml:2: `serve.documents`: must be a path inside the repository",
        ),
        (
            "config_documents_parent",
            "[serve]\ndocuments = [\"docs/../../api.yaml\"]\n",
            "<repo>/meada.toml:2: `serve.documents`: must be a path inside the repository",
        ),
        (
            "config_resource_key",
            "[[resource]]\nkind = \"postgres\"\nid = \"orders\"\nrole = \"read\"\nschema = \"public\"\n",
            "<repo>/meada.toml:5: `resource.schema` is not a meada.toml key",
        ),
        (
            "config_resource_kind",
            "[[resource]]\nkind = \"Postgres\"\nid = \"orders\"\nrole = \"read\"\n",
            "<repo>/meada.toml:2: `resource.kind`: must be a lowercase identifier \
             (ASCII letters, digits and hyphens, starting with a letter)",
        ),
        (
            "config_resource_role",
            "[[resource]]\nkind = \"postgres\"\nid = \"orders\"\nrole = \"append\"\n",
            "<repo>/meada.toml:4: `resource.role`: is not one of the values it accepts \
             (`read`, `write`, `read-write`)",
        ),
        (
            "config_resource_id",
            "[[resource]]\nkind = \"postgres\"\nid = \"\"\nrole = \"read\"\n",
            "<repo>/meada.toml:3: `resource.id`: is empty",
        ),
        (
            "config_prefix",
            "[serve]\nhosts = [\"api.example.com\"]\nprefix = \"api\"\n",
            "<repo>/meada.toml:3: `serve.prefix`: must start with `/`",
        ),
        (
            "config_strip",
            "[serve]\nstrip = \"v1/\"\n",
            "<repo>/meada.toml:2: `serve.strip`: must start with `/`",
        ),
        (
            "config_unknown",
            "[[peer]]\nrepo = \"example.com/acme/api\"\nbranch = \"main\"\n",
            "<repo>/meada.toml:3: `peer.branch` is not a meada.toml key",
        ),
        (
            "config_owner",
            "owner = \"team-web\"\n",
            "<repo>/meada.toml:1: `owner` is not a meada.toml key",
        ),
        (
            "config_added_by",
            "added_by = \"ana\"\n",
            "<repo>/meada.toml:1: `added_by` is not a meada.toml key",
        ),
        (
            "config_missing",
            "[[peer]]\npath = \"../api\"\n",
            "<repo>/meada.toml:1: `peer.repo` is missing",
        ),
        (
            "config_type",
            "[serve]\nhosts = [\n  \"api.example.com\",\n  443,\n]\n",
            "<repo>/meada.toml:4: `serve.hosts`: has the wrong type (a string was expected)",
        ),
        (
            "config_syntax",
            "[[peer]\n",
            "<repo>/meada.toml:1: unclosed array table, expected `]`",
        ),
    ] {
        assert_eq!(config_error(case, toml), expected, "{case}");
    }
}

#[test]
#[ignore = "requires the historical and candidate release binaries"]
fn decision_reader_matrix() {
    use serde_json::{Value, json};
    use std::collections::BTreeSet;
    use std::io::Write;
    use std::path::Path;
    use std::process::Command;
    const REFERENCE: &str = "a81a1767f1a82f7b7de44c495740c652b274928a";
    const OWNER: &str = "example.com/matrix/consumer";
    const OTHER: &str = "example.com/matrix/peer";
    const CALL: &str = "example.com/matrix/consumer::web/src/client.ts::relativeRun::fetch#0";
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("missing {name}"));
    let capture = PathBuf::from(var("MEADA_TEST_MATRIX_OUT"));
    fs::create_dir_all(&capture).unwrap();
    let mut rows = fs::File::create(capture.join("cells.jsonl")).unwrap();
    let mut cells = BTreeSet::new();
    let mut hashes = BTreeSet::new();
    let run = |bin: &Path, root: &Path, args: &[&str]| {
        Command::new(bin)
            .args(args)
            .current_dir(root)
            .env("LANG", "en_US.UTF-8")
            .output()
            .unwrap()
    };
    for reader in ["REFERENCE", "CANDIDATE"] {
        let bin = fs::canonicalize(var(&format!("MEADA_TEST_{reader}_BIN"))).unwrap();
        let revision = var(&format!("MEADA_TEST_{reader}_SHA"));
        if reader == "REFERENCE" {
            assert_eq!(revision, REFERENCE);
        } else {
            assert_eq!(
                common::git(
                    Path::new(env!("CARGO_MANIFEST_DIR")),
                    &["rev-parse", "HEAD"]
                )
                .trim(),
                revision
            );
        }
        let hash = Command::new("sha256sum").arg(&bin).output().unwrap();
        assert!(hash.status.success());
        let digest = String::from_utf8(hash.stdout)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_string();
        assert_eq!(digest, var(&format!("MEADA_TEST_{reader}_DIGEST")));
        assert!(hashes.insert(digest.clone()), "same binary supplied twice");
        let version = run(&bin, Path::new("."), &["--version"]);
        assert!(version.status.success());
        for format in ["legacy", "extended"] {
            for placement in ["root", "named", "discovered"] {
                let case = format!("reader_{reader}_{format}_{placement}");
                let owner = fixture_repo(
                    &case,
                    "base-url-mono",
                    Some("https://example.com/matrix/consumer.git"),
                );
                // Both binaries read the same legacy manifest while this matrix varies the decisions file.
                fs::write(
                    owner.join("meada.toml"),
                    "[[base_url]]\nenv = ['B_URL', 'B_BASE_URL']\ndir = 'svc-b'\n",
                )
                .unwrap();
                let peer = fixture_repo(
                    &case,
                    "ts-basic",
                    Some("https://example.com/matrix/peer.git"),
                );
                let declares = |repo: &Path, id: &str| {
                    let mut file = fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(repo.join("meada.toml"))
                        .unwrap();
                    writeln!(file, "\n[[peer]]\nrepo = \"{id}\"").unwrap();
                };
                let root = if placement == "root" {
                    declares(&owner, OTHER);
                    &owner
                } else {
                    if placement == "named" {
                        declares(&peer, OWNER)
                    } else {
                        declares(&owner, OTHER)
                    }
                    &peer
                };
                let second = format!("{OWNER}::svc-c/main.go::run");
                let first = format!("{OWNER}::svc-b/routes.go::Routes.run");
                let file = owner.join("meada.decisions.toml");
                if format == "extended" {
                    use std::process::Stdio;
                    let mut writer = Command::new(var("MEADA_TEST_CANDIDATE_BIN"))
                        .current_dir(&owner)
                        .args(["decide", "--item", CALL])
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .spawn()
                        .unwrap();
                    writer.stdin.take().unwrap().write_all(b"2\n").unwrap();
                    let result = writer.wait_with_output().unwrap();
                    assert!(
                        result.status.success(),
                        "{}",
                        String::from_utf8_lossy(&result.stderr)
                    );
                    let record = fs::read_to_string(&file)
                        .unwrap()
                        .replace("by = \"human\"", "by = \"matrix-model\"\np = 0.94");
                    fs::write(&file, record).unwrap();
                } else {
                    fs::write(&file, format!("[[decision]]\nkind = \"ambiguous-link\"\ncall = \"{CALL}\"\ntarget = \"{OWNER}::http::POST::/run\"\nby = \"matrix-model\"\np = 0.94\n")).unwrap();
                }
                let status = run(&bin, root, &["status"]);
                let stderr = String::from_utf8(status.stderr).unwrap();
                let stdout = String::from_utf8(status.stdout).unwrap();
                let incompatible = reader == "REFERENCE" && format == "extended";
                let mut selected = Value::Null;
                let mut author = Value::Null;
                let mut open = Value::Null;
                let membership: Vec<_> = [OWNER, OTHER]
                    .into_iter()
                    .filter(|id| stdout.lines().any(|l| l.starts_with(id)))
                    .collect();
                if incompatible && placement != "discovered" {
                    assert!(
                        !status.status.success()
                            && stderr.contains("meada.decisions.toml")
                            && stderr
                                .contains("`decision.evidence` is not a meada.decisions.toml key"),
                        "{case}: {stdout} {stderr}"
                    );
                } else {
                    assert!(status.status.success(), "{case}: {stderr}");
                    if incompatible {
                        assert_eq!(membership, [OTHER], "{stdout}");
                        let result = run(&bin, root, &["export"]);
                        assert!(result.status.success());
                        let export: Value = serde_json::from_slice(&result.stdout).unwrap();
                        assert!(
                            !export["links"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|l| l["consumer"] == CALL)
                        );
                        let count = export["open_items"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|i| i["call"] == CALL)
                            .count();
                        assert_eq!(count, 0);
                        open = json!(count);
                    } else {
                        assert_eq!(membership, [OWNER, OTHER], "{stdout}");
                        let trace = run(&bin, root, &["trace", "relativeRun"]);
                        assert!(trace.status.success());
                        let trace = String::from_utf8(trace.stdout).unwrap();
                        let chosen = reader == "REFERENCE" || format == "extended";
                        assert_eq!(
                            trace.contains("decided by matrix-model"),
                            chosen,
                            "{case}: {trace}"
                        );
                        if chosen {
                            assert!(
                                trace.contains(if reader == "REFERENCE" {
                                    "svc-b/routes.go"
                                } else {
                                    "svc-c/main.go"
                                }),
                                "{trace}"
                            );
                        }
                        // Exports list the open items owned by the checkout being queried.
                        let result = run(&bin, &owner, &["export"]);
                        assert!(result.status.success());
                        let export: Value = serde_json::from_slice(&result.stdout).unwrap();
                        let edges: Vec<_> = export["links"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter(|l| l["consumer"] == CALL && l["level"] == "decided")
                            .collect();
                        let items = export["open_items"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|i| i["call"] == CALL)
                            .count();
                        open = json!(items);
                        if reader == "CANDIDATE" && format == "legacy" {
                            assert!(edges.is_empty());
                            assert_eq!(items, 1);
                        } else {
                            assert_eq!(edges.len(), 1);
                            selected = edges[0]["provider"].clone();
                            author = edges[0]["by"].clone();
                            assert_eq!(
                                selected,
                                if reader == "REFERENCE" {
                                    &first
                                } else {
                                    &second
                                }
                                .as_str()
                            );
                            assert_eq!(author, "matrix-model");
                            assert_eq!(edges[0]["p"], 0.94);
                            assert_eq!(items, 0);
                        }
                    }
                }
                assert!(cells.insert((reader, format, placement)));
                writeln!(rows, "{}", json!({"reader":reader,"format":format,"placement":placement,"revision":revision,
                    "sha256":digest,"version":String::from_utf8_lossy(&version.stdout).trim(),"exit":status.status.code(),
                    "membership":membership,"selected":selected,"by":author,"open":open,"stderr":stderr})).unwrap();
            }
        }
    }
    assert_eq!(cells.len(), 12);
    let mut documentary = Vec::new();
    for placement in ["root", "named", "discovered"] {
        let (web, peer, catalog) = common::chain(&format!("reader_document_{placement}"));
        fs::remove_file(catalog.join("app/api/health/route.ts")).unwrap();
        fs::write(
            catalog.join("openapi.yaml"),
            "openapi: 3.0.3\npaths:\n  /api/health:\n    get: {}\n",
        )
        .unwrap();
        if placement == "named" {
            writeln!(
                fs::OpenOptions::new()
                    .append(true)
                    .open(peer.join("meada.toml"))
                    .unwrap(),
                "\n[[peer]]\nrepo = \"example.com/chain/web\""
            )
            .unwrap();
        }
        let root = if placement == "root" { &web } else { &peer };
        let mut writer = Command::new(var("MEADA_TEST_CANDIDATE_BIN"))
            .args(["decide", "--item", common::HEALTH])
            .current_dir(&web)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        writer.stdin.take().unwrap().write_all(b"1\n").unwrap();
        assert!(writer.wait_with_output().unwrap().status.success());
        let bytes = fs::read(web.join("meada.decisions.toml")).unwrap();
        let d: toml::Value = toml::from_str(std::str::from_utf8(&bytes).unwrap()).unwrap();
        let operation = "example.com/chain/catalog::openapi.yaml::GET /api/health";
        assert_eq!(d["decision"][0]["document"].as_str(), Some(operation));
        for reader in ["REFERENCE", "CANDIDATE"] {
            let bin = PathBuf::from(var(&format!("MEADA_TEST_{reader}_BIN")));
            let result = run(&bin, root, &["status"]);
            let output = String::from_utf8_lossy(&result.stdout);
            let err = String::from_utf8_lossy(&result.stderr);
            let member = output
                .lines()
                .any(|l| l.starts_with("example.com/chain/web"));
            if reader == "CANDIDATE" {
                assert!(
                    result.status.success() && member,
                    "{placement}: {output} {err}"
                );
                let graph = run(&bin, &web, &["export"]);
                let g: Value = serde_json::from_slice(&graph.stdout).unwrap();
                assert!(g["links"].as_array().unwrap().iter().any(|l| l["consumer"]
                    == common::HEALTH
                    && l["document"] == operation
                    && l["by"] == "human"
                    && l["level"] == "decided"));
            } else if placement == "discovered" {
                assert!(result.status.success() && !member, "{output} {err}");
            } else {
                assert!(
                    !result.status.success()
                        && err.contains("meada.decisions.toml")
                        && err.contains("decision.document"),
                    "{err}"
                );
            }
            documentary.push(json!({"reader":reader,"revision":var(&format!("MEADA_TEST_{reader}_SHA")),
                "placement":placement,"operation":operation,"exit":result.status.code(),"consumer_present":member,"stderr":err}));
        }
        assert_eq!(fs::read(web.join("meada.decisions.toml")).unwrap(), bytes);
    }
    fs::write(
        capture.join("documentary.json"),
        serde_json::to_vec_pretty(&documentary).unwrap(),
    )
    .unwrap();

    let consumer = fixture_repo(
        "reader_returned_callback",
        "returned-caller",
        Some("https://example.com/acme/jobs.git"),
    );
    let old = "example.com/acme/jobs::factories.ts::make::fetch#0";
    let current = "example.com/acme/jobs::factories.ts::make.GET /jobs::fetch#0";
    let reference = PathBuf::from(var("MEADA_TEST_REFERENCE_BIN"));
    let candidate = PathBuf::from(var("MEADA_TEST_CANDIDATE_BIN"));
    let mut writer = Command::new(&reference)
        .args(["decide", "--item", old])
        .current_dir(&consumer)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    writer.stdin.take().unwrap().write_all(b"1\n").unwrap();
    assert!(writer.wait().unwrap().success());
    let file = consumer.join("meada.decisions.toml");
    let bytes = fs::read(&file).unwrap();
    common::commit_all(&consumer, "Save the reference reader's choice");
    for (bin, call) in [(&reference, old), (&candidate, current)] {
        let output = run(bin, &consumer, &["export"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let graph: Value = serde_json::from_slice(&output.stdout).unwrap();
        let linked: Vec<_> = graph["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["consumer"] == call)
            .collect();
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0]["level"], "decided");
        assert_eq!(linked[0]["by"], "human");
        assert_eq!(
            linked[0]["provider"],
            "example.com/acme/jobs::routes.ts::GET /tasks"
        );
        assert!(
            graph["stale_decisions"]
                .as_array()
                .is_none_or(Vec::is_empty)
        );
    }
    assert!(
        run(&candidate, &consumer, &["decide", "--prune"])
            .status
            .success()
    );
    assert_eq!(fs::read(&file).unwrap(), bytes);
    fs::write(
        capture.join("returned-caller.json"),
        json!({
            "writer": REFERENCE, "reader": var("MEADA_TEST_CANDIDATE_SHA"),
            "old_call": old, "current_call": current, "by": "human", "survived_prune": true
        })
        .to_string(),
    )
    .unwrap();
}
