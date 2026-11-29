//! Compare the stored chart reader to the pinned, offline Helm renders.
use super::{config, normalize};
use crate::contract::{ConfigFacts, Declared};
use serde::Deserialize;
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Deserialize)]
struct Render {
    fixture: String,
    chart: String,
    values: String,
    images: Vec<String>,
    hosts: Vec<String>,
    env: Vec<(String, String)>,
}

#[test]
fn fixture_charts_agree_with_the_helm_oracle() {
    let recorded = fs::read_to_string("tests/helm-oracle/recorded.jsonl").unwrap();
    let mut expected = BTreeSet::new();
    for case in include_str!("../../tests/helm-oracle/cases.tsv").lines() {
        let fields: Vec<_> = case.split('\t').collect();
        assert_eq!(fields.len(), 3, "{case}");
        for env in fields[2].split(',') {
            let values = if env == "base" {
                "values.yaml".into()
            } else {
                format!("values-{env}.yaml")
            };
            assert!(expected.insert((fields[0].to_owned(), fields[1].to_owned(), values)));
        }
    }
    let mut differences = Vec::new();
    for line in recorded.lines() {
        let r: Render = serde_json::from_str(line).unwrap();
        assert!(
            expected.remove(&(r.fixture.clone(), r.chart.clone(), r.values.clone())),
            "unexpected or duplicate render: {} {} {}",
            r.fixture,
            r.chart,
            r.values
        );
        let root = Path::new("tests/fixtures").join(&r.fixture);
        let path = format!("{}/{}", r.chart, r.values);
        let source = fs::read(root.join(&path)).unwrap();
        let mut declared = Declared::of(&crate::config::load(&root).unwrap());
        let read = |d: &Declared| {
            config::read(
                &path,
                &source,
                &root,
                &ConfigFacts {
                    declared: d,
                    ..Default::default()
                },
            )
        };
        let summary = read(&declared);
        let where_read = format!("{}: {path}", r.fixture);
        let literal: Vec<_> = r.images.iter().filter_map(|i| normalize(i)).collect();
        let template_image = literal
            .iter()
            .find(|name| name.starts_with("mirror.example.com/acme/"))
            .unwrap_or_else(|| panic!("{where_read}: template-derived image is absent"));
        assert!(
            !summary
                .runners
                .iter()
                .any(|row| &row.image == template_image),
            "{where_read}: the static reader claimed a template-derived image"
        );
        for row in &summary.runners {
            if !literal.iter().any(|name| {
                name == &row.image
                    || (row.image.contains('*') && crate::iac::pattern::matches(&row.image, name))
            }) {
                differences.push(format!(
                    "{where_read}: {} read as {}; rendered {literal:?}",
                    row.key, row.image
                ));
            }
        }
        for (_, h) in summary.hosts {
            if !r.hosts.contains(&h) {
                differences.push(format!("{where_read}: host {h}; rendered {:?}", r.hosts));
            }
        }
        for env in summary.envs {
            for pair in env.entries {
                if !r.env.contains(&pair) {
                    differences.push(format!("{where_read}: env {pair:?}; rendered {:?}", r.env));
                }
            }
        }
        if r.fixture == "helm-multi" {
            assert!(!summary.runners.iter().any(|i| i.key == "proxy.container"));
            declared.helm_image.push("proxy.container".into());
            assert!(
                read(&declared)
                    .runners
                    .iter()
                    .any(|i| i.key == "proxy.container" && literal.contains(&i.image))
            );
        }
    }
    assert!(expected.is_empty(), "missing renders: {expected:?}");
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
