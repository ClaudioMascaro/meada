use super::{Engine, Workspace};
use crate::decisions::{self, Association, Decision, LegacyCaller, ProviderMove, Witness};
use crate::index::Export;
use crate::items::OpenItem;
use crate::msg::Msg;
use crate::render::Files;
use crate::{Result, config, index, repo};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

#[derive(PartialEq)]
struct Observation {
    current: Option<(String, Option<Witness>)>,
    evidence: Vec<Association>,
    handler: Option<(String, String)>,
    incomplete: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Relocation {
    pub saved: Decision,
    pub id: String,
    pub witness: Witness,
    pub expression: String,
}

impl Engine {
    /// The decider's queue: the open items of this repository that no saved decision answers,
    /// in id order. A model's answer keeps its item open for a person, and out of this queue.
    pub(crate) fn decider_items(&self) -> Result<Vec<OpenItem>> {
        Ok((self.items()?.into_iter())
            .filter(|(item, chosen)| chosen.is_none() && item.repository == self.identity)
            .map(|(item, _)| item)
            .collect())
    }

    pub(crate) fn saved(&self, id: &str) -> Option<&Decision> {
        self.workspace.repos[0]
            .decisions
            .items
            .iter()
            .find(|d| d.call == id)
    }

    pub(crate) fn saved_for_inspection(&self, id: &str) -> Result<Option<&Decision>> {
        let saved = self.saved(id);
        let choices = &self.workspace.repos[0].decisions.items;
        if saved.is_some()
            || !choices
                .iter()
                .any(|d| d.selected().is_none() && d.witness.is_none())
        {
            return Ok(saved);
        }
        self.refresh()?;
        let aliases = index::legacy_calls(&self.dbs[0])?;
        Ok(choices.iter().find(|d| {
            d.selected().is_none()
                && d.witness.is_none()
                && aliases.get(&d.call).is_some_and(|current| current == id)
        }))
    }

    pub(super) fn check_legacy_callers(&self, exports: &mut [Export]) {
        for (e, r) in exports.iter_mut().zip(&self.workspace.repos) {
            let legacy: BTreeMap<_, _> = r
                .decisions
                .items
                .iter()
                .filter(|d| {
                    d.selected().is_none()
                        && d.target
                            .split_once("::")
                            .is_some_and(|(_, c)| crate::contract::site_choices(c))
                })
                .map(|d| (d.call.as_str(), d))
                .collect();
            if legacy.is_empty() {
                continue;
            }
            let mut paths = BTreeMap::<(String, &str), Vec<&str>>::new();
            for (id, rev) in repo::legacy_origins(&r.root, legacy) {
                match (rev, id.split("::").nth(1)) {
                    (Some(rev), Some(path)) => paths.entry((rev, path)).or_default().push(id),
                    _ => {
                        e.legacy.insert(id.to_owned(), LegacyCaller::Inconclusive);
                    }
                }
            }
            let mut files = Files::new(&r.root);
            let witnesses = std::cell::OnceCell::new();
            for ((rev, path), ids) in paths {
                match repo::changed_since(&r.root, &rev, path) {
                    Some(false) => continue,
                    None => {
                        e.legacy.extend(
                            ids.into_iter()
                                .map(|id| (id.to_owned(), LegacyCaller::Inconclusive)),
                        );
                        continue;
                    }
                    Some(true) => {}
                }
                let prior = repo::show_up_to(&r.root, &rev, path, Some(crate::render::SOURCE_MAX))
                    .ok()
                    .flatten();
                let current = witnesses.get_or_init(|| decisions::Witnesses::legacy(e, &mut files));
                let facts = prior.as_deref().and_then(|bytes| {
                    crate::lang::pack(crate::lang::pack_for(path)?)
                        .parse(path, bytes)
                        .ok()
                });
                let snapshot = facts
                    .as_ref()
                    .filter(|f| !f.misparsed && f.budget.is_none())
                    .and_then(|f| Some((f, index::historical_names(path, f)?, prior.as_deref()?)));
                for id in ids {
                    let current_id = e.legacy_calls.get(id).map_or(id, String::as_str);
                    let Some(c) = e.consumers.iter().find(|c| c.item_site() == current_id) else {
                        continue;
                    };
                    let matches = current.get(c).and_then(|w| {
                        let (facts, names, bytes) = snapshot.as_ref()?;
                        w.tracked_caller(
                            id,
                            path,
                            facts,
                            names.before_returned_handlers(path).unwrap_or(names),
                            bytes,
                            e,
                        )
                    });
                    let state = match matches {
                        Some(true) => continue,
                        Some(false) => LegacyCaller::Collision,
                        None => LegacyCaller::Inconclusive,
                    };
                    e.legacy.insert(id.to_owned(), state);
                }
            }
        }
    }

    fn observations(&self) -> Result<BTreeMap<(String, String), Observation>> {
        self.refresh()?;
        let exports = self.exports()?;
        let core = self.core_links(&exports);
        let replayed = self.links_and_decisions(&exports).0;
        let mut result = BTreeMap::new();
        for (repo, export) in self.workspace.repos.iter().zip(&exports) {
            let mut files = Files::new(&repo.root);
            let witnesses = decisions::Witnesses::new(export, false, &mut files);
            for d in &repo.decisions.items {
                let current = witnesses.current(d);
                let id = current
                    .as_ref()
                    .map_or_else(|| export.decision_call(d), |(id, _)| id.as_str());
                let consumer = export.consumers.iter().find(|c| c.item_site() == id);
                let evidence = consumer.map_or_else(Vec::new, |c| {
                    if let Some(operation) = &d.document {
                        let Some((identity, target)) = d.target.split_once("::") else {
                            return Vec::new();
                        };
                        return exports
                            .iter()
                            .find(|e| e.repository == identity)
                            .and_then(|e| {
                                crate::http::documents::choices(c, repo, export, e, target)
                                    .remove(operation.as_str())
                            })
                            .unwrap_or_default();
                    }
                    decisions::associations(c, &core, &exports, repo)
                });
                let current = consumer.map(|c| (c.item_site().into_owned(), witnesses.get(c)));
                let provider = replayed
                    .iter()
                    .find(|l| l.item_site() == id && l.chosen().is_some());
                let handler = provider.map(|l| {
                    let hash = exports
                        .iter()
                        .flat_map(|e| &e.symbols)
                        .find(|s| s.id == l.provider)
                        .map_or("", |s| s.hash.as_str());
                    (l.provider.clone(), hash.to_owned())
                });
                result.insert(
                    (repo.identity.clone(), d.call.clone()),
                    Observation {
                        current,
                        evidence,
                        handler,
                        incomplete: export.legacy.get(&d.call) == Some(&LegacyCaller::Inconclusive),
                    },
                );
            }
        }
        Ok(result)
    }

    pub(crate) fn review_changes(
        &self,
        changes: repo::Changes,
        out: &mut impl Write,
    ) -> Result<()> {
        let (base, paths) = repo::review_paths(self.root(), changes)?;
        let Some(base) = base else {
            writeln!(
                out,
                "{} {} ({})",
                Msg::DecideNoBaseline.text(),
                self.identity,
                paths.len()
            )?;
            return Ok(());
        };
        for peer in &self.workspace.missing {
            writeln!(
                out,
                "{}: {} ({})",
                Msg::DecideWaitingPeer.text(),
                peer.repo,
                peer.named_by
            )?;
        }
        if paths.is_empty() {
            return Ok(());
        }
        let base = repo::review_checkout(self.root(), &base)?;
        let mut unreadable = BTreeSet::new();
        let mut note = |identity: &str, root: &std::path::Path| {
            unreadable.insert((identity.to_owned(), root.join("meada.decisions.toml")));
        };
        let first = &self.workspace.repos[0];
        let mut old = first.clone();
        old.config = config::load(&base.0)?;
        // Resolve relative peer paths at the original checkout. Only the root's source
        // and index come from the temporary checkout of the base revision.
        let mut baseline = Workspace::discover_from(old, &mut note)?;
        for peer in &baseline.missing {
            writeln!(out, "{} {}", Msg::DecideBaselinePeer.text(), peer.repo)?;
        }
        baseline.repos[0].root.clone_from(&base.0);
        baseline.repos[0].index = index::path(&base.0);
        let before = Self::over(baseline)?;
        let head = Self::over(Workspace::discover_from(first.clone(), &mut note)?)?;
        for (identity, path) in unreadable {
            writeln!(
                out,
                "{} {} ({})",
                Msg::DecideUnreadableConsumer.text(),
                identity,
                path.display()
            )?;
        }
        let prior = before.observations()?;
        let after = head.observations()?;
        // A consumer can leave the workspace in this diff and still have a saved choice.
        let mut seen = BTreeSet::new();
        for repo in head
            .workspace
            .repos
            .iter()
            .chain(before.workspace.repos.iter())
        {
            if !seen.insert(&repo.identity) {
                continue;
            }
            for d in &repo.decisions.items {
                let key = (repo.identity.clone(), d.call.clone());
                let reason = match (prior.get(&key), after.get(&key)) {
                    (Some(a), Some(b))
                        if (a.incomplete || b.incomplete)
                            && repo.root == self.root()
                            && d.call
                                .split("::")
                                .nth(1)
                                .is_some_and(|path| paths.iter().any(|p| p == path)) =>
                    {
                        Msg::DecideIncompleteCaller
                    }
                    (Some(a), Some(b)) if a.current != b.current => Msg::DecideChangedCaller,
                    (Some(a), Some(b)) if a.evidence != b.evidence => Msg::DecideChangedEvidence,
                    (Some(a), Some(b)) if a.handler != b.handler => Msg::DecideChangedHandler,
                    (Some(_), Some(_)) => continue,
                    _ => Msg::DecideReviewChanged,
                };
                writeln!(
                    out,
                    "{} ({}) {} -> {} [{}]; {}",
                    repo.identity,
                    repo.root.display(),
                    d.call,
                    d.selected().unwrap_or(&d.target),
                    d.by,
                    reason.text()
                )?;
                if let Some(p) = d.p {
                    writeln!(out, "p = {p}")?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn validate_picks(&self, picks: &[Decision]) -> Result<BTreeSet<String>> {
        self.refresh()?;
        let repo = &self.workspace.repos[0];
        let partial = self.partial()?;
        let mut files = Files::new(&repo.root);
        let witnesses = decisions::Witnesses::new(&partial.exports[0], false, &mut files);
        let mut replaced = BTreeSet::new();
        for prior in &repo.decisions.items {
            let alias = partial.exports[0].decision_call(prior);
            if alias != prior.call {
                if picks.iter().any(|p| p.call == prior.call) {
                    return Err(format!(
                        "{} -> {alias}: saved ID belongs to a different call",
                        prior.call
                    )
                    .into());
                }
                if picks.iter().any(|p| p.call == alias) {
                    replaced.insert(prior.call.clone());
                }
            }
            if let Some((current, _)) = witnesses.current(prior)
                && prior.call != current
                && picks
                    .iter()
                    .any(|p| p.call == prior.call || p.call == current)
            {
                return Err(format!(
                    "{} -> {}: displaced caller; reconcile the saved calls before picking",
                    prior.call, current
                )
                .into());
            }
        }
        let items = self.items()?;
        for picked in picks.iter().filter(|p| p.selected().is_some()) {
            let current = items.iter().map(|(i, _)| i).find(|i| i.id == picked.call);
            if !current.is_some_and(|i| {
                i.witness == picked.witness
                    && i.candidates.iter().any(|c| {
                        Decision::target(c) == picked.target
                            && c.handler() == picked.site.as_deref()
                            && c.document() == picked.document.as_deref()
                            && if picked.document.is_some() {
                                &c.document_evidence
                            } else {
                                &i.evidence
                            } == &picked.evidence
                    })
            }) {
                return Err(format!(
                    "{}: caller or handler evidence changed before saving",
                    picked.call
                )
                .into());
            }
        }
        Ok(replaced)
    }

    pub(crate) fn relocations(&self) -> Result<Vec<Relocation>> {
        let repo = &self.workspace.repos[0];
        if !repo
            .decisions
            .items
            .iter()
            .any(|d| matches!(d.witness, Some(Witness::Expression { .. })))
        {
            return Ok(Vec::new());
        }
        self.refresh()?;
        let partial = self.partial()?;
        let export: &Export = &partial.exports[0];
        let mut files = Files::new(&repo.root);
        let witnesses = decisions::Witnesses::new(export, false, &mut files);
        let mut batch = Vec::new();
        let mut destinations = BTreeSet::new();
        let mut unresolved = BTreeSet::new();
        for d in &repo.decisions.items {
            let Some(saved @ Witness::Expression { .. }) = &d.witness else {
                continue;
            };
            let Some((id, witness)) = witnesses.current(d) else {
                unresolved.insert(saved.scope());
                continue;
            };
            if !destinations.insert(id.clone()) {
                return Ok(Vec::new());
            }
            if d.call == id {
                continue;
            }
            let Some(row) = export.calls.iter().find(|c| c.id == id) else {
                return Ok(Vec::new());
            };
            let Some(bytes) = files
                .get(&row.span.path)
                .and_then(|b| b.get(row.span.start as usize..row.span.end as usize))
            else {
                return Ok(Vec::new());
            };
            batch.push(Relocation {
                saved: d.clone(),
                id,
                witness,
                expression: String::from_utf8_lossy(bytes).into(),
            });
        }
        if batch.iter().any(|r| {
            unresolved.contains(r.witness.scope())
                || self.saved(&r.id).is_some()
                    && !batch.iter().any(|other| other.saved.call == r.id)
        }) {
            return Ok(Vec::new());
        }
        Ok(batch)
    }

    pub(crate) fn move_from(&self, id: &str) -> Result<Option<&Decision>> {
        let Some(d) = self.saved(id) else {
            return Ok(None);
        };
        let Some(site) = &d.site else { return Ok(None) };
        self.refresh()?;
        let partial = self.partial()?;
        if partial
            .exports
            .iter()
            .flat_map(|e| &e.symbols)
            .any(|s| s.id == *site)
            || partial
                .exports
                .iter()
                .flat_map(|e| &e.providers)
                .any(|p| p.site == *site)
        {
            return Ok(None);
        }
        Ok(Some(d))
    }

    pub(crate) fn move_text(&self, saved: &Decision, movement: ProviderMove) -> Result<String> {
        if self.move_from(&saved.call)? != Some(saved)
            || !self.local_item(&saved.call)?.is_some_and(|i| {
                i.candidates.iter().any(|c| {
                    c.handler() == Some(movement.to.as_str())
                        && Decision::target(c) == movement.target
                })
            })
        {
            return Err("handler move changed before confirmation".into());
        }
        let mut file = decisions::load(self.root())?;
        file.moves.push(movement);
        decisions::render(file)
    }
}
