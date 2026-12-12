//! The code run by the builders retained on an image link.
use super::config::Built;
use crate::{
    contract::{Level, Link},
    index::Export,
    package,
};
use meada_core::export::Execution;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NoDir {
    NoBuilder,
    NoDockerfile,
    NoPackage,
    Packages(Vec<String>),
}

#[derive(Default)]
struct Builds {
    rows: Vec<Built>,
    by_site: BTreeMap<String, BTreeMap<String, Vec<Option<usize>>>>,
}

fn builds(configurations: &[(String, serde_json::Value)]) -> Builds {
    let mut out = Builds::default();
    for (_, config) in configurations {
        let Some(image) = config.get("image").filter(|v| v.get("built").is_some()) else {
            continue;
        };
        let Ok(summary) = serde_json::from_value::<super::config::Summary>(image.clone()) else {
            continue;
        };
        // Earlier summaries only associated a footprint with a location.
        let mut legacy = BTreeMap::new();
        if summary.builders.iter().all(|b| b.footprint.is_none()) {
            for builder in &summary.builders {
                let input = Some((&builder.context, &builder.dockerfile));
                let prior = legacy.entry(&builder.at).or_insert(input);
                if *prior != input {
                    *prior = None;
                }
            }
        }
        let offset = out.rows.len();
        for builder in &summary.builders {
            let index = builder.footprint.or_else(|| {
                legacy.get(&builder.at).copied().flatten()?;
                summary.built.iter().position(|row| row.at == builder.at)
            });
            out.by_site
                .entry(builder.at.clone())
                .or_default()
                .entry(builder.image.clone())
                .or_default()
                .push(
                    index
                        .filter(|&i| {
                            summary.built.get(i).is_some_and(|row| {
                                row.at == builder.at
                                    && builder.dockerfile.as_ref() == Some(&row.dockerfile)
                            })
                        })
                        .map(|i| offset + i),
                );
        }
        out.rows.extend(summary.built);
    }
    out
}

fn kept<'a, 'b>(
    export: &'a Export,
    built: &'b Builds,
    links: &[&Link],
) -> Vec<(&'a str, Option<&'b Built>)> {
    let mut rows = Vec::new();
    for link in links
        .iter()
        .filter(|l| super::repository(&l.provider) == export.repository)
    {
        let matching = || {
            export
                .providers
                .iter()
                .filter(|p| p.site == link.provider && super::matches(&p.contract, &link.contract))
        };
        let literal = matching().any(|p| !p.contract.contains('*'));
        for p in matching().filter(|p| !literal || !p.contract.contains('*')) {
            let at = p.at.as_deref().unwrap_or(&p.site);
            let indices = built
                .by_site
                .get(at)
                .and_then(|by_image| by_image.get(p.contract.strip_prefix("image::")?));
            if let Some(indices) = indices {
                rows.extend(
                    indices
                        .iter()
                        .map(|i| (at, i.and_then(|i| built.rows.get(i)))),
                );
            } else {
                rows.push((at, None));
            }
        }
    }
    rows
}

fn directory<'a>(
    export: &Export,
    rows: impl Iterator<Item = Option<&'a Built>>,
) -> Result<String, NoDir> {
    let mut dirs = BTreeSet::new();
    let mut incomplete = None;
    for row in rows {
        let Some(row) = row else {
            incomplete = Some(NoDir::NoDockerfile);
            continue;
        };
        if let Some(owner) = package::owner_of(&export.manifests, &row.dockerfile) {
            dirs.insert(
                owner
                    .path
                    .rsplit_once('/')
                    .map_or(".", |(d, _)| d)
                    .to_owned(),
            );
        } else {
            incomplete = Some(NoDir::NoPackage);
        }
    }
    if dirs.len() > 1 {
        return Err(NoDir::Packages(dirs.into_iter().collect()));
    }
    if let Some(cause) = incomplete {
        return Err(cause);
    }
    dirs.pop_first().ok_or(NoDir::NoBuilder)
}

pub(super) fn provider_dir<'a>(
    exports: &'a [Export],
    repo: &str,
    links: &[&Link],
) -> Result<(String, BTreeSet<&'a str>), NoDir> {
    let export = exports
        .iter()
        .find(|e| e.repository == repo)
        .ok_or(NoDir::NoBuilder)?;
    let built = builds(&export.configurations);
    let rows = kept(export, &built, links);
    Ok((
        directory(export, rows.iter().map(|(_, b)| *b))?,
        rows.into_iter().map(|(at, _)| at).collect(),
    ))
}

pub(super) fn image_rows(exports: &[Export], links: &[Link]) -> Vec<Execution> {
    let mut groups = BTreeMap::new();
    for link in links.iter().filter(|l| l.contract.starts_with("image::")) {
        groups
            .entry((
                &link.consumer,
                &link.root,
                &link.contract,
                super::repository(&link.provider),
            ))
            .or_insert_with(Vec::new)
            .push(link);
    }
    if groups.is_empty() {
        return Vec::new();
    }
    let sources: BTreeMap<_, _> = exports
        .iter()
        .map(|e| (e.repository.as_str(), (e, builds(&e.configurations))))
        .collect();
    let mut nodes = BTreeMap::new();
    for e in exports {
        for n in &e.iac {
            nodes
                .entry(n.identity(&e.repository))
                .or_insert_with(Vec::new)
                .push((e, n));
        }
    }
    let mut out = Vec::new();
    for ((consumer, root, contract, repo), links) in groups {
        let Some((builder, built)) = sources.get(repo) else {
            continue;
        };
        let Some(workloads) = nodes.get(consumer) else {
            continue;
        };
        let rows: Vec<_> = links
            .iter()
            .flat_map(|link| {
                kept(builder, built, &[link])
                    .into_iter()
                    .map(move |(_, row)| (*link, row))
            })
            .collect();
        let multiple = rows.len() > 1
            && matches!(
                directory(builder, rows.iter().map(|(_, b)| *b)),
                Err(NoDir::Packages(_))
            );
        for (export, n) in workloads {
            if root.as_deref().is_some_and(|r| r != n.root) {
                continue;
            }
            let runs = if n.ty == "HelmValues" {
                n.block == "image"
            } else {
                super::runs(export, n, contract)
            };
            if !runs {
                continue;
            }
            let mut paths = BTreeMap::new();
            for (link, row) in &rows {
                // A service can name its own Compose build without copying local
                // code. Its image link alone cannot make the whole repository run.
                if row.is_none()
                    && n.ty == "service"
                    && n.build_image
                    && n.build.is_some()
                    && link.provider == export.repository
                {
                    continue;
                }
                let level = if multiple || row.is_some_and(|b| b.inferred) {
                    link.level.max(Level::Inferred)
                } else {
                    link.level
                };
                let reason = row.map_or_else(
                    || link.reason.clone(),
                    |b| format!("{}; {}", link.reason, b.reason),
                );
                let source = row.map_or(&[][..], |b| b.paths.as_slice());
                for path in source
                    .iter()
                    .map(String::as_str)
                    .chain(row.is_none().then_some("."))
                {
                    let v = (level, reason.clone());
                    paths
                        .entry(path)
                        .and_modify(|prior| {
                            if v < *prior {
                                *prior = v.clone();
                            }
                        })
                        .or_insert(v);
                }
            }
            out.extend(paths.into_iter().map(|(path, (level, reason))| Execution {
                workload: consumer.clone(),
                root: n.root.clone(),
                repository: repo.into(),
                path: path.into(),
                level,
                reason,
            }));
        }
    }
    out
}
pub(super) fn attach(exports: &mut [Export], links: &[Link]) {
    let mut runs = BTreeMap::<String, Vec<Execution>>::new();
    for row in image_rows(exports, links) {
        runs.entry(row.workload.clone()).or_default().push(row);
    }
    for e in exports {
        for (file, summary) in super::summaries(e) {
            if summary.envs.is_empty() {
                continue;
            }
            let source: Vec<_> = summary
                .runners
                .iter()
                .filter_map(|r| runs.get(&format!("{}::{file}::{}", e.repository, r.key)))
                .flatten()
                .collect();
            if source.is_empty() {
                continue;
            }
            for env in summary.envs {
                let node = super::chart_env_node(&file, env);
                let id = node.identity(&e.repository);
                for x in &source {
                    e.executions.push(Execution {
                        workload: id.clone(),
                        root: node.root.clone(),
                        repository: x.repository.clone(),
                        path: x.path.clone(),
                        level: x.level,
                        reason: format!(
                            "{}{} via {}: {}",
                            super::CHART_IMAGE_RUNS,
                            node.address,
                            x.workload,
                            x.reason
                        ),
                    });
                }
                if !e
                    .iac
                    .iter()
                    .any(|n| n.path == file && n.address == node.address && super::chart_env(n))
                {
                    e.iac.push(node);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::builds;
    use serde_json::json;

    #[test]
    fn older_footprints_require_one_build_input_at_the_location() {
        let at = "ci.yml#jobs.release";
        let builder = |image: &str, dir: &str| {
            json!({
                "at": at, "image": image, "context": dir, "dockerfile": format!("{dir}/Dockerfile"), "inferred": false,
            })
        };
        let mut summary = json!({"image": {
            "builders": [builder("a", "svc-a"), builder("b", "svc-a")], "runners": [],
            "built": [{"at": at, "dockerfile": "svc-a/Dockerfile", "paths": ["svc-a/main.go"],
                 "inferred": false, "reason": "Dockerfile", "missing": []}],
        }});
        let read = |doc| builds(&[("ci.yml".into(), doc)]);
        let shared = read(summary.clone());
        assert_eq!(shared.by_site[at]["a"], [Some(0)]);
        assert_eq!(shared.by_site[at]["b"], [Some(0)]);
        summary["image"]["builders"][1] = builder("b", "svc-b");
        let uncertain = read(summary);
        assert_eq!(uncertain.by_site[at]["a"], [None]);
        assert_eq!(uncertain.by_site[at]["b"], [None]);
    }
}
