//! The query engine: opens a workspace from a directory and answers over its indexes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::contract::{self, ContractKind, Hit, KINDS, Level, Link, Role, Search, View};
pub use crate::decisions::{Cause, Evaluation, Stale, Waiting};
use crate::index::{CallSite, Consumer, Dropped, Export, State, Symbol};
pub use crate::items::{Candidate, Enclosing, ItemKind, OpenItem};
use crate::msg::{Fix, Msg};
use crate::partial::{self, Partial};
use crate::render::{
    DOCUMENTED_ONLY, Files, REPOSITORY_LEVEL, callee, label, mark, rank, section, unresolved,
};
use crate::repo::Change;
pub use crate::repo::Changes;
pub use crate::trace::affected::Affected;
use crate::trace::affected::{Attributed, Open};
pub use crate::trace::{Direction, Start};
use crate::workspace::{Manifest, Missing, Repository, Workspace};
use crate::{
    Result, config, config_values, decisions, document, drift_view, iac, index, items, kube,
    render, repo, trace,
};
use meada_core::context::{self, shape_lines};
use meada_core::search;

#[doc(hidden)]
pub use crate::partial::with_every_row;

/// What `Engine::status_report` gives: the decisions of each repository that are stale or
/// waiting, and each repository's status lines, in workspace order.
pub type Report = (Vec<Evaluation>, Vec<Vec<String>>);

pub struct Engine {
    /// The index of each repository of the workspace, one connection each (SQLite attaches at
    /// most 10 databases to one), in `workspace.repos` order: the first is where Meada runs.
    dbs: Vec<Connection>,
    workspace: Workspace,
    root: PathBuf,
    identity: String,
    /// Opened from a manifest (server mode): every index read-only, never refreshed.
    read_only: bool,
    /// Where the export's `commit` and `dirty` come from (ADR 0004, #512).
    commit_source: CommitSource,
}

/// Where an engine learns the indexed commit of the repository where Meada runs.
enum CommitSource {
    /// Locally: from the checkout, around the refresh `export` makes.
    Checkout,
    /// Server mode: the commit `meada index --workspace` recorded beside the index.
    Recorded,
    /// At a generation: the `head` its document records for each repository, in workspace
    /// order.
    #[cfg(feature = "snapshot")]
    Generation(Vec<Option<String>>),
}

impl Engine {
    /// Opens the workspace of the repository that contains `dir`. Every repository's index
    /// lives inside its own `.meada/`; every query refreshes them first.
    pub fn open(dir: &Path) -> Result<Self> {
        Self::over(Workspace::discover(dir)?)
    }

    /// Opens the workspace the manifest at `manifest` lists (server mode, ADR 0011), `repo`
    /// first, for one answer: every index lives under the manifest's `index_dir`, keyed by
    /// identity, and is opened read-only. Nothing is stat'ed, refreshed, created or written;
    /// only `meada index --workspace` writes. One read transaction lasts as long as the engine,
    /// so open one per answer: it reads each index as one commit left it, and a commit waits
    /// for it. A missing or unreadable index, or one a commit in progress locks past the busy
    /// timeout, is an error naming the repository (`index::open_read`).
    pub fn open_manifest(manifest: &Path, repo: &str) -> Result<Self> {
        let shown = manifest.display().to_string();
        Self::read(
            Manifest::read_listed(manifest)?.workspace(repo, &|_| true)?,
            Fix::Index(&shown),
        )
    }

    /// `open_manifest` over `listed`, the manifest at `manifest` as `served` read it when the
    /// server started, with the repositories `reads` (`Manifest::workspace`): only `repo`'s
    /// mirror is checked again (`Repository::recheck`), and every index is opened as
    /// `open_manifest` opens it. A call of `meada mcp --listen`.
    pub(crate) fn open_listed(
        listed: &Manifest,
        repo: &str,
        manifest: &Path,
        reads: &dyn Fn(&str) -> bool,
    ) -> Result<Self> {
        let workspace = listed.clone().workspace(repo, reads)?;
        (workspace.repos[0].recheck()).map_err(|problem| format!("{repo}: {problem}"))?;
        Self::read(workspace, Fix::Index(&manifest.display().to_string()))
    }

    /// `open_manifest` over the generation `held` (`--generations`, feature `snapshot`), `repo`
    /// first, for one answer: the repositories, mirrors and indexes are the ones the generation
    /// recorded that `reads` (`Manifest::workspace`), and every index opens read-only. Nothing
    /// is read before the indexes; the mirrors are not touched with `git`, since the pull
    /// checked them. A call of `meada mcp --listen --generations` answers from the generation
    /// its request was routed by.
    #[cfg(feature = "snapshot")]
    pub(crate) fn open_held(
        held: &crate::snapshot::serve::Held,
        repo: &str,
        reads: &dyn Fn(&str) -> bool,
    ) -> Result<Self> {
        let dir = held.dir.display().to_string();
        let fix = Fix::Generation {
            id: &held.id,
            dir: &dir,
        };
        let engine = Self::read(held.listed.clone().workspace(repo, reads)?, fix)?;
        Ok(engine.at_generation(held))
    }

    /// `open_held` over one named workspace of the generation (#342): `listed` is the workspace
    /// `Held::context` built, `repo` first.
    #[cfg(feature = "snapshot")]
    pub(crate) fn open_context(
        held: &crate::snapshot::serve::Held,
        listed: &Manifest,
        repo: &str,
        reads: &dyn Fn(&str) -> bool,
    ) -> Result<Self> {
        let dir = held.dir.display().to_string();
        let fix = Fix::Generation {
            id: &held.id,
            dir: &dir,
        };
        let engine = Self::read(listed.clone().workspace(repo, reads)?, fix)?;
        Ok(engine.at_generation(held))
    }

    /// The engine with its indexed commit the one the generation `held` records.
    #[cfg(feature = "snapshot")]
    fn at_generation(mut self, held: &crate::snapshot::serve::Held) -> Self {
        let heads = self.workspace.repos.iter().map(|r| held.head(&r.identity));
        self.commit_source = CommitSource::Generation(heads.collect());
        self
    }

    /// `open_held` over the generation current in the `local_dir` of the node manifest at
    /// `manifest` (`meada export --generations`).
    #[cfg(feature = "snapshot")]
    pub fn open_node(manifest: &Path, repo: &str) -> Result<Self> {
        let (_, local) = crate::snapshot::serve::node(manifest)?;
        repo::isolate(&local);
        Self::open_held(&crate::snapshot::serve::held(&local)?, repo, &|_| true)
    }

    /// Opens every index of `workspace` read-only; `fix` says where an index that cannot be
    /// read is fixed.
    fn read(workspace: Workspace, fix: Fix) -> Result<Self> {
        let dbs = (workspace.repos.iter())
            .map(|r| index::open_read(&r.index, &r.identity, fix))
            .collect::<Result<_>>()?;
        let here = &workspace.repos[0];
        Ok(Self {
            dbs,
            root: here.root.clone(),
            identity: here.identity.clone(),
            workspace,
            read_only: true,
            commit_source: CommitSource::Recorded,
        })
    }

    /// Opens every index of `workspace` where its repository says it lives
    /// (`Repository::index`).
    fn over(workspace: Workspace) -> Result<Self> {
        // Opening builds a missing index, or rebuilds one of another schema.
        Self::over_with(workspace, |r| {
            index::open(&r.index, &r.root, &r.identity, &r.config.serve)
        })
    }

    /// `over`, each index opened by `open`, one repository at a time in workspace order.
    fn over_with(
        workspace: Workspace,
        open: impl Fn(&Repository) -> Result<Connection>,
    ) -> Result<Self> {
        let dbs = (workspace.repos.iter()).map(open).collect::<Result<_>>()?;
        let here = &workspace.repos[0];
        Ok(Self {
            dbs,
            root: here.root.clone(),
            identity: here.identity.clone(),
            workspace,
            read_only: false,
            commit_source: CommitSource::Checkout,
        })
    }

    /// Brings every index of the workspace up to date with the files on disk (ADR 0004), with
    /// no watcher: only files whose mtime or size changed are hashed. Each repository is
    /// refreshed on its own, through its own connection; links are derived from the stored
    /// contracts at query time, so links that touch a changed file follow it. Does nothing on
    /// an engine opened from a manifest: there the operator's `meada index` refreshes. A refresh
    /// reads each repository's `[serve]` table from its `meada.toml` (#758), not the one this
    /// engine read when it opened.
    pub fn refresh(&self) -> Result<()> {
        if self.read_only {
            return Ok(());
        }
        let serve = |root: &Path| -> Result<_> { Ok(config::load(root)?.serve) };
        // The peers' connections stay open for the session (#443): `exports` reads the same
        // handles, so a peer is never refreshed in one file and read from another.
        for (peer, db) in self.workspace.repos[1..].iter().zip(&self.dbs[1..]) {
            index::refresh(db, &peer.root, &peer.identity, &|| serve(&peer.root))?;
        }
        index::refresh(&self.dbs[0], &self.root, &self.identity, &|| {
            serve(&self.root)
        })
    }

    /// The canonical export of the repository where Meada runs: its whole index, plus the
    /// links from its consumers and to its providers, as sorted, pretty-printed JSON.
    pub fn export(&self) -> Result<String> {
        let before = match self.commit_source {
            CommitSource::Checkout => repo::head(&self.root).ok(),
            _ => None,
        };
        self.refresh()?;
        let commit = match &self.commit_source {
            CommitSource::Checkout => self.checkout_commit(before),
            CommitSource::Recorded => {
                index::indexed_commit(&self.dbs[0], &self.workspace.repos[0].index)
                    .map(|commit| (commit, false))
            }
            #[cfg(feature = "snapshot")]
            CommitSource::Generation(heads) => {
                (heads.first().cloned().flatten()).map(|commit| (commit, false))
            }
        };
        let mut exports = self.exports()?;
        let here = format!("{}::", self.identity);
        let (all, mut evaluations) = self.links_and_decisions(&exports);
        // The processes cross repositories: they walk every link, not only the local ones.
        let graph = trace::Graph::new(&self.workspace, &exports, &all);
        let processes = (exports[0].entry_points.iter())
            .map(|e| graph.export_process(e))
            .collect();
        let chart_image_rows = graph.into_chart_image_rows(&exports[0]);
        let items = items::list(
            &self.workspace.repos,
            &exports,
            &all,
            &self.workspace.missing,
        );
        let open_items = self
            .items_from(&exports, items, &all)
            .into_iter()
            .filter_map(|(item, decided)| {
                (!decided && item.repository == self.identity).then(|| item.written())
            })
            .collect();
        let links = all.into_iter();
        let links = links.filter(|l| contract::link_in_repository(l, &self.identity));
        // A use read from a pipeline or an action sits on the CI node that holds its key.
        let holders: HashMap<&str, &str> = (exports.iter().flat_map(|e| &e.config_uses))
            .filter_map(|u| Some((u.site.as_str(), u.holder.as_deref()?)))
            .collect();
        let provisions = iac::provision::links(&exports)
            .into_iter()
            .filter(|l| {
                l.side == self.identity
                    || l.side.starts_with(&here)
                    || l.provisioner.starts_with(&here)
            })
            .map(|mut link| {
                if let Some(holder) = holders.get(link.side.as_str()) {
                    link.side = holder.to_string();
                }
                link
            })
            .collect();
        let mut export = exports.swap_remove(0);
        export.provisions = provisions;
        export.processes = processes;
        export.links = links.collect();
        export.stale_decisions = evaluations.swap_remove(0).stale;
        let mut written = export.written();
        written.executions.extend(chart_image_rows);
        written.open_items = open_items;
        if let Some((commit, dirty)) = commit {
            (written.commit, written.dirty) = (Some(commit), Some(dirty));
        }
        Ok(written.write()?)
    }

    /// The indexed commit of a local checkout and whether it was dirty, read after the refresh:
    /// `before` is what `HEAD` named before it. Both are known only when `HEAD` did not move
    /// and the index is fresh, as `meada index --workspace` decides before recording.
    fn checkout_commit(&self, before: Option<String>) -> Option<(String, bool)> {
        let before = before?;
        // By the `[serve]` table the refresh read (#758), not the one read at the open.
        let serve = config::load(&self.root).map(|config| config.serve);
        // A freshness check that fails leaves the commit unknown rather than failing the export.
        let fresh = serve
            .and_then(|serve| index::fresh(&self.dbs[0], &self.root, &self.identity, &serve))
            .unwrap_or(false);
        if !fresh || repo::head(&self.root).ok().as_ref() != Some(&before) {
            return None;
        }
        repo::changed(&self.root).ok().map(|dirty| (before, dirty))
    }

    /// Read each repository's index in workspace order and retain its identity on failure.
    fn each_index<T>(
        &self,
        read: impl Fn(&Connection, &Repository) -> Result<T>,
    ) -> Result<Vec<T>> {
        (self.dbs.iter().zip(&self.workspace.repos))
            .map(|(db, m)| read(db, m).map_err(|e| format!("{}: {e}", m.identity).into()))
            .collect()
    }

    /// The index content of every repository of the workspace, with the contracts its
    /// `meada.toml` declares, in workspace order.
    fn exports(&self) -> Result<Vec<Export>> {
        let mut exports = self.each_index(|db, m| {
            let mut export = index::export(db, &m.identity)?;
            export.root = m.root.clone();
            export.decisions = m.decisions.clone();
            for kind in contract::KINDS {
                kind.read_declarations(m, db, &mut export)?;
                kind.declare(m, &mut export);
            }
            Ok(export)
        })?;
        // Each kind's step over the whole workspace, once every repository has declared.
        contract::workspace_steps(&mut exports, &self.workspace.repos);
        self.commits(&mut exports);
        Ok(exports)
    }

    /// The exports a query reads (#396, `partial.rs`): every repository's contract rows, with
    /// the symbols the kinds look up (`ContractKind::symbols_read`) and the calls its decisions
    /// name, declared and stepped as `exports` does. The query reads the code rows of its
    /// answer into it before it looks them up.
    fn partial(&self) -> Result<Partial<'_>> {
        let mut partial = Partial::open(&self.dbs, &self.workspace.repos)?;
        for (n, repo) in self.workspace.repos.iter().enumerate() {
            partial.exports[n].decisions = repo.decisions.clone();
            for kind in contract::KINDS {
                kind.read_declarations(repo, &self.dbs[n], &mut partial.exports[n])?;
            }
            for kind in contract::KINDS {
                match kind.symbols_read(repo, &partial.exports[n]) {
                    None => partial.every_symbol(n)?,
                    Some(ids) => partial.symbols(Some(n), &ids)?,
                }
            }
            let decided: Vec<&str> = (repo.decisions.items.iter())
                .map(|d| d.call.as_str())
                .collect();
            partial.calls(Some(n), &decided)?;
            for kind in contract::KINDS {
                kind.declare(repo, &mut partial.exports[n]);
            }
        }
        contract::workspace_steps(&mut partial.exports, &self.workspace.repos);
        self.commits(&mut partial.exports);
        Ok(partial)
    }

    /// Sets the indexed commit of each repository that holds a provider of a kind that reads
    /// it (`ContractKind::reads_commit`), from where this engine learns commits: the checkout,
    /// the commit recorded beside the index, or the generation's document.
    fn commits(&self, exports: &mut [Export]) {
        let read: Vec<_> = (KINDS.iter().filter(|k| k.reads_commit()))
            .map(|k| format!("{}::", k.prefix()))
            .collect();
        for (n, export) in exports.iter_mut().enumerate() {
            let providers = &export.providers;
            if !(providers.iter()).any(|p| read.iter().any(|r| p.contract.starts_with(r))) {
                continue;
            }
            let repo = &self.workspace.repos[n];
            export.commit = match &self.commit_source {
                // ponytail: one `git` call per such repository on each query; keep the head by
                // the mtime of `.git/HEAD` and its ref when a workspace makes it slow.
                CommitSource::Checkout => repo::head(&repo.root).ok(),
                CommitSource::Recorded => index::indexed_commit(&self.dbs[n], &repo.index),
                #[cfg(feature = "snapshot")]
                CommitSource::Generation(heads) => heads.get(n).cloned().flatten(),
            };
        }
    }

    /// Every link of the workspace, sorted.
    fn links(&self, exports: &[Export]) -> Vec<Link> {
        self.links_and_decisions(exports).0
    }

    /// Every link of the workspace, sorted, with the decisions replayed and the passes of the
    /// kinds after them (`ContractKind::after_links`), and the decisions of each repository
    /// that did not apply, in workspace order.
    fn links_and_decisions(&self, exports: &[Export]) -> (Vec<Link>, Vec<Evaluation>) {
        let (mut links, mut evaluations) =
            decisions::replay(self.core_links(exports), &self.workspace, exports, |d| {
                !iac::provision::handles(d) && !KINDS.iter().any(|k| k.owns_decision(d))
            });
        for (evaluation, provisioning) in evaluations
            .iter_mut()
            .zip(iac::provision::reports(&self.workspace, exports))
        {
            evaluation.stale.extend(provisioning.stale);
            evaluation.waiting.extend(provisioning.waiting);
        }
        for kind in contract::KINDS {
            for (evaluation, extra) in evaluations
                .iter_mut()
                .zip(kind.decision_reports(&self.workspace, exports))
            {
                evaluation.stale.extend(extra.stale);
                evaluation.waiting.extend(extra.waiting);
            }
            kind.after_links(&mut links, exports);
        }
        (links, evaluations)
    }

    /// Every link of the workspace as the core derives it from the stored contracts, before
    /// any decision.
    fn core_links(&self, exports: &[Export]) -> Vec<Link> {
        let repos = &self.workspace.repos;
        let providers: Vec<_> = exports
            .iter()
            .zip(repos)
            .flat_map(|(e, m)| e.providers.iter().map(move |p| (m, p)))
            .collect();
        let prepared = contract::KINDS
            .iter()
            .filter_map(|kind| {
                kind.workspace_links(exports, &providers)
                    .map(|links| (kind.prefix(), links))
            })
            .collect::<Vec<_>>();
        let mut links = Vec::new();
        for (export, from) in exports.iter().zip(repos) {
            for consumer in &export.consumers {
                let Some(kind) = consumer.contract.as_deref().and_then(contract::kind_of) else {
                    continue;
                };
                if prepared.iter().any(|(prefix, _)| *prefix == kind.prefix()) {
                    continue;
                }
                links.extend(kind.link(consumer, from, &providers, exports));
            }
        }
        links.extend(prepared.into_iter().flat_map(|(_, links)| links));
        links
    }

    /// For each repository of the workspace, in workspace order, the decisions that do not
    /// apply with their cause (stale), and those that wait on a missing peer.
    pub fn decision_report(&self) -> Result<Vec<Evaluation>> {
        self.refresh()?;
        Ok(self.links_and_decisions(&self.exports()?).1)
    }

    /// `decision_report`, with, for each repository of the workspace, in workspace order, the
    /// status lines: each kind's own (a `via` that names no symbol, a resource no link reaches),
    /// its documents' (one ignored, a route listed twice), the source files a pack dropped for
    /// passing a budget and the shape drift's.
    pub fn status_report(&self) -> Result<Report> {
        self.refresh()?;
        self.report()
    }

    /// `status_report` over the indexes as they are, refreshed or not.
    fn report(&self) -> Result<Report> {
        let exports = self.exports()?;
        let (links, evaluations) = self.links_and_decisions(&exports);
        let repos = &self.workspace.repos;
        let entries = drift_view::entries(repos, &exports, &links);
        let drift = drift_view::counts(repos.len(), &entries);
        let configs = self.each_index(|db, _| config_values::status(db))?;
        let kubes = self.each_index(|db, _| kube::status(db))?;
        let orphans = iac::orphans::Scope::new(&exports).reports();
        let mut prepared_status = contract::KINDS
            .iter()
            .filter_map(|kind| {
                kind.workspace_status(repos, &exports, &links)
                    .map(|rows| (kind.prefix(), rows))
            })
            .collect::<Vec<_>>();
        let lines = (repos
            .iter()
            .zip(&exports)
            .zip(drift)
            .zip(configs)
            .zip(kubes))
        .zip(orphans)
        .enumerate()
        .map(
            |(n, (((((repo, export), drift), config), kube), orphans))| {
                let prefix = format!("{}::", repo.identity);
                let mut lines: Vec<String> = (contract::KINDS.iter())
                    .flat_map(|kind| {
                        match prepared_status
                            .iter_mut()
                            .find(|(prefix, _)| *prefix == kind.prefix())
                        {
                            Some((_, rows)) => std::mem::take(&mut rows[n]),
                            None => kind.scope_status(repo, export, &exports, &links),
                        }
                    })
                    .collect();
                lines.extend(document::report(repo, export));
                lines.extend(orphans);
                lines.extend(config);
                lines.extend(kube);
                lines.extend(export.dropped.iter().map(|(path, limit)| match *limit {
                    Dropped::Bytes(limit) => Msg::FileTooBroad { path, limit }.text(),
                    Dropped::Usings(limit) => Msg::FileTooManyUsings { path, limit }.text(),
                    Dropped::Misparsed => Msg::FileMisparsed { path }.text(),
                }));
                if drift > 0 {
                    lines.push(Msg::Drift(drift).text());
                }
                let inferred = (links.iter())
                    .any(|l| l.level == Level::Inferred && l.consumer.starts_with(&prefix));
                if drift > 0 || inferred {
                    lines.push(Msg::ReportHint.text());
                }
                lines
            },
        )
        .collect();
        Ok((evaluations, lines))
    }

    /// The decisions of the repository where Meada runs that are stale or waiting.
    pub fn local_decisions(&self) -> Result<Evaluation> {
        let all = self.decision_report()?;
        Ok(all
            .into_iter()
            .find(|e| e.repository == self.identity)
            .unwrap_or_else(|| Evaluation {
                repository: self.identity.clone(),
                stale: vec![],
                waiting: vec![],
            }))
    }

    /// The root of the repository where Meada runs.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The setting the index stored for the file at `path` of the repository where Meada runs.
    pub(crate) fn stored_setting(&self, path: &str) -> Option<String> {
        index::stored_setting(&self.dbs[0], path)
    }

    /// The open items whose call lives in the repository where Meada runs, in id order: the
    /// ones `meada decide` works on.
    pub fn local_items(&self) -> Result<Vec<OpenItem>> {
        let mut items = self.open_items()?;
        items.retain(|i| i.repository == self.identity);
        Ok(items)
    }

    /// The item `id` of the repository where Meada runs, open or with a decision that applies,
    /// as the core sees it (every candidate, as if undecided): what `meada decide --item`
    /// redoes. `None` when the call is no such item.
    pub fn local_item(&self, id: &str) -> Result<Option<OpenItem>> {
        Ok((self.items()?.into_iter())
            .map(|(item, _)| item)
            .find(|i| i.id == id && i.repository == self.identity))
    }

    /// The open items of the workspace, ambiguous links and unresolved consumers that no
    /// decision resolves, in id order, each with its sorted candidates. Callers keep the ones
    /// whose `repository` they own.
    pub fn open_items(&self) -> Result<Vec<OpenItem>> {
        Ok((self.items()?.into_iter())
            .filter_map(|(item, decided)| (!decided).then_some(item))
            .collect())
    }

    /// The items of the workspace as the core sees them, in id order, each with whether a
    /// decision applies to it (its call has a `decided` link once the decisions replay).
    fn items(&self) -> Result<Vec<(OpenItem, bool)>> {
        self.refresh()?;
        let mut partial = self.partial()?;
        let core = self.core_links(&partial.exports);
        let mut sites = items::sites(&partial.exports, &core);
        sites.extend(iac::provision::item_sites(&partial.exports));
        partial.sites(sites)?;
        let exports = partial.exports;
        let items = items::list(
            &self.workspace.repos,
            &exports,
            &core,
            &self.workspace.missing,
        );
        let (links, _) = decisions::replay(core, &self.workspace, &exports, |d| {
            !iac::provision::handles(d) && !KINDS.iter().any(|k| k.owns_decision(d))
        });
        Ok(self.items_from(&exports, items, &links))
    }

    fn items_from(
        &self,
        exports: &[Export],
        items: Vec<OpenItem>,
        replayed: &[Link],
    ) -> Vec<(OpenItem, bool)> {
        let decided: HashSet<String> = (replayed.iter())
            .filter(|l| l.level == Level::Decided)
            .map(|l| l.item_site().into_owned())
            .collect();
        let mut items: Vec<_> = (items.into_iter())
            .map(|item| {
                let applied = decided.contains(item.id.as_str());
                (item, applied)
            })
            .collect();
        items.extend(iac::provision::items(&self.workspace, exports));
        for kind in KINDS {
            items.extend(kind.decision_items(exports));
        }
        items.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        items
    }

    /// The chain from `start`, followed `direction` through calls inside repositories and
    /// links between them, across the whole workspace, until it ends, a cycle closes or the
    /// budget runs out; one indented line per call or hop, then the chain footer and any missing
    /// peer. `start` names a symbol, a route (`http::GET::/users/{}`, `GET /users/{}` or
    /// `/users/{}`) or a call site, or takes the symbols the uncommitted changes touch.
    pub fn trace(
        &self,
        start: Start,
        direction: Direction,
        budget: Option<usize>,
    ) -> Result<String> {
        let changes = match start {
            Start::Uncommitted => Some(repo::uncommitted(&self.root)?),
            Start::From(_) | Start::Changes => None,
        };
        self.traced(start, changes, direction, budget)
    }

    /// The chain from the symbols `changes` touch (`Start::Changes`), as `trace` answers it;
    /// a range whose head is not checked out, or over a tree that differs from it, is refused.
    pub fn trace_changes(
        &self,
        changes: Changes,
        direction: Direction,
        budget: Option<usize>,
    ) -> Result<String> {
        let changes = changes.read(&self.root)?;
        self.traced(Start::Changes, Some(changes), direction, budget)
    }

    /// Everything `changes` may affect (`meada trace --affected`): the walk up over the edges
    /// that mean "depends on", with what it could not place listed apart.
    pub fn affected(&self, changes: Changes) -> Result<Affected> {
        let base = changes.base();
        let changes = [changes.read(&self.root)?];
        let mut answers = self.walked(&changes, base, |graph, changes, roots, open, a| {
            trace::affected::answer(graph, changes, roots, open, a)
        })?;
        Ok(answers.remove(0))
    }

    /// `affected` for many changes in one run, each a block of whole files with its label:
    /// one refresh, one reading over every block's starts, one graph, one walk per block.
    pub fn affected_batch(
        &self,
        blocks: Vec<(String, Vec<String>)>,
    ) -> Result<Vec<(String, Affected)>> {
        let changes = (blocks.iter())
            .map(|(_, paths)| Changes::Files(paths).read(&self.root))
            .collect::<Result<Vec<_>>>()?;
        let answers = self.walked(&changes, None, |graph, changes, roots, open, a| {
            trace::affected::answer(graph, changes, roots, open, a)
        })?;
        Ok(blocks
            .into_iter()
            .map(|(label, _)| label)
            .zip(answers)
            .collect())
    }

    /// Reads what each block of `blocks` touches and what the affected walk from them needs,
    /// then hands `then`, per block, the graph, its changes, the ids they root, the paths left
    /// open and what its lockfiles root. `base` is the revision the changes start from, which a
    /// lockfile is compared with.
    pub(crate) fn walked<R>(
        &self,
        blocks: &[Vec<(String, Change)>],
        base: Option<&str>,
        mut then: impl FnMut(
            &trace::Graph<'_>,
            &[(String, Change)],
            &[String],
            Vec<Open>,
            Attributed,
        ) -> R,
    ) -> Result<Vec<R>> {
        self.refresh()?;
        let mut partial = self.partial()?;
        let links = self.links(&partial.exports);
        for changes in blocks {
            trace::starts(&mut partial, Start::Changes, Some(changes), Direction::Up)?;
        }
        let attributed: Vec<Attributed> = {
            let graph = trace::Graph::new(&self.workspace, &partial.exports, &links);
            let facts = |names: &[&str]| crate::index::facts_loading(&self.dbs[0], names);
            let facts_at = |paths: &[&str]| crate::index::facts_of(&self.dbs[0], paths);
            (blocks.iter())
                .map(|changes| trace::affected::attribute(&graph, changes, base, facts, facts_at))
                .collect::<Result<_>>()?
        };
        // The files a lockfile roots are read as whole files are.
        for a in &attributed {
            trace::starts(
                &mut partial,
                Start::Changes,
                Some(&a.as_changes()),
                Direction::Up,
            )?;
        }
        let rooted: Vec<(Vec<String>, Vec<Open>)> = {
            let graph = trace::Graph::new(&self.workspace, &partial.exports, &links);
            (blocks.iter().zip(&attributed))
                .map(|(changes, a)| trace::affected::roots(&graph, changes, a))
                .collect()
        };
        let every: Vec<String> = rooted.iter().flat_map(|(roots, _)| roots.clone()).collect();
        trace::read_affected(&mut partial, &links, every)?;
        // What the changed lines read, so the answer can place it.
        let read: Vec<String> = {
            let graph = trace::Graph::new(&self.workspace, &partial.exports, &links);
            (blocks.iter().zip(&rooted))
                .flat_map(|(changes, (roots, _))| trace::affected::reads(&graph, changes, roots))
                .map(|(id, _)| id.to_string())
                .collect()
        };
        partial.symbols(None, &read)?;
        partial.calls(None, &read)?;
        let graph = trace::Graph::new(&self.workspace, &partial.exports, &links);
        Ok((blocks.iter().zip(rooted).zip(attributed))
            .map(|((changes, (roots, open)), a)| then(&graph, changes, &roots, open, a))
            .collect())
    }

    /// `trace`'s body: `changes` holds what a change start touches.
    fn traced(
        &self,
        start: Start,
        changes: Option<Vec<(String, repo::Change)>>,
        direction: Direction,
        budget: Option<usize>,
    ) -> Result<String> {
        self.refresh()?;
        let mut partial = self.partial()?;
        let links = self.links(&partial.exports);
        // A CI contract starts at the pipeline that provides it, as the pipeline's name does.
        let node = match start {
            Start::From(from) => trace::provider_node(&partial.exports, from),
            Start::Uncommitted | Start::Changes => None,
        };
        let start = node.as_deref().map_or(start, Start::From);
        let starts = trace::starts(&mut partial, start, changes.as_deref(), direction)?;
        let none = starts.is_empty();
        trace::read(&mut partial, &links, starts, direction, true)?;
        if none
            && let Start::From(from) = start
            && !iac::found(&partial.exports, from).is_empty()
        {
            let sites = partial
                .exports
                .iter()
                .flat_map(|e| e.iac.iter().map(|n| n.identity(&e.repository)))
                .collect();
            trace::read(&mut partial, &links, sites, direction, true)?;
        }
        if none && direction == Direction::Down {
            if let Start::From(from) = start
                && !iac::found(&partial.exports, from).is_empty()
            {
                trace::read_executions(&mut partial, &links)?;
            }
            let uses: Vec<String> = iac::provision::links(&partial.exports)
                .into_iter()
                .map(|l| l.side)
                .collect();
            let sites = uses
                .iter()
                .flat_map(|site| (0..self.workspace.repos.len()).map(move |n| (n, site.clone())))
                .collect();
            partial.sites(sites)?;
            trace::read(&mut partial, &links, uses, direction, true)?;
        }
        let exports = partial.exports;
        let graph = trace::Graph::new(&self.workspace, &exports, &links);
        // An IaC node (#649) by its address, when nothing of the code has that name: its
        // references, walked within its root module. Decided on the whole answer, before any
        // budget cuts it.
        if let Start::From(from) = start
            && none
            && graph.answer(start, None, direction, Some(usize::MAX / 8))
                == format!("{}\n", trace::no_start(from))
            && let Some(iac) = iac::trace(
                &self.indexes(),
                &exports,
                from,
                direction,
                budget,
                |r, n, depth| graph.attached_rows(r, n, depth, direction),
                |r, n| graph.node_calls(r, n, direction),
            )?
        {
            return Ok(iac);
        }
        Ok(graph.answer(start, changes.as_deref(), direction, budget))
    }

    /// Symbols of the workspace whose name matches `query` case-insensitively, and contracts
    /// whose identifier or route path does, one line each: exact first, then prefix, then
    /// substring, ties by identity. `kind` keeps only `symbol`, `contract`, `route` (HTTP
    /// contract), `resource` (a declared resource, matched by kind and id) or `channel` (matched
    /// by broker kind and name) matches; `document` lists the documents read, matched by path
    /// or title (see `search_documents`); `package` lists the packages, matched by name (see
    /// `ContractKind::own_search`); `community` lists the communities, matched by name, and `process`
    /// the processes, matched by their entry point's label (`search_communities`,
    /// `search_processes`); `drift` lists the fields consumers read that a route lacks (see
    /// `search_drift`); `duplicate` lists the symbols whose span text is the same in two or more
    /// places of the workspace, in groups (`search_duplicates`); `value` lists the config values
    /// whose value or key path matches (`config_values::matches`), which with no `kind` answer only
    /// when no symbol and no contract does; `iac` lists the IaC nodes whose address, type or
    /// physical name matches (`iac::hits`), never part of the answer with no `kind`; `ambiguous`
    /// and `unresolved` list the open items whose enclosing symbol or call expression matches,
    /// each with the `meada decide` command that resolves it, or with its cause when its kind
    /// leaves it no candidate. The answer is cut at `budget` tokens.
    pub fn search(&self, query: &str, kind: Option<&str>, budget: Option<usize>) -> Result<String> {
        if let Some(item_kind) = kind.and_then(ItemKind::parse) {
            return self.search_items(query, item_kind, budget);
        }
        if kind == Some("document") {
            return self.search_documents(query, budget);
        }
        let selected = kind.and_then(contract::searched);
        if let Some((own, Search::Own(_))) = selected {
            self.refresh()?;
            let exports = self.partial()?.exports;
            let links = self.links(&exports);
            let hits = own.own_search(&exports, &links, &query.to_lowercase());
            return Ok(search::answer(query, hits, budget));
        }
        if kind == Some("drift") {
            return self.search_drift(query, budget);
        }
        if kind == Some("community") {
            return self.search_communities(query, budget);
        }
        if kind == Some("process") {
            return self.search_processes(query, budget);
        }
        if kind == Some("duplicate") {
            return self.search_duplicates(query, budget);
        }
        if kind == Some("value") {
            self.refresh()?;
            return self.search_values(query, budget);
        }
        if kind == Some("iac") {
            self.refresh()?;
            let exports = self.partial()?.exports;
            let orphans = iac::orphans::Scope::new(&exports);
            let mut hits = Vec::new();
            for (identity, db) in self.indexes() {
                hits.extend(iac::hits(identity, db, &query.to_lowercase(), |node| {
                    orphans.node_note(identity, node)
                })?);
            }
            return Ok(search::answer(query, hits, budget));
        }
        // Whether symbols match, and the prefix of the contracts that do.
        let (symbols, contracts) = match (kind, selected) {
            (None, _) => (true, Some(String::new())),
            (Some("symbol"), _) => (true, None),
            (Some("contract"), _) => (false, Some(String::new())),
            (_, Some((filter, _))) => (false, Some(format!("{}::", filter.prefix()))),
            (Some(other), None) => {
                let mut valid: Vec<_> = kind_words().map(|w| format!("`{w}`")).collect();
                let last = valid.pop().unwrap_or_default();
                let valid = format!("{} or {last}", valid.join(", "));
                return Err(format!("`kind` takes {valid}, not `{other}`").into());
            }
        };
        self.refresh()?;
        let exports = self.partial()?.exports;
        let needle = query.to_lowercase();
        // (rank, identity to break ties, line)
        let mut hits: Vec<Hit> = Vec::new();
        let orphans = iac::orphans::Scope::new(&exports);
        // An unresolved consumer a kind owns is an open item, and no contract to list.
        let owned: HashSet<String> = (KINDS.iter())
            .flat_map(|kind| kind.unresolved_causes(&exports).into_keys())
            .collect();
        for ((export, repo), db) in exports.iter().zip(&self.workspace.repos).zip(&self.dbs) {
            let mut files = Files::new(&repo.root);
            if symbols {
                // ponytail: scans every symbol, one row at a time; an indexed lookup waits for
                // a workspace that makes this slow.
                partial::each_symbol(db, |symbol| {
                    let name = label(&symbol.id).to_lowercase();
                    let last = name.rsplit('.').next().unwrap_or(&name);
                    if let Some(r) = [name.as_str(), last]
                        .iter()
                        .filter_map(|n| rank(n, &needle))
                        .min()
                    {
                        let line = line(&repo.identity, &mut files, &symbol, label(&symbol.id));
                        hits.push((r, symbol.id, line));
                    }
                })?;
            }
            let Some(prefix) = &contracts else {
                continue;
            };
            let provided = export
                .providers
                .iter()
                .map(|p| (p.contract.clone(), &p.site, Some(Role::Provider), false));
            // An unresolved consumer has no contract: it shows as `(unresolved) <callee>`.
            let listed = |c: &&Consumer| c.contract.is_some() || !owned.contains(&c.site);
            let consumed = export.consumers.iter().filter(listed).map(|c| {
                let contract = c.contract.clone();
                (
                    contract.unwrap_or_else(|| unresolved(&c.site)),
                    &c.site,
                    Some(Role::Consumer),
                    false,
                )
            });
            let mut ranked = Vec::new();
            let configured = (export.config_uses.iter().map(|u| (u, false)))
                .chain(export.policy_grants.iter().map(|g| (g, true)))
                .map(|(u, grant)| (u.contract.clone(), &u.site, None, grant));
            for (contract, site, role, grant) in provided.chain(consumed).chain(configured) {
                if !contract.starts_with(prefix) {
                    continue;
                }
                if kind.is_none()
                    && contract::kind_of(&contract).is_some_and(|k| !k.in_default_search())
                {
                    continue;
                }
                let Some(r) = contract_rank(&contract, &needle) else {
                    continue;
                };
                ranked.push((r, contract, site, role, grant));
            }
            let sites: Vec<&str> = ranked.iter().map(|(_, _, s, ..)| s.as_str()).collect();
            let spans = partial::spans(db, &sites)?;
            for (r, contract, site, role, grant) in ranked {
                let location = match spans.get(site.as_str()) {
                    Some(span) => files.at(&span.path, span.start),
                    None if export.config_sites.iter().any(|s| &s.id == site) => export
                        .config_sites
                        .iter()
                        .find(|s| &s.id == site)
                        .unwrap()
                        .place(),
                    None if export.config_uses.iter().any(|u| &u.site == site) => {
                        let u = export.config_uses.iter().find(|u| &u.site == site).unwrap();
                        format!("use {} [{}]", u.place(), u.level.name())
                    }
                    None if export.policy_grants.iter().any(|g| &g.site == site) => {
                        let g = export
                            .policy_grants
                            .iter()
                            .find(|g| &g.site == site)
                            .unwrap();
                        format!("policy grant {}", g.place())
                    }
                    None if *site == repo.identity => REPOSITORY_LEVEL.into(),
                    None => match export.document_of(site) {
                        // A route or channel side only a document lists.
                        Some(doc) => format!("{doc} {DOCUMENTED_ONLY}"),
                        None => {
                            contract::place(&contract, &repo.identity, site).unwrap_or_else(|| {
                                // A route file that serves the contract with no function of its own.
                                site.rsplit_once("::")
                                    .map_or(site.as_str(), |(_, p)| p)
                                    .to_string()
                            })
                        }
                    },
                };
                // A policy grant is no orphan (ADR 0026): it carries no orphan note.
                let note = match grant {
                    true => "",
                    false => orphans.use_note(&contract),
                };
                let line = format!(
                    "{} {location} {}{}",
                    repo.identity,
                    contract::shown(&contract),
                    format_args!(
                        "{note}{}",
                        role.zip(contract::kind_of(&contract))
                            .map_or("", |(role, kind)| kind.side_note(&exports, &contract, role))
                    )
                );
                hits.push((r, format!("{contract} {site}"), line));
            }
            for p in &export.provisioners {
                if !p.contract.starts_with(prefix) {
                    continue;
                }
                if let Some(r) = contract_rank(&p.contract, &needle) {
                    let line = format!(
                        "{} provisioner {}{}",
                        p.place(&repo.identity),
                        contract::shown(&p.contract),
                        orphans.provisioner_note(&p.contract)
                    );
                    hits.push((
                        r,
                        format!("{} {} {}", p.contract, p.identity, p.node.root),
                        line,
                    ));
                }
            }
        }
        // With no kind, config values answer only when no symbol and no contract does (ADR 0025).
        if kind.is_none() && hits.is_empty() {
            return self.search_values(query, budget);
        }
        Ok(search::answer(query, hits, budget))
    }

    /// Each repository's identity and index, in workspace order.
    fn indexes(&self) -> Vec<(&str, &Connection)> {
        (self.workspace.repos.iter())
            .map(|r| r.identity.as_str())
            .zip(&self.dbs)
            .collect()
    }

    /// The config values (#639) of every repository whose value or key path matches `query`,
    /// lowercased, as `config_values::matches` finds them, each row read only when shown.
    fn search_values(&self, query: &str, budget: Option<usize>) -> Result<String> {
        let indexes = self.indexes();
        let mut hits = Vec::new();
        for (n, (identity, db)) in indexes.iter().enumerate() {
            let found = config_values::matches(identity, db, &query.to_lowercase())?;
            hits.extend(
                found
                    .into_iter()
                    .map(|(rank, key, rowid)| (rank, key, (n, rowid))),
            );
        }
        search::answer_by(query, hits, budget, |&(n, rowid)| {
            config_values::line(indexes[n].0, indexes[n].1, rowid)
        })
    }

    /// The documents read (spec #21) whose path or `info.title` matches `query`, one line each,
    /// as `<repository> <path> (<format> <version>, routes: <n>) <title>`.
    fn search_documents(&self, query: &str, budget: Option<usize>) -> Result<String> {
        self.refresh()?;
        let needle = query.to_lowercase();
        // (rank, path to break ties, line)
        let mut hits: Vec<Hit> = Vec::new();
        for (export, repo) in self.partial()?.exports.iter().zip(&self.workspace.repos) {
            for doc in &export.documents {
                let Some(shown) = doc.summary.shown() else {
                    continue;
                };
                let title = doc.summary.title.as_deref();
                let path = doc.path.to_lowercase();
                let title_lower = title.map(str::to_lowercase);
                let Some(r) = [Some(path.as_str()), title_lower.as_deref()]
                    .into_iter()
                    .flatten()
                    .filter_map(|n| rank(n, &needle))
                    .min()
                else {
                    continue;
                };
                let title = title.map_or(String::new(), |t| format!(" {t}"));
                let line = format!("{} {} ({shown}){title}", repo.identity, doc.path);
                hits.push((r, format!("{} {}", repo.identity, doc.path), line));
            }
        }
        Ok(search::answer(query, hits, budget))
    }

    /// The drift (spec #23) whose route path or missing field path matches `query`, one line
    /// per missing path, as `<repository> <path>:<line> <caller> <route> missing <path>
    /// (<level>)`.
    fn search_drift(&self, query: &str, budget: Option<usize>) -> Result<String> {
        self.refresh()?;
        let mut partial = self.partial()?;
        let links = self.links(&partial.exports);
        partial.drift(&links)?;
        let exports = partial.exports;
        let entries = drift_view::entries(&self.workspace.repos, &exports, &links);
        let hits = drift_view::matches(&entries, &query.to_lowercase());
        Ok(search::answer(query, hits, budget))
    }

    /// The communities (spec #31) whose name matches `query`, one line each, as `<repository>
    /// <name> (members: <n>)`.
    fn search_communities(&self, query: &str, budget: Option<usize>) -> Result<String> {
        self.refresh()?;
        let needle = query.to_lowercase();
        // (rank, repository and name to break ties, line)
        let mut hits: Vec<Hit> = Vec::new();
        for (repo, db) in self.workspace.repos.iter().zip(&self.dbs) {
            for (name, n) in partial::community_sizes(db)? {
                let Some(r) = rank(&name.to_lowercase(), &needle) else {
                    continue;
                };
                let repository = &repo.identity;
                let line = format!("{repository} {name} (members: {n})");
                hits.push((r, format!("{repository} {name}"), line));
            }
        }
        Ok(search::answer(query, hits, budget))
    }

    /// The processes (spec #31) whose entry point's label matches `query`, one line each, as
    /// `<repository> <label> process::<identity> (<kind>)`: the identity `trace` starts from.
    fn search_processes(&self, query: &str, budget: Option<usize>) -> Result<String> {
        self.refresh()?;
        let needle = query.to_lowercase();
        // (rank, identity to break ties, line)
        let mut hits: Vec<Hit> = Vec::new();
        for export in self.partial()?.exports {
            for e in &export.entry_points {
                let Some(r) = rank(&e.label.to_lowercase(), &needle) else {
                    continue;
                };
                let (repository, kind) = (&export.repository, e.kind.name());
                let line = format!("{repository} {} process::{} ({kind})", e.label, e.identity);
                hits.push((r, e.identity.clone(), line));
            }
        }
        Ok(search::answer(query, hits, budget))
    }

    /// The symbols whose span text is the same in two or more places of the workspace (across
    /// repositories and within one), as groups: a header `<n> copies`, then one line per member in
    /// the symbol format. A group is listed when any member's name or path matches `query`; groups
    /// go by span length, longest first, then smallest member identity, members by identity.
    fn search_duplicates(&self, query: &str, budget: Option<usize>) -> Result<String> {
        self.refresh()?;
        let needle = query.to_lowercase();
        let matches = |symbol: &Symbol| {
            let name = label(&symbol.id).to_lowercase();
            let last = name.rsplit('.').next().unwrap_or(&name);
            let path = symbol.span.path.to_lowercase();
            [name.as_str(), last, path.as_str()]
                .iter()
                .any(|n| rank(n, &needle).is_some())
        };
        // The hashes of the symbols that match, then every symbol with one of them: the groups
        // a match belongs to, whatever repository holds the other members.
        let mut hashes = HashSet::new();
        for db in &self.dbs {
            partial::each_symbol(db, |symbol| {
                if matches(&symbol) {
                    hashes.insert(symbol.hash);
                }
            })?;
        }
        let hashes: Vec<String> = hashes.into_iter().collect();
        let exports = (self.dbs.iter())
            .map(|db| partial::symbols_hashed(db, &hashes))
            .collect::<Result<Vec<_>>>()?;
        // Symbols by hash, as (repository position, symbol); lines are built for the groups
        // that survive, so a query reads only the files of the answer.
        let mut groups: HashMap<&str, Vec<(usize, &Symbol)>> = HashMap::new();
        for (n, symbols) in exports.iter().enumerate() {
            for symbol in symbols {
                groups.entry(&symbol.hash).or_default().push((n, symbol));
            }
        }
        // ponytail: no folding of nested groups (a duplicated class lists its methods as groups of
        // their own) and no minimum span size; add either if one-line copies drown the answer.
        let mut groups: Vec<_> = groups
            .into_values()
            .filter(|g| g.len() > 1)
            .filter(|g| g.iter().any(|(_, symbol)| matches(symbol)))
            .collect();
        // Overloads share an identity, so the position in the file settles ties.
        let place = |(_, s): &(usize, &Symbol)| (s.id.clone(), s.span.path.clone(), s.span.start);
        for group in &mut groups {
            group.sort_by_key(place);
        }
        let length = |g: &Vec<(usize, &Symbol)>| g[0].1.span.end - g[0].1.span.start;
        groups.sort_by(|a, b| {
            (length(b).cmp(&length(a))).then_with(|| place(&a[0]).cmp(&place(&b[0])))
        });
        if groups.is_empty() {
            return Ok(format!("no matches for `{query}`\n"));
        }
        let mut files: Vec<Files> = (self.workspace.repos.iter())
            .map(|repo| Files::new(&repo.root))
            .collect();
        let mut lines = Vec::new();
        for group in groups {
            lines.push(format!("{} copies", group.len()));
            for (n, symbol) in group {
                let identity = &self.workspace.repos[n].identity;
                lines.push(line(identity, &mut files[n], symbol, label(&symbol.id)));
            }
        }
        Ok(render::budgeted(&lines, budget))
    }

    /// The open items of `kind` whose enclosing symbol or call expression matches `query`.
    fn search_items(&self, query: &str, kind: ItemKind, budget: Option<usize>) -> Result<String> {
        let needle = query.to_lowercase();
        // (rank, id, line)
        let mut hits: Vec<Hit> = Vec::new();
        for item in self.open_items()?.into_iter().filter(|i| i.kind == kind) {
            let name = item.enclosing.as_ref().map(|e| e.name.to_lowercase());
            let last = name.as_deref().and_then(|n| n.rsplit('.').next());
            let Some(r) = [
                name.as_deref(),
                last,
                Some(&*item.expression.to_lowercase()),
            ]
            .into_iter()
            .flatten()
            .filter_map(|n| rank(n, &needle))
            .min() else {
                continue;
            };
            // An item no decision closes says why, where another names the command.
            let close = match &item.cause {
                Some(cause) => format!("{cause} (`{}`)", item.id),
                None => format!("run `meada decide --item {}`", item.id),
            };
            let limit = (item.limit.as_ref())
                .map_or(String::new(), |l| format!(" limit: {};", l.describe()));
            let line = format!(
                "{} {} ({}) candidates: {};{limit} {close}",
                item.repository,
                item.location(),
                kind.name(),
                item.candidates.len(),
            );
            hits.push((r, item.id, line));
        }
        Ok(search::answer(query, hits, budget))
    }

    /// The resource, channel or route `contract`: one line per provider and consumer across the
    /// workspace, providers first, as `<repository> <role> <path>:<line> <name>`, where `role`
    /// is `writer` or `reader` (a resource, `<name>` its `via` symbol), `producer` or
    /// `consumer` (a channel, `<name>` the symbol around the producing call, or the handler) or
    /// `provider` (a route, `<name>` its handler; its consumers are calls, which `trace` and
    /// the `contracts:` of their symbols show, so `consumer` is `None` and they are left out).
    /// A side only a document lists is `<repository> <role> <document> (documented only)`;
    /// the shape a document gives a side follows it, `response` for a route and `payload`
    /// for a channel.
    /// A side declared with no `via` is `<repository> <role> (repository-level)`, a handler at
    /// the top level of a file `<repository> <role> <path> (top level)`. The kind also lists the
    /// sides linked to the contract through another name (`ContractKind::related_sides`), each
    /// followed by `[<level>: <reason>]`; a channel's are the producers a consumer's wildcard
    /// pattern matches, the wildcard consumers that match it, and the publishes its bindings
    /// route to it, then the bindings themselves.
    fn contract_sides(
        &self,
        exports: &[Export],
        links: &[Link],
        contract: &str,
        view: View,
        kind: &dyn ContractKind,
    ) -> Vec<String> {
        let carried = view.carried;
        let orphans = iac::orphans::Scope::new(exports);
        // Providers, then consumers, then the bindings that reach a queue; each with the lines
        // of the payload shape a document gives it.
        let mut sides: Vec<(u8, String, Vec<String>)> = Vec::new();
        let mut prepared = kind.workspace_related_sides(exports, links, contract);
        for (n, (export, repo)) in exports.iter().zip(&self.workspace.repos).enumerate() {
            let mut files = Files::new(&repo.root);
            let related = prepared.as_mut().map(|rows| std::mem::take(&mut rows[n]));
            // The IaC nodes by identity, the first of an identity kept: written out for an
            // export with a side on one.
            let nodes = std::cell::OnceCell::new();
            let nodes = || {
                nodes.get_or_init(|| {
                    let nodes = export.iac.iter().rev();
                    let nodes = nodes.map(|n| (n.identity(&repo.identity), n));
                    nodes.collect::<HashMap<_, _>>()
                })
            };
            for (site, order, role, tag, shape) in
                sides_of(exports, export, contract, view, kind, related)
            {
                let place = if let Some(s) = export.symbols.iter().find(|s| s.id == site) {
                    let at = files.at(&s.span.path, s.span.start);
                    format!("{at} {}", label(&s.id))
                } else if let Some(c) = export.calls.iter().find(|c| c.id == site) {
                    let at = files.at(&c.span.path, c.span.start);
                    let name = export.symbols.iter().find(|s| s.id == c.caller);
                    format!("{at} {}", name.map_or("(top level)", |s| label(&s.id)))
                } else if let Some(s) = export.config_sites.iter().find(|s| s.id == site) {
                    s.place()
                } else if let Some(node) = nodes().get(site) {
                    format!("{}:{} {}", node.path, node.line, node.address)
                } else if site == repo.identity {
                    REPOSITORY_LEVEL.into()
                } else if let Some(doc) = export.document_of(site) {
                    // A side only a document lists.
                    format!("{doc} {DOCUMENTED_ONLY}")
                } else if let Some(place) = contract::place(contract, &repo.identity, site) {
                    // A dependency entry of a manifest.
                    place
                } else {
                    format!("{} (top level)", label(site))
                };
                let shape =
                    shape.map_or_else(Vec::new, |s| shape_lines(&repo.identity, s, carried));
                let line = format!(
                    "{} {role} {place}{tag}{}",
                    repo.identity,
                    format_args!(
                        "{}{}",
                        orphans.use_note(contract),
                        kind.side_note(
                            exports,
                            contract,
                            if order == 0 {
                                Role::Provider
                            } else {
                                Role::Consumer
                            }
                        )
                    )
                );
                sides.push((order, line, shape));
            }
        }
        for export in exports {
            for u in &export.config_uses {
                if u.contract == contract {
                    sides.push((
                        2,
                        format!(
                            "{} use {} [{}]{}",
                            export.repository,
                            u.place(),
                            u.level.name(),
                            orphans.use_note(contract)
                        ),
                        Vec::new(),
                    ));
                }
            }
            for g in &export.policy_grants {
                if g.contract == contract {
                    let line = format!("{} policy grant {}", export.repository, g.place());
                    sides.push((2, line, Vec::new()));
                }
            }
            for p in &export.provisioners {
                if p.contract == contract || p.matches(contract) {
                    sides.push((
                        3,
                        format!(
                            "{} provisioner {}:{} {} (root {}){}",
                            export.repository,
                            p.node.path,
                            p.node.line,
                            p.node.address,
                            p.node.root,
                            orphans.provisioner_note(&p.contract)
                        ),
                        Vec::new(),
                    ));
                }
            }
        }
        if sides.is_empty() {
            return vec![format!("no {} matches `{contract}`", kind.prefix())];
        }
        sides.sort();
        let mut lines = vec![contract::shown(contract)];
        for (_, line, shape) in sides {
            lines.push(format!("  {line}"));
            lines.extend(shape.into_iter().map(|l| format!("    {l}")));
        }
        lines
    }

    /// One symbol of the workspace: its community (`community: <name>` or `none`) and the
    /// processes it belongs to (`processes: none`, or a summary `processes: <n> (<k> route, <k>
    /// export; <r> repositories)` and the entries that fit, `<label> (<repository>), ..., +<m>
    /// more`, found by walking upstream), both right after its first line; then its span text
    /// read from disk (only while the file still has the indexed hash), its callers and its
    /// callees. The first line is `<repository> <path>:<start>-<end> <name>`, the span's range
    /// in its file; `<path>:<start>` when the span text is unavailable, `<path>` when the file
    /// cannot be read. `symbol` is an identity, `<path>::<name>` or a name; when it fits several
    /// symbols, they are listed instead of guessed. The answer is cut at `budget` tokens, from
    /// the last to give up: the first line, the community, the processes line (its summary, then
    /// as many entries as fit), the callers, callees, consumers and contracts, and the span
    /// text, which keeps its leading lines and ends with the cut note of `render::cut`, or is
    /// left out when not even that note fits (the agent reads it from the lines the first
    /// line's range names).
    pub fn context(&self, symbol: &str, budget: Option<usize>) -> Result<String> {
        self.refresh()?;
        // A read-only engine never refreshes, so it has nothing to retry with.
        self.context_fresh(symbol, budget, !self.read_only)
    }

    fn context_fresh(&self, symbol: &str, budget: Option<usize>, retry: bool) -> Result<String> {
        let mut partial = self.partial()?;
        let repos = &self.workspace.repos;
        // A contract listed by its sides, as `search` prints it. One its kind lists by its
        // providers alone (its consumers are calls) is followed by the linked consumers that
        // read fields of the carried shape, with their drift, placed at their call (`View`).
        let contract = contract::typed(symbol);
        if let Some(kind) = contract::kind_of(contract)
            && let Some(view) = kind.view(contract)
        {
            let providers = partial
                .exports
                .iter()
                .zip(repos)
                .flat_map(|(e, repo)| e.providers.iter().map(move |p| (repo, p)))
                .collect::<Vec<_>>();
            let prepared_links = kind
                .workspace_links(&partial.exports, &providers)
                .unwrap_or_default();
            let sites = side_sites(&partial.exports, &prepared_links, contract, view, kind);
            partial.sites(sites)?;
            let links = match view.follows_drift() {
                true => {
                    let links = self.links(&partial.exports);
                    partial.drift(&links)?;
                    links
                }
                false => prepared_links,
            };
            let exports = partial.exports;
            let mut lines = self.contract_sides(&exports, &links, contract, view, kind);
            if contract.starts_with("package::npm::") {
                lines.extend(resolved_lines(&exports, repos, contract));
            }
            if view.follows_drift() {
                let entries = drift_view::entries(repos, &exports, &links);
                lines.extend(drift_view::consumers(&entries, contract));
                let listed: HashSet<_> = entries
                    .iter()
                    .filter(|e| e.link.contract == contract)
                    .map(|e| e.link.item_site())
                    .collect();
                let omitted: HashSet<_> = links
                    .iter()
                    .filter(|link| link.contract == contract)
                    .map(|link| link.item_site())
                    .filter(|site| !listed.contains(site))
                    .collect();
                let count = omitted.len();
                if count != 0 {
                    let noun = if count == 1 { "consumer" } else { "consumers" };
                    lines.push(format!(
                        r#"  {count} linked {noun} omitted. See trace with direction "up"."#
                    ));
                }
            }
            return Ok(render::budgeted(&lines, budget));
        }
        let located = config_values::sites::found(&partial.exports, symbol);
        let configured = iac::config_uses::found(&partial.exports, symbol, |e| &e.config_uses);
        let granted = iac::config_uses::found(&partial.exports, symbol, |e| &e.policy_grants);
        if !located.is_empty() || !configured.is_empty() || !granted.is_empty() {
            let links = self.links(&partial.exports);
            let scope = iac::orphans::Scope::new(&partial.exports);
            let ids: HashSet<_> = located.iter().map(|(_, s)| s.id.as_str()).collect();
            let mut lines = Vec::new();
            for (n, site) in located {
                lines.push(format!("{} {}", repos[n].identity, site.place()));
                for u in partial.exports[n]
                    .config_uses
                    .iter()
                    .filter(|u| u.site == site.id)
                {
                    lines.push(format!(
                        "{} use {} [{}] {}{}",
                        repos[n].identity,
                        u.place(),
                        u.level.name(),
                        u.contract,
                        scope.use_note(&u.contract)
                    ));
                }
                for kind in KINDS {
                    lines.extend(kind.context_at(&partial.exports, repos, &links, &site.id, None));
                }
                lines.extend(iac::provision::context(&partial.exports, &site.id));
            }
            for (n, u) in configured
                .into_iter()
                .filter(|(_, u)| !ids.contains(u.site.as_str()))
            {
                lines.push(format!(
                    "{} use {} [{}] {}{}",
                    repos[n].identity,
                    u.place(),
                    u.level.name(),
                    u.contract,
                    scope.use_note(&u.contract)
                ));
                lines.extend(iac::provision::context(&partial.exports, &u.site));
            }
            for (n, g) in granted {
                lines.push(format!(
                    "{} policy grant {} {}",
                    repos[n].identity,
                    g.place(),
                    g.contract
                ));
            }
            return Ok(render::budgeted(&lines, budget));
        }
        for n in 0..repos.len() {
            let named = index::symbols_named(&self.dbs[n], symbol)?;
            partial.add_symbols(n, named);
        }
        let suffix = format!("::{symbol}");
        let exports = &partial.exports;
        let found: Vec<(usize, &Symbol)> = (exports.iter().enumerate())
            .flat_map(|(n, e)| e.symbols.iter().map(move |s| (n, s)))
            .filter(|(_, s)| s.id == symbol || s.id.ends_with(&suffix))
            .collect();
        let [(n, symbol_found)] = found[..] else {
            if found.is_empty() {
                // An IaC node (#649) by its address, when no symbol has that name.
                if let Some(mut lines) = iac::context(&self.indexes(), &partial.exports, symbol)? {
                    let nodes = iac::found(&partial.exports, symbol);
                    if let [(n, node)] = &nodes[..] {
                        let identity = node.identity(&repos[*n].identity);
                        let links = self.links(&partial.exports);
                        let sides: Vec<String> = (KINDS.iter())
                            .flat_map(|kind| {
                                let root = Some(&*node.root);
                                kind.context_at(&partial.exports, repos, &links, &identity, root)
                            })
                            .collect();
                        // The values are the last block of `lines`.
                        let values = |l: &String| l == "values:" || l == "values: none";
                        let at = (node.sides_first())
                            .then(|| lines.iter().rposition(values))
                            .flatten()
                            .unwrap_or(lines.len());
                        lines.splice(at..at, sides);
                        let provisions = iac::provision::links(&partial.exports);
                        lines.extend(iac::provision::decision_context(
                            &provisions,
                            &identity,
                            &node.root,
                        ));
                        let contracts = partial.exports[*n]
                            .provisioners
                            .iter()
                            .filter(|p| p.identity == identity && p.node.root == node.root)
                            .map(|p| p.contract.clone())
                            .chain(
                                provisions
                                    .iter()
                                    .filter(|l| l.provisioner == identity && l.root == node.root)
                                    .map(|l| l.contract.clone()),
                            )
                            .collect::<std::collections::BTreeSet<_>>();
                        let mut sites: Vec<_> = provisions
                            .iter()
                            .filter(|l| l.provisioner == identity && l.root == node.root)
                            .flat_map(|l| (0..repos.len()).map(move |n| (n, l.side.clone())))
                            .collect();
                        for contract in &contracts {
                            if let Some(kind) = contract::kind_of(contract)
                                && let Some(view) = kind.view(contract)
                            {
                                sites.extend(side_sites(
                                    &partial.exports,
                                    &links,
                                    contract,
                                    view,
                                    kind,
                                ));
                            }
                        }
                        partial.sites(sites)?;
                        for contract in contracts {
                            if let Some(kind) = contract::kind_of(&contract)
                                && let Some(view) = kind.view(&contract)
                            {
                                lines.extend(self.contract_sides(
                                    &partial.exports,
                                    &links,
                                    &contract,
                                    view,
                                    kind,
                                ));
                            }
                        }
                    }
                    return Ok(render::budgeted(&lines, budget));
                }
                return Ok(format!("no symbol matches `{symbol}`\n"));
            }
            let short = |s: &Symbol| format!("{}::{}", s.span.path, label(&s.id));
            let mut lines = vec![format!(
                "`{symbol}` fits {} symbols; pass one of:",
                found.len()
            )];
            lines.extend(found.iter().map(|&(n, s)| {
                // `<path>::<name>`, or the identity when another repository has the same one.
                let name = match found.iter().filter(|(_, o)| short(o) == short(s)).count() {
                    1 => short(s),
                    _ => s.id.clone(),
                };
                let mut files = Files::new(&repos[n].root);
                line(&repos[n].identity, &mut files, s, &name)
            }));
            return Ok(render::budgeted(&lines, budget));
        };
        // Owned: the partial export grows below, as the answer reads its rows.
        let symbol_found = &symbol_found.clone();
        let repo = &repos[n];
        let text = span_text(&repo.root, &exports[n], symbol_found);
        if text.is_none() && retry {
            // The file changed without its mtime or size showing it: hash it again.
            index::forget(&self.dbs[n], &symbol_found.span.path)?;
            self.refresh()?;
            return self.context_fresh(symbol, budget, false);
        }
        let mut files = Files::new(&repo.root);
        let identity = &repo.identity;
        let name = label(&symbol_found.id);
        let header = match &text {
            // The range holds exactly the lines the cut note counts (`render::cut` takes its
            // `<m>` from `span.len()`), so a cut or omitted span is read from those lines.
            Some((first, span)) => format!(
                "{identity} {}:{first}-{} {name}",
                symbol_found.span.path,
                first + span.len().saturating_sub(1)
            ),
            // The stored offsets no longer describe the file.
            None => line(identity, &mut files, symbol_found, name),
        };
        let links = self.links(&partial.exports);
        // What the answer looks up: the calls that may reach the symbol and those it makes,
        // the symbols they reach or are made by, what the kinds' sections read, and what is
        // upstream of it for its processes.
        let id = symbol_found.id.as_str();
        let callers = partial.callers(Some(n), &[id], true)?;
        partial.callers_of(&callers)?;
        let mut callees = partial.callees(Some(n), &[id])?;
        callees.extend(partial.uses_held(Some(n), &[id])?);
        let targets: Vec<&str> = (callees.iter())
            .flat_map(|(_, c)| c.target.iter().chain(&c.candidates))
            .map(String::as_str)
            .collect();
        partial.symbols(Some(n), &targets)?;
        let sections: Vec<String> = (KINDS.iter())
            .flat_map(|k| k.context_reads(&links, id))
            .collect();
        let calls = partial.calls(None, &sections)?;
        partial.callers_of(&calls)?;
        trace::read_processes(&mut partial, &links, id)?;
        let exports = partial.exports;
        let export = &exports[n];
        let community = partial::community_of(&self.dbs[n], &symbol_found.id)?;
        let community = format!("community: {}", community.as_deref().unwrap_or("none"));
        // Without the span text there is no span: the note is a line of the tail, kept in its
        // output position and ahead of the callers, so the cut never rewrites it.
        // In server mode nothing refreshes, so the file moved ahead of the index (ADR 0011).
        let unavailable = text.is_none().then(|| match self.read_only {
            true => "index behind the mirror: run meada index --workspace".to_string(),
            false => format!(
                "(span text unavailable: {} changed since indexing)",
                symbol_found.span.path
            ),
        });
        let span = text.map(|(_, span)| span).unwrap_or_default();
        let mut tail = Vec::from_iter(unavailable);
        tail.extend(relations(identity, export, &mut files, &symbol_found.id));
        let sections = (KINDS.iter())
            .flat_map(|k| k.context_sections(&exports, repos, &links, &symbol_found.id));
        tail.extend(sections);
        tail.extend(iac::provision::context(&exports, &symbol_found.id));
        let workspace = (exports.as_slice(), links.as_slice());
        tail.extend(contracts(repo, export, workspace, &mut files, symbol_found));
        let graph = trace::Graph::new(&self.workspace, &exports, &links);
        let found = graph.processes_of(&symbol_found.id);
        let processes = (found.iter())
            .map(|&(n, e)| context::Process {
                repository: &repos[n].identity,
                kind: e.kind,
                label: &e.label,
                identity: &e.identity,
            })
            .collect();
        let symbol = context::Symbol {
            header,
            community,
            processes,
            span,
            tail,
        };
        Ok(symbol.answer(budget))
    }
}

/// Each side of `contract` that `export` (one of the workspace's `exports`) holds, as `Engine::
/// contract_sides` lists them: its site, order (provider, consumer, other), role words, tag and
/// shape. The sides that hold it come from the engine, the others from the kind
/// (`ContractKind::related_sides`).
fn side_sites(
    exports: &[Export],
    links: &[Link],
    contract: &str,
    view: View,
    kind: &dyn ContractKind,
) -> Vec<(usize, String)> {
    let mut prepared = kind.workspace_related_sides(exports, links, contract);
    exports
        .iter()
        .enumerate()
        .flat_map(|(n, e)| {
            let related = prepared.as_mut().map(|rows| std::mem::take(&mut rows[n]));
            sides_of(exports, e, contract, view, kind, related)
                .into_iter()
                .map(move |s| (n, s.0.to_string()))
        })
        .collect()
}

fn sides_of<'e>(
    exports: &'e [Export],
    export: &'e Export,
    contract: &str,
    View {
        provider, consumer, ..
    }: View,
    kind: &dyn ContractKind,
    related: Option<Vec<contract::Related<'e>>>,
) -> Vec<(&'e str, u8, String, String, Option<&'e crate::shape::Shape>)> {
    let provided = export.providers.iter().filter(|p| p.contract == contract);
    let provided = provided.map(|p| (p.site.as_str(), 0, provider.into(), p.shape.as_ref()));
    // A site is listed once: a CI step that installs a package and runs its console script
    // holds two rows of one contract.
    let mut listed = HashSet::new();
    let consumed = export.consumers.iter().filter_map(move |c| {
        let words = consumer.filter(|_| c.contract.as_deref() == Some(contract))?;
        (c.shape.is_some() || listed.insert(c.site.as_str()))
            .then(|| (c.site.as_str(), 1, words.into(), c.shape.as_ref()))
    });
    let own = provided
        .chain(consumed)
        .map(|(site, order, role, shape)| (site, order, role, String::new(), shape));
    let related = related.unwrap_or_else(|| kind.related_sides(exports, export, contract));
    let related = related.into_iter().map(|r| {
        let tag = r.matched.map_or_else(String::new, |(level, reason)| {
            format!(" [{}: {reason}]", level.name())
        });
        let order = match r.role {
            Role::Provider => 0,
            Role::Consumer => 1,
            _ => 2,
        };
        (r.site, order, r.words, tag, r.shape)
    });
    own.chain(related).collect()
}

/// A contract ranks whole and by its kind's parts: `/users` is exact for `http::GET::/users`.
fn contract_rank(contract: &str, needle: &str) -> Option<u8> {
    let lower = contract.to_lowercase();
    let (kind, id) = contract::parts(&lower);
    [Some(lower.as_str()), kind, id]
        .into_iter()
        .flatten()
        .filter_map(|n| rank(n, needle))
        .min()
}

/// `contracts:` with what `symbol` provides, what its calls produce (a provider at a call, then
/// what the kinds add for the call) and the contracts its calls consume, unresolved ones
/// included, each followed by its inferred or decided links; `exports` and `links` are the
/// workspace's.
/// Nothing when it has none.
fn contracts(
    repo: &Repository,
    export: &Export,
    (exports, links): (&[Export], &[Link]),
    files: &mut Files,
    symbol: &Symbol,
) -> Vec<String> {
    let identity = repo.identity.as_str();
    let mut lines = Vec::new();
    let orphans = iac::orphans::Scope::new(exports);
    for p in export.providers.iter().filter(|p| p.site == symbol.id) {
        lines.push(line(
            identity,
            files,
            symbol,
            &format!("provides {}{}", p.contract, orphans.use_note(&p.contract)),
        ));
        lines.extend(
            p.shape
                .as_ref()
                .map_or_else(Vec::new, |s| shape_lines(identity, s, "response")),
        );
    }
    // A provider can sit at a call (a channel producer): the symbol around it produces. A
    // kind may add lines for the call.
    for call in export.calls.iter().filter(|c| c.caller == symbol.id) {
        let location = files.at(&call.span.path, call.span.start);
        for provider in export.providers.iter().filter(|p| p.site == call.id) {
            let contract = contract::shown(&provider.contract);
            lines.push(format!(
                "{identity} {location} produces {contract}{}",
                orphans.use_note(&provider.contract)
            ));
        }
        let added = KINDS
            .iter()
            .flat_map(|k| k.at_call(exports, export, &call.id));
        lines.extend(added.map(|line| format!("{identity} {location} {line}")));
    }
    // A resource reader or a channel handler is a symbol, not a call site.
    let readers = export.consumers.iter().filter(|c| c.site == symbol.id);
    for contract in readers.filter_map(|c| c.contract.as_ref()) {
        let shown = contract::shown(contract);
        lines.push(line(
            identity,
            files,
            symbol,
            &format!("consumes {shown}{}", orphans.use_note(contract)),
        ));
    }
    for consumer in &export.consumers {
        let Some(call) = export
            .calls
            .iter()
            .find(|c| c.id == consumer.site && c.caller == symbol.id)
        else {
            continue;
        };
        let location = files.at(&call.span.path, call.span.start);
        let explained = links
            .iter()
            .filter(|l| {
                l.consumer == consumer.site
                    && (l.level == Level::Decided
                        || (l.level == Level::Inferred
                            && contract::explain_inferred(consumer, repo, l, exports)))
            })
            .filter(|l| consumer.contract.as_ref().is_none_or(|c| *c == l.contract));
        let mut any = false;
        for link in explained {
            any = true;
            lines.push(format!(
                "{identity} {location} consumes {}{} →[{}: {}] {}",
                link.contract,
                orphans.use_note(&link.contract),
                link.level.name(),
                link.reason,
                link.provider
            ));
        }
        if !any {
            let contract = consumer.contract.clone();
            let contract = contract.unwrap_or_else(|| unresolved(&consumer.site));
            lines.push(format!(
                "{identity} {location} consumes {}{}",
                contract::shown(&contract),
                orphans.use_note(&contract)
            ));
        }
    }
    if lines.is_empty() {
        return lines;
    }
    section("contracts", lines)
}

/// The span's first line in its file and its lines, or `None` when its file under `root` no
/// longer has the indexed hash.
fn span_text(root: &Path, export: &Export, symbol: &Symbol) -> Option<(usize, Vec<String>)> {
    let path = &symbol.span.path;
    let indexed = export
        .files
        .iter()
        .find(|f| f.path == *path)
        .map(|f| &f.hash);
    let text = render::source(root, path)
        .filter(|src| indexed.is_some_and(|h| blake3::hash(src).to_hex().as_str() == h.as_str()));
    let src = text?;
    let span = src.get(symbol.span.start as usize..symbol.span.end as usize)?;
    let lines = String::from_utf8_lossy(span)
        .lines()
        .map(str::to_string)
        .collect();
    Some((render::line_of(&src, symbol.span.start), lines))
}

/// `callers:`, `callees:` and, when the symbol has calls that decorate a definition, `annotations:`
/// of the symbol `id`, inside the repository `identity`; then, where there are some, `used by:`
/// and `uses:`, the rows of uses that are no calls, each with its kind.
fn relations(identity: &str, export: &Export, files: &mut Files, id: &str) -> Vec<String> {
    let symbols: HashMap<&str, &Symbol> =
        export.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let (mut callers, mut used_by): (Vec<_>, Vec<_>) = export
        .calls
        .iter()
        .filter(|c| c.target.as_deref() == Some(id) || c.candidates.iter().any(|t| t == id))
        .partition(|c| c.kind.is_none());
    callers.sort_by_key(|c| (&c.span.path, c.span.start));
    let callers: Vec<String> = callers
        .iter()
        .map(|c| {
            let name = symbols
                .contains_key(c.caller.as_str())
                .then(|| label(&c.caller));
            let location = files.at(&c.span.path, c.span.start);
            format!(
                "{identity} {location} {}{}",
                name.unwrap_or("(top level)"),
                mark(c)
            )
        })
        .collect();
    // A use its file makes names the symbol holding it, as `trace` up does.
    used_by.sort_by_key(|c| (&c.span.path, c.span.start));
    let used_by: Vec<String> = (used_by.iter())
        .map(|c| {
            let name = match c.holder.as_deref() {
                Some(holder) => Some(label(holder)),
                None => symbols
                    .contains_key(c.caller.as_str())
                    .then(|| label(&c.caller)),
            };
            let location = files.at(&c.span.path, c.span.start);
            let kind = c.kind.as_deref().unwrap_or_default();
            format!(
                "{identity} {location} {} ({kind})",
                name.unwrap_or("(top level)")
            )
        })
        .collect();
    // A use its file makes is the holding symbol's, as `used by:` reads it.
    let (mut calls, uses): (Vec<_>, Vec<_>) = (export.calls.iter())
        .filter(|c| c.caller == id || c.kind.is_some() && c.holder.as_deref() == Some(id))
        .partition(|c| c.kind.is_none());
    let mut uses: Vec<String> = (uses.iter())
        .filter_map(|c| {
            let t = symbols.get(c.target.as_deref()?)?;
            let kind = c.kind.as_deref().unwrap_or_default();
            Some(line(identity, files, t, label(&t.id)) + &format!(" ({kind})"))
        })
        .collect();
    uses.sort();
    uses.dedup();
    calls.sort_by_key(|c| (c.target.is_none(), &c.id));
    let lines_of = |calls: Vec<&CallSite>, files: &mut Files| -> Vec<String> {
        let mut lines: Vec<String> = calls
            .iter()
            .flat_map(|c| {
                // An ambiguous call lists every candidate, marked, instead of a guess.
                let targets: Vec<&Symbol> = c
                    .target
                    .iter()
                    .chain(&c.candidates)
                    .filter_map(|t| symbols.get(t.as_str()).copied())
                    .collect();
                // An annotation says which definition it decorates.
                let on = c
                    .decorates
                    .as_deref()
                    .map_or(String::new(), |d| format!(" on {}", label(d)));
                if targets.is_empty() {
                    let callee = callee(&c.id);
                    let location = files.at(&c.span.path, c.span.start);
                    return vec![format!("{identity} {location} (unresolved) {callee}{on}")];
                }
                // Overloads of one method show as one set: the first by id stands for them.
                render::overload_sets(targets, |t| &t.id)
                    .into_iter()
                    .map(|set| match set.as_slice() {
                        [t] => line(identity, files, t, label(&t.id)) + &mark(c) + &on,
                        [first, ..] => {
                            let name = render::overload_name(&first.id);
                            let at = line(identity, files, first, name);
                            format!("{at} {}{}{on}", render::overloads(set.len(), true), mark(c))
                        }
                        [] => unreachable!(),
                    })
                    .collect()
            })
            .collect();
        lines.dedup();
        lines
    };
    let (annotations, callees) = calls.into_iter().partition(|c| c.decorates.is_some());
    let callees = lines_of(callees, files);
    let annotations = lines_of(annotations, files);
    let mut lines = section("callers", callers);
    lines.extend(section("callees", callees));
    if !annotations.is_empty() {
        lines.extend(section("annotations", annotations));
    }
    // Uses that are no calls (TS/JS), only where there are some.
    if !used_by.is_empty() {
        lines.extend(section("used by", used_by));
    }
    if !uses.is_empty() {
        lines.extend(section("uses", uses));
    }
    lines
}

/// `<repository> <path>:<line> <name>` for a symbol's definition.
fn line(identity: &str, files: &mut Files, symbol: &Symbol, name: &str) -> String {
    let location = files.at(&symbol.span.path, symbol.span.start);
    format!("{identity} {location} {name}")
}

/// The workspace of the repository containing `dir`: each repository with where it is,
/// relative to the one Meada runs in, and its index state, each followed by the decisions of
/// its `meada.decisions.toml` that are stale or wait on a missing peer; then every peer not
/// found. It never creates an index: only when every repository is indexed at the current
/// schema does it refresh them, like a query, to evaluate the decisions against the files as they
/// are; otherwise, or when an index fails to open or refresh, one line says the decisions and
/// the lines under each repository were not evaluated, and why (#934).
pub fn status(dir: &Path) -> Result<String> {
    let workspace = Workspace::discover(dir)?;
    let here = workspace.repos[0].root.clone();
    let indexed =
        (workspace.repos.iter()).all(|m| matches!(index::state(&m.index), State::Indexed { .. }));
    let report = match indexed {
        true => fresh_report(dir).map_err(|e| Msg::EvaluationFailed(&e.to_string()).text()),
        false => Err(Msg::Unevaluated.text()),
    };
    let heads = (workspace.repos.iter()).map(|m| {
        let state = state_text(index::state(&m.index), Msg::OtherVersion);
        let line = format!("{} ({}) {state}", m.identity, relative(&here, &m.root));
        (m.identity.clone(), line)
    });
    Ok(status_lines(heads, report, &workspace.missing))
}

/// `status_report` of the workspace of `dir`, each index opened and refreshed in turn, so that
/// a failure names the repository it came from: `<identity>: <error>`.
fn fresh_report(dir: &Path) -> Result<Report> {
    let fresh = |r: &Repository| -> Result<Connection> {
        let db = index::open(&r.index, &r.root, &r.identity, &r.config.serve);
        db.and_then(|db| {
            index::refresh(&db, &r.root, &r.identity, &|| {
                Ok(config::load(&r.root)?.serve)
            })?;
            Ok(db)
        })
        .map_err(|e| format!("{}: {e}", r.identity).into())
    };
    Engine::over_with(Workspace::discover(dir)?, fresh)?.report()
}

/// `status` in server mode (ADR 0011): every repository the manifest at `manifest` lists, in
/// manifest order, with its `path` as the manifest writes it and its index state, or why it
/// cannot be served; then every peer a `meada.toml` names that the manifest does not list, and
/// every entry block a mirror's own `meada.toml` overrides. The decision and status lines come,
/// as locally, only when every repository is indexed at the current schema and its index reads;
/// otherwise one line says why they did not (#934). It only reads, as `Engine::open_manifest`
/// does.
pub fn status_workspace(manifest: &Path) -> Result<String> {
    let listed = Manifest::read_listed(manifest)?;
    Ok(status_listed(&listed, manifest))
}

/// The status report and readiness from the same managed workspace version, read once.
pub fn probe_workspace(manifest: &Path) -> Result<(String, bool)> {
    let listed = Manifest::read_listed(manifest)?;
    Ok((
        status_listed(&listed, manifest),
        ready_listed(&listed, manifest),
    ))
}

fn status_listed(listed: &Manifest, manifest: &Path) -> String {
    let shown = manifest.display().to_string();
    let missing = listed.missing();
    // Informational: the exit code of the probe depends on local state only.
    #[cfg(feature = "valkey")]
    let valkey = (listed.valkey.as_ref())
        .map(|config| crate::valkey::status_line(config) + "\n")
        .unwrap_or_default();
    #[cfg(not(feature = "valkey"))]
    let valkey = String::new();
    #[cfg(feature = "postgres")]
    let postgres = (listed.postgres.as_ref())
        .map(|config| crate::postgres::status_line(config) + "\n")
        .unwrap_or_default();
    #[cfg(not(feature = "postgres"))]
    let postgres = String::new();
    let ignored: String = (listed.entries.iter())
        .flat_map(|l| l.ignored.iter().map(|block| (block, &l.repo)))
        .map(|(block, repo)| Msg::IgnoredBlock { block, repo }.text() + "\n")
        .collect();
    let rows: Vec<_> = (listed.entries.iter())
        .map(|l| {
            let index = (l.repository.as_ref())
                .map(|r| r.index.clone())
                .map_err(String::clone);
            (l.repo.clone(), l.path.clone(), index)
        })
        .collect();
    let indexed = (rows.iter()).all(|(_, _, index)| {
        matches!(
            index.as_ref().map(|i| index::state(i)),
            Ok(State::Indexed { .. })
        )
    });
    let first = rows.first().map(|(repo, _, _)| repo.clone());
    let report = match (indexed, first) {
        (true, Some(first)) => (listed.clone().workspace(&first, &|_| true))
            .and_then(|workspace| Engine::read(workspace, Fix::Index(&shown)))
            .and_then(|engine| engine.status_report())
            .map_err(|e| Msg::EvaluationFailed(&e.to_string()).text()),
        (true, None) => Ok(Default::default()),
        (false, _) => Err(Msg::UnevaluatedWorkspace.text()),
    };
    let heads = rows.into_iter().map(|(repo, path, index)| {
        let state = match index {
            Ok(index) => state_text(index::state(&index), Msg::OtherVersionWorkspace),
            Err(problem) => problem,
        };
        let line = format!("{repo} ({path}) {state}");
        (repo, line)
    });
    status_lines(heads, report, &missing) + &ignored + &valkey + &postgres
}

/// `meada index --workspace` (ADR 0011): refreshes every repository the manifest at `manifest`
/// lists into its index under `index_dir`, one transaction each, creating or rebuilding a
/// missing index or one of another schema. Returns the problems, one `<repo>: <problem>` per
/// repository that could not be refreshed, in manifest order; one does not stop the others.
pub fn index_workspace(manifest: &Path) -> Result<Vec<String>> {
    let listed = Manifest::read_listed(manifest)?;
    let refresh = |r: &Repository| {
        let db = index::open(&r.index, &r.root, &r.identity, &r.config.serve)?;
        let before = repo::head(&r.root).ok();
        index::refresh(&db, &r.root, &r.identity, &|| Ok(r.config.serve.clone()))?;
        // Keep provenance on the same read snapshot while another indexing pass may write.
        db.execute_batch("BEGIN")?;
        let fresh = index::fresh(&db, &r.root, &r.identity, &r.config.serve)?;
        let head = repo::head(&r.root)
            .ok()
            .filter(|head| Some(head) == before.as_ref());
        let clean = repo::unclean(&r.root, true).is_ok_and(|changes| changes.is_empty());
        let recorded =
            index::record_commit(&db, &r.index, head.as_deref().filter(|_| clean && fresh));
        db.execute_batch("ROLLBACK")?;
        recorded
    };
    Ok((listed.entries.iter())
        .filter_map(|l| {
            let problem = match &l.repository {
                Ok(r) => refresh(r).err()?.to_string(),
                Err(problem) => problem.clone(),
            };
            Some(format!("{}: {problem}", l.repo))
        })
        .collect())
}

/// The manifest at `manifest` as `meada mcp --listen` serves it, once every repository is
/// servable: its mirror is a checkout of the identity listed and its index opens read-only at
/// the current schema version. Otherwise every problem, one per line, each index problem naming
/// `meada index --workspace`. It only reads.
pub fn served(manifest: &Path) -> Result<Manifest> {
    let listed = Manifest::read_listed(manifest)?;
    check_served(&listed, manifest)?;
    Ok(listed)
}

fn check_served(listed: &Manifest, manifest: &Path) -> Result<()> {
    let shown = manifest.display().to_string();
    let problems: Vec<String> = (listed.entries.iter())
        .filter_map(|l| match &l.repository {
            Ok(r) => (index::open_read(&r.index, &r.identity, Fix::Index(&shown)))
                .err()
                .map(|e| e.to_string()),
            Err(problem) => Some(format!("{}: {problem}", l.repo)),
        })
        .collect();
    if !problems.is_empty() {
        return Err(problems.join("\n").into());
    }
    // The whole workspace opens too: what a call opens, whichever repository it names.
    let first = (listed.entries.first()).ok_or_else(|| format!("{shown}: no repository listed"))?;
    Engine::open_listed(listed, &first.repo, manifest, &|_| true)?;
    Ok(())
}

/// How long the readiness probe waits for a commit in progress: a writer must not stall it.
pub const PROBE_BUSY: std::time::Duration = std::time::Duration::from_millis(50);

/// Whether a node can serve, for `status --workspace` (exit 0 or 1): `served` passes, or it fails
/// only because an index is locked by a commit in progress (the file exists and the running
/// server answers once the lock clears). Run it under `with_busy_timeout(PROBE_BUSY, ..)`.
pub fn ready(manifest: &Path) -> bool {
    Manifest::read_listed(manifest).is_ok_and(|listed| ready_listed(&listed, manifest))
}

fn ready_listed(listed: &Manifest, manifest: &Path) -> bool {
    if check_served(listed, manifest).is_ok() {
        return true;
    }
    let states: Vec<_> = (listed.entries.iter())
        .map(|l| l.repository.as_ref().map(|r| index::state(&r.index)))
        .collect();
    (states.iter()).any(|s| matches!(s, Ok(State::Locked)))
        && (states.iter()).all(|s| matches!(s, Ok(State::Indexed { .. } | State::Locked)))
}

/// The start check of `meada mcp --listen --generations` (feature `snapshot`) and the predicate
/// `status --generations` exits on: the node holds a current generation (otherwise the error
/// names `meada snapshot pull`), every mirror of it is a checkout of the identity recorded, every
/// index opens read-only at this build's schema version and the whole workspace opens. Every
/// problem, one per line. It only reads, and asks the store nothing. Returns the node's
/// `local_dir` and the identities the generation serves.
#[cfg(feature = "snapshot")]
pub fn served_generation(manifest: &Path) -> Result<(PathBuf, Vec<String>)> {
    let (_, local) = crate::snapshot::serve::node(manifest)?;
    repo::isolate(&local);
    let held = crate::snapshot::serve::held(&local)?;
    let dir = held.dir.display().to_string();
    let fix = Fix::Generation {
        id: &held.id,
        dir: &dir,
    };
    // The deployment workspace's repositories and the contexts' (#342), each checked once.
    let mut contexts = Vec::new();
    for id in held.context_ids() {
        contexts.extend(held.context(id)?);
    }
    let mut seen = std::collections::HashSet::new();
    let vetted = |l: &crate::workspace::Listed| -> Option<String> {
        let r = l.repository.as_ref().ok()?;
        repo::trust(&r.root);
        match r.recheck() {
            Err(problem) => Some(format!("{}: {problem}", l.repo)),
            Ok(()) => (index::open_read(&r.index, &r.identity, fix))
                .and_then(|_| index::vet(&r.index, &r.identity, fix))
                .err()
                .map(|e| e.to_string()),
        }
    };
    let all = held.listed.entries.iter();
    let all = all.chain(contexts.iter().flat_map(|c| c.entries.iter()));
    let problems: Vec<String> = all
        .filter(|l| seen.insert((l.repo.as_str(), l.path.as_str())))
        .filter_map(vetted)
        .collect();
    if !problems.is_empty() {
        return Err(problems.join("\n").into());
    }
    match held.listed.entries.first() {
        Some(first) => {
            Engine::open_held(&held, &first.repo, &|_| true)?;
        }
        None => {
            let first = contexts
                .iter()
                .find_map(|c| c.entries.first().map(|l| (c, l)));
            let (context, first) =
                first.ok_or_else(|| format!("{}: no repository listed", local.display()))?;
            Engine::open_context(&held, context, &first.repo, &|_| true)?;
        }
    }
    let served = held.listed.entries.iter().map(|l| l.repo.clone());
    Ok((local, served.collect()))
}

/// `status` for a node that serves generations (feature `snapshot`): the id of its current
/// generation, the ids it holds and whether the store answers, with the id the store holds (with
/// `[generations]`, the id Valkey holds, once the store holds its document). The store and
/// Valkey are informational: whether the node can serve is `served_generation`, local state only.
#[cfg(feature = "snapshot")]
pub fn status_generations(manifest: &Path) -> Result<String> {
    use crate::snapshot::{pull, serve};
    let (config, local) = serve::node(manifest)?;
    let node = pull::current(&local).ok().flatten();
    let current = node.as_ref().map(|(id, _)| id.clone());
    // With `[generations]` the current id is Valkey's, and the store holds no `current`. A
    // node fence above Valkey's is the stuck case (`{<key_prefix>}:fence` lost), named.
    #[cfg(feature = "generation-pointer")]
    let (reached, stuck) = match Manifest::read(manifest)? {
        Manifest {
            generations: Some(_),
            valkey: Some(valkey),
            ..
        } => {
            let reached = serve::reach_pointer(&config, &valkey);
            let stuck = match (&reached, &node) {
                (Ok((_, fence)), Some((_, held))) if held > fence => {
                    let pointer = local.join(pull::POINTER).display().to_string();
                    Some(
                        Msg::FenceStuck {
                            held: *held,
                            pointer: &pointer,
                            fence: *fence,
                            current: &valkey.key("current", true),
                            fence_key: &valkey.key("fence", true),
                        }
                        .text(),
                    )
                }
                _ => None,
            };
            (reached.map(|(id, _)| id), stuck)
        }
        _ => (serve::reach(&config), None),
    };
    #[cfg(not(feature = "generation-pointer"))]
    let (reached, stuck) = (serve::reach(&config), None::<String>);
    let store = match reached {
        Ok(id) => Msg::SnapshotStoreReachable(&id).text(),
        Err(reason) => Msg::SnapshotStoreUnreachable(&reason).text(),
    };
    let current = Msg::SnapshotStatusCurrent(current.as_deref()).text();
    let held = Msg::SnapshotStatusHeld(&serve::ids(&local)).text();
    let stuck = stuck.map(|line| format!("{line}\n")).unwrap_or_default();
    Ok(format!("{current}\n{held}\n{store}\n{stuck}"))
}

/// An index state as `status` shows it, `other` for an index of another schema.
fn state_text(state: State, other: Msg) -> String {
    match state {
        State::Missing => Msg::NotIndexed.text(),
        State::OtherSchema => other.text(),
        State::Locked => Msg::StateLocked.text(),
        State::Indexed { files } => Msg::Indexed(files).text(),
    }
}

/// `status`'s text: how many repositories the workspace holds, the scope of its orphan lines;
/// each repository's line, by identity in workspace order, followed by its decisions that are
/// stale or waiting and its status lines (`Engine::status_report`), or, when the report was not
/// evaluated, the one line `report` gives in their place after the last repository; then the
/// missing peers.
fn status_lines(
    heads: impl ExactSizeIterator<Item = (String, String)>,
    report: std::result::Result<Report, String>,
    missing: &[Missing],
) -> String {
    let (evaluations, status_lines, unevaluated) = match report {
        Ok((evaluations, status_lines)) => (evaluations, status_lines, None),
        Err(line) => (vec![], vec![], Some(line)),
    };
    let mut lines = vec![Msg::Repositories(heads.len()).text()];
    for (n, (identity, head)) in heads.enumerate() {
        lines.push(head);
        for e in evaluations.iter().filter(|e| e.repository == identity) {
            lines.extend(e.lines().map(|l| format!("  {l}")));
        }
        lines.extend((status_lines.get(n).into_iter().flatten()).map(|l| format!("  {l}")));
    }
    lines.extend(unevaluated);
    lines.extend(missing.iter().map(Missing::text));
    lines.iter().map(|l| format!("{l}\n")).collect()
}

/// The `kind` words of `search` the engine answers itself: the first two come before the kinds'
/// filter words, the rest after the kinds' own renderers (`document` sits between the two).
const WORDS_BEFORE: [&str; 2] = ["symbol", "contract"];
const WORDS_AFTER: [&str; 8] = [
    "drift",
    "community",
    "process",
    "duplicate",
    "value",
    "iac",
    "ambiguous",
    "unresolved",
];

/// Every `kind` word of `search`, in the order its error names them: the engine's own, the
/// kinds' filter words in kinds order, `document`, the kinds' own-renderer words, then the rest
/// of the engine's.
pub(crate) fn kind_words() -> impl Iterator<Item = &'static str> {
    let kinds = |own: bool| {
        (KINDS.iter().map(|k| k.search_word()))
            .filter(move |s| matches!(s, Search::Own(_)) == own)
            .map(Search::word)
    };
    (WORDS_BEFORE.into_iter())
        .chain(kinds(false))
        .chain(["document"])
        .chain(kinds(true))
        .chain(WORDS_AFTER)
}

/// `to` as a path from `from`, with `/` separators: `.`, `../api`.
fn relative(from: &Path, to: &Path) -> String {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".into(); from.len() - common];
    parts.extend(
        to[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

/// What the dependencies of the manifest providing the npm package `contract` resolve to, one
/// line each: `  <name> resolves <range or -> to <version> (<origin>)`.
fn resolved_lines(exports: &[Export], repos: &[Repository], contract: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for (export, repo) in exports.iter().zip(repos) {
        let manifests = (export.providers.iter())
            .filter(|p| p.contract == contract)
            .filter_map(|p| p.site.strip_prefix(&repo.identity)?.strip_prefix("::"));
        for manifest in manifests {
            for r in export.resolved.iter().filter(|r| r.manifest == manifest) {
                let range = r.range.as_deref().unwrap_or("-");
                let (name, version, origin) = (&r.name, &r.version, &r.origin);
                lines.push(format!("  {name} resolves {range} to {version} ({origin})"));
            }
        }
    }
    lines
}
#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fs;

    use super::{Engine, kind_words};

    /// No kind's search word is an engine word or another kind's: each `kind` selects one answer.
    #[test]
    fn no_search_word_of_a_kind_collides_with_an_engine_word() {
        let words: Vec<_> = kind_words().collect();
        let distinct: HashSet<_> = words.iter().collect();
        assert_eq!(distinct.len(), words.len(), "{words:?}");
    }

    #[test]
    fn a_span_changed_since_indexing_keeps_the_start_alone_in_the_first_line() {
        let dir = std::env::temp_dir().join(format!("meada-engine-stale-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("a.ts"),
            "export function add() {\n  return 1;\n}\n",
        )
        .unwrap();
        let engine = Engine::open(&dir).unwrap();
        engine.refresh().unwrap();
        // The retry of `context` would refresh the index: ask without it, as a race would.
        fs::write(
            dir.join("a.ts"),
            "export function add() {\n  return 2;\n}\n",
        )
        .unwrap();

        let answer = engine.context_fresh("add", None, false).unwrap();

        let first = format!("{} a.ts:1 add", engine.identity);
        assert_eq!(answer.lines().next(), Some(first.as_str()), "{answer}");
        assert!(
            answer.contains("(span text unavailable: a.ts changed since indexing)"),
            "{answer}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
