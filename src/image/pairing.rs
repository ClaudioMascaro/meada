//! A chart URL can select a package only when its host and image builders agree.
use super::config::{self, Summary};
use super::environment::Environments;
use super::rows::{self, NoDir};
use crate::contract::{Level, Link};
use crate::index::Export;
use crate::workspace::Repository;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub(crate) struct Pair {
    pub directory: String,
    pub prefix: String,
    pub bases: std::sync::Arc<BTreeSet<String>>,
    pub reason: String,
    pub sources: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unpaired {
    Disagree {
        env: String,
    },
    Unlisted {
        env: String,
        host: String,
    },
    ListedTwice {
        env: String,
        host: String,
        charts: Vec<String>,
    },
    ProviderLacks {
        env: String,
        chart: String,
    },
    Apart {
        dirs: Vec<String>,
    },
    Incomplete {
        file: String,
    },
    NoHost,
    Infrastructure,
    Peer,
    Uncertain {
        missing: &'static str,
        image: String,
    },
    NoDirectory {
        image: String,
    },
}

pub(crate) fn paired<'e>(
    exports: &'e [Export],
    repo: &str,
    site: &str,
    variable: &str,
) -> Option<&'e Pair> {
    exports
        .iter()
        .find(|e| e.repository == repo)?
        .pairs
        .get(&(site.to_owned(), variable.to_owned()))
}

fn absolute_base(value: &str) -> std::borrow::Cow<'_, str> {
    if value
        .split_once("://")
        .is_some_and(|(scheme, _)| !scheme.contains(['/', '?', '#']))
    {
        value.into()
    } else {
        format!("http://{value}").into()
    }
}

pub(crate) fn host_and_path(value: &str) -> Option<(String, String)> {
    if !value.is_ascii()
        || value.chars().any(char::is_whitespace)
        || ["{{", "${", "$("]
            .iter()
            .any(|unread| value.contains(unread))
    {
        return None;
    }
    let value = absolute_base(value);
    let (authority, path) = crate::http::base_url(&value)?;
    let host = if let Some((host, port)) = authority.split_once(':') {
        port.parse::<u16>().ok()?;
        host
    } else {
        authority
    };
    if host.is_empty() || host.ends_with('.') {
        return None;
    }
    Some((
        host.to_ascii_lowercase(),
        path.trim_end_matches('/').to_owned(),
    ))
}

struct Chart {
    file: String,
    summary: Summary,
}

impl Chart {
    fn dir(&self) -> &str {
        crate::config_values::parent(&self.file)
    }

    fn env(&self) -> Option<&str> {
        config::environment(self.file.rsplit('/').next()?).flatten()
    }

    fn active(&self, env: &str) -> bool {
        self.env().is_none_or(|e| e == env)
    }
}

type RunnerLinks<'a> = BTreeMap<&'a str, Vec<&'a Link>>;
type SitePairs = BTreeMap<(String, String), Pair>;
type Refusals = BTreeMap<String, Unpaired>;

struct Chain<'a> {
    exports: &'a [Export],
    repository: &'a str,
    charts: Vec<Chart>,
    links: &'a RunnerLinks<'a>,
}

#[derive(Default)]
struct Evidence {
    targets: BTreeSet<(String, String)>,
    reasons: BTreeSet<String>,
    sources: BTreeSet<String>,
    hosts: BTreeSet<String>,
}

impl Chain<'_> {
    fn pair(&self, variable: &str) -> Option<Result<(Pair, BTreeSet<String>), Unpaired>> {
        let mut values = Vec::new();
        let mut bases = BTreeSet::new();
        for chart in &self.charts {
            for map in &chart.summary.envs {
                for (_, value) in map.entries.iter().filter(|(v, _)| v == variable) {
                    let parsed = host_and_path(value);
                    if parsed.is_some() {
                        bases.insert(absolute_base(value).into_owned());
                    }
                    values.push((chart, &map.key, parsed));
                }
            }
        }
        if values.is_empty() {
            return None;
        }
        if let Some(chart) = self.charts.iter().find(|c| c.summary.incomplete_routes) {
            return Some(Err(Unpaired::Incomplete {
                file: chart.file.clone(),
            }));
        }
        let hosts: BTreeSet<_> = values
            .iter()
            .filter_map(|(_, _, hp)| Some(hp.as_ref()?.0.as_str()))
            .collect();
        let involved: BTreeSet<_> = values
            .iter()
            .map(|(c, ..)| c.dir())
            .chain(
                self.charts
                    .iter()
                    .filter(|c| {
                        c.summary
                            .hosts
                            .iter()
                            .any(|(_, h)| hosts.contains(h.as_str()))
                    })
                    .map(Chart::dir),
            )
            .collect();
        let mut environments: BTreeSet<_> = self
            .charts
            .iter()
            .filter(|c| involved.contains(c.dir()))
            .filter_map(Chart::env)
            .collect();
        if environments.is_empty() {
            environments.insert("values.yaml");
        }
        let mut result = Evidence::default();
        for env in environments {
            let names: BTreeSet<_> = values
                .iter()
                .filter(|(c, ..)| c.active(env))
                .map(|(_, _, hp)| hp.as_ref())
                .collect();
            if names.iter().all(|p| p.is_none()) {
                continue;
            }
            if names.len() != 1 {
                return Some(Err(Unpaired::Disagree { env: env.into() }));
            }
            let (host, path) = names.into_iter().flatten().next()?;
            let charts: Vec<_> = self
                .charts
                .iter()
                .filter(|c| c.active(env) && c.summary.hosts.iter().any(|(_, h)| h == host))
                .collect();
            let chart = match charts.as_slice() {
                [one] => one,
                [] => {
                    let absent = self.charts.iter().find(|c| {
                        c.summary.hosts.iter().any(|(_, h)| h == host)
                            && !self
                                .charts
                                .iter()
                                .any(|s| s.dir() == c.dir() && s.active(env))
                    });
                    return Some(Err(match absent {
                        Some(c) => Unpaired::ProviderLacks {
                            env: env.into(),
                            chart: c.dir().into(),
                        },
                        None => Unpaired::Unlisted {
                            env: env.into(),
                            host: host.clone(),
                        },
                    }));
                }
                _ => {
                    return Some(Err(Unpaired::ListedTwice {
                        env: env.into(),
                        host: host.clone(),
                        charts: charts.iter().map(|c| c.dir().to_owned()).collect(),
                    }));
                }
            };
            let inputs: Vec<_> = values
                .iter()
                .filter(|(c, ..)| c.active(env))
                .map(|(c, key, _)| (c.file.as_str(), key.as_str()))
                .collect();
            for (scope, _) in chart.summary.hosts.iter().filter(|(_, h)| h == host) {
                let base = (variable, env, host.as_str(), path.as_str());
                if let Err(cause) = self.builders(chart, scope, base, &inputs, &mut result) {
                    return Some(Err(cause));
                }
            }
            result.hosts.insert(host.clone());
        }
        if result.hosts.is_empty() {
            return Some(Err(Unpaired::NoHost));
        }
        if result.targets.len() != 1 {
            let dirs = result
                .targets
                .into_iter()
                .map(|(dir, prefix)| {
                    if prefix.is_empty() {
                        dir
                    } else {
                        format!("{dir} (base path {prefix})")
                    }
                })
                .collect();
            return Some(Err(Unpaired::Apart { dirs }));
        }
        let (directory, prefix) = result.targets.pop_first()?;
        let pair = Pair {
            directory,
            prefix,
            bases: bases.into(),
            reason: result.reasons.into_iter().collect::<Vec<_>>().join("; "),
            sources: result.sources,
        };
        Some(Ok((pair, result.hosts)))
    }

    fn builders(
        &self,
        chart: &Chart,
        scope: &str,
        (var, env, host, path): (&str, &str, &str, &str),
        inputs: &[(&str, &str)],
        result: &mut Evidence,
    ) -> Result<(), Unpaired> {
        if chart.summary.incomplete_images {
            return Err(Unpaired::Incomplete {
                file: chart.file.clone(),
            });
        }
        let runners = &chart.summary.runners;
        let all = scope.is_empty() && !runners.iter().any(|r| r.scope.is_empty());
        let mut found = false;
        let mut images = BTreeSet::new();
        for runner in runners.iter().filter(|r| all || r.scope == scope) {
            images.insert(runner.image.as_str());
            let site = format!("{}::{}::{}", self.repository, chart.file, runner.key);
            let Some(links) = self.links.get(site.as_str()) else {
                continue;
            };
            if runner.declared.is_none() {
                return Err(Unpaired::Uncertain {
                    missing: "helm_image",
                    image: runner.image.clone(),
                });
            }
            let dir = rows::provider_dir(self.exports, self.repository, links);
            if let Err(NoDir::Packages(dirs)) = &dir {
                return Err(Unpaired::Apart { dirs: dirs.clone() });
            }
            if links.iter().any(|l| l.level > Level::Declared) {
                return Err(Unpaired::Uncertain {
                    missing: "builder",
                    image: runner.image.clone(),
                });
            }
            let (dir, builders) = dir.map_err(|_| Unpaired::NoDirectory {
                image: runner.image.clone(),
            })?;
            for builder in builders {
                for &(file, key) in inputs {
                    result.sources.insert(crate::decisions::digest([
                        "chart-url",
                        self.repository,
                        var,
                        env,
                        file,
                        key,
                        &chart.file,
                        scope,
                        host,
                        path,
                        &runner.key,
                        &runner.image,
                        builder,
                        &dir,
                    ]));
                }
            }
            result.reasons.insert(format!("base URL from {var} in {env}, chart {} lists {host}{path}, image {} built from {dir}", chart.dir(),runner.image));
            result.targets.insert((dir, path.to_owned()));
            found = true;
        }
        if !found {
            let image = if images.is_empty() {
                format!("{} ({scope})", chart.dir())
            } else {
                images.into_iter().collect::<Vec<_>>().join(", ")
            };
            return Err(Unpaired::NoDirectory { image });
        }
        Ok(())
    }
}

pub(super) fn pairs(
    exports: &[Export],
    repositories: &[Repository],
    environments: &Environments<'_>,
    links: &[Link],
) -> Vec<(SitePairs, Refusals)> {
    let mut by_site = RunnerLinks::new();
    for l in links
        .iter()
        .filter(|l| super::repository(&l.consumer) == super::repository(&l.provider))
    {
        by_site.entry(&l.consumer).or_default().push(l);
    }
    exports
        .iter()
        .zip(repositories)
        .map(|(e, r)| {
            let mut pairs = SitePairs::new();
            let mut refused = Refusals::new();
            if r.config.helm_env.is_empty() {
                return (pairs, refused);
            }
            let mut calls = BTreeMap::<_, BTreeSet<_>>::new();
            for c in &e.consumers {
                if let Some(v) = crate::http::base_variable(c) {
                    calls.entry(v).or_default().insert(c.site.as_str());
                }
            }
            if calls.is_empty() {
                return (pairs, refused);
            }
            let chain = Chain {
                exports,
                repository: &e.repository,
                links: &by_site,
                charts: super::summaries(e)
                    .into_iter()
                    .filter(|(_, s)| {
                        !s.skip_chart_status && (!s.chart.is_empty() || s.incomplete_routes)
                    })
                    .map(|(file, summary)| Chart { file, summary })
                    .collect(),
            };
            for (var, sites) in calls {
                let Some(pair) = chain.pair(var) else {
                    continue;
                };
                if r.config.peers_reading(var).next().is_some() {
                    refused.insert(var.into(), Unpaired::Peer);
                    continue;
                }
                let (pair, hosts) = match pair {
                    Ok(found) => found,
                    Err(cause) => {
                        refused.insert(var.into(), cause);
                        continue;
                    }
                };
                for site in sites {
                    let agrees = environments
                        .scoped_values(&e.repository, site, var)
                        .iter()
                        .all(|v| {
                            v.value.and_then(host_and_path).is_some_and(|(host, path)| {
                                hosts.contains(&host) && path == pair.prefix
                            })
                        });
                    if agrees {
                        pairs.insert((site.into(), var.into()), pair.clone());
                    } else {
                        refused.insert(var.into(), Unpaired::Infrastructure);
                    }
                }
            }
            (pairs, refused)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::host_and_path;

    #[test]
    fn a_chart_with_omitted_hosts_or_envs_blocks_a_unique_pair() {
        let mut summary = super::Summary::default();
        summary.envs.push(super::config::ChartEnv {
            key: "env".into(),
            line: 1,
            entries: vec![("API_URL".into(), "https://api.example.com".into())],
        });
        summary.incomplete_routes = true;
        let chain = super::Chain {
            exports: &[],
            repository: "app",
            charts: vec![super::Chart {
                file: "charts/other/values.yaml".into(),
                summary,
            }],
            links: &super::RunnerLinks::new(),
        };
        assert!(chain.pair("UNRELATED_URL").is_none());
        assert!(matches!(
            chain.pair("API_URL"),
            Some(Err(super::Unpaired::Incomplete { file })) if file == "charts/other/values.yaml"
        ));
    }

    #[test]
    fn host_and_path_reads_what_it_can() {
        for (input, host, prefix) in [
            ("https://h/v1", "h", "/v1"),
            ("h/v1", "h", "/v1"),
            ("h/v1?next=https://example.com", "h", "/v1"),
            ("h:8080/v1", "h", "/v1"),
            (
                "https://H.Example.com:443/api/?x#y",
                "h.example.com",
                "/api",
            ),
            ("https://h/", "h", ""),
        ] {
            assert_eq!(host_and_path(input), Some((host.into(), prefix.into())));
        }
        for input in [
            "{{ x }}",
            "${X}",
            "$(X)",
            "https://u@h/",
            "https://h./",
            "https://hé.example/",
            "",
            " h",
            "ftp://h",
            "h:bad",
        ] {
            assert_eq!(host_and_path(input), None, "{input}");
        }
    }
}
