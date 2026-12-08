use crate::contract::Level;
use crate::contract::{Chosen, ContractKind, Ends, Found, Link, Pair, Role};
use crate::iac::actions::run::{Part, Word, literal};
use crate::index::{Consumer, Export, Indexed, Provider};
use crate::resolve::Code;
use crate::workspace::Repository;
use meada_core::export::UnreadCause;
use serde_json::Value;
use std::collections::HashSet;

mod builder;
mod chart;
pub(crate) mod code;
mod config;
mod dockerfile;
pub(crate) mod environment;
mod jib;
#[cfg(test)]
mod oracle;
pub(crate) mod pairing;
mod patterns;
mod rows;

pub(crate) use config::named_file;

pub struct Image;

/// What `link` gives for each consumer of an image, with the workspace's image providers.
fn each_runner(
    exports: &[Export],
    repositories: &[Repository],
    link: impl Fn(&Consumer, &Repository, &[(&Repository, &Provider)]) -> Vec<Link>,
) -> Vec<Link> {
    let providers = exports
        .iter()
        .zip(repositories)
        .flat_map(|(e, r)| {
            e.providers
                .iter()
                .filter(|p| p.contract.starts_with("image::"))
                .map(move |p| (r, p))
        })
        .collect::<Vec<_>>();
    exports
        .iter()
        .zip(repositories)
        .flat_map(|(e, r)| {
            e.consumers
                .iter()
                .filter(|c| {
                    c.contract
                        .as_deref()
                        .is_some_and(|c| c.starts_with("image::"))
                })
                .flat_map(|c| link(c, r, &providers))
        })
        .collect()
}

pub(crate) fn execution_links(exports: &[Export], repositories: &[Repository]) -> Vec<Link> {
    let links = each_runner(exports, repositories, |c, r, providers| {
        Image.link(c, r, providers, exports)
    });
    crate::decisions::replay_repositories(links, repositories, &[], exports, |d| {
        d.target
            .split_once("::")
            .is_some_and(|(_, c)| c.starts_with("image::"))
            && !patterns::handles(d)
    })
    .0
}

impl Image {
    /// The links of one consumer of an image. `undecided` reads a person's choice of a runner name
    /// as not made, which is what the choice takes out.
    fn read(
        &self,
        consumer: &Consumer,
        from: &Repository,
        providers: &[(&Repository, &Provider)],
        exports: &[Export],
        undecided: bool,
    ) -> Vec<Link> {
        let Some(contract) = consumer
            .contract
            .as_deref()
            .filter(|c| c.starts_with("image::"))
        else {
            return Vec::new();
        };
        if exports
            .iter()
            .find(|e| e.repository == from.identity)
            .is_some_and(|e| e.executions.iter().any(|x| runs_locally(x, consumer)))
        {
            return Vec::new();
        }
        let mut candidates = std::collections::BTreeMap::new();
        for (builder, p) in providers
            .iter()
            .filter(|(_, p)| matches(&p.contract, contract))
        {
            let evidence = consumer
                .via
                .as_deref()
                .into_iter()
                .chain(p.evidence.as_deref())
                .collect::<Vec<_>>();
            let pattern = p.contract.contains('*') || contract.contains('*');
            // The two names meet: a wildcard's doubt is on the end that wrote it.
            let form = match pattern {
                true => Pair::NamePattern,
                false => Pair::NameEqual,
            };
            let mut marks = vec![form.read(&p.contract, &consumer.site)];
            let mut reason: String = if evidence.is_empty() {
                contract.into()
            } else {
                format!("{contract}; {}", evidence.join("; "))
            };
            if pattern {
                reason.push_str(&format!("; pattern {} on {contract}", p.contract));
            }
            let mut attribution = None;
            let mut contested = false;
            let at = p.at.clone().unwrap_or_else(|| p.site.clone());
            if let Some(names) = patterns::several(exports, p) {
                marks.push(Pair::RunnerNamesSeveral.read(names.join(", "), &at));
                reason.push_str("; multiple literal runner names");
            } else if let Some(choice) = patterns::builder(exports, p) {
                let selected = (choice.selected()).filter(|(_, d)| !(undecided && d.by == "human"));
                // A person's choice takes the other names out; a model's leaves them as they are.
                match selected {
                    Some((selected, decision)) if selected == contract => {
                        marks.push(crate::decisions::mark(&decision.by, &consumer.site));
                        reason = decision.reason();
                        attribution = Some((decision.by.clone(), decision.p));
                    }
                    Some((_, decision)) if decision.by == "human" => continue,
                    _ => {
                        contested = true;
                        reason.push_str("; multiple literal runner names");
                    }
                }
            }
            let ends = Ends {
                provider: meada_core::marks::level(&p.marks),
                consumer: meada_core::marks::level(&consumer.marks),
            };
            let mut link = Link::read(
                consumer.site.clone(),
                p.site.clone(),
                contract.into(),
                marks,
                ends,
                reason,
            );
            if contested {
                link.contest();
            }
            link.root = consumer.root.clone();
            if let Some((by, p)) = attribution {
                link.by = Some(by);
                link.p = p;
            }
            let key = (
                builder.identity.as_str(),
                p.site.clone(),
                p.contract.clone(),
            );
            let found = (p.evidence.is_some(), patterns::template(p), link);
            let prior = candidates.entry(key).or_insert_with(|| found.clone());
            if (found.2.level, &found.2.reason) < (prior.2.level, &prior.2.reason) {
                *prior = found;
            }
        }
        let literal = (candidates.keys())
            .filter(|(_, _, c)| !c.contains('*'))
            .map(|&(repository, ..)| repository)
            .collect::<std::collections::BTreeSet<_>>();
        candidates
            .retain(|(repository, _, c), _| !c.contains('*') || !literal.contains(repository));
        // A declared wildcard and a wildcard supplied by an expression have independent evidence.
        let rank = |(weak, _, link): &(bool, bool, Link)| (link.level, *weak);
        let mut best = std::collections::HashMap::new();
        for ((repository, _, contract), found) in &candidates {
            let held =
                (best.entry((*repository, contract.clone(), found.1))).or_insert(rank(found));
            *held = rank(found).min(*held);
        }
        candidates.retain(|(repository, _, contract), found| {
            best[&(*repository, contract.clone(), found.1)] == rank(found)
        });
        let builders = (candidates.keys())
            .map(|(repository, _, contract)| (*repository, contract.as_str()))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let mut links: Vec<Link> = candidates.into_values().map(|(_, _, link)| link).collect();
        if builders > 1 {
            for l in &mut links {
                l.contest();
                l.by = None;
                l.p = None;
                // A choice of a runner name chose none of these links: no decision's mark stays.
                l.marks
                    .retain(|m| meada_core::marks::chosen(std::slice::from_ref(m)).is_none());
                l.reason.push_str("; multiple builder repositories");
            }
        }
        links
    }
}

impl ContractKind for Image {
    fn prefix(&self) -> &'static str {
        "image"
    }
    fn extract(&self, _: &Code, _: &Indexed) -> Vec<Found> {
        Vec::new()
    }
    fn config_file(&self, path: &str) -> bool {
        config::is_file(path)
    }
    fn config_summary(
        &self,
        path: &str,
        src: &[u8],
        root: &std::path::Path,
        facts: &crate::contract::ConfigFacts<'_>,
    ) -> Value {
        serde_json::to_value(config::read(path, src, root, facts)).unwrap_or(Value::Null)
    }
    fn sides(&self) -> Option<(&'static str, &'static str)> {
        Some(("builder", "runner"))
    }
    fn calls_from_definition(&self) -> bool {
        true
    }
    fn exports_repository_links(&self) -> bool {
        true
    }
    fn declare(&self, repo: &Repository, export: &mut Export) {
        let mut read = summaries(export);
        let builds = read.iter().any(|(_, s)| !s.builders.is_empty());
        let steps: HashSet<(&str, &str)> = (export.iac.iter())
            .filter(|n| builds && n.ty == crate::iac::actions::STEP)
            .map(|n| (n.path.as_str(), n.address.as_str()))
            .collect();
        let sites: HashSet<_> = export
            .iac
            .iter()
            .filter(|n| {
                builds
                    && matches!(
                        n.ty.as_str(),
                        crate::iac::actions::JOB | crate::iac::actions::STEP
                    )
            })
            .map(|n| (n.path.as_str(), n.address.as_str()))
            .collect();
        for (_, summary) in &mut read {
            for side in summary.builders.drain(..) {
                let site = if side.template {
                    side.at
                        .split_once('#')
                        .filter(|at| sites.contains(at))
                        .map(|(file, key)| format!("{}::{file}::{key}", repo.identity))
                } else {
                    step(&steps, &export.repository, &side.at)
                };
                let template = side.template && !side.inferred && side.image.contains('*');
                let pair = match (template, side.inferred || side.image.contains('*')) {
                    (true, _) => Pair::CiBuildTemplatePattern,
                    (false, true) => Pair::CiBuildPattern,
                    (false, false) => Pair::CiBuildLiteral,
                };
                export.providers.push(Provider {
                    contract: format!("image::{}", side.image),
                    site: site.unwrap_or_else(|| repo.identity.clone()),
                    at: Some(side.at.clone()),
                    marks: vec![pair.read(&side.image, &side.at)],
                    evidence: side.inferred.then_some(side.at),
                    ..Provider::default()
                });
            }
        }
        for (path, summary) in read {
            chart_envs(repo, export, &path, summary.envs);
            for side in summary.runners {
                let pair = match (side.image.contains('*'), &side.declared) {
                    (true, _) => Pair::HelmValuePattern,
                    (false, Some(_)) => Pair::HelmValueDeclared,
                    (false, None) => Pair::HelmValueUndeclared,
                };
                let consumer = runner(
                    (pair, Some(format!("{path}#{}", side.key))),
                    &repo.identity,
                    &path,
                    &side.key,
                    &side.image,
                    if crate::config_values::parent(&path).is_empty() {
                        "."
                    } else {
                        crate::config_values::parent(&path)
                    },
                    Some(format!(
                        "image: {path}#{} ({})",
                        side.key,
                        side.declared
                            .as_ref()
                            .map_or_else(|| "Helm value".into(), |k| format!("helm_image {k}"))
                    )),
                );
                export.consumers.push(consumer);
                export.iac.push(crate::iac::Node {
                    address: side.key.clone(),
                    root: if crate::config_values::parent(&path).is_empty() {
                        ".".into()
                    } else {
                        crate::config_values::parent(&path).into()
                    },
                    ty: "HelmValues".into(),
                    path: path.clone(),
                    line: side.line,
                    end_line: side.line,
                    block: "image".into(),
                    ..Default::default()
                });
            }
        }
        for script in &export.scripts {
            let step = script.site.strip_prefix(&repo.identity);
            let Some((path, step)) = step.and_then(|s| s.strip_prefix("::")?.split_once("::"))
            else {
                continue;
            };
            let at = format!("{path}#{step}.run");
            let images: std::collections::BTreeSet<String> =
                script.commands.iter().flat_map(|c| pushed(c)).collect();
            for image in images {
                let pair = match image.contains('*') {
                    true => Pair::PushCommandPattern,
                    false => Pair::PushCommandLiteral,
                };
                export.providers.push(Provider {
                    marks: vec![pair.read(&image, &at)],
                    evidence: image.contains('*').then(|| at.clone()),
                    contract: format!("image::{image}"),
                    site: script.site.clone(),
                    at: Some(at.clone()),
                    ..Provider::default()
                });
            }
        }
        let runners = images(export)
            .into_iter()
            .filter_map(|(node, image, via)| {
                let name = evaluated(image)?;
                let pair = match (name.contains('*'), via.is_some()) {
                    (true, _) => Pair::WorkloadImagePattern,
                    (false, true) => Pair::WorkloadImageThroughValue,
                    (false, false) => Pair::WorkloadImageLiteral,
                };
                Some(runner(
                    (pair, None),
                    &repo.identity,
                    &node.path,
                    &node.address,
                    &name,
                    &node.root,
                    via,
                ))
            })
            .collect::<Vec<_>>();
        export.consumers.extend(runners);
        for node in &export.iac {
            if node.ty != "service" || crate::iac::types::workload("compose", &node.ty).is_none() {
                continue;
            }
            let Some(image) = &node.image else {
                continue;
            };
            let Some(name) = evaluated(&image.text) else {
                continue;
            };
            let at = format!("{}#{}.image", node.path, node.block);
            let evidence = image
                .overridable
                .then(|| format!("image: {at} (Compose default)"));
            if node.build_image {
                let pair = match (name.contains('*'), image.overridable) {
                    (true, _) => Pair::ComposeBuildPattern,
                    (false, true) => Pair::ComposeBuildOverridable,
                    (false, false) => Pair::ComposeBuildLiteral,
                };
                export.providers.push(Provider {
                    contract: format!("image::{name}"),
                    site: repo.identity.clone(),
                    at: Some(at.clone()),
                    marks: vec![pair.read(&name, &at)],
                    evidence: evidence.map(|_| at),
                    ..Provider::default()
                });
            }
        }
        for (path, summary) in summaries(export) {
            for code in summary.code {
                export.executions.push(meada_core::export::Execution {
                    workload: format!("{}::{path}::{}", repo.identity, code.address),
                    root: code.root,
                    repository: repo.identity.clone(),
                    path: code.path,
                    level: match code.inferred {
                        true => Level::Inferred,
                        false => Level::Exact,
                    },
                    reason: code.reason,
                });
            }
        }
        crate::index::sort_providers(&mut export.providers);
        crate::index::sort_consumers(&mut export.consumers);
        export.consumers.dedup_by(|a, b| {
            a.site == b.site
                && a.contract == b.contract
                && a.via == b.via
                && a.root == b.root
                && (a.identity == b.identity
                    || a.contract
                        .as_deref()
                        .is_some_and(|c| !crate::contract::unresolved(c)))
        });
    }
    fn workspace_step(&self, exports: &mut [Export], repositories: &[Repository]) {
        patterns::prepare(exports);
        let links = execution_links(exports, repositories);
        rows::attach(exports, &links);
        environment::resolve(exports, repositories, &links);
    }
    fn link(
        &self,
        consumer: &Consumer,
        from: &Repository,
        providers: &[(&Repository, &Provider)],
        exports: &[Export],
    ) -> Vec<Link> {
        self.read(consumer, from, providers, exports, false)
    }
    fn unread_cause(&self, contract: &str) -> Option<UnreadCause> {
        let name = contract.strip_prefix("image::")?;
        (name.contains('*') && !crate::iac::pattern::supported(name))
            .then_some(UnreadCause::PatternNotSupported)
    }
    fn consumer_item(&self, link: &Link, exports: &[Export]) -> bool {
        patterns::consumer_item(link, exports)
    }
    fn owns_decision(&self, decision: &crate::decisions::Decision) -> bool {
        patterns::handles(decision)
    }
    fn decision_items(&self, exports: &[Export]) -> Vec<(crate::items::OpenItem, Option<Chosen>)> {
        patterns::items(exports)
    }
    fn excluded_links(&self, exports: &[Export], repositories: &[Repository]) -> Vec<Link> {
        let mut decisions = exports.iter().flat_map(|e| &e.decisions.items);
        if !decisions.any(|d| d.by == "human" && patterns::handles(d)) {
            return Vec::new();
        }
        each_runner(exports, repositories, |c, r, providers| {
            let kept = self.link(c, r, providers, exports);
            let mut out = self.read(c, r, providers, exports, true);
            // One step can publish two names a runner meets: a link is kept by provider and name.
            let name = |l: &Link| {
                let mut marks = l.marks.iter();
                marks.find(|m| m.origin == "name").map(|m| m.detail.clone())
            };
            out.retain(|l| !(kept.iter()).any(|k| k.provider == l.provider && name(k) == name(l)));
            for l in &mut out {
                l.by = Some("human".into());
            }
            out
        })
    }
    fn decision_reports(
        &self,
        workspace: &crate::workspace::Workspace,
        exports: &[Export],
    ) -> Vec<crate::decisions::Evaluation> {
        patterns::reports(workspace, exports)
    }
    fn serves(&self, provider: &Provider, contract: &str) -> bool {
        matches(&provider.contract, contract)
    }
    fn reached_by(&self, link: &Link, name: &str) -> bool {
        // `read` writes the builder's published name in the mark of the form.
        (link.marks.iter()).any(|m| m.origin == "name" && m.detail == name)
    }
    fn link_candidate(&self, provider: &Provider, link: &Link, exports: &[Export]) -> bool {
        provider.site == link.provider && patterns::active_match(exports, provider, &link.contract)
    }
    fn side_note(&self, exports: &[Export], contract: &str, role: Role) -> &'static str {
        let (built, run) = roles(exports, contract);
        match role {
            Role::Provider if !run => " (no runner in the workspace)",
            Role::Consumer if !built => " (no builder in the workspace)",
            _ => "",
        }
    }
    fn scope_status(
        &self,
        _: &Repository,
        export: &Export,
        exports: &[Export],
        links: &[Link],
    ) -> Vec<String> {
        let mut asked = std::collections::HashMap::<String, (bool, bool)>::new();
        let mut scoped = |contract: &str| {
            if !resolved(contract) {
                return false;
            }
            let key = match contract.contains('*') {
                true => contract,
                false => group(contract),
            };
            let found = match asked.get(key) {
                Some(found) => *found,
                None => *asked.entry(key.into()).or_insert(roles(exports, contract)),
            };
            found == (true, true)
        };
        let scope = crate::msg::Scope::of(exports);
        let mut rows = std::collections::BTreeSet::new();
        for p in export.providers.iter().filter(|p| scoped(&p.contract)) {
            if !exports.iter().flat_map(|e| &e.consumers).any(|c| {
                c.contract
                    .as_deref()
                    .is_some_and(|c| patterns::active_match(exports, p, c))
            }) {
                rows.insert(
                    crate::msg::Msg::Orphan {
                        contract: &p.contract,
                        absent: crate::msg::Absent::Runner,
                        scope,
                        place: p.at.as_deref().unwrap_or("(repository-level)"),
                    }
                    .text(),
                );
            }
        }
        for c in
            (export.consumers.iter()).filter(|c| c.contract.as_deref().is_some_and(&mut scoped))
        {
            let contract = c.contract.as_deref().unwrap_or_default();
            if !exports
                .iter()
                .flat_map(|e| &e.providers)
                .any(|p| patterns::active_match(exports, p, contract))
            {
                rows.insert(
                    crate::msg::Msg::Orphan {
                        contract,
                        absent: crate::msg::Absent::Builder,
                        scope,
                        place: c
                            .site
                            .strip_prefix(&format!("{}::", export.repository))
                            .unwrap_or(&c.site),
                    }
                    .text(),
                );
            }
        }
        rows.extend(chain_status(export, exports, links));
        rows.into_iter().collect()
    }
    fn executions(&self, exports: &[Export], links: &[Link]) -> Vec<meada_core::export::Execution> {
        let mut out: Vec<_> = exports
            .iter()
            .flat_map(|e| e.executions.iter().cloned())
            .collect();
        out.extend(rows::image_rows(exports, links));
        out
    }
    fn context_at(
        &self,
        exports: &[Export],
        _: &[Repository],
        links: &[Link],
        symbol: &str,
        root: Option<&str>,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        for e in exports {
            for c in e.consumers.iter().filter(|c| {
                c.site == symbol
                    && root.is_none_or(|r| c.root.as_deref() == Some(r))
                    && c.contract
                        .as_deref()
                        .is_some_and(|c| c.starts_with("image::"))
            }) {
                let contract = c.contract.as_deref().unwrap_or_default();
                if root.is_some_and(|root| {
                    !e.iac.iter().any(|n| {
                        n.root == root
                            && n.identity(&e.repository) == symbol
                            && runs(e, n, contract)
                    })
                }) {
                    continue;
                }
                lines.push(format!(
                    "image: {contract}{}",
                    self.side_note(exports, contract, Role::Consumer)
                ));
                for link in links
                    .iter()
                    .filter(|l| l.consumer == symbol && l.contract == contract && l.root == c.root)
                {
                    lines.push(format!(
                        "  builder: {} [{}: {}]",
                        link.provider,
                        link.level.name(),
                        link.reason
                    ));
                }
            }
            let built = |p: &&Provider| p.site == symbol && p.contract.starts_with("image::");
            for p in e.providers.iter().filter(built) {
                lines.push(format!("builds {}", p.contract));
                for link in (links.iter())
                    .filter(|l| l.provider == symbol && matches(&p.contract, &l.contract))
                {
                    let root = link.root.as_deref();
                    let root = root.map_or(String::new(), |root| format!(" (root {root})"));
                    lines.push(format!(
                        "  runner: {}{root} [{}: {}]",
                        link.consumer,
                        link.level.name(),
                        link.reason
                    ));
                }
            }
            for n in &e.iac {
                let identity = n.identity(&e.repository);
                if identity == symbol && root.is_none_or(|r| r == n.root) {
                    for entry in &n.environment {
                        lines.push(format!(
                            "env {} {} -> {}: {}",
                            entry.container,
                            entry.name,
                            entry.target,
                            entry
                                .value
                                .as_deref()
                                .or(entry.contract.as_deref())
                                .unwrap_or("unresolved")
                        ));
                    }
                }
                if identity == symbol && root.is_none_or(|r| r == n.root) {
                    for execution in e
                        .executions
                        .iter()
                        .filter(|x| x.workload == identity && x.root == n.root)
                    {
                        lines.push(format!(
                            "code: {} {} [{}]",
                            execution.repository,
                            execution.path,
                            execution.level.name()
                        ));
                    }
                }
            }
        }
        lines
    }
}

fn chain_status(export: &Export, exports: &[Export], links: &[Link]) -> Vec<String> {
    use crate::msg::Msg;
    use std::collections::{BTreeMap, BTreeSet};
    let mut lines = Vec::new();
    let mut charts = BTreeMap::new();
    for (file, summary) in summaries(export) {
        if !summary.chart.is_empty() && !summary.skip_chart_status {
            let chart = crate::config_values::parent(&file).to_owned();
            let runners = charts.entry(chart).or_insert_with(Vec::new);
            runners.extend(
                summary
                    .runners
                    .iter()
                    .map(|r| format!("{}::{file}::{}", export.repository, r.key)),
            );
        }
        let template_sites: BTreeSet<_> = summary
            .builders
            .iter()
            .filter(|builder| builder.template)
            .map(|builder| builder.at.as_str())
            .collect();
        for refused in summary.refused {
            let at = &refused.at;
            let line = match &refused.why {
                config::Why::NoImageInput(input) => Msg::BuilderNoImage { at, input }.text(),
                config::Why::NoDockerfile(dockerfile) if template_sites.contains(at.as_str()) => {
                    Msg::BuilderNoDockerfile { at, dockerfile }.text()
                }
                config::Why::NoDockerfile(_) => continue,
            };
            lines.push(line);
        }
        for built in summary.built {
            for source in &built.missing {
                lines.push(
                    Msg::DockerfileSourceMissing {
                        dockerfile: &built.dockerfile,
                        source,
                    }
                    .text(),
                );
            }
        }
    }
    if !charts.is_empty() {
        let running: BTreeSet<_> = rows::image_rows(exports, links)
            .into_iter()
            .map(|r| r.workload)
            .collect();
        for (chart, runners) in charts {
            if !runners.iter().any(|site| running.contains(site)) {
                lines.push(Msg::ChartRunsNoCode { chart: &chart }.text());
            }
        }
    }
    for provider in &export.providers {
        if let Some(names) = patterns::several(exports, provider) {
            let at = provider.at.as_deref().unwrap_or(&provider.site);
            lines.push(
                Msg::TemplateNames {
                    at,
                    names: &names.join(", "),
                }
                .text(),
            );
        }
    }
    let mut images = BTreeMap::new();
    for link in links.iter().filter(|l| {
        l.contract.starts_with("image::") && repository(&l.provider) == export.repository
    }) {
        images
            .entry(&link.contract)
            .or_insert_with(Vec::new)
            .push(link);
    }
    for (image, links) in images {
        if let Err(rows::NoDir::Packages(dirs)) =
            rows::provider_dir(exports, &export.repository, &links)
        {
            lines.push(
                Msg::ImagePackages {
                    image,
                    packages: &dirs.join(", "),
                }
                .text(),
            );
        }
    }
    lines
}

fn chart_envs(repo: &Repository, export: &mut Export, path: &str, envs: Vec<config::ChartEnv>) {
    let Some(owner) = (!envs.is_empty())
        .then(|| crate::package::owner_of(&export.manifests, path))
        .flatten()
    else {
        return;
    };
    let owner = match owner.path.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => ".".to_string(),
    };
    for env in envs {
        let node = chart_env_node(path, env);
        export.executions.push(meada_core::export::Execution {
            workload: node.identity(&repo.identity),
            root: node.root.clone(),
            repository: repo.identity.clone(),
            path: owner.clone(),
            level: Level::Declared,
            reason: format!("{CHART_RUNS}{} ({path})", node.address),
        });
        export.iac.push(node);
    }
}

fn chart_env_node(path: &str, env: config::ChartEnv) -> crate::iac::Node {
    let root = match crate::config_values::parent(path) {
        "" => ".",
        parent => parent,
    };
    let environment = (env.entries.into_iter())
        .map(|(name, value)| crate::iac::environment::Entry {
            container: String::new(),
            image: None,
            name,
            target: "Helm value".into(),
            // A template a chart may render later is no literal.
            value: crate::iac::environment::literal(&value).filter(|v| !v.contains("{{")),
            contract: None,
        })
        .collect();
    crate::iac::Node {
        address: env.key.clone(),
        root: root.into(),
        ty: "HelmValues".into(),
        path: path.into(),
        line: env.line,
        end_line: env.line,
        block: "env".into(),
        environment,
        ..Default::default()
    }
}

const CHART_RUNS: &str = "helm_env ";
const CHART_IMAGE_RUNS: &str = "chart image ";

pub(crate) fn chart_execution(x: &meada_core::export::Execution) -> bool {
    x.reason.starts_with(CHART_RUNS)
}

pub(crate) fn chart_env(node: &crate::iac::Node) -> bool {
    node.ty == "HelmValues" && node.block == "env"
}

pub(crate) fn repository(site: &str) -> &str {
    site.split_once("::")
        .map_or(site, |(repository, _)| repository)
}

fn step(steps: &HashSet<(&str, &str)>, repository: &str, at: &str) -> Option<String> {
    let (path, key) = at.split_once('#')?;
    let mut cuts = key.match_indices('.').map(|(end, _)| &key[..end]);
    let address = cuts.find(|cut| steps.contains(&(path, *cut)))?;
    Some(format!("{repository}::{path}::{address}"))
}

const PUSH_FLAGS: [&str; 5] = [
    "-a",
    "--all-tags",
    "-q",
    "--quiet",
    "--disable-content-trust",
];

fn pushed(command: &[Word]) -> Vec<String> {
    let words: Vec<Option<&str>> = command.iter().map(|w| literal(w)).collect();
    let mut tags = Vec::new();
    match words.as_slice() {
        [Some("docker"), Some("push"), rest @ ..] => {
            let mut rest = rest.iter().zip(&command[2..]);
            while let Some((text, word)) = rest.next() {
                match text {
                    Some(option) if option.starts_with('-') => {
                        if !PUSH_FLAGS.contains(option) && !option.contains('=') {
                            rest.next();
                        }
                    }
                    _ => tags.push((word, 0)),
                }
            }
            tags.truncate(usize::from(tags.len() == 1));
        }
        [Some("docker"), Some("buildx"), Some("build"), ..] => {
            let mut push = false;
            let mut rest = command[3..].iter();
            while let Some(word) = rest.next() {
                match word.as_slice() {
                    [Part::Text(option)] if option == "--push" => push = true,
                    [Part::Text(option)] if option == "-t" || option == "--tag" => {
                        tags.extend(rest.next().map(|tag| (tag, 0)));
                    }
                    [Part::Text(option), ..] if option.starts_with("--tag=") => {
                        tags.push((word, "--tag=".len()));
                    }
                    _ => {}
                }
            }
            if !push {
                return Vec::new();
            }
        }
        _ => {}
    }
    let mut images: Vec<String> = (tags.into_iter())
        .filter_map(|(word, from)| named(word, from))
        .collect();
    images.sort();
    images.dedup();
    images
}

fn named(word: &[Part], from: usize) -> Option<String> {
    let mut name = String::new();
    for part in word {
        match part {
            Part::Text(text) if text.contains('*') => return None,
            Part::Text(text) => name += text,
            Part::Open(_) if name.ends_with('*') => {}
            Part::Open(_) => name.push('*'),
        }
    }
    normalize_name(
        name.get(from..).filter(|name| !name.starts_with('-'))?,
        true,
    )
}

fn runs_locally(execution: &meada_core::export::Execution, consumer: &Consumer) -> bool {
    execution.workload == consumer.site
        && (consumer.root.as_ref()).is_none_or(|root| *root == execution.root)
}

fn runs(export: &Export, node: &crate::iac::Node, contract: &str) -> bool {
    if node.ty == "HelmValues" {
        return summaries(export)
            .iter()
            .filter(|(p, _)| *p == node.path)
            .flat_map(|(_, s)| &s.runners)
            .any(|r| format!("image::{}", r.image) == contract);
    }
    images(export)
        .into_iter()
        .filter(|(n, _, _)| n.root == node.root && n.address == node.address)
        .any(|(_, image, _)| evaluated(image).is_some_and(|i| format!("image::{i}") == contract))
}

pub(crate) fn images(export: &Export) -> Vec<(&crate::iac::Node, &str, Option<String>)> {
    let mut out = Vec::new();
    let mut nodes = std::collections::BTreeMap::new();
    for node in &export.iac {
        nodes.insert((node.root.as_str(), node.address.as_str()), node);
        if node.ty == "service"
            && crate::iac::types::workload("compose", &node.ty).is_some()
            && let Some(image) = &node.image
        {
            out.push((
                node,
                image.text.as_str(),
                image.overridable.then(|| {
                    format!(
                        "image: {}#{}.image (Compose default)",
                        node.path, node.block
                    )
                }),
            ));
        }
        for image in &node.images {
            let via = (!image.through.is_empty())
                .then(|| {
                    let values = image
                        .through
                        .iter()
                        .map(|o| format!("{} {}:{}", o.variable, o.path, o.line))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("image: {}#{} ({values})", node.path, node.block)
                })
                .or_else(|| {
                    image
                        .image
                        .overridable
                        .then(|| format!("image: {}#{} (default)", node.path, node.block))
                });
            out.push((node, image.image.text.as_str(), via));
        }
    }
    for (root, address, image) in &export.workload_images {
        if let Some(node) = nodes.get(&(root.as_str(), address.as_str()))
            && crate::iac::types::workload("kubernetes", &node.ty)
                .is_some_and(|w| !w.images.is_empty())
        {
            out.push((*node, image.as_str(), None));
        }
    }
    out
}

fn roles(exports: &[Export], contract: &str) -> (bool, bool) {
    let side = |c: &str| resolved(c) && same_group(c, contract);
    (
        (exports.iter().flat_map(|e| &e.providers)).any(|p| side(&p.contract)),
        (exports.iter().flat_map(|e| &e.consumers))
            .any(|c| c.contract.as_deref().is_some_and(side)),
    )
}

fn summaries(export: &Export) -> Vec<(String, config::Summary)> {
    export
        .configurations
        .iter()
        .filter_map(|(p, s)| {
            Some((
                p.clone(),
                serde_json::from_value(s.get("image")?.clone()).ok()?,
            ))
        })
        .collect()
}

/// The runner of an image, its mark of `pair`: `at` where the statement has a key path, else the
/// runner's own site.
fn runner(
    (pair, at): (Pair, Option<String>),
    repository: &str,
    path: &str,
    address: &str,
    name: &str,
    root: &str,
    via: Option<String>,
) -> Consumer {
    let site = format!("{repository}::{path}::{address}");
    let marks = vec![pair.read(name, at.as_deref().unwrap_or(&site))];
    Consumer {
        identity: None,
        contract: Some(format!("image::{name}")),
        site,
        via,
        shape: None,
        method: None,
        fragments: Vec::new(),
        hops: Vec::new(),
        root: Some(root.into()),
        lead: None,
        client: None,
        marks,
    }
}

fn matches(left: &str, right: &str) -> bool {
    match (left.strip_prefix("image::"), right.strip_prefix("image::")) {
        (Some(a), Some(b)) if a.contains('*') => crate::iac::pattern::matches(a, b),
        (Some(a), Some(b)) if b.contains('*') => crate::iac::pattern::matches(b, a),
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn evaluated(written: &str) -> Option<String> {
    if let Some(name) = normalize(written) {
        return Some(name);
    }
    let mut out = String::new();
    let mut rest = written;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if rest.starts_with('{') {
            let mut depth = 0usize;
            let end = rest.char_indices().find_map(|(i, c)| {
                match c {
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                (depth == 0).then_some(i + c.len_utf8())
            })?;
            rest = &rest[end..];
        } else {
            let end = rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(rest.len());
            if end == 0 {
                return None;
            }
            rest = &rest[end..];
        }
        if !out.ends_with('*') {
            out.push('*');
        }
    }
    out.push_str(rest);
    normalize_name(&out, true)
}

fn group(contract: &str) -> &str {
    let name = contract.strip_prefix("image::").unwrap_or(contract);
    let Some((registry, path)) = name.split_once('/') else {
        return name;
    };
    match path.split_once('/') {
        Some((namespace, _)) => &name[..registry.len() + 1 + namespace.len()],
        None => registry,
    }
}

fn same_group(a: &str, b: &str) -> bool {
    let start = |c: &str| {
        let name = c.strip_prefix("image::").unwrap_or(c);
        match name.split_once('*') {
            Some((start, _)) => (start.to_string(), false),
            None => (format!("{}/", group(name)), !group(name).contains('/')),
        }
    };
    let (a, b) = (start(a), start(b));
    let ((short, single), (long, _)) = match a.0.len() <= b.0.len() {
        true => (a, b),
        false => (b, a),
    };
    if let Some(rest) = long.strip_prefix(short.as_str()) {
        return !single || !rest.contains('/');
    }
    let shared = (short.bytes().zip(long.bytes()))
        .take_while(|(x, y)| x == y)
        .filter(|(x, _)| *x == b'/')
        .count();
    match shared {
        0 => false,
        1 => short.matches('/').count() == 1 && long.matches('/').count() == 1,
        _ => true,
    }
}

fn resolved(contract: &str) -> bool {
    contract.starts_with("image::") && !crate::contract::unresolved(contract)
}

fn normalize(written: &str) -> Option<String> {
    normalize_name(written, false)
}

fn normalize_name(written: &str, pattern: bool) -> Option<String> {
    let written = written.trim();
    if written.is_empty() || written.contains("://") {
        return None;
    }
    let name = written.split('@').next()?;
    let slash = name.rfind('/');
    let name = match name.rfind(':') {
        Some(at) if slash.is_none_or(|slash| at > slash) => &name[..at],
        _ => name,
    }
    .to_ascii_lowercase();
    if name.is_empty()
        || name.contains(['$', '{', '}'])
        || (!pattern && name.contains('*'))
        || name.chars().any(char::is_whitespace)
    {
        return None;
    }
    if name
        .split('/')
        .any(|p| p.is_empty() || p == "." || p == "..")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/:".contains(&b) || (pattern && b == b'*'))
    {
        return None;
    }
    if pattern && name.contains('*') && !crate::iac::pattern::supported(&name) {
        return Some(name);
    }
    let (first, rest) = name.split_once('/').unwrap_or((&name, ""));
    if first.contains('*') {
        return Some(name);
    }
    let (registry, repository) = if rest.is_empty() {
        ("docker.io", format!("library/{first}"))
    } else if first.contains(['.', ':']) || first == "localhost" {
        let registry = match first {
            "index.docker.io" | "registry-1.docker.io" => "docker.io",
            _ => first,
        };
        let repository = if registry == "docker.io" && !rest.contains('/') {
            format!("library/{rest}")
        } else {
            rest.into()
        };
        (registry, repository)
    } else {
        ("docker.io", name.clone())
    };
    Some(format!("{registry}/{repository}"))
}

#[cfg(test)]
mod tests {
    use super::{UnreadCause, evaluated, group, matches, normalize, pushed, same_group};

    #[test]
    fn a_pattern_no_link_can_use_has_its_cause() {
        let cause = crate::contract::unread_cause;

        assert_eq!(cause("image::*"), Some(UnreadCause::PatternNotSupported));
        assert_eq!(cause("image::ghcr.io/*/part"), None);
        assert_eq!(cause("image::ghcr.io/acme/orders"), None);
    }

    #[test]
    fn a_command_publishes_the_image_a_push_names_and_each_tag_of_a_build_that_pushes() {
        let env = |name: &str| (name == "IMAGE").then_some("ghcr.io/acme/orders");
        let published = |script: &str| -> Vec<String> {
            let commands = crate::iac::actions::run::commands(script, env).unwrap();
            commands.iter().flat_map(|c| pushed(c)).collect()
        };
        let cases: &[(&str, &[&str])] = &[
            (
                "docker push ghcr.io/acme/orders:v1",
                &["ghcr.io/acme/orders"],
            ),
            ("docker push Acme/API", &["docker.io/acme/api"]),
            (
                "docker push -q --all-tags \"$IMAGE\"",
                &["ghcr.io/acme/orders"],
            ),
            (
                "docker push --platform linux/amd64 $IMAGE:$TAG",
                &["ghcr.io/acme/orders"],
            ),
            (
                "docker push --platform=linux/amd64 ${{ env.IMAGE }}@$DIGEST",
                &["ghcr.io/acme/orders"],
            ),
            (
                "docker push ghcr.io/$OWNER/orders:v1",
                &["ghcr.io/*/orders"],
            ),
            ("docker push $OTHER", &["*"]),
            ("docker push ${{ inputs.image }}:${{ github.sha }}", &["*"]),
            ("docker push --unknown ghcr.io/acme/orders", &[]),
            ("docker push ghcr.io/acme/a ghcr.io/acme/b", &[]),
            ("docker push", &[]),
            ("docker push 'ghcr.io/acme/*'", &[]),
            ("docker push https://ghcr.io/acme/orders", &[]),
            ("docker image push ghcr.io/acme/orders", &[]),
            ("echo docker push ghcr.io/acme/orders", &[]),
            ("docker build -t ghcr.io/acme/orders .", &[]),
            ("docker build --push -t ghcr.io/acme/orders .", &[]),
            ("docker buildx build -t ghcr.io/acme/orders .", &[]),
            ("docker buildx build --push .", &[]),
            (
                "docker buildx build --output type=registry -t ghcr.io/acme/orders .",
                &[],
            ),
            (
                "docker buildx build --push -t ghcr.io/acme/b:v1 --tag ghcr.io/acme/a \
                 --tag=$IMAGE:${{ github.sha }} .",
                &["ghcr.io/acme/a", "ghcr.io/acme/b", "ghcr.io/acme/orders"],
            ),
            (
                "docker buildx build -t ghcr.io/acme/orders -t ghcr.io/acme/orders:v1 \
                 --build-arg BASE=ghcr.io/$OWNER/base --label image=$OTHER --push .",
                &["ghcr.io/acme/orders"],
            ),
            ("docker buildx build --push -t $OTHER .", &["*"]),
            ("docker buildx build -t --push .", &[]),
            ("docker buildx build --tag --push .", &[]),
            ("docker buildx build --push -t --load .", &[]),
            ("docker buildx build --push --tag=-x .", &[]),
            ("docker push -- -x", &[]),
            (
                "docker buildx build --push --tag=ghcr.io/acme/${{ matrix.name }} .",
                &["ghcr.io/acme/*"],
            ),
        ];
        for (script, images) in cases {
            assert_eq!(published(script), *images, "{script}");
        }
    }

    #[test]
    fn an_image_is_grouped_by_its_registry_and_namespace() {
        for (contract, expected) in [
            ("image::ghcr.io/acme/shop", "ghcr.io/acme"),
            ("image::ghcr.io/acme/tools/lint", "ghcr.io/acme"),
            ("image::docker.io/library/postgres", "docker.io/library"),
            ("image::localhost:5000/orders", "localhost:5000"),
            ("image::localhost:5000/acme/shop", "localhost:5000/acme"),
        ] {
            assert_eq!(group(contract), expected, "{contract}");
        }
        let shop = "image::ghcr.io/acme/shop";
        let redis = "image::docker.io/library/redis";
        assert!(same_group(shop, "image::ghcr.io/acme/tools/lint"));
        assert!(!same_group(shop, redis));
        assert!(!same_group(shop, "image::ghcr.io/other/shop"));
        assert!(same_group("image::ghcr.io/*/orders", shop));
        assert!(same_group("image::ghcr.io/*", shop));
        assert!(same_group("image::ghcr.io/acme/orders-*", shop));
        assert!(same_group(shop, "image::ghcr.io/acme/orders-*"));
        assert!(!same_group("image::ghcr.io/acme-*", shop));
        assert!(same_group(
            "image::ghcr.io/acme-*",
            "image::ghcr.io/acme-tools/lint"
        ));
        assert!(!same_group("image::ghcr.io/*/orders", redis));
        let orders = "image::localhost:5000/orders";
        assert!(same_group("image::localhost:5000/*", orders));
        assert!(same_group(orders, "image::localhost:5000/ord-*"));
        assert!(!same_group("image::localhost:5000/acme/*", orders));
        assert!(!same_group(orders, "image::localhost:5000/acme/*"));
        assert!(!same_group("image::localhost:5000/acme/shop", orders));
        assert!(same_group(
            "image::ghcr.io/acme/orders-*",
            "image::ghcr.io/acme/billing-*"
        ));
        assert!(same_group("image::ghcr.io/acme-*", "image::ghcr.io/zeta-*"));
        assert!(!same_group(
            "image::ghcr.io/acme/*",
            "image::ghcr.io/zeta-*"
        ));
        assert!(!same_group(
            "image::ghcr.io/acme/*",
            "image::docker.io/acme/*"
        ));
    }

    #[test]
    fn a_wholly_unknown_image_has_no_literal_matching_evidence() {
        assert_eq!(evaluated("${IMAGE}").as_deref(), Some("*"));
        assert!(!matches("image::*", "image::docker.io/library/nginx"));
        assert!(!matches("image::*", "image::*"));
    }

    #[test]
    fn image_names_expand_docker_hub_and_drop_tags_and_digests() {
        for (written, name) in [
            ("nginx:1.27", "docker.io/library/nginx"),
            ("Acme/API:latest", "docker.io/acme/api"),
            ("docker.io/nginx", "docker.io/library/nginx"),
            (
                "index.docker.io/library/nginx@sha256:abc",
                "docker.io/library/nginx",
            ),
            ("GHCR.IO/Acme/Orders:v1@sha256:abc", "ghcr.io/acme/orders"),
            ("localhost:5000/orders:dev", "localhost:5000/orders"),
            ("registry.acme.io:5000/a/b", "registry.acme.io:5000/a/b"),
        ] {
            assert_eq!(normalize(written).as_deref(), Some(name), "{written}");
        }
        for written in [
            "",
            "https://ghcr.io/acme/orders",
            "${IMAGE}",
            "ghcr.io/${ORG}/api",
            "bad name",
            "/api",
            "acme//api",
            "api/../other",
        ] {
            assert_eq!(normalize(written), None, "{written}");
        }
    }
}
