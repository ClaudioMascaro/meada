use super::{Engine, Workspace};
use crate::decisions::{self, Association, Decision, ProviderMove, Witness};
use crate::index::Export;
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
}

#[derive(Debug, PartialEq)]
pub(crate) struct Relocation {
    pub saved: Decision,
    pub id: String,
    pub witness: Witness,
    pub expression: String,
}

impl Engine {
    pub(crate) fn saved(&self, id: &str) -> Option<&Decision> {
        self.workspace.repos[0]
            .decisions
            .items
            .iter()
            .find(|d| d.call == id)
    }

    pub(super) fn check_legacy_callers(&self, exports: &mut [Export]) -> Result<()> {
        if self.read_only {
            return Ok(());
        }
        for (e, r) in exports.iter_mut().zip(&self.workspace.repos) {
            let legacy: BTreeMap<_, _> = r
                .decisions
                .items
                .iter()
                .filter(|d| {
                    d.site.is_none()
                        && d.target
                            .split_once("::")
                            .is_some_and(|(_, c)| crate::contract::site_choices(c))
                })
                .map(|d| (d.call.as_str(), d))
                .collect();
            if legacy.is_empty() {
                continue;
            }
            let mut revisions = BTreeMap::<String, Vec<String>>::new();
            for (id, rev) in repo::legacy_origins(&r.root) {
                if legacy.contains_key(id.as_str())
                    && let Some(path) = id.split("::").nth(1)
                    && repo::changed_since(&r.root, &rev, path)
                {
                    revisions.entry(rev).or_default().push(id);
                }
            }
            if revisions.is_empty() {
                continue;
            }
            let current = decisions::Witnesses::new(e, true, &mut Files::new(&r.root));
            for (rev, ids) in revisions {
                let base = repo::review_checkout(&r.root, &rev)?;
                let decisions_at_base = decisions::load(&base.0)?;
                let cfg = config::load(&base.0)?;
                let db = index::open(&index::path(&base.0), &base.0, &r.identity, &cfg.serve)?;
                let old = index::export(&db, &r.identity)?;
                let prior = decisions::Witnesses::new(&old, true, &mut Files::new(&base.0));
                for id in ids {
                    if !decisions_at_base
                        .items
                        .iter()
                        .any(|d| d == legacy[id.as_str()])
                    {
                        continue;
                    }
                    let Some(w) = old
                        .consumers
                        .iter()
                        .find(|c| c.item_site() == id)
                        .and_then(|c| prior.get(c))
                    else {
                        continue;
                    };
                    let now = e
                        .consumers
                        .iter()
                        .find(|c| c.item_site() == id)
                        .and_then(|c| current.get(c));
                    if now.is_some_and(|n| !w.matches(&n)) {
                        e.legacy_collisions.insert(id);
                    }
                }
            }
        }
        Ok(())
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
                let id = current.as_ref().map_or(d.call.as_str(), |(id, _)| id);
                let consumer = export.consumers.iter().find(|c| c.item_site() == id);
                let evidence = consumer.map_or_else(Vec::new, |c| {
                    decisions::associations(c, &core, &exports, repo)
                });
                let current = consumer.map(|c| (c.item_site().into_owned(), witnesses.get(c)));
                let provider = replayed
                    .iter()
                    .find(|l| l.item_site() == id && l.level == crate::contract::Level::Decided);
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
        let mut repos = self.workspace.repos.clone();
        let old = &mut repos[0];
        old.root.clone_from(&base.0);
        old.index = index::path(&old.root);
        old.config = config::load(&old.root)?;
        let peers = old.config.peers.clone();
        for peer in &peers {
            if !repos.iter().any(|r| r.identity == peer.repo) {
                writeln!(out, "{} {}", Msg::DecideBaselinePeer.text(), peer.repo)?;
            }
        }
        let before = Self::over(Workspace {
            repos,
            missing: self.workspace.missing.clone(),
        })?
        .observations()?;
        let after = self.observations()?;
        for repo in &self.workspace.repos {
            for d in &repo.decisions.items {
                let key = (repo.identity.clone(), d.call.clone());
                let reason = match (before.get(&key), after.get(&key)) {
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
                    d.site.as_ref().unwrap_or(&d.target),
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

    pub(crate) fn validate_picks(&self, picks: &[Decision]) -> Result<()> {
        self.refresh()?;
        let repo = &self.workspace.repos[0];
        let partial = self.partial()?;
        let mut files = Files::new(&repo.root);
        let witnesses = decisions::Witnesses::new(&partial.exports[0], false, &mut files);
        for prior in &repo.decisions.items {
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
        for picked in picks.iter().filter(|p| p.site.is_some()) {
            let current = items.iter().map(|(i, _)| i).find(|i| i.id == picked.call);
            if !current.is_some_and(|i| {
                i.witness == picked.witness
                    && i.evidence == picked.evidence
                    && i.candidates.iter().any(|c| {
                        picked.site.as_ref() == Some(&c.site)
                            && Decision::target(c) == picked.target
                    })
            }) {
                return Err(format!(
                    "{}: caller or handler evidence changed before saving",
                    picked.call
                )
                .into());
            }
        }
        Ok(())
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
                i.candidates
                    .iter()
                    .any(|c| c.site == movement.to && Decision::target(c) == movement.target)
            })
        {
            return Err("handler move changed before confirmation".into());
        }
        let mut file = decisions::load(self.root())?;
        file.moves.push(movement);
        decisions::render(file)
    }
}
