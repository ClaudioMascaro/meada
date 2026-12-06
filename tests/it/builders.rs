use crate::common::fixture_repo;
use meada::engine::Engine;
use serde_json::Value;

#[test]
fn each_declared_call_publishes_only_its_selected_image() {
    for (fixture, images) in [
        (
            "ci-gitlab",
            vec![
                "image::registry.example.com/acme/shop",
                "image::registry.example.com/acme/web",
            ],
        ),
        ("ci-azure", vec!["image::*/acme/bare", "image::*/acme/web"]),
        ("ci-tekton", vec!["image::registry.example.com/acme/web"]),
        ("ci-step-action", vec!["image::*/acme/web"]),
    ] {
        let dir = fixture_repo("declared_build_inputs", fixture, None);
        let e: Value =
            serde_json::from_str(&Engine::open(&dir).unwrap().export().unwrap()).unwrap();
        let mut actual: Vec<_> = e["providers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["contract"].as_str().filter(|c| c.starts_with("image::")))
            .collect();
        actual.sort_unstable();
        assert_eq!(actual, images, "{fixture}");
    }
}

#[test]
fn a_template_call_is_a_builder_at_its_job_site() {
    let dir = fixture_repo("chart_job_site", "helm-umbrella", None);
    let e: Value = serde_json::from_str(&Engine::open(&dir).unwrap().export().unwrap()).unwrap();
    for n in ["orders", "jobs", "shop"] {
        assert!(
            e["providers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["contract"] == format!("image::*/acme/{n}")
                    && p["site"]
                        .as_str()
                        .unwrap()
                        .ends_with(&format!("::.github/workflows/build.yml::jobs.{n}"))),
            "{n}"
        );
    }
}

#[test]
fn a_template_over_two_literal_names_keeps_each_link_inferred() {
    let dir = fixture_repo("template_registries", "image-multi-registry", None);
    let engine = || -> Value {
        serde_json::from_str(&Engine::open(&dir).unwrap().export().unwrap()).unwrap()
    };
    let text = Engine::open(&dir).unwrap().export().unwrap();
    crate::common::assert_golden("builders.template-two-names.export.json", &text);
    let export: Value = serde_json::from_str(&text).unwrap();
    let links: Vec<_> = export["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| {
            l["contract"]
                .as_str()
                .is_some_and(|c| c.ends_with("/acme/shop"))
        })
        .collect();
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|l| {
        l["level"] == "inferred"
            && l["reason"]
                .as_str()
                .unwrap()
                .contains("multiple literal runner names")
    }));
    assert!(
        !Engine::open(&dir)
            .unwrap()
            .open_items()
            .unwrap()
            .iter()
            .any(|i| i.id.starts_with("image-builder::"))
    );
    let conf = dir.join("meada.toml");
    let template = std::fs::read_to_string(&conf).unwrap();
    std::fs::write(
        &conf,
        template.replace("*/{image_name}", "{REGISTRY|*}/{image_name}"),
    )
    .unwrap();
    let from_default = engine();
    assert_eq!(from_default["links"], export["links"]);
    assert_eq!(from_default["open_items"], export["open_items"]);
    let txt = template.replace("*/{image_name}", "registry-a.example.com/{image_name}");
    std::fs::write(conf, txt).unwrap();
    let e = engine();
    let links: Vec<_> = e["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| {
            l["contract"]
                .as_str()
                .is_some_and(|c| c.ends_with("/acme/shop"))
        })
        .collect();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["level"], "declared");
}

#[test]
fn a_repeated_param_invalidates_the_image_only() {
    let dir = fixture_repo("template_duplicate_param", "ci-tekton", None);
    let p = dir.join("tekton/pipeline.yaml");
    let s = std::fs::read_to_string(&p).unwrap();
    let item = s.lines().find(|line| line.contains("name: IMAGE")).unwrap();
    std::fs::write(&p, s.replace(item, &format!("{item}\n{item}"))).unwrap();
    let e: Value = serde_json::from_str(&Engine::open(&dir).unwrap().export().unwrap()).unwrap();
    assert!(
        !e["providers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["contract"].as_str().unwrap().starts_with("image::"))
    );
}

#[test]
fn an_expression_keeps_its_decision_alongside_an_equal_template_pattern() {
    let dir = fixture_repo("template_and_expression", "image-multi-registry", None);
    let wf = dir.join(".github/workflows/extra.yml");
    std::fs::write(
        wf,
        r#"name: extra
on: push
jobs:
  image:
    runs-on: ubuntu-latest
    steps:
      - uses: docker/build-push-action@v6
        with:
          tags: ${{ env.REGISTRY }}/acme/shop:1
"#,
    )
    .unwrap();
    let engine = Engine::open(&dir).unwrap();
    let choices = engine
        .open_items()
        .unwrap()
        .iter()
        .filter(|row| row.id.starts_with("image-builder::"))
        .count();
    assert_eq!(choices, 1);
    let data: Value = serde_json::from_str(&engine.export().unwrap()).unwrap();
    let links: Vec<_> = data["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| {
            l["provider"]
                .as_str()
                .unwrap()
                .contains("::.github/workflows/extra.yml::")
                && l["contract"].as_str().unwrap().ends_with("/acme/shop")
        })
        .collect();
    assert_eq!(links.len(), 2, "{links:?}");
    assert!(links.iter().all(|l| l["level"] == "ambiguous"), "{links:?}");
}

#[test]
fn a_template_star_over_one_literal_name_links_declared_and_expressions_are_inferred() {
    let repo = fixture_repo("builder_provenance", "ci-step-action", None);
    let workflow = repo.join(".github/workflows/build.yml");
    let original = std::fs::read_to_string(&workflow).unwrap();
    for (input, want) in [
        ("acme/web", "declared"),
        ("acme/${{ inputs.n }}", "inferred"),
    ] {
        std::fs::write(
            &workflow,
            original.replace("acme/web", &format!("'{input}'")),
        )
        .unwrap();
        let text = Engine::open(&repo).unwrap().export().unwrap();
        let e: Value = serde_json::from_str(&text).unwrap();
        let images: Vec<_> = e["consumers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["contract"].as_str())
            .filter(|c| c.starts_with("image::"))
            .collect();
        assert_eq!(images, ["image::registry.example.com/acme/web"]);
        let links: Vec<_> = e["links"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["contract"] == images[0])
            .collect();
        assert_eq!(links.len(), 1, "{input}: {links:?}");
        assert_eq!(links[0]["level"], want, "{input}: {links:?}");
        if want == "declared" {
            crate::common::assert_golden("builders.template-pattern.export.json", &text);
        }
    }
}

#[test]
fn status_names_build_inputs_and_ambiguous_names() {
    let repo = fixture_repo("builder_status_inputs", "helm-umbrella", None);
    let path = repo.join(".github/workflows/build.yml");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("image_name: acme/orders, ", "")).unwrap();
    let lines = Engine::open(&repo)
        .unwrap()
        .status_report()
        .unwrap()
        .1
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("jobs.orders") && line.contains("image_name")),
        "{lines:?}"
    );
    let repo = fixture_repo("builder_status_names", "image-multi-registry", None);
    let lines = Engine::open(&repo)
        .unwrap()
        .status_report()
        .unwrap()
        .1
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("registry-a.example.com/acme/shop")
                && line.contains("registry-b.example.com/acme/shop")
                && line.contains("jobs.shop")),
        "{lines:?}"
    );
}
