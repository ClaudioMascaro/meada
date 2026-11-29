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

fn builds(export: &Export) -> BTreeMap<String, Built> {
    export
        .configurations
        .iter()
        .filter_map(|(_, v)| v.get("image")?.get("built"))
        .filter_map(|v| serde_json::from_value::<Vec<Built>>(v.clone()).ok())
        .flatten()
        .map(|b| (b.at.clone(), b))
        .collect()
}

fn kept<'a>(
    export: &Export,
    built: &'a BTreeMap<String, Built>,
    links: &[&Link],
) -> Vec<Option<&'a Built>> {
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
            rows.push(p.at.as_ref().and_then(|at| built.get(at)));
        }
    }
    rows
}

fn directory(export: &Export, rows: &[Option<&Built>]) -> Result<String, NoDir> {
    if rows.is_empty() {
        return Err(NoDir::NoBuilder);
    }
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

pub(super) fn provider_dir(
    exports: &[Export],
    repo: &str,
    links: &[&Link],
) -> Result<String, NoDir> {
    let export = exports
        .iter()
        .find(|e| e.repository == repo)
        .ok_or(NoDir::NoBuilder)?;
    directory(export, &kept(export, &builds(export), links))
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
        .map(|e| (e.repository.as_str(), (e, builds(e))))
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
                    .map(move |row| (*link, row))
            })
            .collect();
        let multiple = rows.len() > 1
            && matches!(provider_dir(exports, repo, &links), Err(NoDir::Packages(_)));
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
pub(super) fn attach(exports: &mut [Export], repositories: &[crate::workspace::Repository]) {
    let links = super::execution_links(exports, repositories);
    let mut runs = BTreeMap::<String, Vec<Execution>>::new();
    for row in image_rows(exports, &links) {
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
