use crate::contract::{EnvironmentScope, EnvironmentValue, ReceiverIdentity};
use crate::contract::{Level, Pair, Reading};
use crate::iac::environment::Entry;
use crate::index::Export;
use crate::workspace::Repository;

use std::collections::BTreeMap;
use std::sync::Arc;

const PENDING: &str = "pending-workload-env:";

pub(crate) fn pending(variable: &str) -> String {
    format!("{PENDING}{variable}")
}

struct Scope<'a> {
    workload: Arc<str>,
    root: &'a str,
    entry: &'a Entry,
    certain: bool,
    through: Option<Level>,
    helm: Option<Helm<'a>>,
}

#[derive(Clone)]
struct Helm<'a> {
    chart: &'a str,
    file: &'a str,
    key: &'a str,
    environments: Arc<[String]>,
}

type Paths<'a> = BTreeMap<&'a str, Vec<Scope<'a>>>;
type Variables<'a> = BTreeMap<&'a str, Paths<'a>>;

pub(crate) struct Environments<'a> {
    scopes: BTreeMap<String, Variables<'a>>,
    manifests: BTreeMap<&'a str, &'a [crate::package::Manifest]>,
}

pub(crate) struct ScopedValue<'a> {
    pub value: Option<&'a str>,
    pub reason: String,
    pub container: &'a str,
    pub workload: &'a str,
    pub root: &'a str,
}

impl<'a> Environments<'a> {
    pub(crate) fn new(exports: &'a [Export], repositories: &[Repository]) -> Self {
        Self::from_links(exports, || super::execution_links(exports, repositories))
    }

    fn from_links<L: AsRef<[crate::contract::Link]>>(
        exports: &'a [Export],
        links: impl FnOnce() -> L,
    ) -> Self {
        if !exports
            .iter()
            .any(|e| e.iac.iter().any(|n| !n.environment.is_empty()))
        {
            return Self {
                scopes: BTreeMap::new(),
                manifests: BTreeMap::new(),
            };
        }
        let links = links();
        let mut builders = BTreeMap::<_, BTreeMap<_, bool>>::new();
        for link in links.as_ref() {
            // A repository is certain when any of its links for the key is: a model's choice
            // leaves the other names' links `ambiguous` beside the chosen one.
            *builders
                .entry((
                    link.consumer.clone(),
                    link.root.as_deref().unwrap_or(".").to_string(),
                    link.contract.clone(),
                ))
                .or_default()
                .entry(super::repository(&link.provider))
                .or_default() |= link.level != Level::Ambiguous;
        }
        let mut executions = BTreeMap::<_, Vec<_>>::new();
        for x in exports.iter().flat_map(|e| &e.executions) {
            executions
                .entry((x.workload.as_str(), x.root.as_str()))
                .or_default()
                .push((
                    x.repository.as_str(),
                    x.path.as_str(),
                    x.reason
                        .starts_with(super::CHART_IMAGE_RUNS)
                        .then_some(x.level),
                ));
        }
        let mut out = Self {
            scopes: BTreeMap::new(),
            manifests: (exports.iter())
                .map(|e| (e.repository.as_str(), e.manifests.as_slice()))
                .collect(),
        };
        for export in exports {
            let charts: BTreeMap<String, Arc<[String]>> = if export.iac.iter().any(super::chart_env)
            {
                (super::summaries(export).into_iter())
                    .filter(|(_, s)| !s.envs.is_empty())
                    .map(|(path, s)| (path, s.chart.into()))
                    .collect()
            } else {
                BTreeMap::new()
            };
            for node in &export.iac {
                if node.environment.is_empty() {
                    continue;
                }
                let helm = super::chart_env(node).then(|| Helm {
                    chart: &node.root,
                    file: &node.path,
                    key: &node.address,
                    environments: charts.get(&node.path).cloned().unwrap_or_else(|| [].into()),
                });
                let workload: Arc<str> = node.identity(&export.repository).into();
                let direct = executions.get(&(workload.as_ref(), node.root.as_str()));
                let mut images = BTreeMap::new();
                for entry in &node.environment {
                    let repositories = images.entry(entry.image.as_deref()).or_insert_with(|| {
                        entry
                            .image
                            .as_deref()
                            .and_then(super::evaluated)
                            .and_then(|i| {
                                builders.get(&(
                                    workload.to_string(),
                                    node.root.clone(),
                                    format!("image::{i}"),
                                ))
                            })
                            .map(|repos| {
                                repos
                                    .iter()
                                    .map(|(repo, certain)| (*repo, *certain))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    });
                    let paths = direct
                        .into_iter()
                        .flatten()
                        .map(|(repository, path, through)| {
                            (
                                *repository,
                                *path,
                                through.is_none_or(|l| l != Level::Ambiguous),
                                *through,
                            )
                        })
                        .chain(
                            repositories
                                .iter()
                                .map(|(r, certain)| (*r, ".", *certain, None)),
                        );
                    for (repository, path, certain, through) in paths {
                        out.scopes
                            .entry(repository.into())
                            .or_default()
                            .entry(&entry.name)
                            .or_default()
                            .entry(path)
                            .or_default()
                            .push(Scope {
                                workload: workload.clone(),
                                root: &node.root,
                                entry,
                                certain,
                                through,
                                helm: helm.clone(),
                            });
                    }
                }
            }
        }
        out
    }

    pub(crate) fn scoped_values(
        &self,
        repository: &str,
        site: &str,
        variable: &str,
    ) -> Vec<ScopedValue<'_>> {
        let mut entries = self.entries(repository, site, variable, false);
        if let Some(variables) = self.scopes.get(repository) {
            let unread = variables
                .keys()
                .filter(|name| {
                    name.strip_suffix('*')
                        .is_some_and(|prefix| variable.starts_with(prefix))
                })
                .flat_map(|name| self.entries(repository, site, name, false))
                .filter(|scope| {
                    !entries.iter().any(|exact| {
                        exact.workload == scope.workload
                            && exact.root == scope.root
                            && exact.entry.container == scope.entry.container
                    })
                })
                .collect::<Vec<_>>();
            entries.extend(unread);
        }
        entries
            .into_iter()
            .map(|scope| ScopedValue {
                value: scope
                    .entry
                    .value
                    .as_deref()
                    .filter(|_| scope.certain && scope.entry.contract.is_none()),
                reason: scope.reason(variable),
                container: &scope.entry.container,
                workload: &scope.workload,
                root: scope.root,
            })
            .collect()
    }

    fn values(
        &self,
        repository: &str,
        site: &str,
        variable: &str,
        helm: bool,
    ) -> Vec<(&str, String, Option<Level>)> {
        let scopes = (self.entries(repository, site, variable, helm).into_iter())
            .filter(|s| s.certain && s.entry.contract.is_none())
            .collect::<Vec<_>>();
        let charts = scopes.iter().filter_map(|s| s.helm.as_ref());
        let set: std::collections::HashSet<(&str, &str)> =
            charts.clone().map(|h| (h.chart, h.file)).collect();
        let every: BTreeMap<&str, &[String]> =
            charts.map(|h| (h.chart, &*h.environments)).collect();
        let mut values = scopes.iter().filter(|s| s.helm.is_some());
        let first = values.next().and_then(|s| s.entry.value.as_deref());
        let agreed = first.is_some()
            && values.all(|s| s.entry.value.as_deref() == first)
            && (every.iter()).all(|(chart, environments)| {
                (environments.iter()).all(|env| set.contains(&(*chart, env.as_str())))
            });
        let said = if agreed {
            Level::Declared
        } else {
            Level::Inferred
        };
        (scopes.into_iter())
            .filter_map(|s| {
                let value = s.entry.value.as_deref()?;
                Some((
                    value,
                    s.reason(variable),
                    s.helm
                        .as_ref()
                        .map(|_| s.through.map_or(said, |l| l.max(said))),
                ))
            })
            .collect()
    }

    fn targets(
        &self,
        repository: &str,
        site: &str,
        variable: &str,
        helm: bool,
    ) -> Vec<(&str, String)> {
        self.entries(repository, site, variable, helm)
            .into_iter()
            .filter(|s| s.certain)
            .filter_map(|s| Some((s.entry.contract.as_deref()?, s.reason(variable))))
            .collect()
    }

    fn receiver_values(
        &self,
        repository: &str,
        site: &str,
        variable: &str,
        helm: bool,
    ) -> Vec<EnvironmentValue> {
        self.entries(repository, site, variable, helm)
            .into_iter()
            .filter(|scope| scope.certain)
            .map(|scope| EnvironmentValue {
                scope: EnvironmentScope {
                    workload: scope.workload.to_string(),
                    root: scope.root.into(),
                    container: scope.entry.container.clone(),
                },
                value: scope.entry.value.clone(),
                target: scope.entry.contract.clone(),
                reason: scope.reason(variable),
            })
            .collect()
    }

    fn entries(&self, repository: &str, site: &str, variable: &str, helm: bool) -> Vec<&Scope<'a>> {
        let Some(path) = site
            .strip_prefix(repository)
            .and_then(|s| s.strip_prefix("::"))
            .and_then(|s| s.split("::").next())
        else {
            return Vec::new();
        };
        let Some(paths) = self
            .scopes
            .get(repository)
            .and_then(|variables| variables.get(variable))
        else {
            return Vec::new();
        };
        let owner = helm
            .then(|| self.manifests.get(repository))
            .flatten()
            .and_then(|manifests| crate::package::owner_of(manifests, path))
            .map(|m| m.path.rsplit_once('/').map_or(".", |(dir, _)| dir));
        let ancestors =
            std::iter::successors(Some(path), |p| p.rsplit_once('/').map(|(parent, _)| parent));
        let mut scopes: Vec<_> = std::iter::once(".")
            .chain(ancestors)
            .filter_map(|path| Some((path, paths.get(path)?)))
            .flat_map(|(path, scopes)| scopes.iter().map(move |s| (path, s)))
            .filter(|(path, s)| {
                s.helm.is_none() || (helm && (s.through.is_some() || owner == Some(*path)))
            })
            .map(|(_, s)| s)
            .collect();
        let owners: std::collections::HashSet<_> = scopes
            .iter()
            .filter(|s| s.helm.is_some() && s.through.is_none())
            .map(|s| s.workload.clone())
            .collect();
        scopes.retain(|s| s.through.is_none() || !owners.contains(&s.workload));
        scopes
    }
}

impl Scope<'_> {
    fn reason(&self, variable: &str) -> String {
        let key = self.helm.as_ref();
        let key = key.map_or(String::new(), |h| format!(", helm_env {}", h.key));
        format!(
            "workload:{} (root {}), env:{variable}{key}",
            self.workload, self.root
        )
    }
}

pub(super) fn resolve(
    exports: &mut [Export],
    repositories: &[Repository],
    links: &[crate::contract::Link],
) {
    let environments = Environments::from_links(exports, || links);
    let pairs = super::pairing::pairs(exports, repositories, &environments, links);
    let scoped = if environments.scopes.is_empty() {
        &[]
    } else {
        &*exports
    };
    let replacements = scoped
        .iter()
        .map(|export| {
            let resolve = |site: &str,
                           contract: &str,
                           via: Option<&str>,
                           operation: Option<&str>,
                           identity: Option<&ReceiverIdentity>| {
                let via = via?;
                let variable = via
                    .strip_prefix("env:")
                    .or_else(|| via.strip_prefix(PENDING))?;
                if !crate::contract::unresolved(contract) {
                    return None;
                }
                let kind = crate::contract::kind_of(contract)?;
                let helm = kind.prefix() == "channel";
                if let Some(identity) = identity
                    && let Some(values) =
                        kind.environment_identity(contract, identity, &|variable| {
                            environments.receiver_values(&export.repository, site, variable, helm)
                        })
                {
                    let values = values.into_iter().map(|(name, via)| (name, via, None));
                    return Some(values.collect::<Vec<_>>()).filter(|v| !v.is_empty());
                }
                type Sources = (std::collections::BTreeSet<String>, Option<Level>);
                let mut values = std::collections::BTreeMap::<String, Sources>::new();
                let repository = &export.repository;
                for (value, reason, level) in environments.values(repository, site, variable, helm)
                {
                    if let Some(name) = kind.environment_name(contract, value, operation) {
                        let (reasons, side) = values.entry(name).or_default();
                        reasons.insert(reason);
                        *side = [*side, level].into_iter().flatten().min();
                    }
                }
                for (target, reason) in environments.targets(repository, site, variable, helm) {
                    if kind.environment_target(contract, target, operation) {
                        values.entry(target.into()).or_default().0.insert(reason);
                    }
                }
                let values = values
                    .into_iter()
                    .map(|(name, (reasons, level))| {
                        (
                            name,
                            reasons.into_iter().collect::<Vec<_>>().join("; "),
                            level,
                        )
                    })
                    .collect::<Vec<_>>();
                (!values.is_empty()).then_some(values)
            };
            let providers = export
                .providers
                .iter()
                .map(|p| {
                    resolve(
                        &p.site,
                        &p.contract,
                        p.via.as_deref(),
                        p.method.as_deref(),
                        p.identity.as_ref(),
                    )
                })
                .collect::<Vec<_>>();
            let consumers = export
                .consumers
                .iter()
                .map(|c| {
                    c.contract.as_deref().and_then(|contract| {
                        resolve(
                            &c.site,
                            contract,
                            c.via.as_deref(),
                            c.method.as_deref(),
                            c.identity.as_ref(),
                        )
                    })
                })
                .collect::<Vec<_>>();
            (providers, consumers)
        })
        .collect::<Vec<_>>();
    for (e, (found, refused)) in exports.iter_mut().zip(pairs) {
        e.pairs = found;
        e.unpaired = refused;
    }
    for (export, (providers, consumers)) in exports.iter_mut().zip(replacements) {
        export.providers = std::mem::take(&mut export.providers)
            .into_iter()
            .zip(providers)
            .flat_map(|(p, replacements)| match replacements {
                None => vec![p],
                Some(values) => values
                    .into_iter()
                    .map(|(contract, via, level)| {
                        let mut p = p.clone();
                        let resource = contract.starts_with("resource::");
                        p.marks = environment_marks(&p.marks, level, resource, &via, &p.site);
                        p.contract = contract;
                        p.via = Some(via);
                        p
                    })
                    .collect(),
            })
            .collect();
        export.consumers = std::mem::take(&mut export.consumers)
            .into_iter()
            .zip(consumers)
            .flat_map(|(c, replacements)| match replacements {
                None => vec![c],
                Some(values) => values
                    .into_iter()
                    .map(|(contract, via, level)| {
                        let mut c = c.clone();
                        let resource = contract.starts_with("resource::");
                        c.marks = environment_marks(&c.marks, level, resource, &via, &c.site);
                        c.contract = Some(contract);
                        c.via = Some(via);
                        c
                    })
                    .collect(),
            })
            .collect();
        crate::index::sort_providers(&mut export.providers);
    }
    clear_pending(exports);
}

/// A side's marks once a workload's environment names it: its marks for `value` are replaced by
/// one `workload-env` mark whose variant follows `level`. `level` is the strongest of the sources
/// that give the name (`resolve`), each the weaker of what the chart's environments say and the
/// image link the value came through. A resource side gets `value` whatever they say.
fn environment_marks(
    marks: &[Reading],
    level: Option<Level>,
    resource: bool,
    via: &str,
    site: &str,
) -> Vec<Reading> {
    let value = |m: &Reading| {
        Pair::of(&m.origin, &m.variant).is_some_and(|p| p.fact() == meada_core::marks::Fact::Value)
    };
    debug_assert!(
        !marks.iter().any(value),
        "the side {site} has a mark for `value` before the workload's environment names it"
    );
    // A resource side is `inferred` whatever the environments say.
    let pair = match level {
        _ if resource => Some(Pair::WorkloadEnvValue),
        Some(Level::Exact | Level::Declared) => Some(Pair::WorkloadEnvAgreed),
        Some(Level::Decided) => Some(Pair::WorkloadEnvDecidedImage),
        Some(Level::Suggested) => Some(Pair::WorkloadEnvSuggestedImage),
        Some(Level::Inferred | Level::Ambiguous) => Some(Pair::WorkloadEnvValue),
        None => crate::contract::environment_reason(Some(via)).map(|_| Pair::WorkloadEnvValue),
    };
    let kept = marks.iter().filter(|m| !value(m)).cloned();
    kept.chain(pair.map(|p| p.read(via, site))).collect()
}

fn clear_pending(exports: &mut [Export]) {
    for export in exports {
        for via in export
            .providers
            .iter_mut()
            .map(|p| &mut p.via)
            .chain(export.consumers.iter_mut().map(|c| &mut c.via))
        {
            if via.as_deref().is_some_and(|via| via.starts_with(PENDING)) {
                *via = None;
            }
        }
        crate::index::sort_consumers(&mut export.consumers);
    }
}
