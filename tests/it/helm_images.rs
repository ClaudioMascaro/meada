use crate::common::fixture_repo;
use meada::engine::Engine;
use serde_json::Value;
use std::{fs, path::Path};

fn export(repo: &Path) -> Value {
    serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap()
}

fn runner<'a>(export: &'a Value, file: &str, key: &str) -> &'a Value {
    let site = format!("::{file}::{key}");
    let mut found = export["consumers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["site"].as_str().unwrap().ends_with(&site));
    let row = found.next().unwrap_or_else(|| panic!("absent {site}"));
    assert!(found.next().is_none(), "duplicate {site}");
    row
}

#[test]
fn each_image_shape_gives_a_runner_at_its_key_path() {
    let repo = fixture_repo("helm_multi_shapes", "helm-multi", None);
    let e = export(&repo);
    let file = "charts/platform/values.yaml";
    for (key, image) in [
        ("global.image.repository", "docker.io/acme/server"),
        (
            "controller.image.image",
            "registry.example.com/acme/controller",
        ),
        ("webhook.image.repository", "ghcr.io/acme/webhook"),
        ("sidecarImage", "quay.io/acme/sidecar"),
    ] {
        let c = runner(&e, file, key);
        assert_eq!(c["contract"], format!("image::{image}"));
        assert!(c["via"].as_str().unwrap().ends_with("(Helm value)"));
    }
    assert_eq!(
        e["consumers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["contract"]
                .as_str()
                .is_some_and(|s| s.starts_with("image::")))
            .count(),
        4
    );
}

#[test]
fn declared_keys_read_under_each_dependency_scope_and_each_environment_uses_its_laid_values() {
    let repo = fixture_repo("helm_aliases", "helm-umbrella", None);
    let prd = repo.join("charts/shop-stack/values-prd.yaml");
    let txt =
        fs::read_to_string(&prd).unwrap() + "\nworker: {image: {repository: acme/jobs-prd}}\n";
    fs::write(prd, txt).unwrap();
    let e = export(&repo);
    for (file, key, image) in [
        ("values-stg.yaml", "api.image.repository", "acme/orders"),
        ("values-stg.yaml", "worker.image.repository", "acme/jobs"),
        (
            "values-prd.yaml",
            "worker.image.repository",
            "acme/jobs-prd",
        ),
    ] {
        let c = runner(&e, &format!("charts/shop-stack/{file}"), key);
        assert_eq!(
            c["contract"],
            format!("image::registry.example.com/{image}")
        );
        assert!(c["via"].as_str().unwrap().ends_with("(helm_image image)"));
    }
    let chart = repo.join("charts/shop-stack/Chart.yaml");
    let text = fs::read_to_string(&chart).unwrap();
    fs::write(chart, text.replace("alias: api", "alias: orders")).unwrap();
    let e = export(&repo);
    assert!(
        runner(
            &e,
            "charts/shop-stack/values-stg.yaml",
            "api.image.repository"
        )["via"]
            .as_str()
            .unwrap()
            .ends_with("(Helm value)")
    );
}

#[test]
fn a_declared_image_links_declared_to_a_literal_builder() {
    let repo = fixture_repo("helm_scaffold_caps", "helm-scaffold", None);
    for (config, expect) in [
        ("", "inferred"),
        ("[[helm_image]]\nkey='image'\n", "declared"),
    ] {
        fs::write(repo.join("meada.toml"), config).unwrap();
        let e = export(&repo);
        let c = runner(&e, "deploy/web/values.yaml", "image.repository");
        let links: Vec<_> = e["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["consumer"] == c["site"] && l["contract"] == "image::ghcr.io/acme/web")
            .collect();
        assert_eq!(links.len(), 1, "{links:?}");
        assert_eq!(links[0]["level"], expect);
        let golden = format!("helm-images.{expect}.export.json");
        let text = Engine::open(&repo).unwrap().export().unwrap();
        crate::common::assert_golden(&golden, &text);
    }
}

#[test]
fn a_wildcard_under_a_declared_key_reads_inferred_and_its_link_keeps_its_level() {
    let repo = fixture_repo("helm_declared_wildcard", "helm-scaffold", None);
    fs::write(repo.join("meada.toml"), "[[helm_image]]\nkey='image'\n").unwrap();
    let values = repo.join("deploy/web/values.yaml");
    let text = fs::read_to_string(&values).unwrap();
    let literal = "  repository: ghcr.io/acme/web\n";
    assert!(text.contains(literal));
    let templated = "  registry: \"{{ .Values.global.imageRegistry }}\"\n  repository: acme/web\n";
    fs::write(values, text.replace(literal, templated)).unwrap();
    let e = export(&repo);
    let c = runner(&e, "deploy/web/values.yaml", "image.repository");
    assert_eq!(c["contract"], "image::*/acme/web");
    assert!(c["via"].as_str().unwrap().ends_with("(helm_image image)"));
    let marks: Vec<_> = (c["marks"].as_array().unwrap().iter())
        .map(|m| {
            (
                m["origin"].as_str().unwrap(),
                m["variant"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(marks, [("helm-value", "pattern")]);
    assert_eq!(c["level"], "inferred");
    let links: Vec<_> = (e["links"].as_array().unwrap().iter())
        .filter(|l| l["consumer"] == c["site"])
        .collect();
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(links[0]["level"], "inferred");
    let text = Engine::open(&repo).unwrap().export().unwrap();
    crate::common::assert_golden("helm-images.declared-wildcard.export.json", &text);
}

#[test]
fn a_top_level_name_that_is_no_dependency_needs_an_absolute_key() {
    let repo = fixture_repo("helm_non_dependency", "helm-umbrella", None);
    let path = repo.join("charts/shop-stack/values.yaml");
    let values = fs::read_to_string(&path).unwrap();
    fs::write(
        path,
        values + "\nextra: {image: {repository: acme/extra}}\n",
    )
    .unwrap();
    for (key, evidence) in [
        ("image", "(Helm value)"),
        ("extra.image", "(helm_image extra.image)"),
    ] {
        fs::write(
            repo.join("meada.toml"),
            format!("[[helm_image]]\nkey='{key}'\n"),
        )
        .unwrap();
        let e = export(&repo);
        for name in ["values.yaml", "values-stg.yaml", "values-prd.yaml"] {
            let file = format!("charts/shop-stack/{name}");
            let via = runner(&e, &file, "extra.image.repository")["via"]
                .as_str()
                .unwrap();
            assert!(
                via.ends_with(evidence),
                "{file} with key={key}: expected {evidence}, got {via}"
            );
        }
    }
}

#[test]
fn a_vendored_chart_reads_its_own_images() {
    let repo = fixture_repo("helm_vendored", "helm-umbrella", None);
    let file = "charts/shop-stack/charts/app/values.yaml";
    fs::write(repo.join(file), "image: {repository: nginx}\n").unwrap();
    let e = export(&repo);
    assert!(
        runner(&e, file, "image.repository")["via"]
            .as_str()
            .unwrap()
            .ends_with("(Helm value)")
    );
}

#[test]
fn images_in_a_second_document_keep_its_number() {
    let repo = fixture_repo("helm_image_documents", "helm-multi", None);
    let file = "charts/platform/values.yaml";
    fs::write(
        repo.join(file),
        "image: acme/first\n---\nparent:\n  sidecarImage: acme/second\n",
    )
    .unwrap();
    let e = export(&repo);
    let first = runner(&e, file, "[0].image");
    let second = runner(&e, file, "[1].parent.sidecarImage");
    assert_eq!(first["contract"], "image::docker.io/acme/first");
    assert_eq!(second["contract"], "image::docker.io/acme/second");
}
