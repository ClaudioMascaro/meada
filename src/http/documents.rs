use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::{PROXY_VIA, contract, fits, gateway_path, route_fits, tail_fits, under};
use crate::contract::{Chosen, Link};
use crate::decisions::{Association, digest};
use crate::document::{Route, Server};
use crate::index::{Consumer, Document, Export, Provider};
use crate::items::Candidate;
use crate::workspace::Repository;
use meada_core::manifest::Serve;

struct Operation {
    site: String,
    doc: usize,
    route: usize,
    scoped: bool,
}

#[derive(Default)]
pub(crate) struct Index {
    routes: BTreeMap<String, Vec<Operation>>,
    serve: Serve,
}

impl Index {
    pub(super) fn new(repo: &Repository, docs: &[Document], scoped: impl Fn(&str) -> bool) -> Self {
        let mut routes = BTreeMap::<_, Vec<_>>::new();
        for (doc, source) in docs.iter().enumerate() {
            let scoped = scoped(&source.path);
            for (route, op) in source.summary.routes.iter().enumerate() {
                let site = format!("{}::{}::{}", repo.identity, source.path, op.label());
                routes.entry(op.contract()).or_default().push(Operation {
                    site,
                    doc,
                    route,
                    scoped,
                });
            }
        }
        Self {
            routes,
            serve: repo.config.serve.clone(),
        }
    }

    pub(crate) fn sites(&self) -> impl Iterator<Item = &String> {
        self.routes.values().flatten().map(|op| &op.site)
    }
}

fn bindings<'a>(route: &'a Route, doc: &'a Document) -> impl Iterator<Item = Option<&'a Server>> {
    let servers = route.servers(&doc.summary);
    servers
        .iter()
        .map(Some)
        .chain(servers.is_empty().then_some(None))
}

fn gateway(
    declared: Option<&Serve>,
    server: Option<&Server>,
    route: &Route,
) -> Option<(String, String)> {
    let prefix = server
        .map(|s| s.path.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| declared.and_then(|d| d.prefix.as_deref()));
    let strip = declared.and_then(|d| d.strip.as_deref());
    if prefix.is_none() && strip.is_none() {
        return None;
    }
    gateway_path(prefix, strip, &route.path)
}

/// The ordinary graph keeps one documented provider per contract. The picker also distinguishes
/// eligible descriptions in another document or behind a handler in a different service.
pub(crate) fn conflicts(
    repos: &[Repository],
    exports: &[Export],
    links: &[Link],
    retained: &HashSet<String>,
) -> HashMap<String, Vec<Candidate>> {
    let mut at = HashMap::<_, BTreeSet<_>>::new();
    for (n, e) in exports.iter().enumerate() {
        let index = &e.documented_http;
        for (target, operations) in &index.routes {
            let entry = (n, target.as_str());
            at.entry(target.clone()).or_default().insert(entry);
            for op in operations {
                let doc = &e.documents[op.doc];
                let route = &doc.summary.routes[op.route];
                let declared = op.scoped.then_some(&index.serve);
                for server in bindings(route, doc) {
                    if let Some((path, _)) = gateway(declared, server, route) {
                        at.entry(contract(&route.method, &path))
                            .or_default()
                            .insert(entry);
                    }
                }
            }
        }
    }
    let mut conflicts = HashMap::new();
    if at.is_empty() {
        return conflicts;
    }
    let mut by_call = HashMap::<_, Vec<_>>::new();
    for l in links {
        by_call
            .entry((l.item_site(), l.contract.as_str()))
            .or_default()
            .push(l);
    }
    for (from, owner) in repos.iter().zip(exports) {
        for c in &owner.consumers {
            let Some(key) = &c.contract else { continue };
            let deployed = urls(c, owner);
            let more;
            let targets = if let Some(urls) = deployed
                && urls.iter().any(|(_, request)| request != key)
            {
                more = std::iter::once(key)
                    .chain(urls.iter().map(|(_, request)| request))
                    .filter_map(|request| at.get(request))
                    .flatten()
                    .copied()
                    .collect::<BTreeSet<_>>();
                &more
            } else if let Some(targets) = at.get(key) {
                targets
            } else {
                continue;
            };
            let id = c.item_site();
            let reopened = retained.contains(id.as_ref());
            let ordinary = by_call
                .get(&(id.clone(), c.contract.as_deref().unwrap_or_default()))
                .map(Vec::as_slice)
                .unwrap_or_default();
            if ordinary.iter().any(|l| l.chosen() == Some(Chosen::Person)) {
                continue;
            }
            let via = c
                .via
                .as_deref()
                .unwrap_or_default()
                .split_ascii_whitespace()
                .next()
                .unwrap_or_default();
            let addressed = deployed.is_some()
                || via.starts_with("host:")
                || via.strip_prefix("env:").is_some_and(|key| {
                    from.config.declared_dir(key).is_some()
                        || from.config.peers_reading(key).next().is_some()
                });
            let mut docs = Vec::new();
            for &(n, target) in targets {
                let e = &exports[n];
                if ordinary.iter().any(|l| {
                    l.provider
                        .split_once("::")
                        .is_some_and(|(repo, _)| repo == e.repository)
                        && super::handler(exports, &l.provider)
                }) {
                    continue;
                }
                if !reopened
                    && !addressed
                    && !ordinary
                        .iter()
                        .any(|l| e.document_of(&l.provider).is_some())
                {
                    continue;
                }
                docs.extend(choices(c, from, owner, e, target).into_iter().map(
                    |(site, evidence)| Candidate {
                        repository: e.repository.clone(),
                        contract: target.into(),
                        site: site.into(),
                        detail: None,
                        document_evidence: evidence,
                    },
                ));
            }
            let handlers = ordinary
                .iter()
                .filter(|l| crate::http::handler(exports, &l.provider))
                .count();
            if !docs.is_empty() && (reopened || handlers + docs.len() > 1) {
                conflicts.insert(id.into_owned(), docs);
            }
        }
    }
    conflicts
}

/// A document vouches for a code route only at a URL served by its own operation.
pub(crate) fn host_origins<'a>(
    c: &'a Consumer,
    from: &'a Repository,
    export: &'a Export,
    provider: &'a Provider,
    host: &'a str,
) -> impl Iterator<Item = &'a str> {
    let eligible = std::cell::OnceCell::new();
    provider.hosts.iter().filter_map(move |(name, origin)| {
        if !name.eq_ignore_ascii_case(host) {
            return None;
        }
        let matches = origin == "meada.toml"
            || eligible
                .get_or_init(|| operations(c, from, export, &provider.contract, None))
                .keys()
                .any(|site| super::path_of(site, &export.repository) == Some(origin.as_str()));
        matches.then_some(origin.as_str())
    })
}

fn urls<'a>(c: &Consumer, owner: &'a Export) -> Option<&'a BTreeSet<(String, String)>> {
    let via = c.via.as_deref()?.split_ascii_whitespace().next()?;
    let variable = via.strip_prefix("env:")?;
    owner
        .http
        .as_ref()?
        .urls
        .get(&(c.site.clone(), variable.into()))
}

pub(crate) fn choices<'a>(
    consumer: &Consumer,
    from: &Repository,
    owner: &Export,
    export: &'a Export,
    target: &str,
) -> BTreeMap<&'a str, Vec<Association>> {
    let Some(urls) = urls(consumer, owner) else {
        return operations(consumer, from, export, target, None);
    };
    let direct = consumer
        .via
        .as_deref()
        .and_then(|v| v.split_ascii_whitespace().next())
        .and_then(|v| v.strip_prefix("env:"))
        .and_then(|v| from.config.declared_dir(v));
    let mut offers = if direct.is_some() {
        operations(consumer, from, export, target, None)
    } else {
        BTreeMap::new()
    };
    for (host, request) in urls {
        for (operation, evidence) in
            operations(consumer, from, export, target, Some((host, request)))
        {
            offers.entry(operation).or_default().extend(evidence);
        }
    }
    for evidence in offers.values_mut() {
        evidence.sort();
        evidence.dedup();
    }
    offers
}

fn operations<'a>(
    consumer: &Consumer,
    from: &Repository,
    export: &'a Export,
    target: &str,
    deployed: Option<(&str, &str)>,
) -> BTreeMap<&'a str, Vec<Association>> {
    let mut offers = BTreeMap::<&str, Vec<Association>>::new();
    let material_via = consumer.via.as_deref().unwrap_or("");
    let via = material_via
        .split_once(PROXY_VIA)
        .map_or(material_via, |(v, _)| v);
    let host = deployed
        .map(|(host, _)| host)
        .or_else(|| via.strip_prefix("host:"));
    let var = via.strip_prefix("env:").filter(|_| deployed.is_none());
    let dir = var.and_then(|v| from.config.declared_dir(v));
    let mut peers = var
        .into_iter()
        .flat_map(|v| from.config.peers_reading(v))
        .peekable();
    let named_peer = dir.is_none() && peers.peek().is_some();
    if named_peer && !peers.any(|p| p == export.repository) {
        return offers;
    }
    let matches = |candidate: &str| match deployed
        .map(|(_, target)| target)
        .or(consumer.contract.as_deref())
    {
        Some(wanted) => fits(candidate, wanted),
        None => match &consumer.lead {
            Some(lead) => tail_fits(candidate, consumer.method.as_deref(), &lead.path),
            None => route_fits(candidate, consumer.method.as_deref(), &consumer.fragments),
        },
    };
    let index = &export.documented_http;
    for p in index.routes.get(target).into_iter().flatten() {
        if let Some(dir) = dir
            && (from.identity != export.repository
                || dir != "." && !under(&p.site, &export.repository, dir))
        {
            continue;
        }
        let doc = &export.documents[p.doc];
        let route = &doc.summary.routes[p.route];
        let declared = p.scoped.then_some(&index.serve);
        for server in bindings(route, doc) {
            let origin = match (host, server.and_then(|s| s.host.as_deref())) {
                (None, _) => "",
                (Some(h), Some(s)) if h.eq_ignore_ascii_case(s) => doc.path.as_str(),
                (Some(h), None)
                    if declared
                        .is_some_and(|d| d.hosts.iter().any(|s| h.eq_ignore_ascii_case(s))) =>
                {
                    "meada.toml"
                }
                _ => continue,
            };
            let gateway = gateway(declared, server, route);
            let (path, reason) = if matches(target) && (host.is_none() || gateway.is_none()) {
                (target, "")
            } else if let Some((path, reason)) = &gateway
                && matches(&contract(&route.method, path))
            {
                (path.as_str(), reason.as_str())
            } else {
                continue;
            };
            let source = digest([
                "openapi",
                &export.repository,
                &p.site,
                target,
                material_via,
                if named_peer { "peer.base_url_env" } else { "" },
                dir.unwrap_or(""),
                origin,
                path,
                reason,
            ]);
            let source = match deployed {
                Some((host, request)) => digest(["deployment-url", &source, host, request]),
                None => source,
            };
            offers.entry(&p.site).or_default().push(Association {
                site: p.site.clone(),
                source,
            });
        }
    }
    for associations in offers.values_mut() {
        associations.sort();
        associations.dedup();
    }
    offers
}
