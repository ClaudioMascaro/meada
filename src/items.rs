use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use crate::contract::{self, Link, kind_of};
use crate::index::{Consumer, Export, Provider};
use crate::lang::Limit;
use crate::render::{Files, callee};
use crate::workspace::{Missing, Repository};
use meada_core::export::{DecisionKind, Unread, UnreadCause, UnreadCount};
use meada_core::http::PARAM;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemKind {
    /// The consumer links to several providers and picks none.
    Ambiguous,
    /// A dynamic URL: Meada could not evaluate the contract the consumer uses.
    Unresolved,
}

impl ItemKind {
    pub fn name(self) -> &'static str {
        match self {
            ItemKind::Ambiguous => "ambiguous",
            ItemKind::Unresolved => "unresolved",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        [ItemKind::Ambiguous, ItemKind::Unresolved]
            .into_iter()
            .find(|k| k.name() == name)
    }
}

/// A provider a decision may pick for an open item.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// The identity of the repository that holds the provider.
    pub repository: String,
    /// The contract it serves, such as `http::GET::/api/health`.
    pub contract: String,
    /// The provider's site, such as `example.com/web::app/api/health/route.ts::GET`.
    pub site: String,
    pub(crate) detail: Option<String>,
    pub(crate) document_evidence: Vec<crate::decisions::Association>,
}

#[derive(Default)]
pub(crate) struct NameCandidates {
    pub candidates: Vec<Candidate>,
    pub distinct: usize,
    pub selected: Option<(String, usize)>,
}

impl Candidate {
    pub(crate) fn handler(&self) -> Option<&str> {
        (self.document_evidence.is_empty() && contract::site_choices(&self.contract))
            .then_some(self.site.as_str())
    }

    pub(crate) fn document(&self) -> Option<&str> {
        (!self.document_evidence.is_empty()).then_some(self.site.as_str())
    }

    /// The contract as its kind labels it: method and path for a route.
    pub fn label(&self) -> String {
        contract::label(&self.contract)
    }

    /// The candidate as a person or a decider sees it: repository identity and label.
    pub fn describe(&self) -> String {
        let label = format!("{} {}", self.repository, self.label());
        if let Some(document) = self.document() {
            return format!(
                "{label} [{}: {document}]",
                crate::msg::Msg::DocumentedHttpContract.text()
            );
        }
        self.detail.as_ref().map_or(label.clone(), |why| {
            format!("{label} [{}] {why}", self.site)
        })
    }
}

/// The symbol a call sits in; for a consumer at a definition, the definition itself.
pub struct Enclosing {
    pub name: String,
    /// Byte range in the call's file.
    pub span: Range<usize>,
}

/// A call of a repository that Meada could not link to one provider, or a consumer at a
/// definition (a method of a declarative client), which stands for its call.
pub struct OpenItem {
    /// The call-site identity, as `meada export` writes it (the definition's for a consumer at
    /// one).
    pub id: String,
    pub kind: ItemKind,
    /// The identity of the repository that holds the call.
    pub repository: String,
    /// Repository-relative path of the call's file.
    pub path: String,
    /// 1-based line from the source or indexed declaration; `None` when unknown.
    pub line: Option<usize>,
    /// The call or definition on one line; repository-level and configuration-key items use
    /// contract/location metadata instead of scalar values.
    pub expression: String,
    /// `None` for a call at the top level of its file.
    pub enclosing: Option<Enclosing>,
    /// Sorted by repository identity, then label (method and path of a route), then site.
    pub candidates: Vec<Candidate>,
    /// Why no provider can be a candidate, for an unresolved consumer whose kind says so
    /// (`ContractKind::unresolved_causes`): `meada decide` has nothing to offer for it.
    pub cause: Option<String>,
    /// Total length of the URL's known path fragments, when it is an unresolved URL.
    pub literal_coverage: Option<usize>,
    /// For a consumer whose URL starts with a part Meada could not read, why (#801).
    pub limit: Option<Limit>,
    /// The record the export writes on this item's consumer when its name was not read.
    pub(crate) unread: Option<Unread>,
    pub(crate) witness: Option<crate::decisions::Witness>,
    pub(crate) evidence: Vec<crate::decisions::Association>,
}

impl OpenItem {
    pub(crate) fn decision_kind(&self) -> DecisionKind {
        match self.kind {
            ItemKind::Ambiguous => DecisionKind::AmbiguousLink,
            ItemKind::Unresolved => DecisionKind::DynamicUrl,
        }
    }

    pub(crate) fn written(&self) -> meada_core::export::OpenItem {
        let mut targets: Vec<String> = self
            .candidates
            .iter()
            .map(crate::decisions::Decision::target)
            .collect();
        targets.sort();
        targets.dedup();
        let mut item =
            meada_core::export::OpenItem::new(self.id.clone(), self.decision_kind(), targets);
        let mut sites = BTreeMap::<_, Vec<_>>::new();
        for c in &self.candidates {
            if let Some(document) = c.document() {
                item.candidate_documents
                    .entry(crate::decisions::Decision::target(c))
                    .or_default()
                    .push(document.into());
                continue;
            }
            sites
                .entry(crate::decisions::Decision::target(c))
                .or_default()
                .push(c.site.clone());
        }
        for v in sites.values_mut() {
            v.sort();
            v.dedup();
        }
        sites.retain(|_, v| v.len() > 1);
        item.candidate_sites = sites;
        item.limit = self.limit.as_ref().map(Limit::describe);
        item
    }

    pub(crate) fn rank_candidates(&mut self) {
        if let Some(coverage) = self.literal_coverage {
            self.candidates.sort_by_cached_key(|candidate| {
                contract::parts(&candidate.contract)
                    .1
                    .map_or(usize::MAX, |path| {
                        path.chars().count().saturating_sub(coverage)
                    })
            });
        }
    }

    /// `path:line`, or `path` when the line is unknown.
    pub fn location(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{line}", self.path),
            None => self.path.clone(),
        }
    }
}

pub(crate) fn sites(
    exports: &[Export],
    links: &[Link],
    documents: &HashMap<String, Vec<Candidate>>,
) -> Vec<(usize, String)> {
    let ambiguous: HashSet<String> = (links.iter())
        .filter(|l| contract::consumer_item(l, exports))
        .map(|l| l.item_site().into_owned())
        .collect();
    let items = exports.iter().enumerate().flat_map(|(n, e)| {
        let open = |c: &&Consumer| {
            c.contract.is_none()
                || ambiguous.contains(c.item_site().as_ref())
                || documents.contains_key(c.item_site().as_ref())
        };
        (e.consumers.iter().filter(open)).map(move |c| (n, c.site.clone()))
    });
    items.collect()
}

pub(crate) fn causes(exports: &[Export]) -> HashMap<String, (UnreadCause, &'static str)> {
    (contract::KINDS.iter())
        .flat_map(|kind| kind.unresolved_causes(exports))
        .collect()
}

/// The word of an unread HTTP call, and the name it carries, from the value that gives its open
/// item the text of `limit` (`Limit::describe`).
pub(crate) fn cause(limit: Option<&Limit>) -> (UnreadCause, Option<&str>) {
    match limit {
        Some(Limit::Returned(callee)) => (UnreadCause::ReturnedValue, Some(callee)),
        Some(Limit::Parameter(name)) => (UnreadCause::Parameter, Some(name)),
        Some(Limit::ClientBase) => (UnreadCause::ClientBase, None),
        Some(Limit::Other) | None => (UnreadCause::OtherPart, None),
    }
}

/// The record of an HTTP call with no contract; `candidates` are those its open item lists.
fn unread_call(
    consumer: &Consumer,
    limit: Option<&Limit>,
    literal_coverage: usize,
    candidates: usize,
) -> Unread {
    let (word, detail) = cause(limit);
    let count = match candidates {
        _ if literal_coverage == 0 => UnreadCount::NoPathRead,
        0 => UnreadCount::None,
        1 => UnreadCount::One,
        _ => UnreadCount::Several,
    };
    let mut unread = Unread::new(word, count);
    unread.detail = detail.map(str::to_string);
    // ponytail: `fragments` keep no mark of a part not read before the first or after the last,
    // so a path joined from them has none at its ends.
    unread.path = match &consumer.lead {
        Some(lead) => Some(lead.path.clone()),
        None => (!consumer.fragments.is_empty()).then(|| consumer.fragments.join(PARAM)),
    };
    unread.whole = Some(consumer.lead.is_some());
    unread
}

pub(crate) fn fits(consumer: &Consumer, provider: &Provider) -> bool {
    kind_of(&provider.contract).is_some_and(|k| k.candidate(consumer, provider))
}

pub(crate) fn retained(repos: &[Repository], exports: &[Export]) -> HashSet<String> {
    let mut retained = HashSet::new();
    for (export, repo) in exports.iter().zip(repos) {
        let mut files = Files::new(&repo.root);
        retained.extend(
            export
                .legacy
                .iter()
                .filter(|(_, state)| **state == crate::decisions::LegacyCaller::Collision)
                .map(|(id, _)| id.clone()),
        );
        let witnesses = crate::decisions::Witnesses::new(export, false, &mut files);
        for d in repo
            .decisions
            .items
            .iter()
            .filter(|d| d.selected().is_some())
        {
            let id = witnesses
                .current(d)
                .map_or_else(|| d.call.clone(), |(id, _)| id);
            retained.insert(id);
        }
    }
    retained
}

pub(crate) fn list(
    repos: &[Repository],
    exports: &[Export],
    links: &[Link],
    mut documents: HashMap<String, Vec<Candidate>>,
    retained: &HashSet<String>,
    missing: &[Missing],
    for_picker: bool,
) -> Vec<OpenItem> {
    let mut ambiguous: HashMap<String, Vec<&Link>> = HashMap::new();
    for link in links.iter().filter(|l| {
        contract::consumer_item(l, exports)
            || documents.contains_key(l.item_site().as_ref())
            || (l.chosen() != Some(contract::Chosen::Person)
                && contract::site_choices(&l.contract)
                && retained.contains(l.item_site().as_ref()))
    }) {
        ambiguous
            .entry(link.item_site().into_owned())
            .or_default()
            .push(link);
    }
    let providers: Vec<(&str, &Provider)> = exports
        .iter()
        .flat_map(|e| e.providers.iter().map(|p| (e.repository.as_str(), p)))
        .collect();
    fn candidate<'a>(&(repository, p): &(&'a str, &'a Provider)) -> (&'a str, &'a str, &'a str) {
        (repository, p.contract.as_str(), p.site.as_str())
    }
    let causes = causes(exports);
    let missing: BTreeSet<&str> = missing.iter().map(|m| m.repo.as_str()).collect();
    let missing = missing.into_iter().collect::<Vec<_>>().join(", ");
    let mut items = Vec::new();
    for (export, repo) in exports.iter().zip(repos) {
        let calls: HashMap<&str, _> = export.calls.iter().map(|c| (c.id.as_str(), c)).collect();
        let symbols: HashMap<&str, _> = (export.symbols.iter())
            .map(|s| (s.id.as_str(), s))
            .collect();
        let mut files = Files::new(&repo.root);
        let witnesses = crate::decisions::Witnesses::new(export, for_picker, &mut files);
        let mut nodes: Option<HashMap<String, &crate::iac::Node>> = None;
        for consumer in &export.consumers {
            let (kind, candidates) = match (
                &consumer.contract,
                ambiguous.get(consumer.item_site().as_ref()),
            ) {
                (None, _) => {
                    let open = !causes.contains_key(consumer.site.as_str());
                    let fitting = (providers.iter()).filter(|(_, p)| open && fits(consumer, p));
                    (
                        ItemKind::Unresolved,
                        fitting.map(candidate).collect::<Vec<_>>(),
                    )
                }
                (Some(_), Some(links)) => {
                    let listed = providers
                        .iter()
                        .filter(|(_, p)| {
                            links
                                .iter()
                                .any(|l| contract::link_candidate(p, l, exports))
                        })
                        .map(candidate);
                    (ItemKind::Ambiguous, listed.collect())
                }
                (Some(contract), None)
                    if contract::site_choices(contract)
                        && (retained.contains(consumer.item_site().as_ref())
                            || documents.contains_key(consumer.item_site().as_ref()))
                        && !links.iter().any(|l| {
                            l.item_site() == consumer.item_site()
                                && l.chosen() == Some(contract::Chosen::Person)
                        }) =>
                {
                    (ItemKind::Ambiguous, Vec::new())
                }
                _ => continue,
            };
            let infrastructure;
            let (span, caller) = match calls.get(consumer.site.as_str()) {
                Some(call) => (&call.span, symbols.get(call.caller.as_str())),
                None => match symbols.get(consumer.site.as_str()) {
                    Some(def) => (&def.span, Some(def)),
                    None => {
                        let nodes = nodes.get_or_insert_with(|| {
                            let nodes = export.iac.iter().rev();
                            nodes.map(|n| (n.identity(&export.repository), n)).collect()
                        });
                        let Some(node) = nodes.get(&consumer.site) else {
                            continue;
                        };
                        infrastructure = node.span(files.get(&node.path));
                        (&infrastructure, None)
                    }
                },
            };
            let range = |start: i64, end: i64| start as usize..end as usize;
            let expression = (files.get(&span.path))
                .and_then(|src| src.get(range(span.start, span.end)))
                .map(|text| {
                    String::from_utf8_lossy(text)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_else(|| callee(&consumer.site).to_string());
            let mut choices = documents
                .remove(consumer.item_site().as_ref())
                .unwrap_or_default();
            for (repository, contract, site) in candidates {
                let make = |site: &str, document_evidence| Candidate {
                    repository: repository.into(),
                    contract: contract.into(),
                    site: site.into(),
                    detail: None,
                    document_evidence,
                };
                if contract::eligible_site(contract, exports, site) {
                    choices.push(make(site, Vec::new()));
                } else if let Some(provider) = exports.iter().find(|e| e.repository == repository)
                    && provider.document_of(site).is_some()
                {
                    for (operation, evidence) in
                        crate::http::documents::choices(consumer, repo, export, provider, contract)
                    {
                        choices.push(make(operation, evidence));
                    }
                }
            }
            let mut candidates = choices;
            candidates.sort_by_cached_key(|c| (c.repository.clone(), c.label(), c.site.clone()));
            let mut listed = HashSet::new();
            candidates.retain(|c| {
                listed.insert((
                    c.repository.clone(),
                    c.contract.clone(),
                    contract::site_choices(&c.contract).then(|| c.site.clone()),
                ))
            });
            let mut counts = HashMap::new();
            for c in &candidates {
                *counts
                    .entry(crate::decisions::Decision::target(c))
                    .or_insert(0) += 1;
            }
            for c in &mut candidates {
                let link = ambiguous
                    .get(consumer.item_site().as_ref())
                    .and_then(|links| {
                        links
                            .iter()
                            .copied()
                            .find(|l| l.provider == c.site && l.contract == c.contract)
                    });
                if counts[&crate::decisions::Decision::target(c)] > 1
                    || link.is_some_and(|l| crate::decisions::grouped(exports, l))
                {
                    c.detail = Some(
                        link.map_or(c.contract.as_str(), |l| l.reason.as_str())
                            .into(),
                    );
                }
            }
            let bound = for_picker
                && candidates
                    .iter()
                    .any(|c| contract::site_choices(&c.contract));
            let witness = bound.then(|| witnesses.get(consumer)).flatten();
            let evidence = if bound {
                crate::decisions::associations(consumer, links, exports, repo)
            } else {
                Vec::new()
            };
            let limit = (consumer.contract.is_none())
                .then(|| consumer.lead.as_ref().map(|l| &l.limit))
                .flatten();
            let (mut cause, mut literal_coverage, mut unread) = (None, None, None);
            if kind == ItemKind::Unresolved {
                if let Some(&(word, text)) = causes.get(&consumer.site) {
                    cause = Some(text.to_string());
                    unread = Some(Unread::new(word, UnreadCount::NotCounted));
                }
                if cause.is_none() {
                    let coverage = consumer.fragments.iter().map(|s| s.chars().count()).sum();
                    literal_coverage = Some(coverage);
                    // ponytail: the export keys these records by site, so two unnamed calls of
                    // one site that differ in `via` or identity would both get the last one's.
                    unread = Some(unread_call(consumer, limit, coverage, candidates.len()));
                    if candidates.is_empty() {
                        let providers = exports.iter().flat_map(|e| &e.providers);
                        let excluded = exports.iter().flat_map(|e| e.excluded.iter());
                        let excluded = excluded.map(|(p, _)| p);
                        let why = contract::KINDS.iter().find_map(|kind| {
                            kind.no_candidates(
                                consumer,
                                &mut providers.clone(),
                                &mut excluded.clone(),
                                &missing,
                            )
                        });
                        if let Some((word, text)) = why {
                            cause = Some(text);
                            let counted = unread.as_mut().filter(|u| u.count == UnreadCount::None);
                            if let Some(unread) = counted {
                                unread.unmatched = Some(word);
                            }
                        }
                    }
                }
            }
            items.push(OpenItem {
                id: consumer.item_site().into_owned(),
                kind,
                repository: export.repository.clone(),
                line: files.line(&span.path, span.start),
                path: span.path.clone(),
                expression,
                enclosing: caller.map(|s| Enclosing {
                    name: crate::render::label(&s.id).to_string(),
                    span: range(s.span.start, s.span.end),
                }),
                candidates,
                witness,
                evidence,
                cause,
                literal_coverage,
                unread,
                limit: limit.cloned(),
            });
        }
    }
    items.sort_by(|a, b| a.id.cmp(&b.id));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::Level;

    fn ambiguous(contract: &str) -> Link {
        let mut link = Link::read(
            "r::src/a.ts::f::g#0".into(),
            "r::src/b.ts::h".into(),
            contract.into(),
            vec![crate::contract::Pair::MatchPathOnly.read("/", "r::src/a.ts::f::g#0")],
            crate::contract::Ends::default(),
            String::new(),
        );
        link.contest();
        link
    }

    #[test]
    fn each_limit_has_one_word() {
        for (limit, word, detail) in [
            (
                Some(Limit::Returned("c.base".into())),
                UnreadCause::ReturnedValue,
                Some("c.base"),
            ),
            (
                Some(Limit::Parameter("endpoint".into())),
                UnreadCause::Parameter,
                Some("endpoint"),
            ),
            (Some(Limit::ClientBase), UnreadCause::ClientBase, None),
            (Some(Limit::Other), UnreadCause::OtherPart, None),
            (None, UnreadCause::OtherPart, None),
        ] {
            assert_eq!(cause(limit.as_ref()), (word, detail), "{limit:?}");
        }
    }

    #[test]
    fn only_an_ambiguous_link_of_a_decidable_kind_is_an_item() {
        assert!(contract::consumer_item(
            &ambiguous("http::GET::/users"),
            &[]
        ));
        let mut exact = ambiguous("http::GET::/users");
        exact.level = Level::Exact;
        assert!(!contract::consumer_item(&exact, &[]));
    }
}
