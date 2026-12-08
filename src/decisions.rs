use std::cell::OnceCell;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::Result;
use crate::config;
use crate::contract::{self, Level, Link};
use crate::index::{Consumer, Export};
use crate::items::{self, Candidate, OpenItem};
use crate::msg::Msg;
use crate::workspace::{Missing, Workspace};

mod continuity;
pub(crate) use continuity::{Witnesses, associations, digest, grouped};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum LegacyCaller {
    Collision,
    Inconclusive,
}

const FILE: &str = "meada.decisions.toml";

#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct Decisions {
    #[serde(default, rename = "decision")]
    pub items: Vec<Decision>,
    #[serde(
        default,
        rename = "move",
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "read_moves"
    )]
    pub moves: Vec<ProviderMove>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderMove {
    pub target: String,
    pub from: String,
    pub to: String,
}

fn handler_site(target: &str, site: &str) -> bool {
    let Some((repo, contract)) = target.split_once("::") else {
        return false;
    };
    contract
        .strip_prefix("http::")
        .and_then(|c| c.split_once("::"))
        .is_some_and(|(method, path)| !method.is_empty() && path.starts_with('/'))
        && site_repository(site) == Some(repo)
}

fn site_repository(site: &str) -> Option<&str> {
    let (repo, rest) = site.split_once("::")?;
    let (path, name) = rest.split_once("::")?;
    (!repo.is_empty()
        && !name.is_empty()
        && !site.contains('\0')
        && path.split('/').all(|p| !matches!(p, "" | "." | "..")))
    .then_some(repo)
}

fn read_moves<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Vec<ProviderMove>, D::Error> {
    let moves = Vec::<ProviderMove>::deserialize(input)?;
    for m in &moves {
        for (key, site) in [("from", &m.from), ("to", &m.to)] {
            if !handler_site(&m.target, site) {
                return Err(serde::de::Error::custom(format!(
                    "invalid `{key}` for move target"
                )));
            }
        }
    }
    Ok(moves)
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Association {
    pub site: String,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Witness {
    Expression {
        scope: String,
        callee: String,
        expression: String,
        group: String,
        matches: usize,
    },
    Declaration {
        scope: String,
        binding: String,
    },
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(try_from = "Raw")]
pub struct Decision {
    pub kind: Kind,
    /// The call site of the item, as `meada export` names it.
    pub call: String,
    /// `<provider repository identity>::<contract identifier>`, such as
    /// `github.com/acme/api::http::GET::/users/{}`.
    pub target: String,
    /// `human` or a model id.
    pub by: String,
    /// The probability a model stated; never set for `human`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub witness: Option<Witness>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Association>,
}

pub use meada_core::export::DecisionKind as Kind;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    kind: Kind,
    call: String,
    target: String,
    by: String,
    p: Option<f64>,
    site: Option<String>,
    document: Option<String>,
    witness: Option<Witness>,
    #[serde(default)]
    evidence: Vec<Association>,
}

impl TryFrom<Raw> for Decision {
    type Error = String;

    fn try_from(raw: Raw) -> std::result::Result<Self, String> {
        match (raw.by == "human", raw.p) {
            (true, Some(_)) => return Err(Msg::DecisionPHuman.text()),
            (false, None) => return Err(Msg::DecisionPMissing.text()),
            (false, Some(p)) if !probability(p) => return Err(Msg::DecisionPRange.text()),
            _ => {}
        }
        if raw
            .site
            .as_ref()
            .is_some_and(|s| !handler_site(&raw.target, s))
        {
            return Err("invalid site for decision target".into());
        }
        if let Some(doc) = &raw.document {
            let operation = doc.splitn(3, "::").nth(2);
            let target = raw.target.split_once("::").map(|(_, target)| target);
            if raw.site.is_some()
                || !handler_site(&raw.target, doc)
                || !operation.zip(target).is_some_and(|(label, target)| {
                    crate::document::Route::matches_label(label, target)
                })
                || raw.witness.is_none()
                || raw.evidence.is_empty()
                || raw.evidence.iter().any(|e| e.site != *doc)
            {
                return Err("invalid documented operation for decision target".into());
            }
        }
        let valid_hash = |s: &str| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        if raw
            .evidence
            .iter()
            .any(|e| !valid_hash(&e.source) || site_repository(&e.site).is_none())
        {
            return Err("invalid evidence site or source".into());
        }
        if let Some(witness) = &raw.witness {
            let valid = match witness {
                Witness::Declaration { scope, binding } => !scope.is_empty() && valid_hash(binding),
                Witness::Expression {
                    scope,
                    callee,
                    expression,
                    group,
                    matches,
                } => {
                    !scope.is_empty()
                        && !callee.is_empty()
                        && *matches > 0
                        && valid_hash(expression)
                        && valid_hash(group)
                }
            };
            if !valid || raw.site.is_none() && raw.document.is_none() {
                return Err("invalid caller witness".into());
            }
        }
        Ok(Self {
            site: raw.site,
            document: raw.document,
            witness: raw.witness,
            evidence: raw.evidence,
            kind: raw.kind,
            call: raw.call,
            target: raw.target,
            by: raw.by,
            p: raw.p,
        })
    }
}

pub(crate) fn probability(p: f64) -> bool {
    (0.0..=1.0).contains(&p)
}

pub fn load(root: &Path) -> Result<Decisions> {
    load_up_to(root, None)
}

pub(crate) fn load_up_to(root: &Path, max: Option<u64>) -> Result<Decisions> {
    let decisions: Decisions = config::read_own_up_to(root, FILE, max)?.unwrap_or_default();
    let mut seen = HashSet::new();
    let Some(repeat) = decisions.items.iter().find(|d| !seen.insert(&d.call)) else {
        return Ok(decisions);
    };
    let file = root.join(FILE);
    let line = (config::text(&file, max)?.unwrap_or_default())
        .lines()
        .enumerate()
        .filter(|(_, l)| l.starts_with("call") && l.contains(&format!("\"{}\"", repeat.call)))
        .nth(1)
        .map_or(1, |(n, _)| n + 1);
    Err(format!(
        "{}:{line}: {}",
        file.display(),
        Msg::CallRepeated(&repeat.call).text()
    )
    .into())
}

pub(crate) fn canonical(root: &Path, new: Vec<Decision>) -> Result<String> {
    let mut all = load(root)?;
    let replaced = if new.iter().any(|picked| picked.selected().is_some()) {
        crate::engine::Engine::open(root)?.validate_picks(&new)?
    } else {
        Default::default()
    };
    for picked in &new {
        if picked.selected().is_some() && picked.witness.is_none() {
            return Err(format!("{}: caller evidence unavailable", picked.call).into());
        }
    }
    all.items
        .retain(|d| !replaced.contains(&d.call) && new.iter().all(|n| n.call != d.call));
    all.items.extend(new);
    render(all)
}

pub(crate) fn pruned(root: &Path, stale: &[Stale]) -> Result<Option<(String, usize)>> {
    let mut all = load(root)?;
    let before = all.items.len();
    for s in stale {
        if matches!(
            s.cause,
            Cause::WrongKind | Cause::UnknownRepository | Cause::NoCandidates
        ) {
            continue;
        }
        all.items
            .retain(|d| d.call != s.call || d.target != s.target);
    }
    let removed = before - all.items.len();
    Ok(if removed == 0 {
        None
    } else {
        Some((render(all)?, removed))
    })
}

pub(crate) fn render(mut all: Decisions) -> Result<String> {
    all.moves.sort();
    all.moves.dedup();
    all.items.sort_by(|a, b| a.call.cmp(&b.call));
    Ok(toml::to_string(&all)?)
}

pub(crate) fn writable(root: &Path) -> Result<()> {
    let file = root.join(FILE);
    match config::unlinked(&file) {
        Ok(None) => Err(format!("{}: {}", file.display(), Msg::DecisionsLinked.text()).into()),
        _ => Ok(()),
    }
}

struct Staged(PathBuf);

impl Staged {
    fn new(root: &Path) -> Result<(Self, File)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!("{FILE}.tmp.{}.{sequence}", std::process::id()));
            match File::create_new(&path) {
                Ok(file) => return Ok((Self(path), file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(at_path(&path, error)),
            }
        }
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(crate) fn at_path(path: &Path, error: io::Error) -> Box<dyn std::error::Error> {
    format!("{}: {error}", path.display()).into()
}

pub(crate) fn check_destination(root: &Path) -> Result<()> {
    writable(root)?;
    let (staged, file) = Staged::new(root)?;
    drop(file);
    drop(staged);
    Ok(())
}

pub(crate) fn locked<T>(root: &Path, update: impl FnOnce() -> Result<T>) -> Result<T> {
    let path = root.join(".meada/decisions.lock");
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| at_path(&path, error))?;
    lock.lock().map_err(|error| at_path(&path, error))?;
    writable(root)?;
    update()
}

pub(crate) fn record(root: &Path, new: Vec<Decision>) -> Result<()> {
    locked(root, || save(root, &canonical(root, new)?))
}

pub(crate) fn save(root: &Path, text: &str) -> Result<()> {
    let destination = root.join(FILE);
    let (staged, mut file) = Staged::new(root)?;
    file.write_all(text.as_bytes())
        .map_err(|error| at_path(&staged.0, error))?;
    file.sync_all().map_err(|error| at_path(&staged.0, error))?;
    drop(file);
    writable(root)?;
    fs::rename(&staged.0, &destination).map_err(|error| at_path(&destination, error))
}

impl Decision {
    pub(crate) fn selected(&self) -> Option<&String> {
        self.site.as_ref().or(self.document.as_ref())
    }

    pub(crate) fn human(item: &OpenItem, candidate: &Candidate) -> Self {
        Self {
            kind: item.decision_kind(),
            call: item.id.clone(),
            target: Self::target(candidate),
            site: candidate.handler().map(str::to_owned),
            document: candidate.document().map(str::to_owned),
            witness: item.witness.clone(),
            evidence: if candidate.document().is_some() {
                candidate.document_evidence.clone()
            } else {
                item.evidence.clone()
            },
            by: "human".into(),
            p: None,
        }
    }

    pub(crate) fn target(candidate: &Candidate) -> String {
        format!("{}::{}", candidate.repository, candidate.contract)
    }

    pub(crate) fn reason(&self) -> String {
        let reason = match self.p {
            Some(p) => format!("decided by {} (p={p:.2})", self.by),
            None => format!("decided by {}", self.by),
        };
        if self.document.is_some() {
            format!("{reason} (documented HTTP contract)")
        } else {
            reason
        }
    }

    fn link(&self, provider: &str, contract: &str) -> Link {
        let marks = vec![mark(&self.by, &self.call)];
        let ends = contract::Ends::default();
        let mut link = Link::read(
            self.call.clone(),
            provider.into(),
            contract.into(),
            marks,
            ends,
            self.reason(),
        );
        (link.by, link.p) = (Some(self.by.clone()), self.p);
        link.document.clone_from(&self.document);
        link
    }
}

pub use meada_core::export::{Cause, Stale};

/// The mark of a saved decision on the link it chose: `person` for a person's, `model` for a
/// model's, with who decided. `at` is the call it answers.
pub(crate) fn mark(by: &str, at: &str) -> contract::Reading {
    let pair = match chooser(by) {
        contract::Chosen::Person => contract::Pair::DecisionPerson,
        contract::Chosen::Model => contract::Pair::DecisionModel,
    };
    pair.read(by, at)
}

/// Who chose, as a saved decision's `by` says it.
pub(crate) fn chooser(by: &str) -> contract::Chosen {
    match by {
        "human" => contract::Chosen::Person,
        _ => contract::Chosen::Model,
    }
}

/// A decision whose target repository is a peer the workspace names and cannot find.
#[derive(Debug)]
pub struct Waiting {
    pub call: String,
    pub target: String,
    /// The identity of the missing peer.
    pub peer: String,
}

/// What the decisions of one repository come to, once evaluated against the current index.
#[derive(Debug)]
pub struct Evaluation {
    pub repository: String,
    /// In file order.
    pub stale: Vec<Stale>,
    /// In file order.
    pub waiting: Vec<Waiting>,
}

impl Evaluation {
    /// One line per stale decision, then one per waiting decision, as `status` and
    /// `meada decide --list` print them.
    pub fn lines(&self) -> impl Iterator<Item = String> {
        let stale = self.stale.iter().map(|s| {
            let (call, target, cause) = (&s.call, &s.target, s.cause);
            Msg::StaleDecision {
                call,
                target,
                cause,
                expected_kind: s.expected_kind,
            }
            .text()
        });
        let waiting = self.waiting.iter().map(|w| {
            let (call, target, peer) = (&w.call, &w.target, &w.peer);
            Msg::WaitingDecision { call, target, peer }.text()
        });
        stale.chain(waiting)
    }
}

enum Fate {
    Applies(String, String),
    Confirm,
    Stale(Cause),
    WrongKind(Kind),
    Waiting(String),
}

fn evaluate(
    d: &Decision,
    export: &Export,
    exports: &[Export],
    core: &[Link],
    missing: &[Missing],
    owned: &dyn Fn(&Consumer) -> bool,
) -> Fate {
    let at = |l: &&Link| l.item_site() == d.call && contract::consumer_item(l, exports);
    if !(export.calls.iter().any(|c| c.id == d.call)
        || export.consumers.iter().any(|c| c.item_site() == d.call))
    {
        return Fate::Stale(Cause::CallGone);
    }
    let target = d.target.split_once("::");
    if let Some(peer) = target.and_then(|(identity, _)| missing.iter().find(|m| m.repo == identity))
    {
        return Fate::Waiting(peer.repo.clone());
    }
    let consumer =
        (export.consumers.iter()).find(|c| c.item_site() == d.call && c.contract.is_none());
    let own_kind = match (core.iter().any(|l| at(&l)), consumer.is_some()) {
        (true, true) => d.kind,
        (true, false) => Kind::AmbiguousLink,
        (false, true) => Kind::DynamicUrl,
        (false, false) => return Fate::Stale(Cause::ItemNotOpen),
    };
    if own_kind != d.kind {
        return Fate::WrongKind(own_kind);
    }
    let Some((identity, contract)) = target else {
        return Fate::Stale(Cause::UnknownRepository);
    };
    let Some(repository) = exports.iter().find(|e| e.repository == identity) else {
        return Fate::Stale(Cause::UnknownRepository);
    };
    let served: Vec<_> = repository
        .providers
        .iter()
        .filter(|p| p.contract == contract)
        .collect();
    if served.is_empty() {
        return Fate::Stale(Cause::TargetGone);
    }
    // A legacy target can select a documented contract without identifying a code handler.
    let legacy_site = |site: &str| {
        contract::eligible_site(contract, exports, site) || repository.document_of(site).is_some()
    };
    match d.kind {
        Kind::DynamicUrl => {
            let consumer = consumer.expect("a dynamic URL has an unresolved consumer");
            let fits = |provider| items::fits(consumer, provider);
            let eligible: std::collections::BTreeSet<_> = served
                .iter()
                .copied()
                .filter(|p| fits(p) && legacy_site(&p.site))
                .map(|p| &p.site)
                .collect();
            if let Some(site) = eligible.first() {
                if owned(consumer) {
                    return Fate::Stale(Cause::NoCandidates);
                }
                if eligible.len() > 1 && contract::site_choices(contract) {
                    return Fate::Confirm;
                }
                return Fate::Applies((*site).clone(), contract.into());
            }
            let any_fit = exports.iter().flat_map(|e| &e.providers).any(fits);
            if any_fit && !owned(consumer) {
                Fate::Stale(Cause::NotCandidate)
            } else {
                Fate::Stale(Cause::NoCandidates)
            }
        }
        Kind::AmbiguousLink => {
            let mut fitting = core.iter().filter(at).filter(|l| {
                legacy_site(&l.provider)
                    && served
                        .iter()
                        .any(|p| contract::link_candidate(p, l, exports))
            });
            let Some(first) = fitting.next() else {
                return Fate::Stale(Cause::NotCandidate);
            };
            if contract::site_choices(contract) && fitting.any(|l| l.provider != first.provider) {
                return Fate::Confirm;
            }
            Fate::Applies(first.provider.clone(), first.contract.clone())
        }
    }
}

fn evaluate_document(
    d: &Decision,
    repo: &crate::workspace::Repository,
    export: &Export,
    exports: &[Export],
    missing: &[Missing],
    owned: &dyn Fn(&Consumer) -> bool,
) -> Fate {
    let operation = d.document.as_deref().expect("documentary decision");
    let (identity, target) = d
        .target
        .split_once("::")
        .expect("validated documentary target");
    if missing.iter().any(|m| m.repo == identity) {
        return Fate::Waiting(identity.into());
    }
    let Some(provider) = exports.iter().find(|e| e.repository == identity) else {
        return Fate::Confirm;
    };
    let Some(c) = export
        .consumers
        .iter()
        .find(|c| c.item_site() == d.call && (d.kind == Kind::DynamicUrl) == c.contract.is_none())
    else {
        return Fate::Confirm;
    };
    if c.contract.is_none() && owned(c) {
        return Fate::Confirm;
    }
    let choices = crate::http::documents::choices(c, repo, export, provider, target);
    if choices.get(operation) == Some(&d.evidence) {
        return Fate::Applies(
            operation.into(),
            c.contract.as_deref().unwrap_or(target).into(),
        );
    }
    Fate::Confirm
}

fn evaluate_site(
    d: &Decision,
    repo: &crate::workspace::Repository,
    export: &Export,
    exports: &[Export],
    core: &[Link],
    missing: &[Missing],
    owned: &dyn Fn(&Consumer) -> bool,
) -> Fate {
    let Some((identity, contract)) = d.target.split_once("::") else {
        return Fate::Stale(Cause::UnknownRepository);
    };
    if missing.iter().any(|p| p.repo == identity) {
        return Fate::Waiting(identity.into());
    }
    let Some(provider) = exports.iter().find(|e| e.repository == identity) else {
        return Fate::Stale(Cause::UnknownRepository);
    };
    let Some(c) = export.consumers.iter().find(|c| {
        c.item_site() == d.call && ((d.kind == Kind::DynamicUrl) == c.contract.is_none())
    }) else {
        return if export.consumers.iter().any(|c| c.item_site() == d.call) {
            Fate::Confirm
        } else {
            Fate::Stale(Cause::CallGone)
        };
    };
    if c.contract.is_none() && owned(c) {
        return Fate::Stale(Cause::NoCandidates);
    }
    let candidates = continuity::eligible(c, core, exports);
    if candidates.is_empty() {
        return Fate::Stale(Cause::NoCandidates);
    }
    let original = d.site.as_deref().expect("site-bound decision");
    let mut site = original;
    let mut visited = HashSet::new();
    while !provider.providers.iter().any(|p| p.site == site) {
        if provider.symbols.iter().any(|s| s.id == site) {
            return Fate::Confirm;
        }
        if !visited.insert(site) {
            return Fate::Confirm;
        }
        let successors: std::collections::BTreeSet<_> = repo
            .decisions
            .moves
            .iter()
            .filter(|m| m.target == d.target && m.from == site)
            .map(|m| m.to.as_str())
            .collect();
        if successors.len() != 1 {
            return Fate::Confirm;
        }
        site = successors.into_iter().next().unwrap();
    }
    if repo
        .decisions
        .moves
        .iter()
        .any(|m| m.target == d.target && m.from == site)
        || !candidates
            .iter()
            .any(|(e, p)| e.repository == identity && p.contract == contract && p.site == site)
    {
        return Fate::Confirm;
    }
    if !d.evidence.is_empty() {
        let mut saved = d.evidence.clone();
        for a in &mut saved {
            if a.site == original {
                a.site = site.into();
            }
        }
        saved.sort();
        saved.dedup();
        if saved != associations(c, core, exports, repo) {
            return Fate::Confirm;
        }
    }
    Fate::Applies(
        site.into(),
        core.iter()
            .find(|l| {
                l.item_site() == d.call && l.provider == site && continuity::grouped(exports, l)
            })
            .map(|l| l.contract.as_str())
            .or(c.contract.as_deref())
            .unwrap_or(contract)
            .into(),
    )
}

pub(crate) fn replay(
    links: Vec<Link>,
    workspace: &Workspace,
    exports: &[Export],
    include: impl Fn(&Decision) -> bool,
) -> (Vec<Link>, Vec<Evaluation>, Vec<Link>) {
    replay_repositories(
        links,
        &workspace.repos,
        &workspace.missing,
        exports,
        include,
    )
}

/// `links` with each decision that applies marked on the link it chose, the evaluations, and
/// the links a person's decision took out, each as it was, with `by`. A model's takes none out.
pub(crate) fn replay_repositories(
    mut links: Vec<Link>,
    repositories: &[crate::workspace::Repository],
    missing: &[Missing],
    exports: &[Export],
    include: impl Fn(&Decision) -> bool,
) -> (Vec<Link>, Vec<Evaluation>, Vec<Link>) {
    let mut evaluations = Vec::new();
    let mut applied = Vec::new();
    let causes = OnceCell::new();
    let document_conflicts = OnceCell::new();
    let owned = |consumer: &Consumer| {
        causes
            .get_or_init(|| items::causes(exports))
            .contains_key(&consumer.site)
    };
    for (repo, export) in repositories.iter().zip(exports) {
        let mut evaluation = Evaluation {
            repository: repo.identity.clone(),
            stale: Vec::new(),
            waiting: Vec::new(),
        };
        let mut files = crate::render::Files::new(&repo.root);
        let witnesses = Witnesses::new(export, false, &mut files);
        let destinations: Vec<_> = repo
            .decisions
            .items
            .iter()
            .map(|saved| {
                let witness = witnesses.current(saved);
                let id = witness
                    .as_ref()
                    .map_or_else(|| export.decision_call(saved), |(id, _)| id.as_str());
                (saved, id.to_owned(), witness.is_some())
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        let collisions: std::collections::HashSet<_> = destinations
            .iter()
            .filter_map(|(_, id, _)| (!seen.insert(id.as_str())).then_some(id.as_str()))
            .collect();
        for (saved, id, witnessed) in &destinations {
            if !include(saved) {
                continue;
            }
            let mut d = (*saved).clone();
            d.call.clone_from(id);
            let fate = if collisions.contains(d.call.as_str())
                || export.legacy.get(&saved.call) == Some(&LegacyCaller::Collision)
            {
                Fate::Confirm
            } else if d.document.is_some() {
                if *witnessed {
                    evaluate_document(&d, repo, export, exports, missing, &owned)
                } else {
                    Fate::Confirm
                }
            } else if d.site.is_some() {
                if d.witness.is_none()
                    || d.evidence.is_empty()
                    || !*witnessed && export.consumers.iter().any(|c| c.item_site() == d.call)
                {
                    Fate::Confirm
                } else {
                    evaluate_site(&d, repo, export, exports, &links, missing, &owned)
                }
            } else {
                let fate = evaluate(&d, export, exports, &links, missing, &owned);
                if let Fate::Applies(site, used) = &fate
                    && let Some((id, target)) = d.target.split_once("::")
                    && let Some(provider) = exports.iter().find(|e| e.repository == id)
                    && provider.document_of(site).is_some()
                    && contract::site_choices(target)
                    && let Some(c) = export.consumers.iter().find(|c| c.item_site() == d.call)
                {
                    let choices =
                        crate::http::documents::choices(c, repo, export, provider, target);
                    let mut operations = choices.keys();
                    match (operations.next(), operations.next()) {
                        (Some(&only), None) => Fate::Applies(only.into(), used.clone()),
                        _ => Fate::Confirm,
                    }
                } else if d.kind == Kind::AmbiguousLink
                    && matches!(fate, Fate::Stale(Cause::ItemNotOpen | Cause::NotCandidate))
                    && let Some((_, target)) = d.target.split_once("::")
                    && contract::site_choices(target)
                    && let Some(choices) = document_conflicts
                        .get_or_init(|| {
                            crate::http::documents::conflicts(
                                repositories,
                                exports,
                                &links,
                                &crate::items::retained(repositories, exports),
                            )
                        })
                        .get(&d.call)
                    && let Some(c) = export.consumers.iter().find(|c| c.item_site() == d.call)
                    && let Some(used) = &c.contract
                {
                    let mut eligible = choices.iter().filter(|op| Decision::target(op) == d.target);
                    match (eligible.next(), eligible.next()) {
                        (Some(one), None) => Fate::Applies(one.site.clone(), used.clone()),
                        (Some(_), Some(_)) => Fate::Confirm,
                        _ => fate,
                    }
                } else {
                    fate
                }
            };
            let (call, target) = (saved.call.clone(), saved.target.clone());
            match fate {
                Fate::Applies(provider, contract) => applied.push((d, provider, contract)),
                Fate::Confirm => {}
                Fate::Stale(cause) => evaluation.stale.push(Stale::new(call, target, cause)),
                Fate::WrongKind(kind) => {
                    let mut stale = Stale::new(call, target, Cause::WrongKind);
                    stale.expected_kind = Some(kind);
                    evaluation.stale.push(stale);
                }
                Fate::Waiting(peer) => evaluation.waiting.push(Waiting { call, target, peer }),
            }
        }
        evaluations.push(evaluation);
    }
    let mut excluded = Vec::new();
    for (d, provider, contract) in applied {
        let source = links
            .iter()
            .find(|l| l.item_site() == d.call && (d.selected().is_none() || l.contract == contract))
            .map(|l| (l.consumer.clone(), l.root.clone()));
        // One step can publish several names a runner's pattern meets: their links share call,
        // provider and contract, and the target says which was chosen.
        let name = d.target.split_once("::").map_or("", |(_, name)| name);
        let counted = (links.iter().enumerate())
            .filter(|(_, l)| {
                l.item_site() == d.call && l.provider == provider && l.contract == contract
            })
            .min_by_key(|(_, l)| !contract::reached_by(l, name))
            .map(|(at, _)| at)
            .map(|at| links.remove(at));
        if d.by == "human" {
            links.retain(|l| {
                let out = l.item_site() == d.call
                    && if contract::site_choices(&contract) {
                        l.contract == contract || continuity::grouped(exports, l)
                    } else {
                        l.level == Level::Ambiguous
                    };
                if out {
                    let mut record = l.clone();
                    record.by = Some(d.by.clone());
                    excluded.push(record);
                }
                !out
            });
        }
        let mut decided = d.link(&provider, &contract);
        if d.selected().is_none()
            && contract::site_choices(&contract)
            && exports.iter().any(|e| e.document_of(&provider).is_some())
        {
            decided.document = Some(provider);
        }
        if let Some(mut kept) = counted {
            // The link the count found stays, with its marks, and gains the decision's.
            (kept.reason, kept.by, kept.p) = (decided.reason, decided.by, decided.p);
            kept.document = decided.document;
            let ends = contract::ends(&kept, exports).0;
            kept.decide(mark(&d.by, &d.call), ends);
            decided = kept;
        } else if let Some((consumer, root)) = source {
            decided.consumer = consumer;
            decided.root = root;
        }
        links.push(decided);
    }
    let order = |a: &Link, b: &Link| (&a.consumer, &a.provider).cmp(&(&b.consumer, &b.provider));
    links.sort_by(order);
    excluded.sort_by(order);
    (links, evaluations, excluded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{Gateway, Provider};
    use std::cell::Cell;

    #[test]
    fn the_reader_round_trips_conflicting_moves_and_the_original_author() {
        let text = r#"[[decision]]
kind = "ambiguous-link"
call = "local/client::client.ts::main::fetch#0"
target = "local/api::http::GET::/orders"
by = "test-model"
p = 0.91
site = "local/api::a.ts::list"

[[move]]
target = "local/api::http::GET::/orders"
from = "local/api::a.ts::list"
to = "local/api::b.ts::list"

[[move]]
target = "local/api::http::GET::/orders"
from = "local/api::a.ts::list"
to = "local/api::c.ts::list"
"#;
        let parsed: Decisions = toml::from_str(text).unwrap();
        let saved = toml::to_string(&parsed).unwrap();
        assert_eq!(
            toml::from_str::<toml::Value>(text).unwrap(),
            toml::from_str(&saved).unwrap()
        );
    }

    #[test]
    fn a_decision_uses_the_first_fitting_site_and_only_reads_causes_when_needed() {
        let call = "example.com/shop::web.ts::load::fetch#0";
        let contract = "http::GET::/orders/{}";
        let shop = Export {
            repository: "example.com/shop".into(),
            consumers: vec![Consumer {
                site: call.into(),
                contract: None,
                via: None,
                shape: None,
                method: Some("GET".into()),
                identity: None,
                fragments: vec!["/shop/orders/".into()],
                lead: None,
                hops: Vec::new(),
                root: None,
                client: None,
                marks: Vec::new(),
            }],
            ..Export::default()
        };
        let api = Export {
            repository: "example.com/api".into(),
            providers: vec![
                Provider {
                    contract: contract.into(),
                    site: "example.com/api::a/route.ts::GET".into(),
                    ..Provider::default()
                },
                Provider {
                    contract: contract.into(),
                    site: "example.com/api::b/route.ts::GET".into(),
                    gateways: vec![Gateway {
                        path: "/shop/orders/{}".into(),
                        reason: "gateway prefix /shop".into(),
                        origin: crate::contract::Pair::ServeGatewayLiteral,
                        at: "meada.toml#serve".into(),
                    }],
                    ..Provider::default()
                },
            ],
            ..Export::default()
        };
        let exports = [shop, api];
        let mut picked = Decision {
            kind: Kind::DynamicUrl,
            call: call.into(),
            target: "example.com/api::http::GET::/missing".into(),
            site: None,
            document: None,
            witness: None,
            evidence: Vec::new(),
            by: "human".into(),
            p: None,
        };
        let reads = Cell::new(0);
        let owned = |_: &Consumer| {
            reads.set(reads.get() + 1);
            false
        };
        assert!(matches!(
            evaluate(&picked, &exports[0], &exports, &[], &[], &owned),
            Fate::Stale(Cause::TargetGone)
        ));
        assert_eq!(reads.get(), 0);
        picked.target = format!("example.com/api::{contract}");
        let result = evaluate(&picked, &exports[0], &exports, &[], &[], &owned);
        assert!(
            matches!(result, Fate::Applies(site, _) if site == "example.com/api::b/route.ts::GET")
        );
        assert_eq!(reads.get(), 1);
    }
}
