//! Minimal chart and build declarations from the usage guides.
use crate::common::fixture_repo;
use meada::engine::Engine;
use meada_core::export::{Export, Level};
use std::{
    fs,
    path::{Path, PathBuf},
};

const GUIDE_1: &str = r#"[[helm_image]]
key = "image"
[[helm_host]]
key = "ingress.hosts"
[[helm_env]]
key = "env"   # a name-to-value mapping or a Kubernetes env list
"#;

const GUIDE_2: &str = GUIDE_1;

const GUIDE_3: &str = r#"[[builder]]
files = ".github/workflows/*"
at = "jobs.*"
callee = "uses"
calls = "acme/ci/.github/workflows/build.yml"
inputs = "with"
image = "*/{image_name}"
context = "{context|.}"
dockerfile = "{context|.}/{dockerfile|Dockerfile}"
"#;

const GUIDE_4: &str = r#"[[builder]]
files = ".github/workflows/*"
at = "jobs.*.steps[*]"
callee = "uses"
calls = "acme/build-action"
inputs = "with"
image = "*/{image_name}"
context = "{context|.}"
dockerfile = "{context|.}/{dockerfile|Dockerfile}"
"#;

const GUIDE_5: &str = r#"[[builder]]
files = ".gitlab-ci.yml"
at = "include[*]"
callee = "component"
calls = "*/acme/ci/docker-build"
inputs = "inputs"
image = "{image}"
context = "{context|.}"
dockerfile = "{dockerfile|Dockerfile}"
"#;

const GUIDE_6: &str = r#"[[builder]]
files = "azure-pipelines.yml"
at = "steps[*]"
callee = "task"
calls = "Docker@2"
inputs = "inputs"
image = "*/{repository}"
context = "{buildContext}"
dockerfile = "{Dockerfile}"
skip = { command = ["push", "login", "logout", "start", "stop"] }
"#;

const GUIDE_7: &str = r#"[[builder]]
files = "tekton/*.yaml"
at = "spec.tasks[*]"
callee = "taskRef.name"
calls = "kaniko"
inputs = "params"
image = "{IMAGE}"
context = "{CONTEXT|.}"
dockerfile = "{DOCKERFILE|Dockerfile}"
"#;

fn export(repo: &Path) -> Export {
    serde_json::from_str(&Engine::open(repo).unwrap().export().unwrap()).unwrap()
}

fn web_paths(e: &Export) -> Vec<&str> {
    let mut paths: Vec<_> = e
        .executions
        .iter()
        .filter(|row| {
            row.workload
                .ends_with("::deploy/web/values.yaml::image.repository")
        })
        .map(|row| row.path.as_str())
        .collect();
    paths.sort_unstable();
    paths
}

fn built_web(fixture: &str, guide: &str) -> (PathBuf, Export) {
    let repo = fixture_repo("guide_builds", fixture, None);
    let config = fs::read_to_string(repo.join("meada.toml")).unwrap();
    assert!(
        config.contains(GUIDE_1) && config.contains(guide),
        "{fixture}"
    );
    let e = export(&repo);
    assert_eq!(
        web_paths(&e),
        [
            "apps/web/Dockerfile",
            "apps/web/package.json",
            "apps/web/src"
        ],
        "{fixture}"
    );
    (repo, e)
}

#[test]
fn the_chart_and_workflow_guides_use_the_written_keys() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    assert_eq!(
        fs::read_to_string(root.join("pair-no-infra/meada.toml")).unwrap(),
        GUIDE_1
    );
    let umbrella = fs::read_to_string(root.join("helm-umbrella/meada.toml")).unwrap();
    assert!(umbrella.contains(GUIDE_2) && umbrella.contains(GUIDE_3));
}

#[test]
fn guide_4_a_step_action_runs_its_dockerfile() {
    assert_eq!(
        GUIDE_4,
        GUIDE_3
            .replace("at = \"jobs.*\"", "at = \"jobs.*.steps[*]\"")
            .replace("acme/ci/.github/workflows/build.yml", "acme/build-action")
    );
    built_web("ci-step-action", GUIDE_4);
}

#[test]
fn guide_5_gitlab_component_runs_and_pairs() {
    let (_, e) = built_web("ci-gitlab", GUIDE_5);
    let http: Vec<_> = e
        .links
        .iter()
        .filter(|link| {
            link.consumer.contains("::apps/shop/src/client.ts::")
                && link.contract.starts_with("http::")
        })
        .collect();
    assert_eq!(http.len(), 1, "{http:?}");
    assert!(http[0].provider.contains("::apps/web/src/routes.ts::"));
    assert_eq!(http[0].level, Level::Declared);
}

#[test]
fn guide_6_azure_task_runs_and_bare_calls_keep_todays_row() {
    let (repo, _) = built_web("ci-azure", GUIDE_6);
    fs::write(
        repo.join("deploy/web/values.yaml"),
        "image: {repository: acr.example.com/acme/bare}\n",
    )
    .unwrap();
    assert_eq!(web_paths(&export(&repo)), ["."]);
}

#[test]
fn guide_7_tekton_task_runs() {
    built_web("ci-tekton", GUIDE_7);
}
