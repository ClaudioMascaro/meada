use super::{Http, PROXY_VIA, contract, fits, gateway_contracts, join, route};
use crate::contract::{ContractKind, Ends, Level, Link, Pair, Reading, ReceiverIdentity};
use crate::iac::Node;
use crate::image::{Image, environment::Environments};
use crate::index::{Consumer, Export, Gateway, Provider};
use crate::workspace::Repository;
use meada_core::export::Execution;
use std::collections::{BTreeMap, BTreeSet};

type LinkKey = (String, String, String);
type Aliases = BTreeMap<(String, String), Vec<Gateway>>;
// ponytail: sixteen source-file ceilings cover ordinary route tables; fan-out must not
// multiply a hostile long route by every Ingress rule without bound.
const ALIAS_BYTES_MAX: usize = 16 << 20;

#[derive(Clone, Default)]
pub(crate) struct Prepared {
    pub(super) links: Vec<Link>,
    explained: BTreeSet<LinkKey>,
    conflicts: BTreeSet<LinkKey>,
    sources: BTreeMap<LinkKey, BTreeSet<String>>,
    pub(super) urls: BTreeMap<(String, String), BTreeSet<(String, String)>>,
}

impl Prepared {
    fn bind_url(&mut self, site: &str, variable: &str, host: &str, target: &str) {
        self.urls
            .entry((site.into(), variable.into()))
            .or_default()
            .insert((host.to_ascii_lowercase(), target.into()));
    }

    pub(crate) fn sources(
        &self,
        call: &str,
        site: &str,
        contract: &str,
    ) -> impl Iterator<Item = &String> {
        self.sources
            .get(&(call.into(), site.into(), contract.into()))
            .into_iter()
            .flatten()
    }

    pub(crate) fn conflict(&self, link: &Link) -> bool {
        self.conflicts.contains(&key(link))
    }

    pub(super) fn explains(&self, link: &Link) -> bool {
        self.explained.contains(&key(link))
    }
}

fn key(link: &Link) -> LinkKey {
    (
        link.consumer.clone(),
        link.provider.clone(),
        link.contract.clone(),
    )
}

fn service_name(host: &str) -> Option<(&str, Option<&str>)> {
    let host = hostname(host)?;
    let label = |s: &str| {
        !s.is_empty()
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !s.starts_with('-')
            && !s.ends_with('-')
    };
    let parts = host.split('.').collect::<Vec<_>>();
    match parts.as_slice() {
        [service] if label(service) => Some((service, None)),
        [service, namespace] if label(service) && label(namespace) => {
            Some((service, Some(namespace)))
        }
        [service, namespace, "svc"] if label(service) && label(namespace) => {
            Some((service, Some(namespace)))
        }
        [service, namespace, "svc", "cluster", "local"] if label(service) && label(namespace) => {
            Some((service, Some(namespace)))
        }
        _ => None,
    }
}

fn hostname(host: &str) -> Option<&str> {
    let host = match host.rsplit_once(':') {
        Some((host, port)) => {
            port.parse::<u16>().ok()?;
            host
        }
        None => host,
    };
    Some(host.strip_suffix('.').unwrap_or(host))
}

fn namespace(node: &Node) -> Option<&str> {
    let (_, rest) = node.address.split_once('/')?;
    Some(
        rest.split_once('/')
            .map_or("default", |(namespace, _)| namespace),
    )
}

fn inside(site: &str, repository: &str, path: &str) -> bool {
    site.strip_prefix(repository)
        .and_then(|s| s.strip_prefix("::"))
        .and_then(|s| s.split("::").next())
        .is_some_and(|file| {
            path == "."
                || file == path
                || file.strip_prefix(path).is_some_and(|p| p.starts_with('/'))
        })
}

struct Location<'a> {
    export: &'a Export,
    node: &'a Node,
}

struct Routing<'a> {
    exports: &'a [Export],
    ingress_ready: bool,
    sources: std::cell::RefCell<BTreeMap<LinkKey, BTreeSet<String>>>,
    providers: Vec<(&'a Repository, &'a Provider)>,
    executions: Vec<Execution>,
    images: BTreeMap<(String, String, String), BTreeSet<String>>,
    nodes: BTreeMap<(String, String), Location<'a>>,
    selected: BTreeMap<(&'a str, &'a str, &'a str), Vec<&'a Node>>,
}

impl<'a> Routing<'a> {
    fn new(exports: &'a [Export], repositories: &'a [Repository]) -> Self {
        let providers = exports
            .iter()
            .zip(repositories)
            .flat_map(|(e, r)| e.providers.iter().map(move |p| (r, p)))
            .collect::<Vec<_>>();
        let mut links = crate::image::execution_links(exports, repositories);
        let mut multiple_containers = BTreeMap::new();
        for export in exports {
            for (node, _, _) in crate::image::images(export) {
                multiple_containers
                    .entry((node.identity(&export.repository), node.root.clone()))
                    .and_modify(|multiple| *multiple = true)
                    .or_insert(false);
            }
        }
        // A builder cannot identify which container serves a route, even when its sibling has no builder.
        links.retain(|link| {
            let key = (
                link.consumer.clone(),
                link.root.clone().unwrap_or_else(|| ".".into()),
            );
            multiple_containers.get(&key) != Some(&true)
        });
        let mut images = BTreeMap::<_, BTreeSet<_>>::new();
        for link in links
            .iter()
            .filter(|l| l.contract.starts_with("image::") && l.level != Level::Ambiguous)
        {
            images
                .entry((
                    link.consumer.clone(),
                    link.root.clone().unwrap_or_else(|| ".".into()),
                    crate::image::repository(&link.provider).into(),
                ))
                .or_default()
                .insert(link.contract.clone());
        }
        let nodes: BTreeMap<_, Location> = exports
            .iter()
            .flat_map(|export| {
                export.iac.iter().map(move |node| {
                    (
                        (node.identity(&export.repository), node.root.clone()),
                        Location { export, node },
                    )
                })
            })
            .collect();
        let executions = Image
            .executions(exports, &links)
            .into_iter()
            .filter(|x| x.level != Level::Ambiguous)
            .filter(|x| {
                (nodes.get(&(x.workload.clone(), x.root.clone())))
                    .is_none_or(|l| !crate::image::chart_env(l.node))
            })
            .collect();
        let mut selected = BTreeMap::<_, Vec<_>>::new();
        for export in exports {
            let nodes = export
                .iac
                .iter()
                .map(|n| ((n.root.as_str(), n.address.as_str()), n))
                .collect::<BTreeMap<_, _>>();
            for reference in &export.iac_references {
                if reference
                    .via
                    .as_deref()
                    .is_some_and(|v| v.starts_with("selector "))
                    && let Some(node) =
                        nodes.get(&(reference.root.as_str(), reference.target.as_str()))
                {
                    selected
                        .entry((
                            export.repository.as_str(),
                            reference.root.as_str(),
                            reference.source.as_str(),
                        ))
                        .or_default()
                        .push(*node);
                }
            }
        }
        Self {
            exports,
            ingress_ready: true,
            images,
            sources: Default::default(),
            providers,
            executions,
            nodes,
            selected,
        }
    }

    fn aliases(&self) -> Option<Aliases> {
        let mut aliases = BTreeMap::<_, Vec<_>>::new();
        let mut room = ALIAS_BYTES_MAX;
        for export in self.exports {
            for node in &export.iac {
                for ingress in &node.ingress {
                    let Some(service) = export.iac.iter().find(|s| {
                        s.root == node.root && s.address == ingress.service && s.ty == "Service"
                    }) else {
                        continue;
                    };
                    let selected = self.selected.get(&(
                        export.repository.as_str(),
                        service.root.as_str(),
                        service.address.as_str(),
                    ));
                    for workload in selected.into_iter().flatten() {
                        for execution in self.running(export, workload) {
                            for (repo, provider) in &self.providers {
                                if repo.identity == execution.repository
                                    && inside(&provider.site, &repo.identity, &execution.path)
                                    && let Some((_, path)) = route(&provider.contract)
                                {
                                    let bytes = provider.site.len()
                                        + provider.contract.len()
                                        + path.len()
                                        + 2 * ingress.prefix.len()
                                        + export.repository.len()
                                        + node.path.len()
                                        + node.address.len()
                                        + 32;
                                    room = room.checked_sub(bytes)?;
                                    aliases
                                        .entry((provider.site.clone(), provider.contract.clone()))
                                        .or_default()
                                        .push(Gateway {
                                            path: join(&ingress.prefix, path),
                                            reason: format!(
                                                "Ingress {} prefix {}",
                                                node.identity(&export.repository),
                                                ingress.prefix
                                            ),
                                            origin: Pair::IngressPathLiteral,
                                            at: format!("{}:{}", node.path, node.line),
                                        });
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(aliases)
    }

    fn location(&self, workload: &str, root: &str) -> Option<&Location<'a>> {
        self.nodes.get(&(workload.into(), root.into()))
    }

    fn callers(&self, repository: &str, site: &str) -> Vec<&Location<'a>> {
        self.executions
            .iter()
            .filter(|x| x.repository == repository && inside(site, repository, &x.path))
            .filter_map(|x| self.location(&x.workload, &x.root))
            .collect()
    }

    fn running(&self, export: &Export, workload: &Node) -> Vec<&Execution> {
        let identity = workload.identity(&export.repository);
        self.executions
            .iter()
            .filter(|x| x.workload == identity && x.root == workload.root)
            .collect()
    }

    fn services(
        &self,
        host: &str,
        caller: Option<&Location>,
        from: &Repository,
    ) -> Vec<(&Export, &Node)> {
        let dns = service_name(host);
        let Some(compose_name) = hostname(host) else {
            return Vec::new();
        };
        self.exports
            .iter()
            .flat_map(|export| export.iac.iter().map(move |node| (export, node)))
            .filter(|(export, node)| {
                if node.ty == "Service" && node.address.starts_with("Service/") {
                    let Some((name, wanted_namespace)) = dns else {
                        return false;
                    };
                    node.name.as_deref() == Some(name)
                        && wanted_namespace.is_none_or(|ns| namespace(node) == Some(ns))
                        && caller.is_none_or(|c| {
                            c.node.ty != "service"
                                && c.export.repository == export.repository
                                && c.node.root == node.root
                                && (wanted_namespace.is_some()
                                    || namespace(c.node) == namespace(node))
                        })
                } else if node.ty == "service"
                    && node
                        .address
                        .strip_prefix("services.")
                        .is_some_and(|name| name.eq_ignore_ascii_case(compose_name))
                {
                    caller.map_or(export.repository == from.identity, |c| {
                        c.node.ty == "service"
                            && c.export.repository == export.repository
                            && c.node.root == node.root
                            && (c.node.address == node.address
                                || export.iac_references.iter().any(|r| {
                                    r.root == node.root
                                        && r.source == c.node.address
                                        && r.target == node.address
                                        && r.via
                                            .as_deref()
                                            .is_some_and(|v| v.starts_with("networks."))
                                }))
                    })
                } else {
                    false
                }
            })
            .collect()
    }

    #[expect(clippy::too_many_arguments)]
    fn through_service(
        &self,
        service_export: &Export,
        service: &Node,
        consumer: &Consumer,
        prefix: Option<(&str, &str)>,
        origins: &[&str],
        reason: &str,
        target: &Reading,
    ) -> Vec<Link> {
        let Some(wanted) = consumer.contract.as_deref() else {
            return Vec::new();
        };
        let bound = meada_core::marks::level(&consumer.marks);
        let selected = if service.ty == "service" {
            vec![service]
        } else {
            self.selected
                .get(&(
                    service_export.repository.as_str(),
                    service.root.as_str(),
                    service.address.as_str(),
                ))
                .cloned()
                .unwrap_or_default()
        };
        let mut candidates = Vec::new();
        for workload in selected {
            for execution in self.running(service_export, workload) {
                for &(repo, provider) in &self.providers {
                    if repo.identity != execution.repository
                        || !inside(&provider.site, &repo.identity, &execution.path)
                    {
                        continue;
                    }
                    // The form: equal names, the Ingress prefix joined to the route, or a gateway's.
                    let (form, gateway) = if fits(&provider.contract, wanted) {
                        (Pair::NameEqual.read(wanted, &consumer.site), None)
                    } else if let Some((prefix, at)) = prefix {
                        let Some((method, path)) = route(&provider.contract) else {
                            continue;
                        };
                        if !fits(&contract(method, &join(prefix, path)), wanted) {
                            continue;
                        }
                        (Pair::IngressPathLiteral.read(prefix, at), None)
                    } else {
                        let Some((_, g)) =
                            gateway_contracts(provider).find(|(g, _)| fits(g, wanted))
                        else {
                            continue;
                        };
                        (g.mark(), Some(g.reason.as_str()))
                    };
                    let reason =
                        gateway.map_or_else(|| reason.into(), |why| format!("{reason}; {why}"));
                    let reason = if route(&provider.contract)
                        .is_some_and(|(method, _)| method == super::ANY)
                    {
                        format!("{reason}; any method")
                    } else {
                        reason
                    };
                    let backend_images = self.images.get(&(
                        execution.workload.clone(),
                        execution.root.clone(),
                        execution.repository.clone(),
                    ));
                    let fields = [
                        "deployment",
                        service_export.repository.as_str(),
                        wanted,
                        &execution.repository,
                        &execution.path,
                    ];
                    let route = [
                        service.path.as_str(),
                        &service.root,
                        &service.address,
                        &workload.path,
                        &workload.address,
                        workload.image.as_ref().map_or("", |i| i.text.as_str()),
                        &provider.contract,
                    ];
                    let source = crate::decisions::digest(
                        fields
                            .into_iter()
                            .chain(origins.iter().copied())
                            .chain(route)
                            .chain(backend_images.into_iter().flatten().map(String::as_str)),
                    );
                    self.sources
                        .borrow_mut()
                        .entry((consumer.site.clone(), provider.site.clone(), wanted.into()))
                        .or_default()
                        .insert(source);
                    let ends = Ends {
                        provider: meada_core::marks::level(&provider.marks),
                        consumer: bound,
                    };
                    candidates.push(Link::read(
                        consumer.site.clone(),
                        provider.site.clone(),
                        wanted.into(),
                        vec![target.clone(), form],
                        ends,
                        reason,
                    ));
                }
            }
        }
        {
            let direct = candidates
                .iter()
                .filter_map(|l| {
                    self.providers
                        .iter()
                        .find(|(_, p)| p.site == l.provider && fits(&p.contract, wanted))
                        .map(|(r, _)| r.identity.as_str())
                })
                .collect::<BTreeSet<_>>();
            candidates.retain(|l| {
                self.providers.iter().any(|(r, p)| {
                    p.site == l.provider
                        && (!direct.contains(r.identity.as_str()) || fits(&p.contract, wanted))
                })
            });
        }
        candidates
    }

    fn links(
        &self,
        consumer: &Consumer,
        from: &Repository,
        host: &str,
        caller: Option<&Location>,
        evidence: Option<&str>,
    ) -> Option<Vec<Link>> {
        let wanted = consumer.contract.as_deref()?;
        let (_, path) = route(wanted)?;
        let host = host.to_ascii_lowercase();
        let host_without_port = host
            .rsplit_once(':')
            .filter(|(_, p)| p.parse::<u16>().is_ok())
            .map_or(host.as_str(), |(h, _)| h);
        let mut ingresses = self
            .exports
            .iter()
            .flat_map(|e| {
                e.iac
                    .iter()
                    .flat_map(move |n| n.ingress.iter().map(move |r| (e, n, r)))
            })
            .filter(|(_, _, r)| {
                r.host == host_without_port
                    && (r.prefix.is_empty()
                        || path == r.prefix
                        || path
                            .strip_prefix(&r.prefix)
                            .is_some_and(|p| p.starts_with('/')))
            })
            .collect::<Vec<_>>();
        if !ingresses.is_empty() {
            if !self.ingress_ready {
                return None;
            }
            let longest = ingresses
                .iter()
                .map(|(_, _, r)| r.prefix.len())
                .max()
                .unwrap_or(0);
            ingresses.retain(|(_, _, r)| r.prefix.len() == longest);
            let routes = ingresses
                .iter()
                .map(|(e, n, r)| {
                    let service = e
                        .iac
                        .iter()
                        .find(|s| s.root == n.root && s.address == r.service && s.ty == "Service");
                    service
                        .into_iter()
                        .flat_map(|s| {
                            let mut reason = format!(
                                "Ingress {} (root {}) prefix {} through Service {} (root {})",
                                n.identity(&e.repository),
                                n.root,
                                if r.prefix.is_empty() { "/" } else { &r.prefix },
                                s.identity(&e.repository),
                                s.root
                            );
                            if let Some(evidence) = evidence {
                                reason.push_str(&format!("; {evidence}"));
                            }
                            let ingress = n.identity(&e.repository);
                            let target = Pair::IngressLiteral.read(ingress, &consumer.site);
                            let at = format!("{}:{}", n.path, n.line);
                            self.through_service(
                                e,
                                s,
                                consumer,
                                Some((&r.prefix, &at)),
                                &[&host, &n.path, &n.root, &n.address, &r.prefix, &r.service],
                                &reason,
                                &target,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            return settle(routes);
        }
        let services = self.services(&host, caller, from);
        let routes = services
            .iter()
            .map(|(export, node)| {
                let (kind, pair) = if node.ty == "service" {
                    ("Compose service", Pair::ComposeServiceLiteral)
                } else {
                    ("Service", Pair::KubeServiceLiteral)
                };
                let target = pair.read(node.identity(&export.repository), &consumer.site);
                let mut reason = format!(
                    "{kind} {} (root {})",
                    node.identity(&export.repository),
                    node.root
                );
                if let Some(evidence) = evidence {
                    reason.push_str(&format!("; {evidence}"));
                }
                self.through_service(export, node, consumer, None, &[&host], &reason, &target)
            })
            .collect();
        settle(routes)
    }
}

fn settle(routes: Vec<Vec<Link>>) -> Option<Vec<Link>> {
    // A route that resolves to nothing is one more candidate Meada could not resolve.
    let unknown = routes.iter().any(Vec::is_empty);
    let found = (routes.into_iter().flatten())
        .map(|mut link| {
            if unknown {
                link.contest();
            }
            link
        })
        .collect::<Vec<_>>();
    (!found.is_empty()).then_some(found)
}

pub(crate) fn base_url(value: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = value.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..at];
    if host.is_empty() || host.contains('@') || host.chars().any(char::is_whitespace) {
        return None;
    }
    let path = rest[at..].split(['?', '#']).next().unwrap_or_default();
    Some((host, path))
}

fn workload_url<'a>(consumer: &'a Consumer, raw: &str) -> Option<(&'a str, String, String)> {
    let wanted = consumer.contract.as_deref().and_then(route);
    if let Some(ReceiverIdentity::HttpBase { strips, suffix }) = &consumer.identity {
        let method = wanted
            .map(|(method, _)| method)
            .or(consumer.method.as_deref())?;
        let base = strips.iter().fold(raw, |base, op| op.apply(base));
        let url = format!("{base}{suffix}");
        let (host, path) = base_url(&url)?;
        return Some((method, host.into(), path.into()));
    }
    let (method, path) = wanted?;
    let (host, base) = base_url(raw)?;
    Some((method, host.into(), join(base, path)))
}

// A deployment prefix can reach the same handler through another registration.
fn use_direct_contracts(
    links: &mut [Link],
    direct: usize,
    exports: &[Export],
    sources: &mut BTreeMap<LinkKey, BTreeSet<String>>,
) {
    if direct == 0 {
        return;
    }
    let (direct, deployment) = links.split_at_mut(direct);
    let handlers: BTreeMap<_, _> = direct
        .iter()
        .filter(|l| super::handler(exports, &l.provider))
        .map(|l| (l.provider.as_str(), &l.contract))
        .collect();
    for link in deployment {
        let Some(contract) = handlers.get(link.provider.as_str()) else {
            continue;
        };
        if **contract != link.contract {
            let evidence = sources.remove(&key(link));
            link.contract.clone_from(contract);
            if let Some(evidence) = evidence {
                sources.entry(key(link)).or_default().extend(evidence);
            }
        }
    }
}

fn collapse(mut links: Vec<Link>) -> Vec<Link> {
    let mut grouped = BTreeMap::<LinkKey, (Link, BTreeSet<String>)>::new();
    for link in links.drain(..) {
        let reason = link.reason.clone();
        let entry = grouped
            .entry(key(&link))
            .or_insert_with(|| (link.clone(), BTreeSet::new()));
        // Two ways to one link are alternatives: the stronger is kept whole, with its marks, and
        // the one held already on a tie.
        if link.level < entry.0.level {
            entry.0 = link;
        }
        entry.1.insert(reason);
    }
    let mut links = grouped
        .into_values()
        .map(|(mut link, reasons)| {
            link.reason = reasons.into_iter().collect::<Vec<_>>().join("; ");
            link
        })
        .collect::<Vec<_>>();
    let counts = links
        .iter()
        .fold(BTreeMap::<_, usize>::new(), |mut counts, l| {
            *counts.entry(l.contract.clone()).or_default() += 1;
            counts
        });
    for link in &mut links {
        if counts[&link.contract] > 1 {
            link.contest();
        }
    }
    links
}

fn compare(
    mut links: Vec<Link>,
    direct: usize,
    exports: &[Export],
    sources: &mut BTreeMap<LinkKey, BTreeSet<String>>,
    conflicts: &mut BTreeSet<LinkKey>,
) -> (Vec<Link>, bool) {
    use_direct_contracts(&mut links, direct, exports, sources);
    let mut links = collapse(links);
    let distinct = links
        .iter()
        .map(|l| &l.provider)
        .collect::<BTreeSet<_>>()
        .len();
    let competing = distinct > 1
        && links
            .iter()
            .map(|l| &l.contract)
            .collect::<BTreeSet<_>>()
            .len()
            > 1;
    if competing {
        for l in &mut links {
            l.contest();
            conflicts.insert(key(l));
        }
    }
    (links, competing)
}

// The explicit directory always sees the original request. Only the chart request takes its prefix.
fn configured(
    consumer: &Consumer,
    repo: &Repository,
    providers: &[(&Repository, &Provider)],
    exports: &[Export],
    pair: Option<&crate::image::pairing::Pair>,
    sources: &mut BTreeMap<LinkKey, BTreeSet<String>>,
) -> (Vec<Link>, usize, Vec<Consumer>) {
    let direct = super::base_variable(consumer)
        .and_then(|v| repo.config.declared_dir(v))
        .is_some();
    let mut links = if direct {
        super::match_routes(consumer, repo, providers, exports, None)
    } else {
        Vec::new()
    };
    let direct = links.len();
    let mut resolved = Vec::new();
    if let Some(pair) = pair
        && let Some((method, _, path)) =
            workload_url(consumer, &format!("http://chart{}", pair.prefix))
    {
        let mut request = consumer.clone();
        request.contract = Some(contract(method, &path));
        let chart = super::match_routes(&request, repo, providers, exports, Some(pair));
        resolved.push(request);
        for link in chart {
            sources
                .entry(key(&link))
                .or_default()
                .extend(pair.sources.iter().cloned());
            links.push(link);
        }
    }
    (links, direct, resolved)
}

pub(super) fn ordinary(
    consumer: &Consumer,
    repo: &Repository,
    providers: &[(&Repository, &Provider)],
    exports: &[Export],
) -> Vec<Link> {
    let pair = super::base_variable(consumer)
        .and_then(|v| crate::image::pairing::paired(exports, &repo.identity, &consumer.site, v));
    if pair.is_none() {
        return super::match_routes(consumer, repo, providers, exports, None);
    }
    let mut sources = BTreeMap::new();
    let (links, direct, _) = configured(consumer, repo, providers, exports, pair, &mut sources);
    compare(links, direct, exports, &mut sources, &mut BTreeSet::new()).0
}

pub(super) fn prepare(exports: &mut [Export], repositories: &[Repository]) {
    let is_http = |c: &Consumer| {
        c.contract.as_deref().and_then(route).is_some()
            || matches!(c.identity, Some(ReceiverIdentity::HttpBase { .. }))
    };
    if !exports.iter().any(|e| e.consumers.iter().any(is_http)) {
        return;
    }
    if !exports.iter().any(|e| {
        !e.pairs.is_empty()
            || e.iac.iter().any(|n| {
                n.ty == "Service"
                    || n.ty == "service"
                    || !n.ingress.is_empty()
                    || !n.environment.is_empty()
            })
    }) {
        return;
    }
    let environments = Environments::new(exports, repositories);
    let mut routing = Routing::new(exports, repositories);
    let aliases = routing.aliases();
    routing.ingress_ready = aliases.is_some();
    let mut aliases = aliases.unwrap_or_default();
    let mut prepared = Vec::new();
    let mut replacements = Vec::new();
    for (export, repo) in exports.iter().zip(repositories) {
        let mut out = Prepared::default();
        let mut consumers = Vec::new();
        for consumer in &export.consumers {
            if !is_http(consumer) {
                consumers.push(consumer.clone());
                continue;
            };
            let via = consumer.via.as_deref().unwrap_or_default();
            let (via, proxy) = via
                .split_once(PROXY_VIA)
                .map_or((via, None), |(v, p)| (v, Some(p)));
            if let Some(variable) = via.strip_prefix("env:") {
                let scoped =
                    environments.scoped_values(&export.repository, &consumer.site, variable);
                let pair = crate::image::pairing::paired(
                    exports,
                    &repo.identity,
                    &consumer.site,
                    variable,
                );
                if !scoped.is_empty() || pair.is_some() {
                    let (mut links, direct, mut resolved) = configured(
                        consumer,
                        repo,
                        &routing.providers,
                        exports,
                        pair,
                        &mut routing.sources.borrow_mut(),
                    );
                    if let Some(pair) = pair {
                        for base in pair.bases.iter() {
                            if let Some((method, host, path)) = workload_url(consumer, base) {
                                out.bind_url(
                                    &consumer.site,
                                    variable,
                                    &host,
                                    &contract(method, &path),
                                );
                            }
                        }
                    }
                    for value in scoped {
                        let Some((method, host, path)) =
                            value.value.and_then(|raw| workload_url(consumer, raw))
                        else {
                            continue;
                        };
                        let mut consumer = consumer.clone();
                        let target = contract(method, &path);
                        out.bind_url(&consumer.site, variable, &host, &target);
                        consumer.contract = Some(target);
                        let caller = routing.location(value.workload, value.root);
                        let found = routing
                            .links(&consumer, repo, &host, caller, Some(&value.reason))
                            .unwrap_or_else(|| {
                                let mut by_host = consumer.clone();
                                by_host.via = Some(format!(
                                    "host:{host}{}",
                                    proxy.map_or_else(String::new, |p| format!("{PROXY_VIA}{p}"))
                                ));
                                Http.link(&by_host, repo, &routing.providers, exports)
                                    .into_iter()
                                    .map(|mut l| {
                                        // The base was completed from the deployment's value.
                                        let completed = Pair::WorkloadEnvCompleted;
                                        l.add(completed.read(variable, value.workload));
                                        l.reason.push_str(&format!("; {}", value.reason));
                                        l
                                    })
                                    .collect()
                            });
                        for link in &found {
                            let source = crate::decisions::digest([
                                "workload-env",
                                value.workload,
                                value.root,
                                value.container,
                                variable,
                                &link.contract,
                                &host,
                                &path,
                            ]);
                            routing
                                .sources
                                .borrow_mut()
                                .entry(key(link))
                                .or_default()
                                .insert(source);
                        }
                        links.extend(found);
                        resolved.push(consumer);
                    }
                    let (links, competing) = compare(
                        links,
                        direct,
                        exports,
                        &mut routing.sources.borrow_mut(),
                        &mut out.conflicts,
                    );
                    if direct > 0 {
                        resolved.clear();
                    } else if competing {
                        // One expression can have a separate effective URL in each deployment.
                        resolved.truncate(1);
                    }
                    out.explained.extend(links.iter().map(key));
                    out.links.extend(links);
                    if resolved.is_empty() {
                        consumers.push(consumer.clone());
                    } else {
                        crate::index::sort_consumers(&mut resolved);
                        resolved.dedup_by(|a, b| {
                            a.site == b.site
                                && a.contract == b.contract
                                && a.via == b.via
                                && a.root == b.root
                        });
                        consumers.extend(resolved);
                    }
                    continue;
                }
            }
            consumers.push(consumer.clone());
            let mut inferred = false;
            let links = if let Some(host) = via.strip_prefix("host:") {
                let callers = routing.callers(&export.repository, &consumer.site);
                let callers = if callers.is_empty() {
                    vec![None]
                } else {
                    callers.into_iter().map(Some).collect()
                };
                let mut links = Vec::new();
                for caller in callers {
                    if let Some(found) = routing.links(consumer, repo, host, caller, None) {
                        inferred = true;
                        links.extend(found);
                    }
                }
                if inferred {
                    links.extend(Http.link(consumer, repo, &routing.providers, exports));
                    collapse(links)
                } else {
                    Http.link(consumer, repo, &routing.providers, exports)
                }
            } else {
                Http.link(consumer, repo, &routing.providers, exports)
            };
            if inferred {
                out.explained.extend(links.iter().map(key));
            }
            out.links.extend(links);
        }
        crate::index::sort_consumers(&mut consumers);
        out.sources = routing.sources.take();
        prepared.push(out);
        replacements.push(consumers);
    }
    for ((export, prepared), consumers) in exports.iter_mut().zip(prepared).zip(replacements) {
        export.http = Some(prepared);
        export.consumers = consumers;
        for provider in &mut export.providers {
            if let Some(forms) = aliases.remove(&(provider.site.clone(), provider.contract.clone()))
            {
                for form in forms {
                    if !provider.gateways.contains(&form) {
                        provider.gateways.push(form);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Execution, Export, Level, Node, Repository, Routing, service_name};

    #[test]
    fn routing_skips_helm_environment_executions() {
        let repo = Repository {
            identity: "example.com/acme/svc".into(),
            root: Default::default(),
            config: Default::default(),
            decisions: Default::default(),
            index: Default::default(),
        };
        let node = |ty: &str, path: &str, address: &str, block: &str| Node {
            ty: ty.into(),
            path: path.into(),
            address: address.into(),
            block: block.into(),
            root: ".".into(),
            ..Default::default()
        };
        let nodes = [
            node("HelmValues", "chart/values.yaml", "lib-chart.envs", "env"),
            node("service", "compose.yaml", "services.svc", "services.svc"),
        ];
        let executions = (nodes.iter())
            .map(|n| Execution {
                workload: n.identity(&repo.identity),
                root: ".".into(),
                repository: repo.identity.clone(),
                path: ".".into(),
                level: Level::Declared,
                reason: String::new(),
            })
            .collect();
        let exports = [Export {
            repository: repo.identity.clone(),
            iac: nodes.to_vec(),
            executions,
            ..Export::default()
        }];
        let repositories = [repo];
        let routing = Routing::new(&exports, &repositories);
        let site = "example.com/acme/svc::main.go::main";
        let callers = routing.callers("example.com/acme/svc", site);
        let types: Vec<&str> = callers.iter().map(|l| l.node.ty.as_str()).collect();
        assert_eq!(types, ["service"]);
    }

    #[test]
    fn kubernetes_service_dns_forms_keep_the_optional_namespace_and_port() {
        for (host, namespace) in [
            ("orders", None),
            ("orders.shop", Some("shop")),
            ("orders.shop.svc", Some("shop")),
            ("orders.shop.svc.cluster.local", Some("shop")),
        ] {
            assert_eq!(service_name(host), Some(("orders", namespace)));
            let port = format!("{host}:8080");
            assert_eq!(service_name(&port), Some(("orders", namespace)));
        }
        for host in [
            "",
            "orders..shop",
            "-orders",
            "orders-",
            "orders.shop.svc.cluster",
            "orders.shop.svc.example.com",
            "orders:port",
            "orders:65536",
            "orders:80:90",
            "[::1]:80",
            "orders/shop",
        ] {
            assert_eq!(service_name(host), None, "{host}");
        }
    }
}
