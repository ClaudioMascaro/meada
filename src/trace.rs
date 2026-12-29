use std::collections::{HashMap, HashSet};

use crate::contract::{self, Level, Link};
use crate::entry::EntryPoint;
use crate::index::{CallSite, Consumer, Export, Symbol};
use crate::render;
use crate::render::{DOCUMENTED_ONLY, Files, REPOSITORY_LEVEL, callee, label, mark, unresolved};
use meada_core::export::{Mark, Process, Step as ProcessStep, Via as StepVia};
use meada_core::trace::{Chain, Row, arrow, level_mark};

use crate::Result;
use crate::partial::Partial;
use crate::repo::Change;
use crate::workspace::{Missing, Workspace};

pub(crate) mod affected;
mod implementations;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    /// From callers to callees, from consumers to the providers they reach, and from writers
    /// and producers to the readers and handlers of what they write or produce.
    Down,
    /// The reverse of `Down`.
    Up,
}

#[derive(Clone, Copy, Debug)]
pub enum Start<'a> {
    /// A symbol, a route or a call site, by identity or by name; or a process, as
    /// `process::<entry point identity>` (walked down only).
    From(&'a str),
    /// The symbols of the repository where Meada runs whose spans overlap the working-tree
    /// diff against `HEAD`, untracked files included.
    Uncommitted,
    /// The symbols of the repository where Meada runs that given changes touch (a range, a
    /// file list).
    Changes,
}

type Call<'a> = (usize, &'a CallSite);

pub(crate) struct Graph<'a> {
    workspace: &'a Workspace,
    exports: &'a [Export],
    provisions: Vec<meada_core::export::Provision>,
    executions: Vec<meada_core::export::Execution>,
    symbols: HashMap<&'a str, (usize, &'a Symbol)>,
    iac: HashMap<String, (usize, &'a crate::iac::Node)>,
    calls: HashMap<&'a str, Call<'a>>,
    callees: HashMap<&'a str, Vec<Call<'a>>>,
    callers: HashMap<&'a str, Vec<Call<'a>>>,
    consumers: HashMap<&'a str, Vec<&'a Consumer>>,
    providers: Vec<(&'a str, &'a str)>,
    documented: HashMap<&'a str, &'a str>,
    unresolved_sides: HashMap<&'a str, Vec<(Mark, &'a str)>>,
    out: HashMap<&'a str, Vec<&'a Link>>,
    into: HashMap<&'a str, Vec<&'a Link>>,
    entry_points: HashMap<&'a str, (usize, &'a EntryPoint)>,
    /// By call, what its line says of the functions it may run (`; candidates: ...`).
    runs: HashMap<String, String>,
    /// The members each method implements, and what implements each member.
    implements: HashMap<&'a str, Vec<&'a str>>,
    implemented: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Graph<'a> {
    pub(crate) fn with_runs(mut self, runs: HashMap<String, String>) -> Self {
        self.runs = runs;
        self
    }

    fn reader_call(&self, id: &str) -> Option<Call<'a>> {
        self.consumers
            .get(id)?
            .iter()
            .any(|c| contract::flows_to_consumer(c.contract.as_deref()))
            .then(|| self.calls.get(id).copied())
            .flatten()
    }

    fn callees_at(&self, id: &str) -> &[Call<'a>] {
        let owner = self
            .reader_call(id)
            .map_or(id, |(_, call)| call.caller.as_str());
        self.callees.get(owner).map_or(&[], Vec::as_slice)
    }

    /// Rows for the local chart image runners are projected only after their image links resolve.
    pub(crate) fn into_chart_image_rows(
        self,
        local: &Export,
    ) -> Vec<meada_core::export::Execution> {
        let mut sites = std::collections::HashMap::new();
        for n in local
            .iac
            .iter()
            .filter(|n| n.ty == "HelmValues" && n.block == "image")
        {
            sites
                .entry(n.identity(&local.repository))
                .or_insert_with(std::collections::HashSet::new)
                .insert(n.root.as_str());
        }
        let direct: std::collections::HashSet<_> = local
            .executions
            .iter()
            .map(|e| (e.workload.as_str(), e.root.as_str()))
            .collect();
        self.executions
            .into_iter()
            .filter(|row| {
                let key = (row.workload.as_str(), row.root.as_str());
                sites.get(key.0).is_some_and(|roots| roots.contains(key.1))
                    && !direct.contains(&key)
            })
            .collect()
    }

    pub(crate) fn new(workspace: &'a Workspace, exports: &'a [Export], links: &'a [Link]) -> Self {
        let mut graph = Self {
            workspace,
            exports,
            provisions: crate::iac::provision::links(exports),
            executions: contract::KINDS
                .iter()
                .flat_map(|k| k.executions(exports, links))
                .collect(),
            symbols: HashMap::new(),
            iac: HashMap::new(),
            calls: HashMap::new(),
            callees: HashMap::new(),
            callers: HashMap::new(),
            consumers: HashMap::new(),
            providers: Vec::new(),
            documented: HashMap::new(),
            unresolved_sides: HashMap::new(),
            out: HashMap::new(),
            into: HashMap::new(),
            entry_points: HashMap::new(),
            runs: HashMap::new(),
            implements: HashMap::new(),
            implemented: HashMap::new(),
        };
        for pair in exports.iter().flat_map(|e| &e.implementations) {
            let (member, own) = (pair.member.as_str(), pair.implementation.as_str());
            graph.implements.entry(own).or_default().push(member);
            graph.implemented.entry(member).or_default().push(own);
        }
        for (n, export) in exports.iter().enumerate() {
            for node in &export.iac {
                graph
                    .iac
                    .entry(node.identity(&export.repository))
                    .or_insert((n, node));
            }
            for e in &export.entry_points {
                graph.entry_points.insert(&e.identity, (n, e));
            }
            for s in &export.symbols {
                graph.symbols.insert(&s.id, (n, s));
            }
            for c in &export.calls {
                graph.calls.insert(&c.id, (n, c));
                if c.kind.is_none() {
                    graph.callees.entry(&c.caller).or_default().push((n, c));
                }
                for t in c.target.iter().chain(&c.candidates) {
                    graph.callers.entry(t).or_default().push((n, c));
                }
            }
            for c in &export.consumers {
                graph.consumers.entry(&c.site).or_default().push(c);
            }
            let provided = export.providers.iter();
            graph
                .providers
                .extend(provided.map(|p| (p.contract.as_str(), p.site.as_str())));
            let sites = export
                .providers
                .iter()
                .map(|p| &p.site)
                .chain(export.documented_http.sites())
                .chain(export.consumers.iter().map(|c| &c.site));
            for site in sites {
                if let Some(doc) = export.document_of(site) {
                    graph.documented.insert(site, doc);
                }
            }
            let produced = export.providers.iter();
            let consumed = export.consumers.iter();
            let sides = produced
                .map(|p| (Mark::Produces, Some(&p.contract), &p.site))
                .chain(consumed.map(|c| (Mark::Consumes, c.contract.as_ref(), &c.site)));
            for (side, contract, site) in sides {
                if let Some(contract) = contract.filter(|c| contract::unresolved(c)) {
                    graph
                        .unresolved_sides
                        .entry(site)
                        .or_default()
                        .push((side, contract));
                }
            }
        }
        let order = |(n, c): &Call| (*n, c.span.path.clone(), c.span.start, c.id.clone());
        for calls in graph.callees.values_mut().chain(graph.callers.values_mut()) {
            calls.sort_by_key(order);
        }
        for l in links {
            graph.out.entry(&l.consumer).or_default().push(l);
            graph.into.entry(&l.provider).or_default().push(l);
        }
        graph
    }

    /// The answer to `start`, when the rows read so far hold it: all of them do when `read` is `None`, and
    /// else the levels nearest to the start, as many as it says. `None` asks for more rows.
    pub(crate) fn answer(
        &self,
        start: Start,
        changes: Option<&[(String, Change)]>,
        direction: Direction,
        budget: Option<usize>,
        read: Option<usize>,
    ) -> Option<String> {
        let files = (self.workspace.repos.iter())
            .map(|m| Files::new(&m.root))
            .collect();
        let mut walk = self.walk(direction, files, WALK_DEPTH);
        let roots = match start {
            Start::Uncommitted | Start::Changes => {
                let roots = self.changed(changes.unwrap_or_default(), &mut walk.files[0]);
                if roots.is_empty() && matches!(start, Start::Uncommitted) {
                    return Some("no symbol overlaps the uncommitted changes\n".into());
                }
                if roots.is_empty() {
                    return Some("no symbol overlaps the changes\n".into());
                }
                Roots::Nodes(roots)
            }
            Start::From(from) => match self.find(from, &mut walk) {
                Lookup::Nodes(ids) => Roots::Nodes(ids),
                Lookup::Call(call) => Roots::Call(call),
                _ if read.is_some() => return None,
                Lookup::Process(n, entry) => match direction {
                    Direction::Down => {
                        walk.process(n, entry);
                        return Some(walk.chain().answer(budget));
                    }
                    Direction::Up => {
                        let lines = [
                            "a process is what its entry point sets in motion: trace it down"
                                .to_string(),
                        ];
                        return Some(render::budgeted(&lines, budget));
                    }
                },
                Lookup::Answer(lines) => return Some(render::budgeted(&lines, budget)),
            },
        };
        let code = match &roots {
            Roots::Nodes(ids) => ids.iter().all(|id| self.symbols.contains_key(id)),
            Roots::Call(_) => true,
        };
        let nearest = code || !matches!(start, Start::From(_));
        walk.pairs = crosses(start);
        if let Some(levels) = read {
            let levels = Extent::Levels(levels);
            return nearest
                .then(|| self.nearest(walk, &roots, budget, levels))
                .flatten();
        }
        walk.begin(&roots);
        if !nearest {
            return Some(walk.chain().answer(budget));
        }
        let mut again = self.walk(direction, std::mem::take(&mut walk.files), 0);
        again.pairs = walk.pairs;
        let whole = walk.chain();
        if whole.fits(whole.rows.len(), budget) {
            return Some(whole.answer(budget));
        }
        let rows = Extent::Rows(whole.rows.len());
        let nearest = self.nearest(again, &roots, budget, rows);
        Some(nearest.unwrap_or_else(|| whole.answer_cut(budget)))
    }

    /// The levels of the chain nearest to the roots, as many as fit whole. When not even the first does, that
    /// level is cut, each root's rows from the strongest level to the weakest. `None` when what is known of the
    /// chain does not tell where the cut is.
    fn nearest(
        &self,
        first: Walk<'_, 'a>,
        roots: &Roots<'a>,
        budget: Option<usize>,
        known: Extent,
    ) -> Option<String> {
        let levels = match known {
            Extent::Levels(levels) => levels.min(WALK_DEPTH - 1),
            Extent::Rows(_) => WALK_DEPTH - 1,
        };
        let (direction, pairs, mut files) = (first.direction, first.pairs, first.files);
        let room = render::bytes(budget.unwrap_or(render::DEFAULT_BUDGET));
        let mut fitting: Option<Chain> = None;
        let mut least = HashMap::new();
        for limit in 1..=levels {
            let mut walk = self.walk(direction, files, limit);
            walk.pairs = pairs;
            // The first level is walked whole: when it does not fit, its rows are sorted first.
            let left = if limit == 1 { usize::MAX } else { room };
            walk.nearest = Some(Nearest { left, least });
            walk.begin(roots);
            files = std::mem::take(&mut walk.files);
            let nearest = walk.nearest.take().unwrap_or_default();
            let over = nearest.left == 0;
            least = nearest.least;
            if limit == 1 {
                walk.strongest_first();
            }
            let chain = walk.chain();
            // A chain that ends at this level has no cut note to fit beside.
            if !over && chain.fits(chain.rows.len(), budget) {
                match known {
                    Extent::Rows(rows) if rows == chain.rows.len() => {
                        return Some(chain.answer(budget));
                    }
                    Extent::Levels(_) if !chain.fits_cut(budget) => return None,
                    _ => {}
                }
            }
            if over || !chain.fits_cut(budget) {
                return Some(fitting.unwrap_or(chain).answer_cut(budget));
            }
            fitting = Some(chain);
        }
        match known {
            Extent::Levels(_) => None,
            Extent::Rows(_) => fitting.map(|chain| chain.answer_cut(budget)),
        }
    }

    fn walk<'g>(
        &'g self,
        direction: Direction,
        files: Vec<Files<'a>>,
        limit: usize,
    ) -> Walk<'g, 'a> {
        Walk {
            graph: self,
            direction,
            files,
            rows: Vec::new(),
            depths: Vec::new(),
            pairs: false,
            through: HashSet::new(),
            ancestors: Vec::new(),
            expanded: HashSet::new(),
            executed: HashSet::new(),
            held: HashSet::new(),
            limit,
            nearest: None,
        }
    }

    pub(crate) fn attached_rows(
        &self,
        repository: usize,
        node: &crate::iac::Node,
        depth: usize,
        direction: Direction,
    ) -> Vec<Row> {
        let identity = format!(
            "{}::{}::{}",
            self.exports[repository].repository, node.path, node.address
        );
        let files = (self.workspace.repos.iter())
            .map(|r| Files::new(&r.root))
            .collect();
        let mut walk = self.walk(direction, files, depth + WALK_DEPTH - 1);
        if let Some((&site, _)) = self
            .into
            .get_key_value(identity.as_str())
            .or_else(|| self.out.get_key_value(identity.as_str()))
        {
            walk.enter(
                site,
                depth.saturating_sub(1),
                Row::call(String::new(), repository, None),
            );
            walk.rows.remove(0);
            walk.depths.remove(0);
        }
        if direction == Direction::Up {
            return walk.rows;
        }
        for link in self
            .provisions
            .iter()
            .filter(|l| l.provisioner == identity && l.root == node.root)
        {
            let id = link.side.as_str();
            let call = self.calls.get(id).copied();
            let Some(site) = self
                .exports
                .iter()
                .flat_map(crate::iac::provision::uses)
                .map(|(site, _)| site)
                .find(|s| *s == id)
            else {
                continue;
            };
            let (n, text) = match call {
                Some(c) => (c.0, format!("{} {}", walk.site(c), walk.caller(c))),
                None => walk.node(site),
            };
            let mut row = Row::call(
                format!(
                    "provisions {} [{}: {}] {text}",
                    link.contract,
                    link.level.name(),
                    link.reason
                ),
                n,
                Some(link.level),
            );
            row.link = true;
            match call {
                Some(c) => {
                    walk.push(depth, row);
                    walk.call_down(c, depth + 1, &mut HashSet::new());
                }
                None if self.ends(site) && self.into.get(site).is_none_or(Vec::is_empty) => {
                    walk.push(depth, row)
                }
                None => walk.enter(site, depth, row),
            }
        }
        for execution in self
            .executions
            .iter()
            .filter(|x| x.workload == identity && x.root == node.root)
        {
            let Some(n) = self
                .exports
                .iter()
                .position(|e| e.repository == execution.repository)
            else {
                continue;
            };
            let mut row = Row::call(
                format!(
                    "runs code {} {} [{}: {}]",
                    execution.repository,
                    execution.path,
                    execution.level.name(),
                    execution.reason
                ),
                n,
                Some(execution.level),
            );
            row.link = true;
            walk.push(depth, row);
            if execution.level != Level::Ambiguous {
                for entry in self.exports[n].entry_points.iter().filter(|e| {
                    self.symbols.get(e.site.as_str()).is_some_and(|(_, s)| {
                        runs(execution, &self.exports[n].manifests, &s.span.path)
                    })
                }) {
                    let (n, text) = walk.node(&entry.site);
                    walk.enter(
                        &entry.site,
                        depth + 1,
                        Row::call(text, n, Some(execution.level)),
                    );
                }
            }
        }
        walk.rows
    }

    pub(crate) fn node_calls(
        &self,
        repository: usize,
        node: &crate::iac::Node,
        direction: Direction,
    ) -> Vec<(usize, crate::iac::Node, &'a Link)> {
        let identity = node.identity(&self.exports[repository].repository);
        let (links, other): (_, fn(&Link) -> &str) = match direction {
            Direction::Up => (self.into.get(identity.as_str()), |l| &l.consumer),
            Direction::Down => (self.out.get(identity.as_str()), |l| &l.provider),
        };
        (links.into_iter().flatten())
            .filter(|link| calls_on_link(link))
            .filter_map(|&link| {
                let &(n, reached) = self.iac.get(other(link))?;
                let reached = match (link.root.as_deref(), direction) {
                    (Some(root), Direction::Down) if root != node.root => return None,
                    (Some(root), Direction::Up) => (self.exports[n].iac.iter())
                        .find(|x| {
                            x.root == root && x.path == reached.path && x.address == reached.address
                        })
                        .unwrap_or(reached),
                    _ => reached,
                };
                Some((n, reached.clone(), link))
            })
            .collect()
    }

    fn find(&self, from: &str, walk: &mut Walk) -> Lookup<'a> {
        if let Some(identity) = from.strip_prefix("process::") {
            return match self.entry_points.get(identity) {
                Some(&(n, entry)) => Lookup::Process(n, entry),
                None => Lookup::Answer(vec![format!(
                    "no process `{from}`: pass `process::<entry point identity>`"
                )]),
            };
        }
        let mut sites: Vec<&str> = (contract::KINDS.iter())
            .flat_map(|kind| kind.starts(from, &self.providers))
            .collect();
        sites.sort();
        sites.dedup();
        if !sites.is_empty() {
            return Lookup::Nodes(sites);
        }
        if let Some(kind) = contract::kind_of(from)
            && let Some((provider, consumer)) = kind.sides()
        {
            return Lookup::Answer(vec![format!(
                "`{from}` is a {}, and a trace starts from a symbol, a route or a call \
                 site: run `context` on it for its {provider}s and {consumer}s, then trace \
                 from one",
                kind.prefix()
            )]);
        }
        let keys = config_starts(self.exports, from);
        if !keys.is_empty() {
            return Lookup::Nodes(keys);
        }
        if self.is_repo(from)
            && self
                .provisions
                .iter()
                .any(|l| crate::iac::provision::at_site(l, from))
        {
            let id = self
                .workspace
                .repos
                .iter()
                .find(|r| r.identity == from)
                .unwrap();
            return Lookup::Nodes(vec![&id.identity]);
        }
        let suffix = format!("::{from}");
        let fits = |id: &str| id == from || id.ends_with(&suffix);
        let mut symbols: Vec<&str> = self.symbols.keys().copied().filter(|id| fits(id)).collect();
        symbols.sort();
        if let [id] = symbols[..] {
            return Lookup::Nodes(vec![id]);
        }
        if !symbols.is_empty() {
            let mut lines = vec![format!(
                "`{from}` fits {} symbols; pass one of:",
                symbols.len()
            )];
            lines.extend(symbols.iter().map(|id| format!("{} {id}", walk.node(id).1)));
            return Lookup::Answer(lines);
        }
        let mut calls: Vec<Call> = (self.calls.iter())
            .filter(|(id, _)| fits(id))
            .map(|(_, &call)| call)
            .collect();
        calls.sort_by_key(|(_, c)| &c.id);
        match calls[..] {
            [call] => Lookup::Call(call),
            [] => Lookup::Answer(vec![no_start(from)]),
            _ => {
                let mut lines = vec![format!(
                    "`{from}` fits {} call sites; pass one of:",
                    calls.len()
                )];
                lines.extend(
                    calls
                        .iter()
                        .map(|&c| format!("{} {}", walk.site(c), c.1.id)),
                );
                Lookup::Answer(lines)
            }
        }
    }

    fn changed(&self, changes: &[(String, Change)], files: &mut Files) -> Vec<&'a str> {
        let changes: HashMap<&str, &Change> =
            changes.iter().map(|(p, c)| (p.as_str(), c)).collect();
        let mut hits: Vec<(&str, i64, &str)> = Vec::new();
        for &(n, s) in self.symbols.values() {
            let Some(change) = changes.get(s.span.path.as_str()).filter(|_| n == 0) else {
                continue;
            };
            let hit = match change {
                Change::Untracked => true,
                Change::Deleted => false,
                Change::Lines(ranges) => {
                    let first = files.line(&s.span.path, s.span.start);
                    let last = files.line(&s.span.path, (s.span.end - 1).max(s.span.start));
                    (first.zip(last)).is_some_and(|(first, last)| {
                        ranges.iter().any(|&(a, b)| a <= last && first <= b)
                    })
                }
            };
            if hit {
                hits.push((&s.span.path, s.span.start, &s.id));
            }
        }
        hits.sort();
        hits.into_iter().map(|(_, _, id)| id).collect()
    }

    fn repo(&self, id: &str) -> usize {
        if let Some(&(n, _)) = self.symbols.get(id) {
            return n;
        }
        (self.workspace.repos.iter())
            .position(|m| {
                id == m.identity
                    || id
                        .strip_prefix(&m.identity)
                        .is_some_and(|r| r.starts_with("::"))
            })
            .unwrap_or(0)
    }

    fn is_repo(&self, id: &str) -> bool {
        self.workspace.repos.iter().any(|m| m.identity == id)
    }

    fn ends(&self, id: &str) -> bool {
        self.is_repo(id)
            || self.documented.contains_key(id)
            || self.exports.iter().any(|e| {
                e.config_uses.iter().any(|u| u.site == id)
                    && !e.config_sites.iter().any(|s| s.id == id)
            })
    }
}

pub(crate) fn no_start(from: &str) -> String {
    format!("no symbol, route or call site matches `{from}`")
}

fn config_starts<'a>(exports: &'a [Export], from: &str) -> Vec<&'a str> {
    let declared = crate::config_values::sites::found(exports, from);
    let uses = crate::iac::config_uses::found(exports, from, |e| &e.config_uses);
    let mut seen = HashSet::new();
    declared
        .into_iter()
        .map(|(_, s)| s.id.as_str())
        .chain(uses.into_iter().map(|(_, u)| u.site.as_str()))
        .filter(|site| seen.insert(*site))
        .collect()
}

pub(crate) fn runs(
    x: &meada_core::export::Execution,
    manifests: &[crate::package::Manifest],
    file: &str,
) -> bool {
    if !crate::image::chart_execution(x) {
        return in_path(file, &x.path);
    }
    let owner = crate::package::owner_of(manifests, file);
    owner.map(|m| m.path.rsplit_once('/').map_or(".", |(dir, _)| dir)) == Some(x.path.as_str())
}

fn in_path(file: &str, directory: &str) -> bool {
    directory == "."
        || file == directory
        || file
            .strip_prefix(directory)
            .is_some_and(|s| s.starts_with('/'))
}

pub(crate) fn read_executions(partial: &mut Partial, links: &[Link]) -> Result<()> {
    let executions = contract::KINDS
        .iter()
        .flat_map(|k| k.executions(&partial.exports, links))
        .collect::<Vec<_>>();
    let mut starts = Vec::new();
    for execution in executions {
        let Some(n) = partial
            .exports
            .iter()
            .position(|e| e.repository == execution.repository)
        else {
            continue;
        };
        let sites = partial.exports[n]
            .entry_points
            .iter()
            .map(|e| e.site.clone())
            .collect::<Vec<_>>();
        partial.symbols(Some(n), &sites)?;
        let manifests = &partial.exports[n].manifests;
        starts.extend(
            partial.exports[n]
                .symbols
                .iter()
                .filter(|s| runs(&execution, manifests, &s.span.path))
                .map(|s| s.id.clone()),
        );
    }
    read(partial, links, starts, Direction::Down, true)?;
    Ok(())
}

pub(crate) fn provider_node(exports: &[Export], from: &str) -> Option<String> {
    if !contract::kind_of(from).is_some_and(|kind| kind.starts_at_provider()) {
        return None;
    }
    let providers: Vec<(&str, &str)> = (exports.iter())
        .flat_map(|e| &e.providers)
        .map(|p| (p.contract.as_str(), p.site.as_str()))
        .collect();
    if (contract::KINDS.iter()).any(|kind| !kind.starts(from, &providers).is_empty()) {
        return None;
    }
    exports.iter().find_map(|e| {
        let site = &e.providers.iter().find(|p| p.contract == from)?.site;
        let node = |n: &crate::iac::Node| n.identity(&e.repository) == *site;
        e.iac.iter().any(node).then(|| site.clone())
    })
}

pub(crate) fn starts(
    partial: &mut Partial,
    start: Start,
    changes: Option<&[(String, Change)]>,
    direction: Direction,
) -> Result<Vec<String>> {
    let from = match start {
        Start::Uncommitted | Start::Changes => {
            let changed = changes.unwrap_or_default().iter();
            let paths: Vec<&str> = changed.map(|(p, _)| p.as_str()).collect();
            let found = crate::index::symbols_in(partial.db(0), &paths)?;
            let mut ids: Vec<String> = found.iter().map(|s| s.id.clone()).collect();
            partial.add_symbols(0, found);
            if matches!(start, Start::Changes) {
                let identity = &partial.exports[0].repository;
                let files: Vec<String> = (changes.unwrap_or_default().iter())
                    .filter(|(_, c)| !matches!(c, Change::Deleted))
                    .map(|(p, _)| format!("{identity}::{p}"))
                    .collect();
                partial.callees(Some(0), &files)?;
                ids.extend(files);
            }
            return Ok(ids);
        }
        Start::From(from) => from,
    };
    if let Some(identity) = from.strip_prefix("process::") {
        let entries = partial.exports.iter().flat_map(|e| &e.entry_points);
        let sites = entries
            .filter(|e| e.identity == identity)
            .map(|e| e.site.clone());
        return Ok(match direction {
            Direction::Down => sites.collect(),
            Direction::Up => Vec::new(),
        });
    }
    let providers: Vec<(&str, &str)> = (partial.exports.iter())
        .flat_map(|e| &e.providers)
        .map(|p| (p.contract.as_str(), p.site.as_str()))
        .collect();
    let sites: Vec<String> = (contract::KINDS.iter())
        .flat_map(|kind| kind.starts(from, &providers))
        .map(String::from)
        .collect();
    if !sites.is_empty() {
        return Ok(sites);
    }
    if contract::kind_of(from).is_some_and(|kind| kind.sides().is_some()) {
        return Ok(Vec::new());
    }
    let keys = config_starts(&partial.exports, from);
    if !keys.is_empty() {
        return Ok(keys.into_iter().map(str::to_string).collect());
    }
    if partial.exports.iter().any(|e| e.repository == from)
        && crate::iac::provision::links(&partial.exports)
            .iter()
            .any(|l| crate::iac::provision::at_site(l, from))
    {
        return Ok(vec![from.to_string()]);
    }
    let mut symbols = HashSet::new();
    for n in 0..partial.exports.len() {
        let found = crate::index::symbols_named(partial.db(n), from)?;
        symbols.extend(found.iter().map(|s| s.id.clone()));
        partial.add_symbols(n, found);
    }
    if !symbols.is_empty() {
        return Ok(match symbols.len() {
            1 => symbols.into_iter().collect(),
            _ => Vec::new(),
        });
    }
    let mut calls = HashSet::new();
    for n in 0..partial.exports.len() {
        let found = crate::index::calls_named(partial.db(n), from)?;
        calls.extend(found.iter().map(|c| c.id.clone()));
        partial.add_calls(n, found);
    }
    Ok(match calls.len() {
        1 => calls.into_iter().collect(),
        _ => Vec::new(),
    })
}

pub(crate) fn read(
    partial: &mut Partial,
    links: &[Link],
    starts: Vec<String>,
    direction: Direction,
    candidates: bool,
) -> Result<HashSet<String>> {
    let mut reading = Reading::new(partial, links, starts, direction, candidates);
    while !reading.done() {
        reading.step(partial)?;
    }
    Ok(reading.reached)
}

pub(crate) fn read_affected(
    partial: &mut Partial,
    links: &[Link],
    starts: Vec<String>,
) -> Result<()> {
    let mut reading = Reading::new(partial, links, starts, Direction::Up, true);
    reading.affected = true;
    while !reading.done() {
        reading.step(partial)?;
    }
    Ok(())
}

/// Reads the rows of the indexes around some starts, one step of calls and links at a time.
pub(crate) struct Reading<'l> {
    direction: Direction,
    candidates: bool,
    affected: bool,
    /// Whether it goes from a method to the calls of what it implements, and from a member to what
    /// implements it.
    pub(crate) pairs: bool,
    /// Going up, what a node calls matters to a trace only when a link or a provision ends at the call. These
    /// calls, by caller, once they are read. `None` reads everything a node calls.
    ends: Option<HashMap<String, Vec<CallSite>>>,
    receiving: HashSet<String>,
    by_consumer: HashMap<&'l str, Vec<&'l Link>>,
    by_provider: HashMap<&'l str, Vec<&'l Link>>,
    reached: HashSet<String>,
    frontier: Vec<String>,
    /// Whether a link reached one of `frontier`.
    linked: bool,
    steps: usize,
    /// The steps that may have added no level: a link goes to a call, and the row is of the function around
    /// it.
    between: usize,
}

impl<'l> Reading<'l> {
    pub(crate) fn new(
        partial: &Partial,
        links: &'l [Link],
        starts: Vec<String>,
        direction: Direction,
        candidates: bool,
    ) -> Self {
        let receiving = (partial.exports.iter())
            .flat_map(|export| &export.consumers)
            .filter(|consumer| contract::flows_to_consumer(consumer.contract.as_deref()))
            .map(|consumer| consumer.site.clone())
            .collect();
        let mut by_consumer: HashMap<&str, Vec<&Link>> = HashMap::new();
        let mut by_provider: HashMap<&str, Vec<&Link>> = HashMap::new();
        for l in links {
            by_consumer.entry(&l.consumer).or_default().push(l);
            by_provider.entry(&l.provider).or_default().push(l);
        }
        Self {
            direction,
            candidates,
            affected: false,
            pairs: false,
            ends: None,
            receiving,
            by_consumer,
            by_provider,
            reached: HashSet::new(),
            frontier: starts,
            linked: false,
            steps: 0,
            between: 0,
        }
    }

    /// Reads what the nodes call only where a link or a provision ends.
    pub(crate) fn at_the_ends(&mut self, partial: &mut Partial) -> Result<()> {
        let mut ids: Vec<String> = (self.by_consumer.values().flatten())
            .filter(|link| contract::flows_to_consumer(Some(&link.contract)))
            .map(|link| link.consumer.clone())
            .collect();
        let provisions = crate::iac::provision::links(&partial.exports);
        ids.extend(provisions.into_iter().map(|link| link.side));
        ids.sort();
        ids.dedup();
        let mut ends: HashMap<String, Vec<CallSite>> = HashMap::new();
        for (_, call) in partial.calls(None, &ids)? {
            ends.entry(call.caller.clone()).or_default().push(call);
        }
        self.ends = Some(ends);
        Ok(())
    }

    fn made(&self, partial: &mut Partial, callers: &[String]) -> Result<Vec<CallSite>> {
        Ok(match &self.ends {
            Some(ends) => {
                let made = callers.iter().filter_map(|id| ends.get(id));
                made.flatten().cloned().collect()
            }
            None => {
                let calls = partial.callees(None, callers)?;
                calls.into_iter().map(|(_, call)| call).collect()
            }
        })
    }

    /// Whether everything the starts reach is read.
    pub(crate) fn done(&self) -> bool {
        self.frontier.is_empty()
    }

    /// The levels under the starts whose rows are all read. No path has two steps in a row between levels.
    pub(crate) fn levels(&self) -> usize {
        let after_first = self.steps.saturating_sub(1);
        (after_first.saturating_sub(self.between)).max(after_first / 2)
    }

    /// How many symbols, calls and sites are read.
    pub(crate) fn size(&self) -> usize {
        self.reached.len()
    }

    fn across(&self, id: &str, next: &mut Vec<String>) {
        let out = self.by_consumer.get(id).into_iter().flatten();
        next.extend(out.map(|l| l.provider.clone()));
        let inward = self.by_provider.get(id).into_iter().flatten();
        next.extend(inward.map(|l| l.consumer.clone()));
    }

    /// Reads what the last step reached, and finds what that reaches.
    pub(crate) fn step(&mut self, partial: &mut Partial) -> Result<()> {
        let new: Vec<String> = (std::mem::take(&mut self.frontier).into_iter())
            .filter(|id| self.reached.insert(id.clone()))
            .collect();
        partial.symbols(None, &new)?;
        let sites = partial.calls(None, &new)?;
        partial.callers_of(&sites)?;
        self.steps += 1;
        self.between += usize::from(self.linked || !sites.is_empty());
        let (mut next, mut linked) = (Vec::new(), Vec::new());
        for id in &new {
            self.across(id, &mut linked);
        }
        match self.direction {
            Direction::Down => {
                for (_, call) in &sites {
                    if self.receiving.contains(&call.id) {
                        next.push(call.caller.clone());
                    }
                }
                if self.pairs {
                    next.extend(partial.implementations(&new, true)?);
                }
                let mut calls = sites;
                let callees = partial.callees(None, &new)?;
                calls.extend(callees.into_iter().filter(|(_, c)| c.kind.is_none()));
                for (_, c) in &calls {
                    next.extend(c.target.iter().chain(&c.candidates).cloned());
                    self.across(&c.id, &mut linked);
                }
            }
            Direction::Up => {
                let flows = |link: &&&Link| contract::flows_to_consumer(Some(&link.contract));
                for call in self.made(partial, &new)? {
                    let read = self.by_consumer.get(call.id.as_str()).into_iter().flatten();
                    linked.extend(read.filter(flows).map(|link| link.provider.clone()));
                    if self.affected {
                        let written = self.by_provider.get(call.id.as_str()).into_iter().flatten();
                        linked.extend(written.filter(flows).map(|link| link.consumer.clone()));
                    }
                }
                let mut calls = sites;
                calls.extend(partial.callers(None, &new, self.candidates)?);
                if self.pairs {
                    let members = partial.implementations(&new, false)?;
                    calls.extend(partial.callers(None, &members, self.candidates)?);
                }
                for (_, c) in calls {
                    if self.affected {
                        next.extend(c.decorates);
                    }
                    next.extend(c.holder);
                    next.push(c.caller);
                }
            }
        }
        self.linked = !linked.is_empty();
        next.append(&mut linked);
        self.frontier = next;
        Ok(())
    }
}

/// Whether a trace from `start` goes through the interfaces it meets. What changed is followed by its own
/// calls alone.
pub(crate) fn crosses(start: Start) -> bool {
    matches!(start, Start::From(_))
}

fn held(c: &CallSite) -> &str {
    c.holder.as_deref().unwrap_or(&c.caller)
}

pub(crate) fn read_processes(partial: &mut Partial, links: &[Link], id: &str) -> Result<()> {
    let reached = read(partial, links, vec![id.to_string()], Direction::Up, false)?;
    let symbols: HashSet<&str> = (partial.exports.iter())
        .flat_map(|e| &e.symbols)
        .map(|s| s.id.as_str())
        .collect();
    let files: Vec<String> = (reached.into_iter())
        .filter(|id| !symbols.contains(id.as_str()))
        .collect();
    partial.callees(None, &files)?;
    Ok(())
}

fn calls_on_link(link: &Link) -> bool {
    contract::calls_from_definition(Some(&link.contract))
}

enum Lookup<'a> {
    Nodes(Vec<&'a str>),
    Call(Call<'a>),
    Process(usize, &'a EntryPoint),
    Answer(Vec<String>),
}

/// What is known of a chain: how many of its first levels are read, or, when it is read whole, how many rows
/// it has.
#[derive(Clone, Copy)]
enum Extent {
    Levels(usize),
    Rows(usize),
}

/// Where a walk starts.
enum Roots<'a> {
    Nodes(Vec<&'a str>),
    Call(Call<'a>),
}

struct Walk<'g, 'a> {
    graph: &'g Graph<'a>,
    direction: Direction,
    files: Vec<Files<'a>>,
    rows: Vec<Row>,
    /// The depth of each row.
    depths: Vec<usize>,
    /// Whether it goes through interfaces, and the rows that do.
    pairs: bool,
    through: HashSet<usize>,
    ancestors: Vec<&'a str>,
    expanded: HashSet<&'a str>,
    executed: HashSet<(String, String)>,
    held: HashSet<String>,
    limit: usize,
    nearest: Option<Nearest>,
}

/// A walk of the levels nearest to the roots. Its limit leaves no mark.
#[derive(Default)]
struct Nearest {
    /// The bytes the rows may still take: 0 once they passed them, which ends the walk.
    left: usize,
    /// The least depth each node was met at, by this walk and the shorter ones before it. A walk
    /// shows every node down to its limit, so the next one knows where to follow each: at its
    /// least depth alone, or the levels under a node met far first would be short.
    least: HashMap<String, usize>,
}

impl<'a> Walk<'_, 'a> {
    fn begin(&mut self, roots: &Roots<'a>) {
        match roots {
            Roots::Nodes(ids) => ids.iter().for_each(|id| self.root(id)),
            Roots::Call(call) => self.root_call(*call),
        }
    }

    /// Sorts the rows under each root from the strongest level to the weakest, the ones that go through an
    /// interface last.
    fn strongest_first(&mut self) {
        let through = std::mem::take(&mut self.through);
        let mut rows: Vec<(usize, bool, Row)> = (self.depths.drain(..).zip(self.rows.drain(..)))
            .enumerate()
            .map(|(at, (depth, row))| (depth, through.contains(&at), row))
            .collect();
        let mut at = 0;
        while at < rows.len() {
            let under = rows[at + 1..].iter().take_while(|(d, ..)| *d > 0).count();
            rows[at + 1..=at + under].sort_by_key(|(_, through, r)| (*through, r.level));
            at += under + 1;
        }
        (self.depths, self.rows) = rows.into_iter().map(|(d, _, r)| (d, r)).unzip();
    }

    /// What ends the branch of `id` at `depth`: a mark, or nothing for one whose rows a walk of the
    /// nearest levels leaves out or shows further down, nearer to a root.
    fn seen(&mut self, id: &str, depth: usize, cycle: bool, walked: bool) -> Option<&'static str> {
        let nearer = match &mut self.nearest {
            Some(nearest) => {
                let least = nearest.least.entry(id.to_string()).or_insert(depth);
                *least = depth.min(*least);
                Some(*least < depth)
            }
            None => None,
        };
        match nearer {
            _ if cycle => Some(" (cycle)"),
            _ if walked => Some(" (see above)"),
            Some(nearer) => (nearer || depth >= self.limit).then_some(""),
            None => (depth >= self.limit).then_some(" (depth limit)"),
        }
    }

    fn root(&mut self, id: &'a str) {
        let (n, text) = self.node(id);
        self.enter(id, 0, Row::call(text, n, None));
    }

    fn root_call(&mut self, call: Call<'a>) {
        let text = format!("{} {}", self.site(call), callee(&call.1.id));
        if self.direction == Direction::Down && self.graph.reader_call(&call.1.id).is_some() {
            self.enter(&call.1.id, 0, Row::call(text, call.0, None));
            return;
        }
        self.push(0, Row::call(text, call.0, None));
        match self.direction {
            Direction::Down => self.call_down(call, 1, &mut HashSet::new()),
            Direction::Up => {
                let site = self.site(call);
                self.unresolved_sides(&call.1.id, 1, call.0, &site);
                let text = format!("{site} {}", self.caller(call));
                self.enter(&call.1.caller, 1, Row::call(text, call.0, None));
            }
        }
    }

    fn enter(&mut self, id: &'a str, depth: usize, mut row: Row) {
        if self.nearest.as_ref().is_some_and(|n| n.left == 0) {
            return;
        }
        let (cycle, walked) = (self.ancestors.contains(&id), self.expanded.contains(id));
        let seen = self.seen(id, depth, cycle, walked);
        row.text += seen.unwrap_or_default();
        self.push(depth, row);
        if seen.is_some() {
            return;
        }
        self.expanded.insert(id);
        self.ancestors.push(id);
        let graph = self.graph;
        if let Some(&(n, s)) = graph.symbols.get(id) {
            let place = format!(
                "{} {}",
                graph.workspace.repos[n].identity,
                self.files[n].at(&s.span.path, s.span.start)
            );
            self.unresolved_sides(id, depth + 1, n, &place);
        }
        let mut shown = HashSet::new();
        match self.direction {
            Direction::Down => {
                for &call in graph.callees_at(id) {
                    self.call_down(call, depth + 1, &mut shown);
                }
                if graph.symbols.contains_key(id) && graph.consumers.contains_key(id) {
                    let (n, place) = (graph.repo(id), self.place(id));
                    self.consumers_down(id, n, &place, depth + 1, true, &mut shown);
                }
                if graph.iac.contains_key(id) {
                    for link in (graph.out.get(id).into_iter().flatten())
                        .filter(|l| calls_on_link(l) && graph.symbols.contains_key(&*l.provider))
                    {
                        if shown.insert((&link.provider, true)) {
                            self.reach(&link.provider, depth + 1, link);
                        }
                    }
                }
                for link in (graph.into.get(id).into_iter().flatten()).filter(|l| !calls_on_link(l))
                {
                    let reader = link.consumer.as_str();
                    let ends = graph.ends(reader);
                    if (ends
                        || graph
                            .exports
                            .iter()
                            .any(|e| e.config_sites.iter().any(|s| s.id == reader))
                        || graph.iac.contains_key(reader)
                        || graph.symbols.contains_key(reader)
                        || graph.reader_call(reader).is_some())
                        && shown.insert((reader, true))
                    {
                        self.reach(reader, depth + 1, link);
                    }
                }
                self.implementations_down(id, depth + 1, &mut shown);
            }
            Direction::Up => {
                self.executors_up(id, depth + 1);
                self.provisioners_up(id, depth + 1);
                for &(_, c) in graph.callees.get(id).into_iter().flatten() {
                    self.provisioners_up(&c.id, depth + 1);
                    for link in graph
                        .out
                        .get(c.id.as_str())
                        .into_iter()
                        .flatten()
                        .filter(|link| contract::flows_to_consumer(Some(&link.contract)))
                    {
                        self.writer_up(link, depth + 1, &mut shown);
                    }
                }
                let callers = graph.callers.get(id).map_or(&[][..], Vec::as_slice);
                let calls: HashSet<&str> = (callers.iter())
                    .filter(|(_, c)| c.kind.is_none())
                    .map(|(_, c)| held(c))
                    .collect();
                for &call @ (n, c) in callers {
                    let from = held(c);
                    // The row of a holder that calls it says so, and not that it also hands it over.
                    let value = c.kind.as_deref() == Some("value");
                    if value && calls.contains(from) || !shown.insert((from, false)) {
                        continue;
                    }
                    let kind = (c.kind.as_deref()).map_or(String::new(), |k| format!(" ({k})"));
                    let text =
                        format!("{} {}{}{kind}", self.site(call), self.holder(call), mark(c));
                    self.enter(from, depth + 1, Row::call(text, n, c.level));
                }
                self.members_up(id, depth + 1, &mut shown);
                for link in graph.into.get(id).into_iter().flatten() {
                    let Some(&call @ (n, c)) = graph.calls.get(link.consumer.as_str()) else {
                        let method = link.consumer.as_str();
                        if graph.symbols.contains_key(method)
                            && calls_on_link(link)
                            && shown.insert((method, true))
                        {
                            self.reach(method, depth + 1, link);
                        }
                        if let Some(&(n, node)) = graph.iac.get(method)
                            && graph.symbols.contains_key(id)
                            && calls_on_link(link)
                            && shown.insert((method, true))
                        {
                            let text = format!("{} {}", arrow(link), self.node(method).1);
                            let mut path = Vec::new();
                            self.holders_up(
                                n,
                                node,
                                depth + 1,
                                Row::link(text, n, link),
                                &mut path,
                            );
                        }
                        continue;
                    };
                    let from = held(c);
                    if !shown.insert((from, true)) {
                        continue;
                    }
                    let text = format!("{} {} {}", arrow(link), self.site(call), self.holder(call));
                    self.enter(from, depth + 1, Row::link(text, n, link));
                }
                for link in (graph.out.get(id).into_iter().flatten()).filter(|l| !calls_on_link(l))
                {
                    self.writer_up(link, depth + 1, &mut shown);
                }
            }
        }
        self.ancestors.pop();
    }

    fn holders_up(
        &mut self,
        n: usize,
        node: &crate::iac::Node,
        depth: usize,
        mut row: Row,
        path: &mut Vec<String>,
    ) {
        let graph = self.graph;
        let export = &graph.exports[n];
        let identity = node.identity(&export.repository);
        let (cycle, walked) = (path.contains(&identity), self.held.contains(&identity));
        let seen = self.seen(&identity, depth, cycle, walked);
        row.text += seen.unwrap_or_default();
        self.push(depth, row);
        if seen.is_some() {
            return;
        }
        self.held.insert(identity.clone());
        path.push(identity);
        for (m, caller, link) in graph.node_calls(n, node, Direction::Up) {
            let at = crate::iac::at(&graph.exports[m].repository, &caller);
            let row = Row::link(format!("{} {at}", arrow(link)), m, link);
            self.holders_up(m, &caller, depth + 1, row, path);
        }
        let mut holders: Vec<_> = (export.iac_references.iter())
            .filter(|r| r.root == node.root && r.target == node.address)
            .filter_map(|r| {
                let holds = |h: &&crate::iac::Node| h.root == r.root && h.address == r.source;
                Some((export.iac.iter().find(holds)?, &r.via))
            })
            .collect();
        holders.sort_by_key(|(h, via)| (&h.path, h.line, &h.address, *via));
        for (holder, via) in holders {
            let via = via.as_ref().map_or(String::new(), |v| format!(" via {v}"));
            let text = format!("{}{via}", crate::iac::at(&export.repository, holder));
            let row = Row::call(text, n, Some(Level::Exact));
            self.holders_up(n, holder, depth + 1, row, path);
        }
        path.pop();
    }

    fn writer_up(&mut self, link: &'a Link, depth: usize, shown: &mut HashSet<(&'a str, bool)>) {
        let writer = link.provider.as_str();
        if let Some(&call @ (n, c)) = self.graph.calls.get(writer) {
            if shown.insert((c.caller.as_str(), true)) {
                let text = format!("{} {} {}", arrow(link), self.site(call), self.caller(call));
                self.enter(&c.caller, depth, Row::link(text, n, link));
            }
        } else if shown.insert((writer, true)) {
            self.reach(writer, depth, link);
        }
    }

    fn provisioners_up(&mut self, site: &str, depth: usize) {
        let graph = self.graph;
        for link in graph
            .provisions
            .iter()
            .filter(|l| crate::iac::provision::at_site(l, site))
        {
            if let Some((n, p)) = crate::iac::provision::target(graph.exports, link) {
                let text = format!(
                    "provisions {} [{}: {}] {}",
                    link.contract,
                    link.level.name(),
                    link.reason,
                    p.place(&graph.exports[n].repository)
                );
                let mut row = Row::call(text, n, Some(link.level));
                row.link = true;
                self.push(depth, row);
            }
        }
    }

    fn executors_up(&mut self, id: &str, depth: usize) {
        let graph = self.graph;
        let Some(&(n, symbol)) = graph.symbols.get(id) else {
            return;
        };
        for execution in graph.executions.iter().filter(|x| {
            x.repository == graph.exports[n].repository
                && runs(x, &graph.exports[n].manifests, &symbol.span.path)
        }) {
            for (m, export) in graph.exports.iter().enumerate() {
                for node in &export.iac {
                    if node.identity(&export.repository) == execution.workload
                        && node.root == execution.root
                        && self
                            .executed
                            .insert((execution.workload.clone(), execution.root.clone()))
                    {
                        let text = format!(
                            "runs code [{}: {}] {} {}:{} {} (root {})",
                            execution.level.name(),
                            execution.reason,
                            export.repository,
                            node.path,
                            node.line,
                            node.address,
                            node.root
                        );
                        let mut row = Row::call(text, m, Some(execution.level));
                        row.link = true;
                        self.push(depth, row);
                    }
                }
            }
        }
    }

    fn call_down(
        &mut self,
        call @ (n, c): Call<'a>,
        depth: usize,
        shown: &mut HashSet<(&'a str, bool)>,
    ) {
        let graph = self.graph;
        let targets: Vec<_> = (c.target.iter().chain(&c.candidates))
            .filter_map(|t| graph.symbols.get(t.as_str()).copied())
            .collect();
        // What a call of a parameter or of a key may run is no link: its line ends the branch.
        let mut runs = graph.runs.get(&c.id).map_or("", String::as_str);
        if targets.is_empty() && !runs.is_empty() {
            let text = format!("{} {}{runs}", self.site(call), unresolved(&c.id));
            self.push(depth, Row::call(text, n, None));
        }
        for set in render::overload_sets(targets, |(_, s)| &s.id) {
            let &(m, s) = &set[0];
            if !shown.insert((&s.id, false)) {
                continue;
            }
            let mut text = self.node(&s.id).1;
            if set.len() > 1 {
                let (name, n) = (render::overload_name(&s.id), set.len());
                text.truncate(text.len() - label(&s.id).len());
                text += &format!("{name} {}", render::overloads(n, false));
                let text = text + &mark(c) + std::mem::take(&mut runs);
                self.push(depth, Row::call(text, m, c.level));
                continue;
            }
            let text = text + &mark(c) + std::mem::take(&mut runs);
            self.enter(&s.id, depth, Row::call(text, m, c.level));
        }
        let place = self.site(call);
        self.consumers_down(&c.id, n, &place, depth, false, shown);
        self.unresolved_sides(&c.id, depth, n, &place);
        for link in graph.into.get(c.id.as_str()).into_iter().flatten() {
            let handler = link.consumer.as_str();
            if shown.insert((handler, true)) {
                self.reach(handler, depth, link);
            }
        }
    }

    fn consumers_down(
        &mut self,
        site: &'a str,
        n: usize,
        place: &str,
        depth: usize,
        at_definition: bool,
        shown: &mut HashSet<(&'a str, bool)>,
    ) {
        let graph = self.graph;
        for (consumer, links) in graph.consumer_links(site, at_definition) {
            if links.is_empty() {
                let text = match &consumer.contract {
                    Some(contract) => format!("{place} consumes {contract}, no provider"),
                    None => format!("{place} {}", unresolved(site)),
                };
                self.push(depth, Row::call(text, n, None));
            }
            for link in links {
                if shown.insert((&link.provider, true)) {
                    self.reach(&link.provider, depth, link);
                }
            }
        }
    }

    fn reach(&mut self, id: &'a str, depth: usize, link: &Link) {
        let (m, text) = self.node(id);
        let row = Row::link(format!("{} {text}", arrow(link)), m, link);
        match self.graph.ends(id) {
            true => self.push(depth, row),
            false => self.enter(id, depth, row),
        }
    }

    fn unresolved_sides(&mut self, site: &str, depth: usize, repo: usize, place: &str) {
        let sides = self.graph.unresolved_sides.get(site).into_iter().flatten();
        for &(side, contract) in sides {
            let text = format!("{place} {} {}", side.verb(), contract::shown(contract));
            self.push(depth, Row::call(text, repo, None));
        }
    }

    fn push(&mut self, depth: usize, mut row: Row) {
        row.text.insert_str(0, &"  ".repeat(depth));
        row.text += &std::mem::take(&mut row.end);
        if let Some(Nearest { left, .. }) = &mut self.nearest {
            *left = left.saturating_sub(render::line_bytes(&row.text));
        }
        self.depths.push(depth);
        self.rows.push(row);
    }

    fn node(&mut self, id: &str) -> (usize, String) {
        let graph = self.graph;
        let n = graph.repo(id);
        let identity = &graph.workspace.repos[n].identity;
        let document = graph.documented.get(id);
        let text = match graph.symbols.get(id) {
            Some((_, s)) => {
                let at = self.files[n].at(&s.span.path, s.span.start);
                format!("{identity} {at} {}", label(id))
            }
            None if graph.calls.contains_key(id) => {
                let call = graph.calls[id];
                format!("{} {}", self.site(call), self.caller(call))
            }
            None if graph.iac.contains_key(id) => {
                let (_, node) = graph.iac[id];
                format!("{identity} {}:{} {}", node.path, node.line, node.address)
            }
            None if graph.exports[n].config_sites.iter().any(|s| s.id == id) => {
                let site = graph.exports[n]
                    .config_sites
                    .iter()
                    .find(|s| s.id == id)
                    .unwrap();
                format!("{identity} {}", site.place())
            }
            None if graph.exports[n].config_uses.iter().any(|u| u.site == id) => {
                let u = graph.exports[n]
                    .config_uses
                    .iter()
                    .find(|u| u.site == id)
                    .unwrap();
                format!("{identity} use {} [{}]", u.place(), u.level.name())
            }
            None if graph.is_repo(id) => format!("{identity} {REPOSITORY_LEVEL}"),
            None => match document {
                Some(doc) => format!("{identity} {doc} {} {DOCUMENTED_ONLY}", label(id)),
                None => format!("{identity} {} (top level)", label(id)),
            },
        };
        (n, text)
    }

    fn site(&mut self, (n, c): Call) -> String {
        let at = self.files[n].at(&c.span.path, c.span.start);
        format!("{} {at}", self.graph.workspace.repos[n].identity)
    }

    fn holder(&self, call @ (_, c): Call<'a>) -> &'a str {
        match c.holder.as_deref() {
            Some(holder) => label(holder),
            None => self.caller(call),
        }
    }

    fn caller(&self, (_, c): Call) -> &'a str {
        match self.graph.symbols.get(c.caller.as_str()) {
            Some((_, s)) => label(&s.id),
            None => "(top level)",
        }
    }

    fn chain(self) -> Chain {
        let missing = (self.graph.workspace.missing.iter())
            .map(Missing::text)
            .collect();
        Chain {
            rows: self.rows,
            missing,
        }
    }
}

/// How a step of a process was reached.
#[derive(Clone, Copy)]
enum Via<'a> {
    /// It is the entry point itself.
    Entry,
    /// A call inside a repository, or a note under one.
    Call,
    Link(&'a Link),
}

// ponytail: a fixed depth keeps the recursion off the stack limit however long a call chain is;
// a walk with its own stack lifts it.
const WALK_DEPTH: usize = 256;

pub(crate) struct Step<'a> {
    depth: usize,
    repo: usize,
    via: Via<'a>,
    /// The level of the call or link that reached it.
    level: Option<Level>,
    /// What the step is at: a symbol, a file, a repository or a side only a document lists, or
    /// for a note, the call site or symbol it is about.
    node: &'a str,
    mark: Option<Mark>,
    /// The candidates of an ambiguous call or link.
    candidates: Vec<&'a str>,
    contract: Option<&'a str>,
}

impl<'a> Step<'a> {
    fn new(depth: usize, repo: usize, via: Via<'a>, level: Option<Level>, node: &'a str) -> Self {
        Self {
            depth,
            repo,
            via,
            level,
            node,
            mark: None,
            candidates: Vec::new(),
            contract: None,
        }
    }

    fn marked(mut self, mark: Mark) -> Self {
        self.mark = Some(mark);
        self
    }

    fn about(mut self, contract: &'a str) -> Self {
        self.contract = Some(contract);
        self
    }
}

enum Edge<'a> {
    Side {
        site: &'a str,
        repo: usize,
        mark: Mark,
        contract: &'a str,
    },
    Call {
        to: &'a str,
        level: Option<Level>,
    },
    Guess {
        at: &'a str,
        repo: usize,
        level: Option<Level>,
        candidates: Vec<&'a str>,
    },
    Dead {
        at: &'a str,
        repo: usize,
        contract: Option<&'a str>,
    },
    Link {
        to: &'a str,
        link: &'a Link,
    },
}

impl<'a> Graph<'a> {
    fn edges(&self, id: &'a str) -> Vec<Edge<'a>> {
        let mut edges = Vec::new();
        self.sides_at(id, self.repo(id), &mut edges);
        let mut shown = HashSet::new();
        for &call in self.callees_at(id) {
            self.call_edges(call, &mut shown, &mut edges);
        }
        if self.symbols.contains_key(id) {
            self.consumer_edges(id, self.repo(id), true, &mut shown, &mut edges);
        }
        for link in (self.into.get(id).into_iter().flatten()).filter(|l| !calls_on_link(l)) {
            let reader = link.consumer.as_str();
            let reaches = self.ends(reader)
                || self.symbols.contains_key(reader)
                || self.reader_call(reader).is_some();
            if reaches && shown.insert((reader, true)) {
                edges.push(Edge::Link { to: reader, link });
            }
        }
        edges
    }

    fn call_edges(
        &self,
        (n, c): Call<'a>,
        shown: &mut HashSet<(&'a str, bool)>,
        edges: &mut Vec<Edge<'a>>,
    ) {
        if c.target.is_none() && !c.candidates.is_empty() && shown.insert((&c.id, false)) {
            edges.push(Edge::Guess {
                at: &c.id,
                repo: n,
                level: c.level,
                candidates: c.candidates.iter().map(String::as_str).collect(),
            });
        }
        if let Some(t) = &c.target
            && let Some(&(_, s)) = self.symbols.get(t.as_str())
            && shown.insert((&s.id, false))
        {
            edges.push(Edge::Call {
                to: &s.id,
                level: c.level,
            });
        }
        self.consumer_edges(&c.id, n, false, shown, edges);
        self.sides_at(&c.id, n, edges);
        for link in self.into.get(c.id.as_str()).into_iter().flatten() {
            let handler = link.consumer.as_str();
            if shown.insert((handler, true)) {
                edges.push(Edge::Link { to: handler, link });
            }
        }
    }

    fn consumer_edges(
        &self,
        site: &'a str,
        n: usize,
        at_definition: bool,
        shown: &mut HashSet<(&'a str, bool)>,
        edges: &mut Vec<Edge<'a>>,
    ) {
        for (consumer, links) in self.consumer_links(site, at_definition) {
            if links.is_empty() {
                edges.push(Edge::Dead {
                    at: site,
                    repo: n,
                    contract: consumer.contract.as_deref(),
                });
            }
            let (guesses, links): (Vec<&Link>, Vec<&Link>) =
                links.into_iter().partition(|l| l.level == Level::Ambiguous);
            let candidates: Vec<&str> = (guesses.iter())
                .map(|l| l.provider.as_str())
                .filter(|p| shown.insert((p, true)))
                .collect();
            if !candidates.is_empty() {
                edges.push(Edge::Guess {
                    at: site,
                    repo: n,
                    level: Some(Level::Ambiguous),
                    candidates,
                });
            }
            for link in links {
                if shown.insert((&link.provider, true)) {
                    edges.push(Edge::Link {
                        to: &link.provider,
                        link,
                    });
                }
            }
        }
    }

    fn consumer_links(
        &self,
        site: &str,
        at_definition: bool,
    ) -> Vec<(&'a Consumer, Vec<&'a Link>)> {
        let consumers = self.consumers.get(site).into_iter().flatten();
        let consumers = consumers.copied().filter(|c| {
            if at_definition {
                contract::calls_from_definition(c.contract.as_deref())
            } else {
                !contract::flows_to_consumer(c.contract.as_deref())
            }
        });
        consumers
            .map(|consumer| {
                let out = self.out.get(site).into_iter().flatten().copied();
                let links = match &consumer.contract {
                    Some(contract) => out.filter(|l| l.contract == *contract).collect(),
                    None => {
                        let others = |l: &Link| {
                            let mut all = self.consumers.get(site).into_iter().flatten();
                            all.any(|o| o.contract.as_deref() == Some(l.contract.as_str()))
                        };
                        out.filter(|l| !others(l)).collect()
                    }
                };
                (consumer, links)
            })
            .collect()
    }

    fn sides_at(&self, site: &'a str, repo: usize, edges: &mut Vec<Edge<'a>>) {
        for &(mark, contract) in self.unresolved_sides.get(site).into_iter().flatten() {
            edges.push(Edge::Side {
                site,
                repo,
                mark,
                contract,
            });
        }
    }

    pub(crate) fn processes_of(&self, id: &'a str) -> Vec<(usize, &'a EntryPoint)> {
        let mut up: HashMap<&str, Vec<&str>> = HashMap::new();
        let nodes: HashSet<&str> = (self.symbols.keys().chain(self.callees.keys()))
            .copied()
            .chain(
                self.consumers
                    .keys()
                    .copied()
                    .filter(|id| self.reader_call(id).is_some()),
            )
            .collect();
        for from in nodes {
            for edge in self.edges(from) {
                if let Edge::Call { to, .. } | Edge::Link { to, .. } = edge {
                    up.entry(to).or_default().push(from);
                }
            }
        }
        let mut reached = HashSet::from([id]);
        reached.extend(
            self.callees
                .get(id)
                .into_iter()
                .flatten()
                .filter(|(_, call)| self.reader_call(&call.id).is_some())
                .map(|(_, call)| call.id.as_str()),
        );
        let mut todo: Vec<_> = reached.iter().copied().collect();
        while let Some(node) = todo.pop() {
            for &caller in up.get(node).into_iter().flatten() {
                if reached.insert(caller) {
                    todo.push(caller);
                }
            }
        }
        let mut found: Vec<_> = (self.entry_points.values())
            .filter(|(_, e)| reached.contains(e.site.as_str()))
            .copied()
            .collect();
        found.sort_by(|(_, a), (_, b)| a.identity.cmp(&b.identity));
        found
    }

    pub(crate) fn process(&self, entry: &'a EntryPoint) -> Vec<Step<'a>> {
        let mut descent = Descent {
            graph: self,
            steps: Vec::new(),
            ancestors: Vec::new(),
            expanded: HashSet::new(),
        };
        descent.enter(&entry.site, 0, Via::Entry, None);
        descent.steps
    }

    pub(crate) fn export_process(&self, entry: &'a EntryPoint) -> Process {
        let steps = self.process(entry).into_iter().map(|s| {
            let via = match s.via {
                Via::Entry => StepVia::Entry,
                Via::Call => StepVia::Call,
                Via::Link(_) => StepVia::Link,
            };
            let reason = match s.via {
                Via::Link(link) => Some(link.reason.clone()),
                _ => None,
            };
            ProcessStep::new(
                s.depth,
                self.workspace.repos[s.repo].identity.clone(),
                s.level,
                via,
                s.node.to_string(),
                reason,
                s.mark,
                s.candidates.iter().map(|c| c.to_string()).collect(),
                s.contract.map(String::from),
            )
        });
        let (identity, label) = (entry.identity.clone(), entry.label.clone());
        Process::new(identity, entry.kind, label, steps.collect())
    }
}

struct Descent<'g, 'a> {
    graph: &'g Graph<'a>,
    steps: Vec<Step<'a>>,
    ancestors: Vec<&'a str>,
    expanded: HashSet<&'a str>,
}

impl<'a> Descent<'_, 'a> {
    fn enter(&mut self, id: &'a str, depth: usize, via: Via<'a>, level: Option<Level>) {
        let graph = self.graph;
        let mut step = Step::new(depth, graph.repo(id), via, level, id);
        match () {
            _ if self.ancestors.contains(&id) => step = step.marked(Mark::Cycle),
            _ if self.expanded.contains(id) => step = step.marked(Mark::Seen),
            _ if depth >= WALK_DEPTH => step = step.marked(Mark::DepthLimit),
            _ => {}
        }
        let seen = step.mark.is_some();
        self.steps.push(step);
        if seen {
            return;
        }
        self.expanded.insert(id);
        self.ancestors.push(id);
        for edge in graph.edges(id) {
            self.follow(edge, depth + 1);
        }
        self.ancestors.pop();
    }

    fn follow(&mut self, edge: Edge<'a>, depth: usize) {
        match edge {
            Edge::Side {
                site,
                repo,
                mark,
                contract,
            } => {
                let step = Step::new(depth, repo, Via::Call, None, site);
                self.steps.push(step.marked(mark).about(contract));
            }
            Edge::Call { to, level } => self.enter(to, depth, Via::Call, level),
            Edge::Guess {
                at,
                repo,
                level,
                candidates,
            } => {
                let mut step = Step::new(depth, repo, Via::Call, level, at);
                step.candidates = candidates;
                self.steps.push(step.marked(Mark::Ambiguous));
            }
            Edge::Dead { at, repo, contract } => {
                let step = Step::new(depth, repo, Via::Call, None, at);
                self.steps.push(match contract {
                    Some(contract) => step.marked(Mark::NoProvider).about(contract),
                    None => step.marked(Mark::Unresolved),
                });
            }
            Edge::Link { to, link } => self.reach(to, depth, link),
        }
    }

    fn reach(&mut self, id: &'a str, depth: usize, link: &'a Link) {
        let level = Some(link.level);
        match self.graph.ends(id) {
            true => {
                let step = Step::new(depth, self.graph.repo(id), Via::Link(link), level, id);
                self.steps.push(step);
            }
            false => self.enter(id, depth, Via::Link(link), level),
        }
    }
}

impl<'a> Walk<'_, 'a> {
    fn process(&mut self, n: usize, entry: &'a EntryPoint) {
        self.push(0, Row::call(format!("process {}", entry.label), n, None));
        for step in self.graph.process(entry) {
            self.show(&step);
        }
    }

    fn place(&mut self, id: &str) -> String {
        let graph = self.graph;
        match (graph.calls.get(id), graph.symbols.get(id)) {
            (Some(&call), _) => self.site(call),
            (None, Some(&(n, s))) => {
                let at = self.files[n].at(&s.span.path, s.span.start);
                format!("{} {at}", graph.workspace.repos[n].identity)
            }
            (None, None) => self.node(id).1,
        }
    }

    fn show(&mut self, step: &Step<'a>) {
        let contract = step.contract.unwrap_or_default();
        let row = match step.mark {
            Some(Mark::Ambiguous) => {
                let sets = render::overload_sets(step.candidates.clone(), |c| c);
                let candidates = (sets.iter())
                    .map(|set| match set.as_slice() {
                        [one] => one.to_string(),
                        [first, ..] => {
                            format!(
                                "{} {}",
                                render::overload_name(first),
                                render::overloads(set.len(), false)
                            )
                        }
                        [] => unreachable!(),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let text = format!(
                    "{} {}{}: {candidates}",
                    self.place(step.node),
                    callee(step.node),
                    level_mark(step.level)
                );
                Row::call(text, step.repo, step.level)
            }
            Some(Mark::Unresolved) => {
                let text = format!("{} {}", self.place(step.node), unresolved(step.node));
                Row::call(text, step.repo, None)
            }
            Some(Mark::NoProvider) => {
                let text = format!("{} consumes {contract}, no provider", self.place(step.node));
                Row::call(text, step.repo, None)
            }
            Some(side @ (Mark::Produces | Mark::Consumes)) => {
                let text = format!(
                    "{} {} {}",
                    self.place(step.node),
                    side.verb(),
                    contract::shown(contract)
                );
                Row::call(text, step.repo, None)
            }
            seen => {
                let text = self.node(step.node).1;
                let mut row = match step.via {
                    Via::Entry => Row::call(text, step.repo, None),
                    Via::Call => Row::call(text + &level_mark(step.level), step.repo, step.level),
                    Via::Link(link) => {
                        Row::link(format!("{} {text}", arrow(link)), step.repo, link)
                    }
                };
                row.text += match seen {
                    Some(Mark::Cycle) => " (cycle)",
                    Some(Mark::DepthLimit) => " (depth limit)",
                    Some(_) => " (see above)",
                    None => "",
                };
                row
            }
        };
        self.push(step.depth, row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::decisions::Decisions;
    use crate::entry::EntryKind;
    use crate::index::Span;
    use crate::workspace::Repository;

    fn repository(names: &[String], calls: &[(String, String)]) -> (Workspace, [Export; 1]) {
        let id = |name: &str| format!("r::a.ts::{name}");
        let span = || {
            let mut span = Span::default();
            span.path = "a.ts".into();
            span
        };
        let export = Export {
            repository: "r".into(),
            symbols: (names.iter())
                .map(|name| {
                    let mut symbol = Symbol::default();
                    symbol.id = id(name);
                    symbol.span = span();
                    symbol
                })
                .collect(),
            calls: (calls.iter().enumerate())
                .map(|(n, (caller, callee))| {
                    let mut call = CallSite::default();
                    call.id = format!("{}@{n}", id(caller));
                    call.caller = id(caller);
                    call.target = Some(id(callee));
                    call.level = Some(Level::Exact);
                    call.span = span();
                    call
                })
                .collect(),
            ..Export::default()
        };
        let workspace = Workspace {
            repos: vec![Repository {
                root: "r".into(),
                identity: "r".into(),
                config: Config::default(),
                decisions: Decisions::default(),
                index: "".into(),
            }],
            missing: Vec::new(),
        };
        (workspace, [export])
    }

    #[test]
    fn a_chain_past_the_depth_limit_ends_at_it() {
        let f = |n: usize| format!("f{n}");
        let length = WALK_DEPTH + 50;
        let names: Vec<String> = (0..=length).map(f).collect();
        let calls: Vec<_> = (0..length).map(|n| (f(n), f(n + 1))).collect();
        let (workspace, exports) = repository(&names, &calls);
        let entry = EntryPoint {
            identity: "r::a.ts::f0".into(),
            kind: EntryKind::Export,
            label: "f0".into(),
            site: "r::a.ts::f0".into(),
        };
        let graph = Graph::new(&workspace, &exports, &[]);

        let steps = graph.process(&entry);

        assert_eq!(steps.len(), WALK_DEPTH + 1);
        let last = steps.last().unwrap();
        assert_eq!(last.depth, WALK_DEPTH);
        assert!(last.mark == Some(Mark::DepthLimit));
        assert!(steps[..WALK_DEPTH].iter().all(|s| s.mark.is_none()));
    }

    #[test]
    fn a_trace_follows_a_node_met_at_the_depth_limit_where_a_shorter_path_meets_it_again() {
        let g = |n: usize| format!("g{n}");
        let mut names: Vec<String> = (1..WALK_DEPTH).map(g).collect();
        names.extend(["f0", "x", "y"].map(String::from));
        let mut calls = vec![("f0".to_string(), g(1))];
        calls.extend((1..WALK_DEPTH - 1).map(|n| (g(n), g(n + 1))));
        calls.push((g(WALK_DEPTH - 1), "x".into()));
        calls.extend([("f0", "x"), ("x", "y")].map(|(a, b)| (a.to_string(), b.to_string())));
        let (workspace, exports) = repository(&names, &calls);
        let graph = Graph::new(&workspace, &exports, &[]);

        let budget = Some(usize::MAX / 8);
        let answer = graph.answer(Start::From("f0"), None, Direction::Down, budget, None);
        let answer = answer.unwrap();

        let limit = format!("{}r a.ts x (depth limit)\n", "  ".repeat(WALK_DEPTH));
        let tail = format!("{limit}  r a.ts x\n    r a.ts y\nchain: ");
        assert!(answer.contains(&tail), "{answer}");
    }

    #[test]
    fn a_trace_of_many_functions_in_one_file_grows_with_the_functions_reached() {
        const WIDTH: usize = 80;
        let dir = std::env::temp_dir().join(format!("meada-trace-745-{}", std::process::id()));
        let tree = |n: usize| {
            let f = |i: usize| format!("f{i}");
            let names: Vec<String> = (0..n).map(f).collect();
            let edges: Vec<(usize, usize)> = (0..n)
                .flat_map(|i| (3 * i + 1..=3 * i + 3).map(move |j| (i, j)))
                .filter(|&(_, j)| j < n)
                .collect();
            let calls: Vec<_> = edges.iter().map(|&(i, j)| (f(i), f(j))).collect();
            let (mut workspace, [mut export]) = repository(&names, &calls);
            let root = dir.join(n.to_string());
            std::fs::create_dir_all(&root).unwrap();
            let source: String = (0..n)
                .map(|i| format!("{:<1$}\n", format!("function f{i}() {{}}"), WIDTH - 1))
                .collect();
            std::fs::write(root.join("a.ts"), source).unwrap();
            workspace.repos[0].root = root;
            let line = |i: usize| ((i * WIDTH) as i64, (i * WIDTH + WIDTH - 2) as i64);
            for (i, symbol) in export.symbols.iter_mut().enumerate() {
                (symbol.span.start, symbol.span.end) = line(i);
            }
            for (call, &(i, _)) in export.calls.iter_mut().zip(&edges) {
                (call.span.start, call.span.end) = line(i);
            }
            (workspace, [export])
        };
        let (small, large) = (tree(500), tree(4000));
        let [small, large] = [&small, &large].map(|(w, e)| Graph::new(w, e, &[]));
        let run = |graph: &Graph| {
            let started = std::time::Instant::now();
            let answer = graph.answer(Start::From("f0"), None, Direction::Down, None, None);
            let answer = answer.unwrap();
            assert!(answer.contains("a.ts:"), "{answer}");
            started.elapsed()
        };
        let (mut at_small, mut at_large) = (std::time::Duration::MAX, std::time::Duration::MAX);
        for _ in 0..5 {
            at_small = at_small.min(run(&small));
            at_large = at_large.min(run(&large));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            at_large < at_small * 24,
            "{at_small:?} for 500 functions, {at_large:?} for 4,000"
        );
    }
}
