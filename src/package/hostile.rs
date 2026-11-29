//! Hostile input (`CODING_STANDARDS.md`): the readers of the manifests and configurations a
//! repository holds, each fed a file built to explode (many keys, deep nesting, wide fan-out)
//! within `lang::MAX_BYTES`, the most each of them reads. A lockfile is read up to its own cap,
//! `lock::MAX_LOCK_BYTES`, and `a_lockfile_at_its_cap_stays_bounded` holds it to its own time
//! and heap, `LOCK_BUDGET` and `LOCK_HEAP`. `probes` is the table a new reader adds
//! its row to: a row reads such a file and answers the size of what the reader returned, and the
//! test holds every row to `BUDGET` in time, to `MAX_OUT` in size and to `HEAP` in memory, the
//! most its thread held above what it held when the row started (`heap` counts it). A file past
//! a format's own limit (`XML_NODES`, `MAX_NESTING`) is unreadable, which is what that row proves;
//! a row just under the limit proves the reader.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::maven::Maven;
use super::nuget::Nuget;
use super::{Ecosystem, Export, Manifest, Providers, read_manifest};
use crate::config_values;
use crate::document::events::{self, Syntax};
use crate::dotnet::{appsettings, msbuild};
use crate::jvm::spring;
use crate::lang::csharp::CSharp;
use crate::lang::swift::Swift;
use crate::lang::{Facts, LanguagePack, MAX_BYTES};

/// The time of one row, from its start. A row takes a few seconds at most in debug; a reader that
/// does work per pair of nodes, or per link of a chain, misses any bound.
const BUDGET: Duration = Duration::from_secs(30);

/// What one reader may return for a file of `MAX_BYTES`: a few times its input, since a key is
/// joined with its parents (`YAML_KEY_BUDGET`) and a summary repeats a name.
const MAX_OUT: usize = 4 * MAX_BYTES;

/// The heap one row may hold at once: a full file's parse tree and what the reader builds from
/// it, a few times over. A reader that copies a value per reference to it passes it by far.
const HEAP: usize = 256 << 20;

/// The heap past which the allocator refuses a row, which aborts the tests (`heap`): a reader that
/// grows without end stops there instead of taking the machine. Run the test with
/// `--nocapture` to see the row that started last.
const HEAP_CEILING: usize = 1 << 30;

/// How deep a row nests a file whose format puts no limit of its own on its size.
const NESTING: usize = 100_000;

/// The projects of a repository a row puts under one props file.
const PROJECTS: usize = 200;

/// `unit(0)`, `unit(1)`, ... until the text reaches the `share`th part of `MAX_BYTES` less the
/// room a row needs around it.
fn fill(share: usize, unit: impl Fn(usize) -> String) -> String {
    let mut text = String::new();
    let mut i = 0;
    while text.len() < (MAX_BYTES - (1 << 12)) / share {
        text += &unit(i);
        i += 1;
    }
    text
}

/// `unit(0)` to `unit(n - 1)`.
fn count(n: usize, unit: impl Fn(usize) -> String) -> String {
    (0..n).map(unit).collect()
}

/// A file as the reader gets it: within `MAX_BYTES`, else a row would test the size check.
fn file(text: String) -> Vec<u8> {
    assert!(text.len() <= MAX_BYTES, "{} bytes", text.len());
    text.into_bytes()
}

/// The size of the summary the manifest at `path` reads as.
fn manifest(path: &str, text: String) -> usize {
    let summary = read_manifest(path, &file(text));
    serde_json::to_string(&summary).unwrap().len()
}

/// The size of what the Spring configuration `name` (`application.yml`) reads as.
fn configured(name: &str, text: String) -> usize {
    let path = format!("src/main/resources/{name}");
    let configs = spring::Configs::read(&[(&path, &file(text))], &[]);
    let found = configs.of("src/main/java/A.java");
    (found.into_iter().flatten())
        .map(|(k, v)| k.len() + v.len())
        .sum()
}

/// The size of a project as MSBuild files read it, in the bytes of its names.
fn project_size(project: Option<msbuild::Project>) -> usize {
    let project = project.unwrap_or_default();
    let usings = (project.usings.iter()).map(|u| match u {
        msbuild::Using::Namespace(n) | msbuild::Using::Static(n) => n.len(),
        msbuild::Using::Alias(a, n) => a.len() + n.len(),
    });
    let references = (project.packages.iter().chain(&project.projects))
        .map(|r| r.include.len() + r.version.as_ref().map_or(0, String::len));
    usings.chain(references).sum()
}

/// How many documents and scalars the event reader gives for `text` read as `syntax`, every
/// document and every scalar with its position; a stream it cannot read gives the scalars handed
/// out before it stopped.
fn stream(syntax: Syntax, text: String) -> usize {
    let mut handed = 0;
    let documents = events::read(syntax, &file(text), |_| handed += 1);
    handed + documents.map_or(0, |d| d.len())
}

/// The bytes of the key paths and values config values store for `text` at `path`, read whole
/// as a file a reader of a kind takes (`config_values::kind_file`): past `VALUES_MAX` a generic
/// file stores none (#817).
fn stored(path: &str, text: String) -> usize {
    let (outcome, rows) = config_values::read_with(path, &file(text), &Default::default(), || true);
    assert_ne!(outcome, config_values::Outcome::Data, "{path}");
    (rows.iter())
        .map(|r| r.key.len() + r.value.as_ref().map_or(0, String::len))
        .sum()
}

/// The bytes of the addresses and names the IaC nodes and references of `text`, a lone
/// `main.tf`, store.
fn nodes(text: String) -> usize {
    tree(vec![("main.tf".into(), text)])
}

/// The bytes of the addresses and names the IaC nodes and references of the Terraform files
/// `files` (path and text) store.
fn tree(files: Vec<(String, String)>) -> usize {
    let files: Vec<(String, Vec<u8>)> = (files.into_iter())
        .map(|(path, text)| (path, file(text)))
        .collect();
    let (nodes, references) = crate::iac::evaluate(&files);
    let nodes = (nodes.iter()).map(|n| {
        n.address.len()
            + n.name.as_ref().map_or(0, String::len)
            + n.workload_size()
            + n.subscription
                .as_ref()
                .map_or(0, |s| serde_json::to_vec(s).unwrap().len())
    });
    let references = (references.iter())
        .map(|r| r.source.len() + r.target.len() + r.via.as_ref().map_or(0, String::len));
    nodes.chain(references).sum()
}

/// The bytes of the addresses the IaC nodes and references of `text`, a lone `compose.yaml`,
/// store.
fn compose(text: String) -> usize {
    let (nodes, references) = crate::iac::evaluate(&[("compose.yaml".into(), file(text))]);
    let nodes = nodes.iter().map(|n| {
        n.address.len()
            + n.environment
                .iter()
                .map(crate::iac::environment::Entry::size)
                .sum::<usize>()
    });
    let references = (references.iter())
        .map(|r| r.source.len() + r.target.len() + r.via.as_ref().map_or(0, String::len));
    nodes.chain(references).sum()
}

/// The bytes of the addresses, names and references the IaC nodes of `text`, a lone
/// `template.yaml` of CloudFormation (#653), store.
fn template(text: String) -> usize {
    let head = "AWSTemplateFormatVersion: x\n";
    let (nodes, references) =
        crate::iac::evaluate(&[("template.yaml".into(), file(format!("{head}{text}")))]);
    let nodes = (nodes.iter()).map(|n| {
        n.address.len()
            + n.name.as_ref().map_or(0, String::len)
            + n.subscription
                .as_ref()
                .map_or(0, |s| serde_json::to_vec(s).unwrap().len())
    });
    let references = (references.iter())
        .map(|r| r.source.len() + r.target.len() + r.via.as_ref().map_or(0, String::len));
    nodes.chain(references).sum()
}

/// A template whose parameter `Long` defaults to half of `MAX_BYTES`, with a bucket `B` named by
/// it, and a queue named by `name` with `REFS` replaced by `reference` repeated, joined by
/// `between`, to fill the rest of the file.
fn cloudformation_long(name: &str, reference: &str, between: &str) -> usize {
    let long = "x".repeat(MAX_BYTES / 2);
    let room = MAX_BYTES / 2 - (1 << 12);
    let refs = vec![reference; room / (reference.len() + between.len())].join(between);
    template(format!(
        "Parameters:\n  Long:\n    Type: String\n    Default: {long}\nResources:\n  B:\n    Type: AWS::S3::Bucket\n    Properties:\n      BucketName: !Ref Long\n  Q:\n    Type: AWS::SQS::Queue\n    Properties:\n      QueueName: {}\n",
        name.replace("REFS", &refs)
    ))
}

/// The bytes of the addresses, names, selectors, passed and hollow keys and references the CI
/// nodes of `text`, a lone pipeline (#823), store.
fn pipeline(text: String) -> usize {
    let (nodes, references) =
        crate::iac::actions::evaluate(".github/workflows/ci.yml", &file(text));
    let nodes = nodes.iter().map(|n| {
        let facts = n.actions.as_ref().map_or(0, |f| {
            let secrets = match &f.secrets {
                Some(meada_core::export::Secrets::Keys(keys)) => keys.as_slice(),
                _ => &[],
            };
            let keys = f.with.iter().chain(secrets).chain(&f.hollow);
            let keys = keys.map(String::len).sum::<usize>();
            f.id.as_ref().map_or(0, String::len) + f.uses.as_ref().map_or(0, String::len) + keys
        });
        n.address.len() + n.name.as_ref().map_or(0, String::len) + facts
    });
    let references = (references.iter())
        .map(|r| r.source.len() + r.target.len() + r.via.as_ref().map_or(0, String::len));
    nodes.chain(references).sum()
}

/// The bytes of the addresses, names, handlers, events and references the IaC nodes of `text`, a
/// lone `serverless.yml` (#654), store.
fn service(text: String) -> usize {
    let head = "service: s\nprovider:\n  stage: ${opt:stage, 'dev'}\n";
    let (nodes, references) =
        crate::iac::evaluate(&[("serverless.yml".into(), file(format!("{head}{text}")))]);
    let nodes = nodes.iter().map(|n| {
        let handler = n.handler.as_ref().map_or(0, |h| h.text.len());
        let events: usize = n.events.iter().map(|e| e.text.len()).sum();
        n.address.len() + n.name.as_ref().map_or(0, String::len) + handler + events
    });
    let references = (references.iter())
        .map(|r| r.source.len() + r.target.len() + r.via.as_ref().map_or(0, String::len));
    nodes.chain(references).sum()
}

/// The bytes of the addresses, references, images and unresolved entries `kube::evaluate` stores
/// for the files `files` (path and text) of one repository.
fn objects(files: Vec<(&str, String)>) -> usize {
    let files: Vec<(String, Vec<u8>)> = (files.into_iter())
        .map(|(path, text)| (path.to_string(), file(text)))
        .collect();
    let out = crate::kube::evaluate(&files);
    let nodes = out.nodes.iter().map(|n| {
        n.address.len()
            + n.provisioned
                .as_ref()
                .map_or(0, crate::iac::Projection::size)
            + n.environment
                .iter()
                .map(crate::iac::environment::Entry::size)
                .sum::<usize>()
            + n.ingress
                .iter()
                .map(|r| r.host.len() + r.prefix.len() + r.service.len())
                .sum::<usize>()
    });
    let references = (out.references.iter())
        .map(|r| r.source.len() + r.target.len() + r.via.as_ref().map_or(0, String::len));
    let images = out.images.iter().map(|i| i.address.len() + i.image.len());
    let unresolved = out.unresolved.iter().map(|u| u.entry.len());
    nodes
        .chain(references)
        .chain(images)
        .chain(unresolved)
        .sum()
}

/// A ConfigMap `m` whose data fills half of `MAX_BYTES`.
fn config_map() -> String {
    let data = fill(2, |i| format!("  k{i}: v\n"));
    format!("apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: m\ndata:\n{data}")
}

/// A large shared host must not expand once for every path before its budget is checked.
fn ingress_fanout() -> usize {
    let paths = fill(2, |i| {
        format!(
            "          - {{path: /p{i}, pathType: Prefix, backend: {{service: {{name: api}}}}}}\n"
        )
    });
    let text = format!(
        "apiVersion: networking.k8s.io/v1\nkind: Ingress\nmetadata: {{name: api}}\nspec:\n  rules:\n    - host: {}\n      http:\n        paths:\n{paths}",
        "h".repeat(70_000)
    );
    objects(vec![("ingress.yaml", text)])
}

#[test]
fn ingress_host_path_fanout_stays_bounded() {
    let start = Instant::now();
    let size = ingress_fanout();
    eprintln!("hostile Ingress: {:?}, {size} bytes", start.elapsed());
    assert!(start.elapsed() < BUDGET);
    assert!(size <= MAX_OUT);
}

/// A kustomization file naming `entries`.
fn kustomization(entries: impl Iterator<Item = String>) -> String {
    entries
        .map(|e| format!("  - {e}\n"))
        .fold("resources:\n".into(), |a, e| a + &e)
}

/// An SDK-style project file with `body` in it.
fn project(body: &str) -> String {
    format!("<Project Sdk=\"Microsoft.NET.Sdk\">{body}</Project>")
}

/// How many imports a row resolves from the files of one project: `entries` is asked again for
/// each, so a walk of the project's references per import costs the imports times the walk.
const IMPORTS: usize = 1000;

/// The size of the entries `Nuget.entries` gives a file of the project `App`, asked for each of
/// `IMPORTS` files of it, in a repository of the projects `projects` (`(name, project file)`).
fn referenced(projects: Vec<(String, String)>) -> usize {
    let manifests = (projects.into_iter())
        .map(|(name, text)| {
            let path = format!("{name}/{name}.csproj");
            Manifest {
                summary: read_manifest(&path, &file(text)),
                path,
            }
        })
        .collect();
    let exports = [Export {
        manifests,
        ..Export::default()
    }];
    let providers = Providers::new(&exports);
    let files: Vec<String> = (0..IMPORTS).map(|i| format!("App/A{i}.cs")).collect();
    let sizes = (files.iter()).map(|file| {
        let entries = Nuget.entries(&exports, &providers, (0, file), "c");
        entries.iter().map(|(e, _)| e.name.len()).sum::<usize>()
    });
    sizes.max().unwrap_or(0)
}

/// The size of the entries `Maven.entries` gives a file of the module `app`, asked for each of
/// `IMPORTS` files of it, in a repository of the modules `poms` (`(name, pom.xml)`).
fn modules(poms: Vec<(String, String)>) -> usize {
    let manifests = (poms.into_iter())
        .map(|(name, text)| {
            let path = format!("{name}/pom.xml");
            Manifest {
                summary: read_manifest(&path, &file(text)),
                path,
            }
        })
        .collect();
    let exports = [Export {
        manifests,
        ..Export::default()
    }];
    let providers = Providers::new(&exports);
    let files: Vec<String> = (0..IMPORTS)
        .map(|i| format!("app/src/main/java/A{i}.java"))
        .collect();
    let sizes = (files.iter()).map(|file| {
        let entries = Maven.entries(&exports, &providers, (0, file), "c");
        entries.iter().map(|(e, _)| e.name.len()).sum::<usize>()
    });
    sizes.max().unwrap_or(0)
}

fn dependency(artifact: &str) -> String {
    let (group, version) = ("<groupId>g</groupId>", "<version>${v}</version>");
    format!("<dependency>{group}<artifactId>{artifact}</artifactId>{version}</dependency>")
}

fn pom(artifact: &str, body: &str) -> String {
    format!("<project><groupId>g</groupId><artifactId>{artifact}</artifactId>{body}</project>")
}

/// A probe: its name, and a row that reads one file built to explode and answers the size of what
/// the reader returned.
type Probe = (&'static str, fn() -> usize);

fn probes() -> Vec<Probe> {
    vec![
        (
            "http iac: a full file repeating wide routes through count",
            || {
                use crate::contract::ContractKind;
                let mut text = format!(
                    r#"
resource "aws_lambda_function" "target" {{ function_name = "wide" }}
resource "aws_apigatewayv2_api" "api" {{ protocol_type = "HTTP" }}
resource "aws_apigatewayv2_integration" "target" {{
 api_id = aws_apigatewayv2_api.api.id
 integration_type = "AWS_PROXY"
 integration_uri = aws_lambda_function.target.invoke_arn
}}
resource "aws_apigatewayv2_route" "wide" {{
 count = 1000
 api_id = aws_apigatewayv2_api.api.id
 route_key = "GET /{}"
 target = "integrations/${{aws_apigatewayv2_integration.target.id}}"
}}
"#,
                    "x".repeat(32 << 10)
                );
                text.extend(std::iter::repeat_n(' ', MAX_BYTES - text.len()));
                let src = file(text);
                let (nodes, _) = crate::iac::evaluate(&[("main.tf".into(), src.clone())]);
                crate::http::Http
                    .config_summary(
                        "main.tf",
                        &src,
                        std::path::Path::new("/missing-http-iac-source"),
                        &crate::contract::ConfigFacts {
                            nodes: &nodes.iter().collect::<Vec<_>>(),
                            ..Default::default()
                        },
                    )
                    .to_string()
                    .len()
            },
        ),
        ("alert: inherited labels across many rules", || {
            use crate::contract::ContractKind;
            let rules = fill(2, |i| format!("      - {{alert: A{i}, expr: up}}\n"));
            let text = format!(
                "groups:\n  - name: g\n    labels: {{support: \"{}\"}}\n    rules:\n{rules}",
                "x".repeat(MAX_BYTES / 4)
            );
            crate::alert::Alert
                .config_summary(
                    "rules.yaml",
                    &file(text),
                    std::path::Path::new("."),
                    &Default::default(),
                )
                .to_string()
                .len()
        }),
        ("alert: deeply nested routes", || {
            use crate::contract::ContractKind;
            let text = format!(
                "route: {}0{}\nreceivers: []\n",
                "[".repeat(NESTING),
                "]".repeat(NESTING)
            );
            crate::alert::Alert
                .config_summary(
                    "alertmanager.yaml",
                    &file(text),
                    std::path::Path::new("."),
                    &Default::default(),
                )
                .to_string()
                .len()
        }),
        ("alert: many Terraform Grafana rules", || {
            use crate::contract::ContractKind;
            let rules = fill(1, |i| {
                format!(
                    "  rule {{\n    name = \"a{i}\"\n    labels = {{ support = \"ops\" }}\n  }}\n"
                )
            });
            let text = format!("resource \"grafana_rule_group\" \"ops\" {{\n{rules}}}\n");
            crate::alert::Alert
                .config_summary(
                    "grafana.tf",
                    &file(text),
                    std::path::Path::new("."),
                    &Default::default(),
                )
                .to_string()
                .len()
        }),
        ("alert: one wide Terraform object", || {
            use crate::contract::ContractKind;
            let labels = fill(1, |i| format!("      k{i} = \"v\"\n"));
            let text = format!(
                "resource \"grafana_rule_group\" \"ops\" {{\n  rule {{\n    name = \"a\"\n    labels = {{\n{labels}    }}\n  }}\n}}\n"
            );
            crate::alert::Alert
                .config_summary(
                    "grafana.tf",
                    &file(text),
                    std::path::Path::new("."),
                    &Default::default(),
                )
                .to_string()
                .len()
        }),
        ("alert: many Datadog monitor tags", || {
            use crate::contract::ContractKind;
            let tags = fill(1, |i| format!("\"key{i}:team-b\",\n"));
            let text = file(format!(
                "resource \"datadog_monitor\" \"wide\" {{\n name = \"Wide\"\n tags = [{tags}]\n}}\n"
            ));
            crate::alert::Alert
                .config_summary(
                    "monitors.tf",
                    &text,
                    std::path::Path::new("."),
                    &crate::contract::ConfigFacts::default(),
                )
                .to_string()
                .len()
        }),
        ("alert: wide OpsGenie criteria", || {
            use crate::contract::ContractKind;
            let conditions = fill(1, |i| {
                format!(
                    "conditions {{\n field = \"tags\"\n operation = \"equals\"\n expected_value = \"key{i}:team-b\"\n}}\n"
                )
            });
            let text = file(format!(
                "resource \"opsgenie_team_routing_rule\" \"wide\" {{\n team_id = \"team\"\n criteria {{\n type = \"match-all-conditions\"\n{conditions} }}\n}}\n"
            ));
            crate::alert::Alert
                .config_summary(
                    "routes.tf",
                    &text,
                    std::path::Path::new("."),
                    &crate::contract::ConfigFacts::default(),
                )
                .to_string()
                .len()
        }),
        ("alert: deeply nested PagerDuty condition", || {
            use crate::contract::ContractKind;
            let expression = format!(
                "{}event.custom_details.support matches 'team-b'{}",
                "(".repeat(MAX_BYTES / 4),
                ")".repeat(MAX_BYTES / 4)
            );
            let text = file(format!(
                "resource \"pagerduty_event_orchestration_service\" \"wide\" {{\n service = \"wide\"\n set {{\n id = \"start\"\n rule {{\n condition {{ expression = \"{expression}\" }}\n actions {{}}\n }}\n }}\n}}\n"
            ));
            crate::alert::Alert
                .config_summary(
                    "pagerduty.tf",
                    &text,
                    std::path::Path::new("."),
                    &crate::contract::ConfigFacts::default(),
                )
                .to_string()
                .len()
        }),
        ("image: repeated workflow keys", || {
            use crate::contract::ContractKind;
            let key = "j".repeat(900);
            let tags = fill(2, |i| format!("            ghcr.io/acme/image-{i}\n"));
            let text = file(format!(
                "jobs:\n  {key}:\n    steps:\n      - uses: docker/build-push-action@v6\n        with:\n          tags: |\n{tags}"
            ));
            crate::image::Image
                .config_summary(
                    ".github/workflows/build.yml",
                    &text,
                    std::path::Path::new("."),
                    &Default::default(),
                )
                .to_string()
                .len()
        }),
        (
            "image: a chart environment of many entries under many keys",
            || {
                use crate::contract::ContractKind;
                let entries = fill(1, |i| format!("    E{i}: v{i}\n"));
                let mut keys: Vec<String> = (0..1000).map(|i| format!("lib-chart.k{i}")).collect();
                keys.push("lib-chart.envs".into());
                // The fixture's chart: its `values.yaml` lies under the file.
                crate::image::Image
                    .config_summary(
                        "svc/chart/api/values-stg.yaml",
                        &file(format!("lib-chart:\n  envs:\n{entries}")),
                        std::path::Path::new("tests/fixtures/helm-env"),
                        &crate::contract::ConfigFacts {
                            declared: &crate::contract::Declared {
                                helm_env: keys,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    )
                    .to_string()
                    .len()
            },
        ),
        ("image: many Skaffold artifacts", || {
            use crate::contract::ContractKind;
            let items = fill(1, |i| format!("    - image: ghcr.io/acme/image-{i}\n"));
            crate::image::Image
                .config_summary(
                    "skaffold.yaml",
                    &file(format!("build:\n  artifacts:\n{items}")),
                    std::path::Path::new("."),
                    &Default::default(),
                )
                .to_string()
                .len()
        }),
        ("image: deeply nested Maven Jib", || {
            use crate::contract::ContractKind;
            let text = file(format!(
                "{}x{}",
                "<plugin>".repeat(NESTING / 2),
                "</plugin>".repeat(NESTING / 2)
            ));
            crate::image::Image
                .config_summary(
                    "pom.xml",
                    &text,
                    std::path::Path::new("."),
                    &Default::default(),
                )
                .to_string()
                .len()
        }),
        ("image: deeply nested Gradle Jib", || {
            use crate::contract::ContractKind;
            let text = file(format!(
                "plugins {{ id(\"com.google.cloud.tools.jib\") }} {} image = \"ghcr.io/acme/x\" {}",
                "jib {".repeat(NESTING),
                "}".repeat(NESTING)
            ));
            crate::image::Image
                .config_summary(
                    "build.gradle.kts",
                    &text,
                    std::path::Path::new("."),
                    &Default::default(),
                )
                .to_string()
                .len()
        }),
        // npm: `package.json`
        ("npm: many dependencies", || {
            let deps = fill(1, |i| format!("\"p{i}\":\"^1.0.{i}\","));
            let text = format!("{{\"dependencies\":{{{deps}\"z\":\"1\"}}}}");
            manifest("package.json", text)
        }),
        ("npm: many exports", || {
            let exports = fill(1, |i| {
                format!("\"./e{i}\":{{\"import\":{{\"types\":\"./t\",\"default\":\"./d\"}}}},")
            });
            manifest(
                "package.json",
                format!("{{\"exports\":{{{exports}\"z\":1}}}}"),
            )
        }),
        ("npm: deep exports", || {
            let nest = "{\"a\":".repeat(NESTING) + "1" + &"}".repeat(NESTING);
            manifest("package.json", format!("{{\"exports\":{nest}}}"))
        }),
        // tsconfig.json
        ("tsconfig: many options and comments", || {
            let options = fill(1, |i| {
                format!("/* c{i} */ \"o{i}\": {{\"a\": [1, 2,],}},\n")
            });
            let text = format!("{{\"compilerOptions\":{{{options}\"outDir\":\"d\"}}}}");
            format!("{:?}", super::read_tsconfig(&file(text))).len()
        }),
        // PyPI: `pyproject.toml`, `requirements.txt`
        ("pyproject: many dependencies", || {
            let deps = fill(1, |i| format!("\"dep{i} >=1.{i}; python_version>'3'\",\n"));
            let text = format!("[project]\nname=\"p\"\ndependencies=[{deps}]\n");
            manifest("pyproject.toml", text)
        }),
        ("pyproject: many poetry dependencies and scripts", || {
            let deps = fill(2, |i| format!("dep{i} = \"^1.{i}\"\n"));
            let scripts = fill(4, |i| format!("s{i} = \"m{i}:main\"\n"));
            let text = format!(
                "[tool.poetry]\nname=\"p\"\n[tool.poetry.dependencies]\n{deps}[project.scripts]\n{scripts}"
            );
            manifest("pyproject.toml", text)
        }),
        ("pyproject: many dependencies and uv sources", || {
            let deps = fill(2, |i| format!("\"d{i}\",\n"));
            let sources = fill(2, |i| format!("s{i} = {{ path = \"s\" }}\n"));
            let text = format!(
                "[project]\nname=\"p\"\ndependencies=[{deps}]\n[tool.uv.sources]\n{sources}"
            );
            manifest("pyproject.toml", text)
        }),
        ("pyproject: deep arrays", || {
            let nest = "[".repeat(NESTING) + &"]".repeat(NESTING);
            manifest("pyproject.toml", format!("[project]\nx={nest}\n"))
        }),
        ("requirements: many lines", || {
            manifest(
                "requirements.txt",
                fill(1, |i| format!("dep{i}==1.{i} # c\n")),
            )
        }),
        ("requirements: one continued line", || {
            manifest("requirements.txt", fill(1, |_| "dep>=1,\\\n".into()))
        }),
        // Cargo: `Cargo.toml`
        ("cargo: many dependencies", || {
            let deps = fill(1, |i| {
                format!("dep{i} = {{ version = \"1\", features = [\"a\"] }}\n")
            });
            manifest(
                "Cargo.toml",
                format!("[package]\nname=\"p\"\n[dependencies]\n{deps}"),
            )
        }),
        (
            "cargo: many target tables and workspace dependencies",
            || {
                let targets = fill(2, |i| {
                    format!("[target.'cfg(x{i})'.dependencies]\nt{i} = \"1\"\n")
                });
                let work = fill(4, |i| format!("w{i} = {{ path = \"../w{i}\" }}\n"));
                let text =
                    format!("[package]\nname=\"p\"\n{targets}[workspace.dependencies]\n{work}");
                manifest("Cargo.toml", text)
            },
        ),
        ("cargo: deep arrays", || {
            let nest = "[".repeat(NESTING) + &"]".repeat(NESTING);
            manifest("Cargo.toml", format!("[package]\nname=\"p\"\nx={nest}\n"))
        }),
        // Go: `go.mod`
        ("go.mod: many requires and replaces", || {
            let requires = fill(2, |i| format!("\texample.com/m{i} v1.{i}.0\n"));
            let replaces = fill(4, |i| format!("\texample.com/m{i} => ../r{i}\n"));
            let text =
                format!("module example.com/h\nrequire (\n{requires})\nreplace (\n{replaces})\n");
            manifest("go.mod", text)
        }),
        ("go.mod: unclosed blocks", || {
            manifest(
                "go.mod",
                fill(1, |i| format!("require (\nexample.com/m{i} v1.0.0\n")),
            )
        }),
        // Maven: `pom.xml`
        ("pom: many dependencies", || {
            let deps = fill(1, |i| dependency(&format!("a{i}")));
            manifest(
                "pom.xml",
                pom("app", &format!("<dependencies>{deps}</dependencies>")),
            )
        }),
        ("pom: dependencies up to the node limit", || {
            let deps = count(9000, |i| dependency(&format!("a{i}")));
            manifest(
                "pom.xml",
                pom("app", &format!("<dependencies>{deps}</dependencies>")),
            )
        }),
        ("pom: one dependency of many elements", || {
            let more = count(30000, |i| format!("<x{i}>1</x{i}>"));
            let dep = format!(
                "<dependency><groupId>g</groupId><artifactId>a</artifactId>{more}</dependency>"
            );
            manifest(
                "pom.xml",
                pom("app", &format!("<dependencies>{dep}</dependencies>")),
            )
        }),
        ("pom: deep elements", || {
            let nest = "<a>".repeat(NESTING) + &"</a>".repeat(NESTING);
            manifest("pom.xml", pom("app", &nest))
        }),
        ("pom: modules passing on to each other", || {
            // `app` depends on thousands of modules, the first two hundred of which exist and
            // depend on each other.
            let deps = count(9000, |i| dependency(&format!("m{i}")));
            let mut poms = vec![(
                "app".to_string(),
                pom("app", &format!("<dependencies>{deps}</dependencies>")),
            )];
            let some = count(200, |i| dependency(&format!("m{}", (i * 7) % 200)));
            for i in 0..200 {
                let text = pom(
                    &format!("m{i}"),
                    &format!("<dependencies>{some}</dependencies>"),
                );
                poms.push((format!("m{i}"), text));
            }
            modules(poms)
        }),
        // Gradle: `build.gradle`, `settings.gradle`
        ("gradle: many dependencies", || {
            let deps = fill(1, |i| format!("  implementation 'g:a{i}:1.{i}'\n"));
            manifest("build.gradle", format!("dependencies {{\n{deps}}}\n"))
        }),
        ("gradle: deep blocks", || {
            manifest("build.gradle.kts", "a {\n".repeat(NESTING))
        }),
        ("gradle: one statement of many arguments", || {
            let includes = fill(1, |i| format!("'a{i}', "));
            manifest("settings.gradle", format!("include({includes})\n"))
        }),
        ("gradle: one unclosed statement", || {
            manifest(
                "build.gradle",
                format!("foo(\n{}", fill(1, |i| format!("'a{i}' + \n"))),
            )
        }),
        ("gradle: many properties", || {
            let lines = fill(1, |i| format!("p{i}=v{i}\n"));
            manifest("gradle.properties", lines)
        }),
        ("gradle: one property of a long value", || {
            manifest(
                "gradle.properties",
                format!("a={}\n", "v".repeat(MAX_BYTES - 16)),
            )
        }),
        ("gradle: catalog many libraries", || {
            let libs = fill(1, |i| {
                format!("a{i} = {{ module = \"g:a{i}\", version.ref = \"v{i}\" }}\n")
            });
            manifest("gradle/libs.versions.toml", format!("[libraries]\n{libs}"))
        }),
        ("gradle: catalog many versions", || {
            let versions = fill(1, |i| format!("v{i} = \"1.{i}\"\n"));
            let library = "a = { module = \"g:a\", version.ref = \"v0\" }\n";
            manifest(
                "libs.versions.toml",
                format!("[versions]\n{versions}[libraries]\n{library}"),
            )
        }),
        ("gradle: catalog deep arrays", || {
            let nest = format!("{}{}", "[".repeat(NESTING), "]".repeat(NESTING));
            manifest(
                "gradle/libs.versions.toml",
                format!("[libraries]\nx={nest}\n"),
            )
        }),
        (
            "gradle: many catalog accessors and one property web",
            || {
                let deps = fill(1, |i| {
                    format!("  implementation libs.a{i}\n  api \"g:${{p{i}}}\"\n")
                });
                manifest("build.gradle", format!("dependencies {{\n{deps}}}\n"))
            },
        ),
        // NuGet: `*.csproj`, `Directory.Build.props`
        ("csproj: many references", || {
            let refs = fill(1, |i| {
                format!(
                    "<PackageReference Include=\"P{i}\" Version=\"1\"/><ProjectReference Include=\"..\\P{i}\\P{i}.csproj\"/>"
                )
            });
            manifest(
                "src/App/App.csproj",
                project(&format!("<ItemGroup>{refs}</ItemGroup>")),
            )
        }),
        ("csproj: many elements", || {
            manifest(
                "src/App/App.csproj",
                project(&fill(1, |i| format!("<A{i}/>"))),
            )
        }),
        ("csproj: elements up to the node limit", || {
            manifest(
                "src/App/App.csproj",
                project(&count(60000, |i| format!("<A{i}/>"))),
            )
        }),
        ("props: many references", || {
            let refs = fill(1, |i| {
                format!("<PackageReference Include=\"P{i}\" Version=\"1\"/>")
            });
            let text = format!("<Project><ItemGroup>{refs}</ItemGroup></Project>");
            manifest("Directory.Build.props", text)
        }),
        (
            "gradle: properties and a catalog filling many builds",
            || {
                // Each build asks the one catalog and `gradle.properties` for every dependency.
                let properties = fill(2, |i| format!("p{i}=v{i}\n"));
                let libraries = fill(2, |i| format!("a{i} = \"g:a{i}:1\"\n"));
                let build = count(100, |i| {
                    format!("  implementation libs.a{i}\n  api \"g:${{p{i}}}\"\n")
                });
                let mut manifests = vec![
                    ("gradle.properties".to_string(), properties),
                    (
                        "gradle/libs.versions.toml".to_string(),
                        format!("[libraries]\n{libraries}"),
                    ),
                ];
                for i in 0..PROJECTS {
                    manifests.push((
                        format!("m{i}/build.gradle"),
                        format!("dependencies {{\n{build}}}\n"),
                    ));
                }
                let mut manifests: Vec<_> = (manifests.into_iter())
                    .map(|(path, text)| Manifest {
                        summary: read_manifest(&path, &file(text)),
                        path,
                    })
                    .collect();
                super::inherit(&mut manifests);
                (manifests.iter().skip(2))
                    .map(|m| serde_json::to_string(&m.summary).unwrap().len())
                    .sum()
            },
        ),
        ("nuget: a props file inherited by many projects", || {
            // Each project takes the props file's references: the size is all of theirs.
            let refs = fill(1, |i| format!("<PackageReference Include=\"P{i}\"/>"));
            let props = format!("<Project><ItemGroup>{refs}</ItemGroup></Project>");
            let path = "Directory.Build.props".to_string();
            let mut manifests = vec![Manifest {
                summary: read_manifest(&path, props.as_bytes()),
                path,
            }];
            for i in 0..PROJECTS {
                let path = format!("src/P{i}/P{i}.csproj");
                let summary = read_manifest(&path, project("").as_bytes());
                manifests.push(Manifest { summary, path });
            }
            super::inherit(&mut manifests);
            (manifests.iter().skip(1))
                .map(|m| serde_json::to_string(&m.summary).unwrap().len())
                .sum()
        }),
        ("nuget: projects passing on to each other", || {
            // `App` references thousands of projects, the first two hundred of which exist and
            // reference each other.
            let refs = |n: usize, to: &dyn Fn(usize) -> usize| {
                count(n, |i| {
                    format!(
                        "<ProjectReference Include=\"..\\P{0}\\P{0}.csproj\"/>",
                        to(i)
                    )
                })
            };
            let app = project(&format!("<ItemGroup>{}</ItemGroup>", refs(9000, &|i| i)));
            let mut projects = vec![("App".to_string(), app)];
            let some = refs(200, &|i| (i * 7) % 200);
            for i in 0..200 {
                projects.push((
                    format!("P{i}"),
                    project(&format!(
                        "<ItemGroup>{some}<PackageReference Include=\"K{i}\"/></ItemGroup>"
                    )),
                ));
            }
            referenced(projects)
        }),
        // MSBuild: `msbuild::read`, `msbuild::props`
        ("msbuild: usings added and removed in one file", || {
            let added = fill(2, |i| format!("N{i};"));
            let removed = fill(2, |i| format!("N{};", 2 * i));
            let text = project(&format!(
                "<ItemGroup><Using Include=\"{added}\"/><Using Remove=\"{removed}\"/></ItemGroup>"
            ));
            project_size(msbuild::read(&file(text), &[]))
        }),
        ("msbuild: a chain of props files of many usings", || {
            // The most props files `chain` follows, each of the most usings one adds, and a
            // project removing thousands: the average is per file.
            let names = count(msbuild::PROPS_ITEMS, |i| format!("N{i};"));
            let added =
                format!("<Project><ItemGroup><Using Include=\"{names}\"/></ItemGroup></Project>");
            let added = msbuild::props(msbuild::PROPS, &file(added)).unwrap();
            let names = fill(2, |i| format!("N{i};"));
            let removed = project(&format!(
                "<ItemGroup><Using Remove=\"{names}\"/></ItemGroup>"
            ));
            let layers = vec![&added; msbuild::PROPS_DEPTH];
            project_size(msbuild::read(&file(removed), &layers)) / msbuild::PROPS_DEPTH
        }),
        ("msbuild: a props file of many imports", || {
            let imports = fill(1, |_| {
                "<Import Project=\"$(MSBuildThisFileDirectory)../Directory.Build.props\"/>".into()
            });
            let read = msbuild::props(
                "a/b/Directory.Build.props",
                &file(format!("<Project>{imports}</Project>")),
            );
            project_size(read.map(|p| p.project))
        }),
        (
            "msbuild: a props file of many elements over many projects",
            || {
                // The C# pack's `join` reads every project under the props files above it: a props
                // file read again for each project costs its bytes times the projects, past `BUDGET`
                // at a thousand.
                let elements = count(60000, |i| format!("<A{i}/>"));
                let props = file(format!(
                    "<Project><PropertyGroup>{elements}</PropertyGroup></Project>"
                ));
                let csproj = project("<ItemGroup><Using Include=\"N\"/></ItemGroup>");
                let paths: Vec<String> = (0..5 * PROJECTS)
                    .map(|i| format!("P{i}/P{i}.csproj"))
                    .collect();
                let mut configs: Vec<(&str, &[u8])> = vec![("Directory.Build.props", &props)];
                configs.extend(paths.iter().map(|p| (p.as_str(), csproj.as_bytes())));
                let join = CSharp.join(&configs, &BTreeMap::new());
                (paths.iter())
                    .map(|p| {
                        let mut facts = Facts::default();
                        join(&p.replace(".csproj", ".cs"), &mut facts);
                        facts.imports.len()
                    })
                    .sum()
            },
        ),
        // Backstage: `app-config.yaml`, its proxy table (#616)
        ("app-config: many proxy endpoints and rewrite rules", || {
            // A quarter of the file stays under `YAML_KEY_BUDGET`, so the endpoints are read.
            let endpoints = fill(4, |i| {
                format!(
                    "    '/e{i}':\n      target: https://h{i}\n      pathRewrite:\n        '^/api/proxy/e{i}': ''\n        '^/r{i}': '/'\n"
                )
            });
            let root = file(format!("proxy:\n  endpoints:\n{endpoints}"));
            crate::http::app_config_probe(&[("app-config.yaml", root)])
        }),
        // Backstage's `$include` (#689): one partial named from far more keys than
        // `includes::INCLUDES`, each grafting it, so the count stops it.
        ("app-config: an include fanned out to many keys", || {
            let root = fill(8, |i| format!("k{i}: {{ $include: p.yaml }}\n"));
            let partial = fill(256, |i| format!("p{i}: {{ url: '${{U{i}}}' }}\n"));
            crate::http::app_config_probe(&[
                ("app-config.yaml", file(root)),
                ("p.yaml", file(partial)),
            ])
        }),
        // A chain of partials far past `includes::DEPTH`, each a mapping of many keys.
        ("app-config: a chain of includes past the depth", || {
            let mut files = vec![(
                "app-config.yaml".to_string(),
                file("k: { $include: c1.yaml }\n".into()),
            )];
            for n in 1..=64 {
                let keys = fill(128, |i| format!("v{i}: x\n"));
                files.push((
                    format!("c{n}.yaml"),
                    file(format!("{keys}k: {{ $include: c{}.yaml }}\n", n + 1)),
                ));
            }
            let files: Vec<(&str, Vec<u8>)> =
                files.iter().map(|(p, s)| (p.as_str(), s.clone())).collect();
            crate::http::app_config_probe(&files)
        }),
        // Two partials that include each other from many keys each: past `includes::INCLUDES`
        // grafts (or `MAX_BYTES` grafted, for larger ones) the count stops what the cycle check
        // does not.
        ("app-config: a cycle of includes", || {
            let root = "a: { $include: a.yaml }\nb: { $include: b.yaml }\n".to_string();
            let a = fill(256, |i| format!("a{i}: {{ $include: b.yaml }}\n"));
            let b = fill(256, |i| format!("b{i}: {{ $include: a.yaml }}\n"));
            crate::http::app_config_probe(&[
                ("app-config.yaml", file(root)),
                ("a.yaml", file(a)),
                ("b.yaml", file(b)),
            ])
        }),
        // Many values left unread (an `$env` beside another key) under one key of half the file:
        // where each sits is compared with the proxy table's key paths (#709), never copied.
        (
            "app-config: many values left unread under a long key",
            || {
                let key = "k".repeat(MAX_BYTES / 2);
                let unread = fill(4, |i| format!("  e{i}: {{ $env: A, x: 1 }}\n"));
                let root = format!("? {key}\n:\n{unread}");
                crate::http::app_config_probe(&[("app-config.yaml", file(root))])
            },
        ),
        // Hundreds of small roots each including one large partial: the roots of one reading graft
        // `includes::READING_MAX` together, where each parsed and grafted the partial again.
        ("app-config: many roots including one large partial", || {
            let partial = fill(1, |i| {
                format!("k{i}:\n  url: https://h{i}.example.com/{i}\n")
            });
            let mut files = vec![("p.yaml".to_string(), file(partial))];
            for r in 0..256 {
                let root = "shared: { $include: ../p.yaml }\n".to_string();
                files.push((format!("r{r}/app-config.yaml"), file(root)));
            }
            let files: Vec<(&str, Vec<u8>)> =
                files.iter().map(|(p, s)| (p.as_str(), s.clone())).collect();
            crate::http::app_config_probe(&files)
        }),
        // Thousands of roots each giving every key a value of its own: the channel kind keeps
        // every value of a key (`Config::literals`, front 6), so all of them are held at once.
        (
            "app-config: many roots each giving every key its own value",
            || {
                let files: Vec<(String, Vec<u8>)> = (0..4096)
                    .map(|r| {
                        let root =
                            format!("acme:\n{}", count(64, |i| format!("  k{i}: v{r}-{i}\n")));
                        (format!("r{r}/app-config.yaml"), file(root))
                    })
                    .collect();
                let files: Vec<(&str, Vec<u8>)> =
                    files.iter().map(|(p, s)| (p.as_str(), s.clone())).collect();
                crate::http::app_config_probe(&files)
            },
        ),
        // Hundreds of roots each including, from many keys, a partial of 335 bytes whose aliases
        // expand it to 48 KB: an include is charged its value's size, not its file's bytes.
        (
            "app-config: many roots including a partial its aliases expand",
            || {
                let level = |name: &str, anchor: &str, item: &str| {
                    let items: Vec<String> = (0..10).map(|i| format!("k{i}: {item}")).collect();
                    format!("{name}: {anchor}{{{}}}\n", items.join(", "))
                };
                let bomb = [
                    level("a", "&a ", "x"),
                    level("b", "&b ", "*a"),
                    level("c", "&c ", "*b"),
                    level("d", "", "*c"),
                ]
                .concat();
                let root = count(64, |i| format!("k{i}: {{ $include: ../bomb.yaml }}\n"));
                let mut files = vec![("bomb.yaml".to_string(), file(bomb))];
                for r in 0..256 {
                    files.push((format!("r{r}/app-config.yaml"), file(root.clone())));
                }
                let files: Vec<(&str, Vec<u8>)> =
                    files.iter().map(|(p, s)| (p.as_str(), s.clone())).collect();
                crate::http::app_config_probe(&files)
            },
        ),
        // Hundreds of roots each naming 64 distinct partials of 335 bytes whose aliases expand
        // them to 48 KB: what a root has no room for is parsed too, so it counts against
        // `includes::READING_MAX`, past which no file is read.
        (
            "app-config: many roots including distinct partials their aliases expand",
            || {
                let level = |name: &str, anchor: &str, item: &str| {
                    let items: Vec<String> = (0..10).map(|i| format!("k{i}: {item}")).collect();
                    format!("{name}: {anchor}{{{}}}\n", items.join(", "))
                };
                let bomb = [
                    level("a", "&a ", "x"),
                    level("b", "&b ", "*a"),
                    level("c", "&c ", "*b"),
                    level("d", "", "*c"),
                ]
                .concat();
                let root = count(64, |i| format!("k{i}: {{ $include: p{i}.yaml }}\n"));
                let mut files = Vec::new();
                for r in 0..256 {
                    files.push((format!("r{r}/app-config.yaml"), file(root.clone())));
                    for i in 0..64 {
                        files.push((format!("r{r}/p{i}.yaml"), file(bomb.clone())));
                    }
                }
                let files: Vec<(&str, Vec<u8>)> =
                    files.iter().map(|(p, s)| (p.as_str(), s.clone())).collect();
                crate::http::app_config_probe(&files)
            },
        ),
        // Hundreds of roots each naming, from 64 keys, a partial whose aliases expand past the
        // YAML reader's budget: a file that does not parse is parsed once a reading.
        (
            "app-config: many roots including a partial that does not parse",
            || {
                let level = |name: &str, anchor: &str, item: &str, n: usize| {
                    let items: Vec<String> = (0..n).map(|i| format!("k{i}: {item}")).collect();
                    format!("{name}: {anchor}{{{}}}\n", items.join(", "))
                };
                let bomb = [
                    level("a", "&a ", "x", 10),
                    level("b", "&b ", "*a", 10),
                    level("c", "&c ", "*b", 10),
                    level("d", "&d ", "*c", 10),
                    level("e", "", "*d", 4),
                ]
                .concat();
                let root = count(64, |i| format!("k{i}: {{ $include: ../bomb.yaml }}\n"));
                let mut files = vec![("bomb.yaml".to_string(), file(bomb))];
                for r in 0..256 {
                    files.push((format!("r{r}/app-config.yaml"), file(root.clone())));
                }
                let files: Vec<(&str, Vec<u8>)> =
                    files.iter().map(|(p, s)| (p.as_str(), s.clone())).collect();
                crate::http::app_config_probe(&files)
            },
        ),
        // Spring: `application.properties`, `application.yml`
        ("spring: many properties", || {
            configured(
                "application.properties",
                fill(1, |i| format!("k{i}.a.b=v{i}\n")),
            )
        }),
        ("spring: continued lines", || {
            configured("application.properties", fill(1, |_| "k=a\\\n".into()))
        }),
        ("spring: placeholders doubling each other", || {
            // 40 keys, each two of the next: 2^40 copies of the last, were each read.
            let keys = count(40, |i| format!("k{i}=${{k{0}}}${{k{0}}}\n", i + 1));
            let text = keys + "k40=" + &"x".repeat(1000) + "\n";
            let path = "src/main/resources/application.properties";
            let configs = spring::Configs::read(&[(path, &file(text))], &[]);
            let parts = spring::resolve("${k0}", configs.of("src/main/java/A.java"));
            format!("{parts:?}").len()
        }),
        ("spring: many yaml keys", || {
            configured(
                "application.yml",
                fill(1, |i| format!("k{i}:\n  a: v{i}\n  b:\n    c: {i}\n")),
            )
        }),
        ("spring: deep yaml", || {
            // One space more for each level, as deep as the file allows.
            configured(
                "application.yml",
                fill(1, |i| format!("{}a:\n", " ".repeat(i))),
            )
        }),
        ("spring: a long yaml key over many children", || {
            // Joined with each child's, the keys would weigh gigabytes (`YAML_KEY_BUDGET`).
            let children = count(3000, |n| format!("  c{n}: v\n"));
            configured(
                "application.yml",
                format!("? {}\n:\n{children}", "k".repeat(200_000)),
            )
        }),
        ("spring: yaml aliases expanding", || {
            // Nine levels of ten aliases each: 10^9 nodes from a few hundred bytes.
            let first = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_string();
            let levels = count(9, |n| {
                format!(
                    "a{0}: &a{0} [{1}]\n",
                    n + 1,
                    vec![format!("*a{n}"); 10].join(", ")
                )
            });
            configured("application.yml", first + &levels)
        }),
        // YAML and JSON: the event reader (`document::events`), every document and scalar
        ("events: many documents", || {
            stream(
                Syntax::Yaml,
                fill(1, |i| format!("--- {{k{i}: [a, &a{i} b, *a{i}]}}\n")),
            )
        }),
        ("events: deep and wide", || {
            // At the nesting limit, every scalar is handed out at the full depth.
            let wide = fill(1, |_| "1, ".into());
            stream(Syntax::Yaml, format!("{}[{wide}1]\n", "- ".repeat(127)))
        }),
        ("events: aliases fanning out", || {
            let anchor = format!("a: &a [{}]\n", vec!["x"; 1000].join(", "));
            stream(Syntax::Yaml, anchor + &fill(1, |i| format!("b{i}: *a\n")))
        }),
        ("events: aliases one level deeper each", || {
            // Each anchor holds the one before: the nesting limit stops it, not the stack.
            let first = "a0: &a0 [x]\n".to_string();
            stream(
                Syntax::Yaml,
                first + &fill(1, |i| format!("a{}: &a{0} [*a{i}]\n", i + 1)),
            )
        }),
        ("events: deep and wide json", || {
            let wide = fill(1, |_| "1,".into());
            let nest = |c: &str| c.repeat(100);
            stream(Syntax::Json, format!("{}{wide}1{}", nest("["), nest("]")))
        }),
        ("events: json nested past serde_json's limit", || {
            let nest = |c: &str| c.repeat(NESTING);
            stream(Syntax::Json, format!("{}1{}", nest("["), nest("]")))
        }),
        ("events: anchors nested around a long list", || {
            // Each anchor would keep its own copy of the list.
            let open: String = (0..100).map(|i| format!("&a{i} [")).collect();
            let list = fill(2, |_| "1,".into());
            stream(Syntax::Yaml, format!("{open}{list}1{}", "]".repeat(100)))
        }),
        // Config values (#639): the rows a YAML or JSON file stores
        ("config values: long keys nested deep", || {
            let key = "k".repeat(1000);
            let deep = format!("{{\"{key}\": ").repeat(100);
            let leaves = fill(2, |i| format!("\"v{i}\": 1, "));
            let text = format!("{deep}{{{leaves}\"z\": 1}}{}", "}".repeat(100));
            stored("a.json", text)
        }),
        ("config values: many scalars", || {
            stored("a.yaml", fill(1, |i| format!("- {}\n", i % 10)))
        }),
        ("config values: secrets in many documents", || {
            let secret = "---\napiVersion: v1\nkind: Secret\ndata: {a: b, c: d}\n";
            stored("a.yaml", count(999, |_| secret.to_string()))
        }),
        ("hcl: long labels nested deep", || {
            let label = "k".repeat(4000);
            let open = format!("b \"{label}\" {{\n").repeat(50);
            let leaves = fill(2, |i| format!("v{i} = 1\n"));
            stored("a.tf", format!("{open}{leaves}{}", "}\n".repeat(50)))
        }),
        ("hcl: many attributes", || {
            stored("a.tf", fill(1, |i| format!("a{i} = {}\n", i % 10)))
        }),
        ("hcl: many blocks of one type", || {
            stored("a.tf", fill(1, |i| format!("b {{ a = {} }}\n", i % 10)))
        }),
        ("hcl: deep brackets", || {
            stored("a.tf", format!("x = {}", "[".repeat(NESTING)))
        }),
        ("hcl: long heredoc", || {
            let line = format!("{}\n", "a".repeat(79));
            stored(
                "a.tf",
                format!("x = <<EOT\n{}EOT\n", fill(1, |_| line.clone())),
            )
        }),
        ("hcl: heredoc of interpolations", || {
            let body = fill(1, |i| format!("${{var.a{i}}}\n"));
            stored("a.tf", format!("x = <<EOT\n{body}EOT\n"))
        }),
        ("hcl: long expression", || {
            stored(
                "a.tf",
                format!("x = f({}0)\n", fill(1, |i| format!("a{i}, "))),
            )
        }),
        ("hcl: many tfvars", || {
            stored("a.tfvars", fill(1, |i| format!("v{i} = \"x\"\n")))
        }),
        ("hcl: one wide object", || {
            let keys = fill(1, |i| format!("k{i} = 1\n"));
            stored("a.tf", format!("x = {{\n{keys}}}\n"))
        }),
        ("hcl: a wide object after a heredoc's end", || {
            let keys = fill(1, |i| format!("k{i} = 1\n"));
            stored("a.tf", format!("x = [<<EOT\nfoo\nEOT, {{\n{keys}}}]\n"))
        }),
        // IaC nodes (#649): what the evaluation of one root module stores
        ("iac json: many repeated blocks with long labels", || {
            let label = "a".repeat(1000);
            let blocks = fill(1, |i| {
                format!("\"resource\":{{\"{label}\":{{\"r{i}\":{{}}}}}},")
            });
            tree(vec![(
                "main.tf.json".into(),
                format!("{{{blocks}\"//\":\"end\"}}"),
            )])
        }),
        ("iac json: wide expression objects", || {
            let keys = fill(1, |i| format!("\"k{i}\":true,"));
            tree(vec![(
                "main.tofu.json".into(),
                format!(
                    "{{\"locals\":{{\"wide\":{{{keys}\"z\":true}}}},\"resource\":{{\"a\":{{\"r\":{{\"name\":\"${{join(\\\"\\\", keys(local.wide))}}\"}}}}}}}}"
                ),
            )])
        }),
        ("iac json: dependencies of tiny non-traversals", || {
            let items = "0,".repeat(400_000);
            tree(vec![(
                "main.tf.json".into(),
                format!("{{\"resource\":{{\"a\":{{\"r\":{{\"depends_on\":[{items}0]}}}}}}}}"),
            )])
        }),
        ("iac json: many template interpolations", || {
            let template = "${a}".repeat(240_000);
            tree(vec![(
                "main.tf.json".into(),
                format!("{{\"resource\":{{\"a\":{{\"r\":{{\"name\":\"{template}\"}}}}}}}}"),
            )])
        }),
        (
            "iac: AWS subscriptions with repeated references and filters",
            || {
                let subscriptions = fill(1, |i| {
                    format!(
                        "resource \"aws_sns_topic_subscription\" \"s{i}\" {{\n topic_arn = aws_sns_topic.source.arn\n protocol = \"sqs\"\n endpoint = aws_sqs_queue.target.arn\n filter_policy = jsonencode({{x = [\"a\"]}})\n}}\n"
                    )
                });
                nodes(format!(
                    "resource \"aws_sns_topic\" \"source\" {{ name = \"source\" }}\nresource \"aws_sqs_queue\" \"target\" {{ name = \"target\" }}\n{subscriptions}"
                ))
            },
        ),
        (
            "iac: Azure subscription rules and Function app settings",
            || {
                // As many settings as `OBJECT_WORK_MAX` lets one object read, values long
                // enough to fill half the file.
                let value = "v".repeat(110);
                let attributes = count(4000, |i| format!(" K{i} = \"{value}\"\n"));
                let subscriptions = fill(3, |i| {
                    format!(
                        "resource \"azurerm_servicebus_subscription\" \"s{i}\" {{\n name = \"audit-{i}\"\n topic_id = azurerm_servicebus_topic.source.id\n}}\nresource \"azurerm_servicebus_subscription_rule\" \"r{i}\" {{\n name = \"filter\"\n subscription_id = azurerm_servicebus_subscription.s{i}.id\n filter_type = \"SqlFilter\"\n sql_filter = \"x = 1\"\n}}\n"
                    )
                });
                nodes(format!(
                    "resource \"azurerm_servicebus_topic\" \"source\" {{ name = \"source\" }}\nresource \"azurerm_linux_function_app\" \"worker\" {{\n name = \"worker\"\n app_settings = {{\n{attributes} }}\n}}\n{subscriptions}"
                ))
            },
        ),
        ("iac: AWS EventBridge rules and targets", || {
            let routes = fill(1, |i| {
                format!(
                    "resource \"aws_cloudwatch_event_rule\" \"r{i}\" {{\n name = \"r{i}\"\n event_bus_name = \"events\"\n event_pattern = \"{{}}\"\n}}\nresource \"aws_cloudwatch_event_target\" \"t{i}\" {{\n rule = aws_cloudwatch_event_rule.r{i}.name\n event_bus_name = \"events\"\n arn = aws_sqs_queue.target.arn\n}}\n"
                )
            });
            nodes(format!(
                "{routes}resource \"aws_sqs_queue\" \"target\" {{ name = \"target\" }}\n"
            ))
        }),
        ("iac: a chain of resources", || {
            nodes(fill(1, |i| {
                format!("resource \"a\" \"r{}\" {{ x = a.r{i}.id }}\n", i + 1)
            }))
        }),
        ("iac: locals naming each other twice", || {
            let locals = fill(2, |i| format!("  l{} = [local.l{i}, local.l{i}]\n", i + 1));
            let users = fill(2, |i| {
                format!("resource \"b\" \"u{i}\" {{ x = local.l{i} }}\n")
            });
            nodes(format!(
                "resource \"a\" \"t\" {{}}\nlocals {{\n  l0 = a.t.id\n{locals}}}\n{users}"
            ))
        }),
        ("iac: every resource naming a wide local", || {
            let all = count(5000, |i| format!("a.r{i}, "));
            let users = fill(2, |i| {
                format!("resource \"a\" \"r{i}\" {{ x = local.all }}\n")
            });
            nodes(format!("locals {{\n  all = [{all}]\n}}\n{users}"))
        }),
        ("iac: a module calling itself", || {
            nodes(fill(1, |i| {
                format!("module \"m{i}\" {{ source = \"./\" }}\n")
            }))
        }),
        // Static evaluation (#650): what the names and instances one root evaluates store
        (
            "iac eval: a list doubled by locals under a for_each",
            || {
                let locals = count(40, |i| {
                    format!("  l{} = concat(local.l{i}, local.l{i})\n", i + 1)
                });
                let users = fill(2, |i| {
                    format!(
                        "resource \"a\" \"r{i}\" {{\n  for_each = toset(local.l{})\n  name = \"${{each.key}}-${{local.s40}}\"\n}}\n",
                        i % 41
                    )
                });
                let strings = count(40, |i| {
                    format!("  s{} = \"${{local.s{i}}}${{local.s{i}}}\"\n", i + 1)
                });
                nodes(format!(
                    "locals {{\n  l0 = [\"a\", \"b\"]\n  s0 = \"ab\"\n{locals}{strings}}}\n{users}"
                ))
            },
        ),
        ("iac eval: a for in a for in a for over a wide list", || {
            let items = count(1000, |i| format!("\"k{i}\", "));
            let users = fill(2, |i| {
                format!(
                    "resource \"a\" \"r{i}\" {{ name = length([for a in local.l : [for b in local.l : [for c in local.l : 1]]]) }}\n"
                )
            });
            nodes(format!("locals {{\n  l = [{items}]\n}}\n{users}"))
        }),
        (
            "iac eval: a name through many variables, named by every resource",
            || {
                let variables = fill(4, |i| format!("variable \"v{i}\" {{ default = \"\" }}\n"));
                let parts = count(variables.lines().count(), |i| format!("${{var.v{i}}}"));
                let users = fill(4, |i| {
                    format!("resource \"aws_sqs_queue\" \"q{i}\" {{ name = local.n }}\n")
                });
                nodes(format!(
                    "{variables}locals {{\n  n = \"{parts}\"\n}}\n{users}"
                ))
            },
        ),
        ("iac eval: names through cyclic locals", || {
            let n = 2000;
            let locals = count(n, |i| {
                format!("  a{i} = \"${{local.a{}}}-x\"\n", (i + 1) % n)
            });
            let users = fill(2, |i| {
                format!("resource \"a\" \"r{i}\" {{ name = local.a{} }}\n", i % n)
            });
            nodes(format!("locals {{\n{locals}}}\n{users}"))
        }),
        (
            "iac eval: modules nested past the ceiling, each passing a name down",
            || {
                let depth = 20;
                let files = (0..depth)
                .map(|level| {
                    let calls = count(2, |c| {
                        format!(
                            "module \"m{c}\" {{\n  source = \"../l{}\"\n  name = \"${{var.name}}-{c}\"\n}}\n",
                            level + 1
                        )
                    });
                    let resources = fill(depth, |i| {
                        format!("resource \"a\" \"r{i}\" {{ name = \"${{var.name}}-{i}\" }}\n")
                    });
                    let text = format!("variable \"name\" {{\n  default = \"q\"\n}}\n{calls}{resources}");
                    (format!("l{level}/main.tf"), text)
                })
                .collect();
                tree(files)
            },
        ),
        ("iac: wide counts", || {
            nodes(fill(1, |i| {
                format!("resource \"a\" \"r{i}\" {{ count = 1000 }}\n")
            }))
        }),
        ("iac: one wide object", || {
            let keys = fill(1, |i| format!("    k{i} = 1\n"));
            nodes(format!("locals {{\n  m = {{\n{keys}  }}\n}}\n"))
        }),
        ("iac: a var file of nested fors", || {
            let fors = (1..=8).fold("1".to_string(), |body, i| {
                format!("[for v{i} in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] : {body}]")
            });
            tree(vec![
                (
                    "main.tf".into(),
                    "variable \"x\" {}\nresource \"a\" \"r\" { name = \"q-${length(var.x)}\" }\n"
                        .into(),
                ),
                ("terraform.tfvars".into(), format!("x = {fors}\n")),
            ])
        }),
        (
            "iac eval: a wide object in every instance of a module",
            || {
                let keys = count(4000, |i| format!("    k{i} = \"v\"\n"));
                tree(vec![
                    (
                        "main.tf".into(),
                        "module \"m\" {\n  source = \"./m\"\n  count = 1000\n}\n".into(),
                    ),
                    (
                        "m/main.tf".into(),
                        format!(
                            "locals {{\n  m = {{\n{keys}  }}\n}}\nresource \"a\" \"r\" {{ name = local.m.k0 }}\n"
                        ),
                    ),
                ])
            },
        ),
        ("iac eval: trims of a long text by a long set", || {
            let users = count(10, |i| {
                format!(
                    "resource \"a\" \"r{i}\" {{ name = \"q{i}${{trim(local.a, local.c)}}\" }}\n"
                )
            });
            nodes(format!(
                "locals {{\n  a = \"{}\"\n  c = \"{}b\"\n}}\n{users}",
                "b".repeat(60_000),
                "a".repeat(60_000)
            ))
        }),
        ("iac eval: toset of many strings", || {
            let items = fill(1, |i| format!("\"s{i}\", "));
            nodes(format!(
                "resource \"a\" \"r\" {{ name = \"${{length(toset([{items}]))}}\" }}\n"
            ))
        }),
        ("iac eval: toset of many numbers", || {
            // As many numbers as `EVAL_COST_MAX` lets evaluate (8 bytes each).
            let items = count(125_000, |i| format!("{i}, "));
            nodes(format!(
                "resource \"a\" \"r\" {{ name = \"${{length(toset([{items}]))}}\" }}\n"
            ))
        }),
        ("compose: many services on one network", || {
            let services = fill(1, |i| format!("  s{i}:\n    networks: [n]\n"));
            compose(format!("services:\n{services}"))
        }),
        (
            "compose: long image repeated by environment entries",
            || {
                let entries = count(512, |i| format!("      Q{i}: orders\n"));
                let mut text = format!(
                    "services:\n  worker:\n    image: {}\n    environment:\n{entries}",
                    "i".repeat(400 << 10)
                );
                text.push_str(&" ".repeat(MAX_BYTES - text.len()));
                compose(text)
            },
        ),
        (
            "compose: long service name repeated by environment entries",
            || {
                let entries = count(512, |i| format!("      Q{i}: orders\n"));
                let mut text = format!(
                    "services:\n  ? {}\n  :\n    image: worker\n    environment:\n{entries}",
                    "w".repeat(400 << 10)
                );
                text.push_str(&" ".repeat(MAX_BYTES - text.len()));
                compose(text)
            },
        ),
        ("compose: a default naming a default", || {
            let nest = "${A:-".repeat(5000) + "x" + &"}".repeat(5000);
            compose(format!("services:\n  a:\n    image: {nest}\n"))
        }),
        ("compose: an alias per service", || {
            let services = fill(1, |i| format!("  s{i}: *base\n"));
            compose(format!(
                "x: &base {{image: a, depends_on: [s0]}}\nservices:\n{services}"
            ))
        }),
        // CloudFormation and SAM (#653): what one template's evaluation stores
        (
            "cloudformation: tagged intrinsics nested to the limit",
            || {
                let nest = "!Join ['', [".repeat(60) + "x" + &"]]".repeat(60);
                let resources = fill(1, |i| {
                    format!(
                        "  R{i}:\n    Type: AWS::SQS::Queue\n    Properties:\n      QueueName: {nest}\n"
                    )
                });
                template(format!("Resources:\n{resources}"))
            },
        ),
        ("cloudformation: every resource depends on many", || {
            let deps = (0..100)
                .map(|i| format!("R{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            let resources = fill(4, |i| {
                format!("  R{i}:\n    Type: AWS::SQS::Queue\n    DependsOn: [{deps}]\n")
            });
            template(format!("Resources:\n{resources}"))
        }),
        ("cloudformation: names built from a long default", || {
            let long = "n".repeat(900);
            let resources = fill(4, |i| {
                format!(
                    "  R{i}:\n    Type: AWS::SQS::Queue\n    Properties:\n      QueueName: !Sub '${{P}}${{P}}${{P}}'\n"
                )
            });
            template(format!(
                "Parameters:\n  P:\n    Default: {long}\nResources:\n{resources}"
            ))
        }),
        (
            "cloudformation: a chain of resources naming the last",
            || {
                let resources = fill(1, |i| {
                    format!(
                        "  R{i:06}:\n    Type: AWS::S3::Bucket\n    Properties:\n      BucketName: !Sub '${{R{:06}}}-x'\n",
                        i + 1
                    )
                });
                template(format!("Resources:\n{resources}"))
            },
        ),
        ("cloudformation: an alias per resource", || {
            let resources = fill(4, |i| format!("  R{i}: *base\n"));
            template(format!(
                "x: &base {{Type: AWS::SQS::Queue, DependsOn: R0}}\nResources:\n{resources}"
            ))
        }),
        (
            "cloudformation: an aliased section of many resources",
            || {
                let resources = fill(4, |i| {
                    format!(
                        "  R{i}:\n    Type: AWS::SQS::Queue\n    Properties:\n      QueueName: q\n"
                    )
                });
                template(format!("x: &r\n{resources}Resources: *r\n"))
            },
        ),
        (
            "cloudformation: an aliased section of one-line resources",
            || {
                let resources = fill(2, |i| format!("  R{i}: {{Type: AWS::SQS::Queue}}\n"));
                template(format!("x: &r\n{resources}Resources: *r\n"))
            },
        ),
        ("cloudformation: flat JSON of many resources", || {
            let resources = fill(4, |i| {
                format!("\"R{i}\": {{\n\"Type\": \"AWS::SQS::Queue\"\n}},\n")
            });
            template(format!(
                "{{\n\"Resources\": {{\n{resources}\"Z\": {{}}\n}}\n}}\n"
            ))
        }),
        ("compose: flat JSON of many services", || {
            let services = fill(4, |i| format!("\"s{i}\": {{\n\"image\": \"a\"\n}},\n"));
            compose(format!(
                "{{\n\"services\": {{\n{services}\"z\": {{}}\n}}\n}}\n"
            ))
        }),
        ("compose: a long blank line above an alias", || {
            let services = fill(4, |i| format!("  s{i}: {{image: a}}\n"));
            let blanks = " ".repeat(MAX_BYTES / 2);
            compose(format!("x: &all\n{services}{blanks}\nservices: *all\n"))
        }),
        ("compose: an aliased section of many services", || {
            let services = fill(4, |i| format!("  s{i}:\n    image: a\n"));
            compose(format!("x: &all\n{services}services: *all\n"))
        }),
        (
            "cloudformation: tagged aliases that expand past the budget",
            || {
                let mut text = String::from("x0: &l0 !Ref [x, x, x, x, x, x, x, x, x, x]\n");
                for n in 1..=9 {
                    let p = n - 1;
                    text += &format!(
                        "x{n}: &l{n} !Ref [{}]\n",
                        vec![format!("*l{p}"); 10].join(", ")
                    );
                }
                template(format!("{text}Resources: {{}}\n"))
            },
        ),
        (
            "cloudformation: a join of many refs to a long default",
            || cloudformation_long("!Join ['', [REFS]]", "!Ref Long", ", "),
        ),
        (
            "cloudformation: a sub naming a long default many times",
            || cloudformation_long("!Sub 'REFS'", "${Long}", ""),
        ),
        (
            "cloudformation: a join of many refs to a resource named by a long default",
            || cloudformation_long("!Join ['', [REFS]]", "!Ref B", ", "),
        ),
        (
            "cloudformation: a sub naming its variable twice at every level",
            || {
                let mut value = serde_json::json!("x");
                for _ in 0..30 {
                    value = serde_json::json!({"Fn::Sub": ["${A}${A}", {"A": value}]});
                }
                let doc = serde_json::json!({"AWSTemplateFormatVersion": "x", "Resources": {
                    "Q": {"Type": "AWS::SQS::Queue", "Properties": {"QueueName": value}}}});
                let src = file(doc.to_string());
                let (nodes, _) = crate::iac::evaluate(&[("template.json".into(), src)]);
                nodes
                    .iter()
                    .map(|n| n.name.as_ref().map_or(0, String::len))
                    .sum()
            },
        ),
        (
            "cloudformation: a name through many parameters, named by many resources",
            || {
                let params = fill(4, |i| format!("  P{i}:\n    Default: ''\n"));
                let refs = (0..params.matches("Default").count())
                    .map(|i| format!("!Ref P{i}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let users = fill(4, |i| {
                    format!(
                        "  B{i}:\n    Type: AWS::S3::Bucket\n    Properties:\n      BucketName: !Ref A\n"
                    )
                });
                template(format!(
                    "Parameters:\n{params}Resources:\n  A:\n    Type: AWS::S3::Bucket\n    Properties:\n      BucketName: !Join ['', [{refs}]]\n{users}"
                ))
            },
        ),
        // Serverless (#654): what one service file's evaluation stores
        ("serverless: functions with many events", || {
            let events = "      - sqs: arn:aws:sqs:eu:1:queue-name\n".repeat(200);
            let functions = fill(4, |i| {
                format!("  f{i}:\n    handler: h.f\n    events:\n{events}")
            });
            service(format!("functions:\n{functions}"))
        }),
        ("serverless: a diamond of self variables", || {
            let custom = fill(4, |i| {
                format!(
                    "  c{i}: ${{self:custom.c{}}}-${{self:custom.c{}}}\n",
                    i + 1,
                    i + 1
                )
            });
            service(format!(
                "custom:\n{custom}functions:\n  f:\n    name: ${{self:custom.c0}}\n"
            ))
        }),
        (
            "serverless: a chain past the depth limit with a wide fan-out",
            || {
                let fan = vec!["${self:custom.NEXT}"; 40].join("-");
                let custom: String = (0..16)
                    .map(|i| format!("  c{i}: {}\n", fan.replace("NEXT", &format!("c{}", i + 1))))
                    .collect();
                service(format!(
                    "custom:\n{custom}  c16: end\nfunctions:\n  f:\n    name: ${{self:custom.c0}}\n"
                ))
            },
        ),
        (
            "serverless: a chain past the stack cut with a wide fan-out",
            || {
                let fan = vec!["${self:custom.NEXT}"; 40].join("-");
                let custom: String = (0..200)
                    .map(|i| format!("  c{i}: {}\n", fan.replace("NEXT", &format!("c{}", i + 1))))
                    .collect();
                let functions: String = (0..200)
                    .map(|i| format!("  f{i}:\n    name: ${{self:custom.c{i}}}\n"))
                    .collect();
                service(format!(
                    "custom:\n{custom}  c200: end\nfunctions:\n{functions}"
                ))
            },
        ),
        ("serverless: variables in every resource", || {
            let resources = fill(4, |i| {
                format!(
                    "    R{i}:\n      Type: AWS::SQS::Queue\n      Properties:\n        QueueName: ${{self:service}}-${{opt:stage, 'a'}}-${{env:X}}-${{ssm:/p}}\n"
                )
            });
            service(format!("resources:\n  Resources:\n{resources}"))
        }),
        ("serverless: a function referencing many resources", || {
            let env = (0..300)
                .map(|i| format!("      E{i}: !Ref R{i}\n"))
                .collect::<String>();
            let resources = count(300, |i| format!("    R{i}:\n      Type: AWS::SQS::Queue\n"));
            let functions = fill(4, |i| {
                format!("  f{i}:\n    handler: h\n    environment:\n{env}")
            });
            service(format!(
                "functions:\n{functions}resources:\n  Resources:\n{resources}"
            ))
        }),
        // GitHub Actions (#823): what one pipeline file's evaluation stores
        ("pipeline: thousands of steps under long job ids", || {
            // Each step's address repeats its job's id: a hundred times the bytes written.
            let steps = "      - run: x\n".repeat(500);
            let id = "j".repeat(2000);
            let jobs = fill(1, |i| format!("  {id}{i}:\n    steps:\n{steps}"));
            pipeline(format!("jobs:\n{jobs}"))
        }),
        ("pipeline: flat steps of one job", || {
            let steps = fill(1, |i| format!("      - id: s{i}\n        uses: a/b@v{i}\n"));
            pipeline(format!("jobs:\n  build:\n    steps:\n{steps}"))
        }),
        ("pipeline: one huge run script beside deep nesting", || {
            let script = fill(2, |i| format!("          echo line {i}\n"));
            let deep = (0..100)
                .map(|i| format!("{}k{i}:\n", " ".repeat(10 + 2 * i)))
                .collect::<String>();
            let nested = fill(4, |i| {
                format!(
                    "      - id: n{i}\n        with:\n{deep}{}v: 1\n",
                    " ".repeat(210)
                )
            });
            pipeline(format!(
                "jobs:\n  build:\n    steps:\n      - run: |\n{script}{nested}"
            ))
        }),
        (
            "pipeline: run scripts of a variable a long literal gives",
            || {
                // #831: the gate of the command table reads each stored script, a value within
                // `VALUE_MAX`, and the literals it reads add at most the script's own length and
                // one value's.
                use crate::iac::actions::run::{Part, commands};
                let script = "pip install $A$A ".repeat(crate::config_values::VALUE_MAX / 17);
                let literal = "a".repeat(100);
                let read = commands(&script, |_| Some(&literal)).unwrap();
                let parts = read.iter().flatten().flatten();
                let bytes: usize = parts.map(|(Part::Text(t) | Part::Open(t))| t.len()).sum();
                let most = 2 * script.len() + crate::config_values::VALUE_MAX;
                assert!(bytes <= most, "{bytes}");
                // As many such CI steps as one file holds.
                bytes * (MAX_BYTES / script.len())
            },
        ),
        ("pipeline: calls that pass long keys", || {
            // #824: a call keeps the keys of `with` and of `secrets`, never their values.
            let keys = |section: &str| {
                let keys = (0..20).map(|i| format!("      key-{i:060}: v\n"));
                format!("    {section}:\n{}", keys.collect::<String>())
            };
            let jobs = fill(1, |i| {
                let (with, secrets) = (keys("with"), keys("secrets"));
                format!("  j{i}:\n    uses: a/b/.github/workflows/c.yml@v1\n{with}{secrets}")
            });
            pipeline(format!("jobs:\n{jobs}"))
        }),
        ("pipeline: every job needs every other", || {
            let needs = (0..300)
                .map(|i| format!("j{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            let jobs = fill(1, |i| format!("  j{i}:\n    needs: [{needs}]\n"));
            pipeline(format!("jobs:\n{jobs}"))
        }),
        (
            "pipeline: an unread permissions block above every job",
            || {
                // #834: a CI job takes its pipeline's block only when that block is read.
                let block = fill(2, |i| format!("  - p{i}\n"));
                let jobs = fill(2, |i| format!("  j{i}: {{}}\n"));
                pipeline(format!("permissions:\n{block}jobs:\n{jobs}"))
            },
        ),
        ("pipeline: an alias per step and per job", || {
            let steps = fill(4, |_| "      - *s\n".into());
            let jobs = fill(4, |i| format!("  j{i}: *j\n"));
            pipeline(format!(
                "x-step: &s\n  id: {}\n  run: x\njobs:\n  first: &j\n    steps:\n{steps}{jobs}",
                "i".repeat(1000)
            ))
        }),
        // Kubernetes and Kustomize (#651): what one repository's evaluation stores
        ("kustomize: a chain of bases", || {
            let mut files: Vec<(String, String)> = Vec::new();
            for i in 0..4000 {
                let (dir, next) = (format!("d{i}"), format!("../d{}", i + 1));
                files.push((
                    format!("{dir}/kustomization.yaml"),
                    kustomization([next].into_iter()),
                ));
            }
            let files = files.iter().map(|(p, t)| (p.as_str(), t.clone())).collect();
            objects(files)
        }),
        ("kustomize: bases naming each other", || {
            let mut files: Vec<(String, String)> = Vec::new();
            for i in 0..4000 {
                let next = (1..=3).map(|k| format!("../d{}", (i + k) % 4000));
                files.push((format!("d{i}/kustomization.yaml"), kustomization(next)));
            }
            files.push((
                "root/kustomization.yaml".into(),
                kustomization(["../d0".to_string()].into_iter()),
            ));
            let files = files.iter().map(|(p, t)| (p.as_str(), t.clone())).collect();
            objects(files)
        }),
        ("kustomize: a base named many times", || {
            let base = count(900, |i| {
                format!("---\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: c{i}\n")
            });
            let names = fill(2, |_| "  - ../base\n".to_string());
            objects(vec![
                (
                    "base/kustomization.yaml",
                    "resources:\n  - all.yaml\n".into(),
                ),
                ("base/all.yaml", base),
                ("o/kustomization.yaml", format!("resources:\n{names}")),
            ])
        }),
        ("kustomize: many overlays over one base", || {
            let base = count(900, |i| {
                format!("---\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: c{i}\n")
            });
            let mut files = vec![
                (
                    "base/kustomization.yaml",
                    "resources:\n  - all.yaml\n".to_string(),
                ),
                ("base/all.yaml", base),
            ];
            let overlays: Vec<(String, String)> = (0..300)
                .map(|i| {
                    (
                        format!("o{i}/kustomization.yaml"),
                        "resources:\n  - ../base\n".to_string(),
                    )
                })
                .collect();
            files.extend(overlays.iter().map(|(p, t)| (p.as_str(), t.clone())));
            objects(files)
        }),
        // Components that each list the next level's ten, five deep, each adding a prefix, over
        // 900 objects: each object a component is handed counts against `kube::WALK_MAX`.
        (
            "kustomize: components reaching one another along many paths",
            || {
                let base = count(900, |i| {
                    format!("---\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: c{i}\n")
                });
                let mut files = vec![
                    ("o/all.yaml".to_string(), base),
                    (
                        "o/kustomization.yaml".to_string(),
                        "resources:\n  - all.yaml\ncomponents:\n  - ../l0n0\n".to_string(),
                    ),
                ];
                for level in 0..5 {
                    for n in 0..10 {
                        let next: String = (0..10)
                            .map(|m| format!("  - ../l{}n{m}\n", level + 1))
                            .collect();
                        files.push((
                            format!("l{level}n{n}/kustomization.yaml"),
                            format!("kind: Component\nnamePrefix: p-\ncomponents:\n{next}"),
                        ));
                    }
                }
                for n in 0..10 {
                    let kustomization = "kind: Component\nnamePrefix: p-\n".to_string();
                    files.push((format!("l5n{n}/kustomization.yaml"), kustomization));
                }
                let files = files.iter().map(|(p, t)| (p.as_str(), t.clone())).collect();
                objects(files)
            },
        ),
        ("kubernetes: environment reference fan-out", || {
            let data = fill(2, |i| format!("  Q{i}: {}\n", "x".repeat(512)));
            let refs = fill(4, |_| "        - configMapRef: {name: values}\n".into());
            objects(vec![(
                "env.yaml",
                format!(
                    "apiVersion: v1\nkind: ConfigMap\nmetadata: {{name: values}}\ndata:\n{data}---\napiVersion: v1\nkind: Pod\nmetadata: {{name: app}}\nspec:\n  containers:\n    - name: app\n      image: nginx\n      envFrom:\n{refs}"
                ),
            )])
        }),
        (
            "kubernetes: long container name repeated by environment entries",
            || {
                let entries = count(512, |i| {
                    format!("        - {{name: Q{i}, value: orders}}\n")
                });
                let mut text = format!(
                    "apiVersion: v1\nkind: Pod\nmetadata: {{name: app}}\nspec:\n  containers:\n    - name: {}\n      image: nginx\n      env:\n{entries}",
                    "w".repeat(400 << 10)
                );
                text.push_str(&" ".repeat(MAX_BYTES - text.len()));
                objects(vec![("env.yaml", text)])
            },
        ),
        ("kubernetes: ingress host/path fan-out", ingress_fanout),
        ("kubernetes: custom topology binding fan-out", || {
            let bindings = count(900, |i| {
                format!(
                    "---\napiVersion: rabbitmq.com/v1beta1\nkind: Binding\nmetadata: {{name: b{i}}}\nspec:\n  rabbitmqClusterReference: {{name: broker}}\n  source: events\n  destination: inbox\n  destinationType: queue\n  routingKey: order.*\n"
                )
            });
            let endpoints = "apiVersion: rabbitmq.com/v1beta1\nkind: Queue\nmetadata: {name: q}\nspec:\n  rabbitmqClusterReference: {name: broker}\n  name: inbox\n---\napiVersion: rabbitmq.com/v1beta1\nkind: Exchange\nmetadata: {name: ex}\nspec:\n  rabbitmqClusterReference: {name: broker}\n  name: events\n  type: topic\n";
            let mut text = format!("{endpoints}{bindings}");
            text.push_str(&" ".repeat(MAX_BYTES - text.len()));
            objects(vec![("rabbit.yaml", text)])
        }),
        ("kubernetes: services selecting many workloads", || {
            let pair = |i: usize| {
                format!(
                    "---\napiVersion: v1\nkind: Service\nmetadata:\n  name: s{i}\nspec:\n  selector:\n    app: a\n\
                     ---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: d{i}\nspec:\n  template:\n    \
                     metadata:\n      labels:\n        app: a\n    spec:\n      containers: []\n"
                )
            };
            let files: Vec<(String, String)> = (0..9)
                .map(|n| (format!("f{n}.yaml"), count(450, |i| pair(n * 450 + i))))
                .collect();
            objects(files.iter().map(|(p, t)| (p.as_str(), t.clone())).collect())
        }),
        ("kustomize: a large config map listed many times", || {
            let names = fill(4, |_| "  - map.yaml\n".to_string());
            objects(vec![
                ("map.yaml", config_map()),
                ("kustomization.yaml", format!("resources:\n{names}")),
            ])
        }),
        (
            "kustomize: a diamond of bases over a large config map",
            || {
                // Each level names the next through two bases: the map is reached along 4,096 paths.
                let mut files = vec![
                    ("d12/map.yaml".to_string(), config_map()),
                    (
                        "d12/kustomization.yaml".to_string(),
                        "resources:\n  - map.yaml\n".to_string(),
                    ),
                ];
                for level in 0..12 {
                    let base = |side: &str| {
                        let next = level + 1;
                        let text = format!("namePrefix: {side}-\nresources:\n  - ../../d{next}\n");
                        (format!("d{level}/{side}/kustomization.yaml"), text)
                    };
                    let both = "resources:\n  - a\n  - b\n".to_string();
                    files.extend([
                        (format!("d{level}/kustomization.yaml"), both),
                        base("a"),
                        base("b"),
                    ]);
                }
                objects(files.iter().map(|(p, t)| (p.as_str(), t.clone())).collect())
            },
        ),
        ("kustomize: many image rules over many images", || {
            let rules = fill(1, |i| format!("  - {{name: i{i}, newTag: t}}\n"));
            let containers = fill(1, |i| format!("        - {{name: c{i}, image: i{i}}}\n"));
            objects(vec![
                (
                    "kustomization.yaml",
                    format!("resources:\n  - deploy.yaml\nimages:\n{rules}"),
                ),
                (
                    "deploy.yaml",
                    format!(
                        "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: d\nspec:\n  template:\n    spec:\n      containers:\n{containers}"
                    ),
                ),
            ])
        }),
        (
            "kubernetes: long volume name repeated by projected sources",
            || {
                let sources = fill(2, |i| format!("            - configMap: {{name: c{i}}}\n"));
                let text = format!(
                    "apiVersion: v1\nkind: Pod\nmetadata: {{name: p}}\nspec:\n  containers: []\n  volumes:\n    - name: {}\n      projected:\n        sources:\n{sources}",
                    "v".repeat(400 << 10)
                );
                objects(vec![("pod.yaml", text)])
            },
        ),
        // Crossplane (#655): compositions, their patch sets, and the kinds XRDs define
        ("crossplane: resources naming many patch sets", || {
            let sets = fill(2, |i| {
                format!(
                    "    - name: p{i}\n      patches:\n        - fromFieldPath: a\n          \
                     toFieldPath: metadata.name\n"
                )
            });
            let resources = fill(2, |i| {
                format!(
                    "    - name: r{i}\n      base: {{apiVersion: s3.aws.upbound.io/v1, kind: B}}\n      \
                     patches:\n        - {{type: PatchSet, patchSetName: p{i}}}\n"
                )
            });
            let text = format!(
                "apiVersion: apiextensions.crossplane.io/v1\nkind: Composition\nmetadata:\n  name: c\n\
                 spec:\n  patchSets:\n{sets}  resources:\n{resources}"
            );
            objects(vec![("c.yaml", text)])
        }),
        ("crossplane: claims of a kind many XRDs define", || {
            let pair = |i: usize| {
                format!(
                    "---\napiVersion: apiextensions.crossplane.io/v1\nkind: CompositeResourceDefinition\n\
                     metadata:\n  name: x{i}\nspec:\n  group: acme.io\n  names: {{kind: X}}\n  \
                     claimNames: {{kind: C}}\n---\napiVersion: acme.io/v1\nkind: C\nmetadata:\n  name: c{i}\n"
                )
            };
            let files: Vec<(String, String)> = (0..9)
                .map(|n| (format!("f{n}.yaml"), count(450, |i| pair(n * 450 + i))))
                .collect();
            objects(files.iter().map(|(p, t)| (p.as_str(), t.clone())).collect())
        }),
        // .NET: `appsettings.json`
        ("appsettings: many keys", || {
            let keys = fill(1, |i| format!("\"Key{i}\": {{\"A\": \"v{i}\"}}, // c\n"));
            let text = format!("{{{keys}\"Z\": \"1\",}}");
            let settings = appsettings::Settings::read(&[("appsettings.json", &file(text))]);
            settings.get("", "Missing:A").map_or(0, str::len)
                + settings.get("", "Z").map_or(0, str::len)
        }),
        ("appsettings: deep nesting", || {
            // Past `serde_json`'s limit the file is not read, within it a key reads to the end.
            let nest = |n: usize| "{\"A\":".repeat(n) + "\"x\"" + &"}".repeat(n);
            let key = "A:".repeat(NESTING);
            let size = |n: usize| {
                let settings = appsettings::Settings::read(&[("appsettings.json", &file(nest(n)))]);
                settings.get("", &key).map_or(0, str::len)
            };
            size(NESTING) + size(120)
        }),
        ("appsettings: many comments", || {
            let comments = fill(1, |_| "/* a */ // b\n".into());
            let text = format!("{{{comments}\"A\": [1,],}}");
            let settings = appsettings::Settings::read(&[("appsettings.json", &file(text))]);
            settings.get("", "A").map_or(0, str::len)
        }),
        // Swift: `Package.swift`, read by the pack's `join` for every file of the repository.
        ("Package.swift: many targets", || {
            let targets = fill(1, |i| {
                format!(".target(name: \"T{i}\", path: \"S/T{i}\"),\n")
            });
            swift_modules(format!("let package = Package(targets: [{targets}])"))
        }),
        ("Package.swift: many dependencies and products", || {
            let deps = fill(2, |i| {
                format!(".package(url: \"https://h/p{i}.git\", from: \"1.{i}\"),\n")
            });
            let libs = fill(2, |i| {
                format!(".library(name: \"L{i}\", targets: [\"T{i}\"]),\n")
            });
            manifest(
                "Package.swift",
                format!(
                    "let package = Package(name: \"P\", products: [{libs}], dependencies: [{deps}])"
                ),
            )
        }),
        ("Package.swift: deep nesting in the package reader", || {
            let nest = "[".repeat(NESTING) + ".package(path: \"a\")" + &"]".repeat(NESTING);
            manifest(
                "Package.swift",
                format!("let package = Package(name: \"P\", dependencies: {nest})"),
            )
        }),
        ("Package.swift: deep nesting", || {
            let nest = "[".repeat(NESTING) + ".target(name: \"T\")" + &"]".repeat(NESTING);
            swift_modules(format!("let package = Package(targets: {nest})"))
        }),
        // Python: the factory reader of boto3 clients, walking the returns of a function in the
        // frame of each call that reaches it.
        (
            "python factories: a frame of many clients read by many returns",
            || {
                let n = 2000;
                let params: String = (0..n).map(|i| format!(", a{i}")).collect();
                let returns: String = (0..n)
                    .map(|i| format!("    if c == {i}: return a{i}\n"))
                    .collect();
                let clients = ", boto3.client('sns')".repeat(n);
                let found = python_factories(format!(
                    "import boto3\n\n\ndef make(c{params}):\n{returns}    return a0\n\n\n\
                 make(1{clients}).publish(TopicArn='wide')\n"
                ));
                assert_eq!(found, 1, "the operation's client");
                found
            },
        ),
        // Google Cloud: the constructor walk of `contract/sdk/origins.rs`, reading a call through
        // a wrapper that forwards thousands of clients to a function returning each of them.
        (
            "gcp origins: a frame of many clients forwarded through a wrapper",
            || {
                let n = 2000;
                let params: String = (0..n).map(|i| format!(", a{i}")).collect();
                let returns: String = (0..n)
                    .map(|i| format!("    if c == {i}: return a{i}\n"))
                    .collect();
                let clients = ", pubsub_v1.PublisherClient()".repeat(n);
                let found = python(
                    format!(
                        "from google.cloud import pubsub_v1\n\n\n\
                         def make(c{params}):\n{returns}    return a0\n\n\n\
                         def forward(c{params}):\n    return make(c{params})\n\n\n\
                         forward(1{clients}).publish('projects/p/topics/wide', b'x')\n"
                    ),
                    |code| crate::contract::gcp::sdk::extract(code, true).len(),
                );
                assert_eq!(found, 1, "the operation's topic");
                found
            },
        ),
    ]
}

/// What `read` answers of the Python file `text`, alone in its repository.
fn python<T>(text: String, read: impl FnOnce(&crate::resolve::Code<'_>) -> T) -> T {
    use crate::lang::python::Python;
    use crate::resolve::{Code, Resolver};
    let facts = Python.parse("app.py", text.as_bytes()).unwrap();
    let files = BTreeMap::from([("app.py", &facts)]);
    let modules = Python.modules(&[], &BTreeMap::new()).unwrap();
    let resolver = Resolver::new(&files, modules, &Python);
    read(&Code::new(&resolver, &files, &Python))
}

/// How many calls of the Python file `text` the factory reader of boto3 clients traces to a
/// constructor.
fn python_factories(text: String) -> usize {
    python(text, |code| {
        let mut factories =
            crate::names::python::Factories::new(code, &["boto3.client"], &[], "service_name");
        (code.files()["app.py"].calls.iter())
            .filter(|call| factories.read("app.py", call).is_some())
            .count()
    })
}

/// The size of the imports the Swift pack's `join` gives each of `IMPORTS` files under the
/// manifest `text`, deep in the tree.
fn swift_modules(text: String) -> usize {
    let manifest = file(text);
    let join = Swift.join(&[("Package.swift", &manifest)], &BTreeMap::new());
    (0..IMPORTS)
        .map(|i| {
            let mut facts = Facts::default();
            join(&format!("S/T{i}/{}/a.swift", "d/".repeat(64)), &mut facts);
            facts.imports.len() + facts.unit.len()
        })
        .sum()
}

#[test]
fn azure_reader_stays_bounded_on_a_full_file() {
    let (_, probe) = probes()
        .into_iter()
        .find(|(name, _)| name.starts_with("iac: Azure"))
        .unwrap();
    let start = Instant::now();
    let size = probe();
    let elapsed = start.elapsed();
    eprintln!("Azure IaC hostile probe: {elapsed:?}, {size} stored bytes");
    assert!(size > 1000 && size <= MAX_OUT, "{size}");
    assert!(elapsed < BUDGET, "{elapsed:?}");
}

#[test]
fn custom_topology_reader_stays_bounded_on_a_full_file() {
    let (_, probe) = probes()
        .into_iter()
        .find(|(name, _)| *name == "kubernetes: custom topology binding fan-out")
        .unwrap();
    let start = Instant::now();
    let size = probe();
    let elapsed = start.elapsed();
    eprintln!("Custom topology hostile probe: {elapsed:?}, {size} stored bytes");
    assert!(size > 1000 && size <= MAX_OUT, "{size}");
    assert!(elapsed < BUDGET, "{elapsed:?}");
}

#[test]
fn http_iac_route_reader_stays_bounded_on_a_full_file() {
    let (_, probe) = probes()
        .into_iter()
        .find(|(name, _)| name.starts_with("http iac:"))
        .unwrap();
    let start = Instant::now();
    let size = probe();
    let elapsed = start.elapsed();
    eprintln!("HTTP IaC hostile probe: {elapsed:?}, {size} stored bytes");
    assert!(size <= MAX_OUT, "{size}");
    assert!(elapsed < BUDGET, "{elapsed:?}");
}

/// A Berry lockfile at `lock::MAX_LOCK_BYTES`, with a dependency chain through every entry, each
/// with wide keys and an edge that matches no key (so it reaches by name every entry of a name
/// half the file holds), read twice as `trace --affected` reads base and head, then diffed,
/// walked from the deepest entry and from one of that name, and listed.
fn lockfile_probe() -> usize {
    use super::lock;
    let text = |bumped: bool| {
        let mut text = "__metadata:\n  version: 8\n\n\"root@workspace:., root@workspace:^\":\n  \
                        version: 0.0.0-use.local\n  resolution: \"root@workspace:.\"\n  \
                        dependencies:\n    c0: \"npm:^1\"\n    x: \"weird:1\"\n\n"
            .to_string();
        let mut i = 0;
        while text.len() < lock::MAX_LOCK_BYTES - (1 << 12) {
            let keys: Vec<String> = (0..16).map(|k| format!("c{i}@npm:^1.{k}")).collect();
            let (next, keys) = (i + 1, keys.join(", "));
            text += &format!(
                "\"{keys}, c{i}@npm:^1\":\n  version: 1.0.0\n  resolution: \"c{i}@npm:1.0.0\"\n  \
                 dependencies:\n    c{next}: \"npm:^1\"\n    x: \"weird:1\"\n  checksum: 10c0/{i}\n\n\
                 \"x@npm:^{i}\":\n  version: {i}.0.0\n  resolution: \"x@npm:{i}.0.0\"\n  \
                 checksum: 10c0/x{i}\n\n"
            );
            i += 1;
        }
        if bumped {
            let last = i - 1;
            text = text.replace(&format!("checksum: 10c0/{last}\n"), "checksum: 10c0/z\n");
            text = text.replace("checksum: 10c0/x0\n", "checksum: 10c0/xz\n");
        }
        assert!(text.len() <= lock::MAX_LOCK_BYTES, "{} bytes", text.len());
        text.into_bytes()
    };
    let (base, head) = (text(false), text(true));
    let none = BTreeMap::new();
    let (base, head) = (
        lock::read(&base, &none).unwrap(),
        lock::read(&head, &none).unwrap(),
    );
    let moved = lock::diff(&base, &head);
    assert_eq!(moved.len(), 18, "{moved:?}");
    let reached = lock::reached(&base, &head, &moved);
    assert_eq!(reached.len(), 1, "{reached:?}");
    format!("{moved:?}{reached:?}").len() + lock::direct(&head).len()
}

/// The heap `lockfile_probe` may hold: two parse trees of a full lockfile and the entries read
/// from them. A reader that copies the keys of every entry of a name per edge passes it by far.
const LOCK_HEAP: usize = 768 << 20;

/// The time `lockfile_probe` may take: two full parses of 16 MiB in a debug build.
const LOCK_BUDGET: Duration = Duration::from_secs(120);

/// Entries that all list one descriptor in their key and all depend on it: the walk takes that
/// descriptor's dependents once, not once per entry that lists it.
#[test]
fn a_lockfile_of_shared_keys_stays_bounded() {
    use super::lock;
    let n = 30_000;
    let text = |bumped: bool| {
        let mut text = "__metadata:\n  version: 8\n\n\"root@workspace:.\":\n  version: \
                        0.0.0-use.local\n  resolution: \"root@workspace:.\"\n  dependencies:\n    \
                        e0: \"npm:1\"\n\n"
            .to_string();
        for i in 0..n {
            let sum = if bumped && (i == 0 || i == n - 1) {
                "z"
            } else {
                ""
            };
            text += &format!(
                "\"e{i}@npm:1, x@npm:1\":\n  version: 1.0.{i}\n  resolution: \"e{i}@npm:1.0.{i}\"\n  \
                 dependencies:\n    x: \"npm:1\"\n  checksum: 10c0/{i}{sum}\n\n"
            );
        }
        assert!(text.len() <= lock::MAX_LOCK_BYTES, "{} bytes", text.len());
        text.into_bytes()
    };
    let start = Instant::now();
    let held = heap::watch(LOCK_HEAP);
    let none = BTreeMap::new();
    let base = lock::read(&text(false), &none).unwrap();
    let head = lock::read(&text(true), &none).unwrap();
    let reached = lock::reached(&base, &head, &lock::diff(&base, &head));
    let peak = heap::unwatch().saturating_sub(held);
    let took = start.elapsed();
    eprintln!("shared keys: {took:?}, {} MiB", peak >> 20);
    assert_eq!(reached.keys().collect::<Vec<_>>(), ["."]);
    assert!(took < LOCK_BUDGET, "{took:?}");
    assert!(peak < LOCK_HEAP, "{} MiB", peak >> 20);
}

/// A lockfile built to explode, at its own cap (16 MiB, past `MAX_BYTES`), stays within its own
/// time and heap bounds and returns a bounded size.
#[test]
fn a_lockfile_at_its_cap_stays_bounded() {
    let start = Instant::now();
    let held = heap::watch(HEAP_CEILING.max(2 * LOCK_HEAP));
    let size = lockfile_probe();
    let peak = heap::unwatch().saturating_sub(held);
    let took = start.elapsed();
    eprintln!(
        "hostile lockfile: {took:?}, {size} bytes, {} MiB",
        peak >> 20
    );
    assert!(size <= MAX_OUT, "{size}");
    assert!(took < LOCK_BUDGET, "{took:?}");
    assert!(peak < LOCK_HEAP, "{} MiB", peak >> 20);
}

/// Every reader, given a file built to explode, returns within `BUDGET` of its start, holds no
/// more than `HEAP` and gives back no more than `MAX_OUT`. The rows run on a pool of as many threads as the machine has
/// cores, so a row's time is its reader's, not the wait of a hundred rows started at once beside
/// the rest of the suite (CI's `cloud` job missed the budget that way); the test names the rows
/// that missed.
#[test]
fn every_reader_stays_bounded_on_a_file_built_to_explode() {
    let rows = probes();
    let names: Vec<&str> = rows.iter().map(|(name, _)| *name).collect();
    let workers = (std::thread::available_parallelism()).map_or(4, |n| n.get().min(names.len()));
    let queue = Arc::new(Mutex::new(rows.into_iter().enumerate()));
    let (tx, rx) = mpsc::channel();
    for _ in 0..workers {
        let (queue, tx) = (Arc::clone(&queue), tx.clone());
        std::thread::spawn(move || {
            loop {
                let next = queue.lock().unwrap().next();
                let Some((i, (name, probe))) = next else {
                    break;
                };
                let start = Instant::now();
                if tx.send(Run::Started(i, start)).is_err() {
                    break;
                }
                eprintln!("hostile {name}: started");
                let held = heap::watch(HEAP_CEILING);
                let size = std::panic::catch_unwind(probe).ok();
                let peak = heap::unwatch().saturating_sub(held);
                let _ = tx.send(Run::Ended(i, size, start.elapsed(), peak));
            }
        });
    }
    drop(tx);
    // The start of each running row, the rows that ended or missed, and the threads a row past
    // the budget still holds.
    let (mut running, mut ended) = (BTreeMap::new(), vec![false; names.len()]);
    let (mut late, mut failed) = (Vec::new(), Vec::new());
    while ended.contains(&false) && late.len() < workers {
        let wait = (running.values())
            .map(|start: &Instant| BUDGET.saturating_sub(start.elapsed()))
            .min()
            .unwrap_or(BUDGET);
        match rx.recv_timeout(wait) {
            Ok(Run::Started(i, start)) => {
                running.insert(i, start);
            }
            Ok(Run::Ended(i, size, took, peak)) => {
                running.remove(&i);
                late.retain(|&j| j != i);
                if ended[i] {
                    continue;
                }
                ended[i] = true;
                match size {
                    Some(size) => {
                        let mib = peak >> 20;
                        eprintln!("hostile {}: {took:?}, {size} bytes, {mib} MiB", names[i]);
                        if took > BUDGET {
                            failed.push(format!("{}: {took:?}", names[i]));
                        } else if size > MAX_OUT {
                            failed.push(format!("{}: {size} bytes", names[i]));
                        } else if peak > HEAP {
                            failed.push(format!("{}: {mib} MiB held", names[i]));
                        }
                    }
                    None => failed.push(format!("{}: a panic", names[i])),
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        for (&i, start) in &running {
            if !ended[i] && start.elapsed() >= BUDGET {
                ended[i] = true;
                late.push(i);
                failed.push(format!("{}: no end within {BUDGET:?}", names[i]));
            }
        }
    }
    for (i, _) in ended.iter().enumerate().filter(|(_, ended)| !**ended) {
        failed.push(format!(
            "{}: not run, every thread held by a row past the budget",
            names[i]
        ));
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// What a thread of the pool says about a row: its index and when it started, then its index,
/// the size it answered (none for a panic), the time it took and the most heap it held.
enum Run {
    Started(usize, Instant),
    Ended(usize, Option<usize>, Duration, usize),
}

/// The heap each thread of the unit tests holds, counted by their allocator: a row of `probes` is
/// held to `HEAP` above what its thread held when it started, and past `HEAP_CEILING` the
/// allocator refuses it, which aborts the tests rather than exhaust the machine.
mod heap {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        /// The bytes this thread holds, the most it held since `watch`, and the most it may hold.
        static HELD: Cell<usize> = const { Cell::new(0) };
        static PEAK: Cell<usize> = const { Cell::new(0) };
        static LIMIT: Cell<usize> = const { Cell::new(usize::MAX) };
    }

    /// The system's allocator, counting what each thread takes and gives back. A block another
    /// thread frees lowers that thread's count, never below zero.
    struct Counted;

    #[global_allocator]
    static COUNTED: Counted = Counted;

    /// Counts `bytes` more on this thread: false, counting nothing, past its limit.
    fn take(bytes: usize) -> bool {
        let taken = HELD.try_with(|held| {
            let now = held.get().saturating_add(bytes);
            if now > LIMIT.with(Cell::get) {
                return false;
            }
            held.set(now);
            PEAK.with(|peak| peak.set(peak.get().max(now)));
            true
        });
        taken.unwrap_or(true)
    }

    fn give(bytes: usize) {
        let _ = HELD.try_with(|held| held.set(held.get().saturating_sub(bytes)));
    }

    // SAFETY: every call goes to `System` with the caller's own arguments; the counts only decide
    // whether to refuse, which answers null as an allocator may.
    unsafe impl GlobalAlloc for Counted {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if !take(layout.size()) {
                return std::ptr::null_mut();
            }
            let block = unsafe { System.alloc(layout) };
            if block.is_null() {
                give(layout.size());
            }
            block
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            if !take(layout.size()) {
                return std::ptr::null_mut();
            }
            let block = unsafe { System.alloc_zeroed(layout) };
            if block.is_null() {
                give(layout.size());
            }
            block
        }

        unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
            unsafe { System.dealloc(block, layout) };
            give(layout.size());
        }

        unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            let grows = size.saturating_sub(layout.size());
            if !take(grows) {
                return std::ptr::null_mut();
            }
            let moved = unsafe { System.realloc(block, layout, size) };
            if moved.is_null() {
                give(grows);
            } else {
                give(layout.size().saturating_sub(size));
            }
            moved
        }
    }

    /// Starts watching this thread, answering what it holds: its peak starts there, and it may
    /// hold `ceiling` more.
    pub(super) fn watch(ceiling: usize) -> usize {
        let held = HELD.with(Cell::get);
        PEAK.with(|peak| peak.set(held));
        LIMIT.with(|limit| limit.set(held.saturating_add(ceiling)));
        held
    }

    /// Stops watching this thread, answering the most it held since `watch`.
    pub(super) fn unwatch() -> usize {
        LIMIT.with(|limit| limit.set(usize::MAX));
        PEAK.with(Cell::get)
    }
}

#[test]
fn incident_readers_stay_bounded_on_their_hostile_inputs() {
    for (name, probe) in probes().into_iter().filter(|(name, _)| {
        name.starts_with("alert: many Datadog")
            || name.starts_with("alert: wide OpsGenie")
            || name.starts_with("alert: deeply nested PagerDuty")
    }) {
        let started = Instant::now();
        let size = probe();
        let elapsed = started.elapsed();
        eprintln!("hostile {name}: {elapsed:?}, {size} bytes");
        assert!(size <= MAX_OUT, "{name}: {size} bytes");
        assert!(elapsed <= BUDGET, "{name}: {elapsed:?}");
    }
}
