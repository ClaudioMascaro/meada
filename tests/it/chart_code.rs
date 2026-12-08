//! The code reached through the image of a chart outside its service package.
use crate::common::{fixture_repo, of_files};
use meada::engine::{Direction, Engine, Start};
use serde_json::Value;
use std::{collections::BTreeSet, fs, path::Path};

fn export(repo: &Path) -> Value {
    serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap()
}

fn paths(e: &Value, level: &str) -> BTreeSet<String> {
    e["executions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            r["workload"]
                .as_str()
                .unwrap()
                .ends_with("::chart/api/values-stg.yaml::lib-chart.envs")
                && r["level"] == level
        })
        .map(|r| r["path"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_root_chart_runs_from_the_code_its_image_gives() {
    let repo = fixture_repo("chart_root_sources", "helm-env-root", None);
    for level in ["declared", "inferred"] {
        if level == "inferred" {
            fs::write(
                repo.join("meada.toml"),
                "[[helm_env]]\nkey='lib-chart.envs'\n",
            )
            .unwrap();
        }
        let e = export(&repo);
        let actual = paths(&e, level);
        let expected: BTreeSet<_> = fs::read_dir(repo.join("svc"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|p| p.path().extension().is_some_and(|s| s == "go"))
            .map(|p| format!("svc/{}", p.file_name().to_str().unwrap()))
            .chain(["svc/go.mod", "svc/Dockerfile", "svc/config"].map(str::to_owned))
            .collect();
        assert_eq!(actual, expected);
        assert!(e["links"].as_array().unwrap().iter().any(|l| {
            l["contract"] == "channel::kafka::orders.created"
                && l["consumer"]
                    .as_str()
                    .unwrap()
                    .contains("::svc/consumer.go::")
                && l["level"] == level
        }));
        assert!(
            !e["consumers"].as_array().unwrap().iter().any(|c| c["site"]
                .as_str()
                .unwrap()
                .contains("::svc/nested/")
                && c["contract"] == "channel::kafka::orders.created")
        );
    }
}

#[test]
fn without_an_image_reaching_code_a_root_chart_has_no_environment() {
    let repo = fixture_repo("chart_missing_image", "helm-env-root", None);
    let original = export(&repo);
    let id = format!(
        "{}::chart/api/values-stg.yaml::lib-chart.envs",
        original["repository"].as_str().unwrap()
    );
    let trace = || {
        Engine::open(&repo)
            .unwrap()
            .trace(Start::From(&id), Direction::Down, None)
            .unwrap()
    };
    assert!(trace().lines().next().unwrap().ends_with(" lib-chart.envs"));
    fs::remove_file(repo.join(".github/workflows/build.yml")).unwrap();
    let absent = trace();
    assert!(
        absent.starts_with("no symbol, route or call site matches"),
        "{absent}"
    );
    let e = export(&repo);
    assert!(paths(&e, "declared").is_empty());
    assert!(
        !e["iac_nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|node| node["identity"]
                .as_str()
                .is_some_and(|id| id.ends_with("::chart/api/values-stg.yaml::lib-chart.envs")))
    );
    assert!(
        !e["consumers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["contract"] == "channel::kafka::orders.created")
    );
}

#[test]
fn a_copied_file_change_reaches_the_root_chart_environment() {
    let repo = fixture_repo("chart_image_affected", "helm-env-root", None);
    for (file, reaches) in [
        ("svc/config/config.go", true),
        ("svc/nested/reader.go", false),
    ] {
        let result = of_files(&repo, &[file]);
        assert_eq!(
            result["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["path"] == "chart/api/values-stg.yaml"),
            reaches,
            "{result}"
        );
        assert_eq!(
            result["iac"].as_array().unwrap().iter().any(|n| {
                n["id"]
                    .as_str()
                    .unwrap()
                    .ends_with("::chart/api/values-stg.yaml::lib-chart.envs")
            }),
            reaches,
            "affected chart environment for {file}: {}",
            result["iac"]
        );
    }
}

#[test]
fn a_chart_beside_its_code_keeps_its_row_and_gains_copied_paths() {
    let repo = fixture_repo("owned_chart_shared_copy", "helm-env", None);
    let values = repo.join("svc/chart/api/values.yaml");
    let base = fs::read_to_string(&values).unwrap().replace(
        "lib-chart:",
        "lib-chart:\n  image: {repository: ghcr.io/acme/svc}",
    );
    fs::write(&values, base).unwrap();
    let config = repo.join("meada.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(config, text + "\n[[helm_image]]\nkey = 'image'\n").unwrap();
    fs::create_dir_all(repo.join("libs/shared")).unwrap();
    fs::write(repo.join("libs/shared/util.go"), "package shared\n").unwrap();
    fs::write(
        repo.join("svc/Dockerfile"),
        "FROM scratch\nCOPY svc/ /svc/\nCOPY libs/shared/ /shared/\n",
    )
    .unwrap();
    fs::create_dir_all(repo.join(".github/workflows")).unwrap();
    fs::write(
        repo.join(".github/workflows/build.yml"),
        r#"on: push
jobs:
  image:
    runs-on: ubuntu-latest
    steps:
      - uses: docker/build-push-action@v6
        with:
          context: .
          file: svc/Dockerfile
          tags: ghcr.io/acme/svc:1
"#,
    )
    .unwrap();
    let e = export(&repo);
    let rows: Vec<_> = e["executions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| {
            r["workload"]
                .as_str()
                .unwrap()
                .ends_with("::svc/chart/api/values-stg.yaml::lib-chart.envs")
        })
        .collect();
    for (path, reason) in [("svc", "helm_env "), ("libs/shared", "chart image ")] {
        assert!(
            rows.iter().any(|r| r["path"] == path
                && r["level"] == "declared"
                && r["reason"].as_str().unwrap().starts_with(reason)),
            "{rows:?}"
        );
    }
}

/// `helm-env-root` with a builder whose wildcard two runner names match, and the name `meada decide`
/// saved: the chart's.
fn chart_with_a_decided_builder(case: &str) -> std::path::PathBuf {
    let repo = fixture_repo(case, "helm-env-root", None);
    let edit = |file: &str, old: &str, new: &str| {
        let text = fs::read_to_string(repo.join(file)).unwrap();
        assert!(text.contains(old), "{file}: {old}");
        fs::write(repo.join(file), text.replace(old, new)).unwrap();
    };
    edit(
        ".github/workflows/build.yml",
        "ghcr.io/acme/svc:${{ github.sha }}",
        "ghcr.io/acme/svc-${{ matrix.region }}:1",
    );
    edit(
        "chart/api/values.yaml",
        "ghcr.io/acme/svc",
        "ghcr.io/acme/svc-west",
    );
    fs::write(
        repo.join("compose.yaml"),
        "services:\n  east:\n    image: ghcr.io/acme/svc-east:1\n",
    )
    .unwrap();
    let (out, err, ok) = crate::common::meada(&repo, &["decide"], "2\n", |c| {
        c.env("LANG", "en_US.UTF-8");
    });
    assert!(ok && out.contains("wrote 1 decision"), "{out}\n{err}");
    repo
}

#[test]
fn a_chart_environment_through_a_decided_image_link_names_its_side_at_that_level() {
    let repo = chart_with_a_decided_builder("chart_decided_image");
    let text = Engine::open(&repo).unwrap().export().unwrap();
    let e: Value = serde_json::from_str(&text).unwrap();
    let links = e["links"].as_array().unwrap();
    assert!(
        links
            .iter()
            .any(|l| l["contract"] == "image::ghcr.io/acme/svc-west"
                && l["level"] == "decided"
                && l["by"] == "human"),
        "{text}"
    );
    assert!(
        links
            .iter()
            .any(|l| l["contract"] == "channel::kafka::orders.created"
                && l["consumer"]
                    .as_str()
                    .unwrap()
                    .contains("::svc/consumer.go::")
                && l["level"] == "decided"
                && l.get("by").is_none()),
        "{text}"
    );
    let out = e["excluded_links"].as_array().into_iter().flatten();
    let out: Vec<_> = out.collect();
    assert!(
        !out.is_empty()
            && out
                .iter()
                .all(|l| l["contract"] == "image::ghcr.io/acme/svc-east"
                    && l["level"] == "ambiguous"
                    && l["by"] == "human"),
        "{text}"
    );
    crate::common::assert_golden("chart-code.decided-image.export.json", &text);
}

#[test]
fn a_chart_environment_through_an_image_link_a_model_chose_names_its_side_at_suggested() {
    let repo = chart_with_a_decided_builder("chart_suggested_image");
    let file = repo.join("meada.decisions.toml");
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains(r#"by = "human""#), "{saved}");
    let by_model = saved.replace(r#"by = "human""#, "by = \"openrouter/jev\"\np = 0.62");
    fs::write(&file, by_model).unwrap();
    let text = Engine::open(&repo).unwrap().export().unwrap();
    let e: Value = serde_json::from_str(&text).unwrap();
    let rows = |key: &str| e[key].as_array().cloned().unwrap_or_default();
    let links = rows("links");
    assert!(
        links
            .iter()
            .any(|l| l["contract"] == "image::ghcr.io/acme/svc-west"
                && l["level"] == "suggested"
                && l["by"] == "openrouter/jev"),
        "{text}"
    );
    let in_consumer = |site: &Value| site.as_str().unwrap().contains("::svc/consumer.go::");
    assert!(
        rows("consumers").iter().any(|c| in_consumer(&c["site"])
            && (c["marks"].as_array().unwrap().iter())
                .any(|m| m["origin"] == "workload-env" && m["variant"] == "suggested-image")),
        "{text}"
    );
    assert!(
        links
            .iter()
            .any(|l| l["contract"] == "channel::kafka::orders.created"
                && in_consumer(&l["consumer"])
                && l["level"] == "suggested"
                && l.get("by").is_none()),
        "{text}"
    );
    assert!(
        (rows("open_items").iter())
            .any(|i| i["call"].as_str().unwrap().starts_with("image-builder::")),
        "{text}"
    );
    crate::common::assert_golden("chart-code.suggested-image.export.json", &text);
    let (queue, err, ok) =
        crate::common::meada(&repo, &["decide", "--decider", "--show-request"], "", |c| {
            c.env("LANG", "en_US.UTF-8")
                .env("MEADA_DECIDER_PROTOCOL", "chat")
                .env("MEADA_DECIDER_URL", "http://127.0.0.1:9/v1")
                .env("MEADA_DECIDER_KEY", "unused")
                .env("MEADA_DECIDER_MODEL", "local/test-model");
        });
    assert!(ok, "{err}");
    assert_eq!(queue, "no open items\n");
}
