//! Source paths of the build retained for an image runner.
use crate::common::fixture_repo;
use meada::engine::Engine;
use serde_json::Value;
use std::{fs, path::Path};

fn executions(repo: &Path, values: &str) -> Vec<(String, String)> {
    let export: Value =
        serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap();
    let suffix = format!("::{values}::image.repository");
    let mut rows: Vec<_> = export["executions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["workload"].as_str().unwrap().ends_with(&suffix))
        .map(|r| {
            (
                r["path"].as_str().unwrap().to_owned(),
                r["level"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    rows.sort();
    rows
}

fn expected(paths: &[&str], level: &str) -> Vec<(String, String)> {
    paths
        .iter()
        .map(|p| (p.to_string(), level.to_string()))
        .collect()
}

#[test]
fn a_literal_context_runs_the_dockerfile_and_its_copied_paths() {
    let repo = fixture_repo("chart_build_sources", "helm-scaffold", None);
    assert_eq!(
        executions(&repo, "deploy/web/values.yaml"),
        expected(
            &[
                "apps/web/Dockerfile",
                "apps/web/package.json",
                "apps/web/src"
            ],
            "inferred"
        )
    );
}

#[test]
fn incomplete_builds_run_their_context_and_named_contexts_keep_the_repository() {
    for (fixture, path, level) in [
        ("image-build-output", "svc", "inferred"),
        ("image-upstream-only", "ui", "inferred"),
        ("image-named-context", ".", "declared"),
    ] {
        let repo = fixture_repo("chart_incomplete_builds", fixture, None);
        assert_eq!(
            executions(&repo, "deploy/app/values.yaml"),
            expected(&[path], level),
            "{fixture}"
        );
        if fixture == "image-build-output" {
            let dockerfile = repo.join("svc/Dockerfile");
            let complete = fs::read_to_string(&dockerfile)
                .unwrap()
                .replace("COPY target/app.jar /app.jar", "");
            fs::write(dockerfile, complete).unwrap();
            assert_eq!(
                executions(&repo, "deploy/app/values.yaml"),
                expected(&["svc/Dockerfile", "svc/pom.xml"], "declared")
            );
        }
    }
}

#[test]
fn changed_build_inputs_select_their_fallback() {
    let repo = fixture_repo("chart_build_input_fallback", "helm-scaffold", None);
    let file = repo.join(".github/workflows/build.yml");
    let original = fs::read_to_string(&file).unwrap();
    let context = "          context: ./apps/web\n";
    let dockerfile = "          file: ./apps/web/Dockerfile\n";
    for text in [
        original.replace(context, "").replace(dockerfile, ""),
        original.replace(context, ""),
        original.replace("./apps/web\n", "${{ matrix.dir }}\n"),
        original.replace("./apps/web/Dockerfile", "./apps/web/absent"),
    ] {
        fs::write(&file, text).unwrap();
        assert_eq!(
            executions(&repo, "deploy/web/values.yaml"),
            expected(&["."], "inferred")
        );
    }
    fs::write(&file, &original).unwrap();
    fs::write(
        repo.join("apps/web/Dockerfile"),
        "FROM scratch\nCOPY --frobnicate src/ .\n",
    )
    .unwrap();
    assert_eq!(
        executions(&repo, "deploy/web/values.yaml"),
        expected(&["apps/web"], "inferred")
    );
}

#[test]
fn two_packages_for_one_image_cap_every_row_inferred() {
    let repo = fixture_repo("chart_multiple_build_packages", "image-two-packages", None);
    assert_eq!(
        executions(&repo, "deploy/app/values.yaml"),
        expected(
            &[
                "apps/a/Dockerfile",
                "apps/a/src",
                "apps/b/Dockerfile",
                "apps/b/src"
            ],
            "inferred"
        )
    );
}

#[test]
fn two_dockerfiles_in_one_package_keep_one_directory() {
    let repo = fixture_repo("chart_one_build_package", "image-one-package", None);
    assert_eq!(
        executions(&repo, "deploy/app/values.yaml"),
        expected(
            &[
                "svc/Dockerfile",
                "svc/Dockerfile.production",
                "svc/go.mod",
                "svc/main.go"
            ],
            "declared"
        )
    );
}

#[test]
fn status_names_broken_image_inputs_and_charts_without_code() {
    let status = |repo: &Path| {
        Engine::open(repo)
            .unwrap()
            .status_report()
            .unwrap()
            .1
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
    };
    for (fixture, fields) in [
        (
            "image-build-output",
            vec!["svc/Dockerfile", "svc/target/app.jar"],
        ),
        (
            "image-two-packages",
            vec!["ghcr.io/acme/app", "apps/a", "apps/b"],
        ),
    ] {
        let repo = fixture_repo("image_status_explanation", fixture, None);
        let lines = status(&repo);
        assert!(
            lines
                .iter()
                .any(|line| fields.iter().all(|field| line.contains(*field))),
            "{fixture}: {lines:?}"
        );
    }
    let repo = fixture_repo("builder_status_dockerfile", "helm-umbrella", None);
    fs::remove_file(repo.join("services/orders/Dockerfile")).unwrap();
    let lines = status(&repo);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("services/orders/Dockerfile")
                && line.contains(".github/workflows/build.yml#jobs.orders")),
        "{lines:?}"
    );
    for part in ["builder", "image"] {
        let repo = fixture_repo("chart_status_no_code", "helm-env-root", None);
        if part == "builder" {
            fs::remove_file(repo.join(".github/workflows/build.yml")).unwrap();
        } else {
            let path = repo.join("chart/api/values.yaml");
            let text = fs::read_to_string(&path)
                .unwrap()
                .replace("repository: ghcr.io/acme/svc", "repository: ''");
            fs::write(path, text).unwrap();
        }
        let lines = status(&repo);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("chart/api ") && l.contains("reach no code")),
            "{part}: {lines:?}"
        );
    }
    let library = fixture_repo("chart_status_library", "helm-env-root", None);
    fs::remove_file(library.join(".github/workflows/build.yml")).unwrap();
    let chart = library.join("chart/api/Chart.yaml");
    let manifest = fs::read_to_string(&chart).unwrap();
    fs::write(&chart, format!("{manifest}\ntype: library\n")).unwrap();
    assert!(
        !status(&library)
            .iter()
            .any(|line| line.contains("chart/api ") && line.contains("reach no code"))
    );
    let repo = fixture_repo("chart_status_vendored", "helm-umbrella", None);
    assert!(
        !status(&repo)
            .iter()
            .any(|l| l.contains("charts/shop-stack/charts/app ") && l.contains("reach no code"))
    );
}
