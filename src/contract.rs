//! The contract-kind interface: each kind turns pack output, or what `meada.toml` declares,
//! into provider and consumer contracts and matches them into links (ADR 0005). The kinds are
//! HTTP (`http::`), resources (`resource::`, spec #19), channels (`channel::`, spec #20) and
//! packages (`package::`, spec #22); later kinds plug in behind the same trait.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use crate::alert::Alert;
use crate::channel::Channel;
use crate::ci::Ci;
use crate::entry::EntryKind;
use crate::http::Http;
use crate::image::Image;
use crate::index::{Consumer, Export, Indexed, Provider};
use crate::package::Packages;
use crate::resolve::Code;
use crate::resource::Resource;
use crate::shape::Shape;
use crate::workspace::Repository;

pub use meada_core::export::{Level, Link};

pub(crate) mod azure;
pub(crate) mod gcp;
mod receiver;
pub(crate) mod sdk;
pub use receiver::{EnvironmentScope, EnvironmentValue, ReceiverIdentity};

/// A kind's additional, already-routed use of infrastructure, kept only for this query.
pub struct ProvisionUse {
    pub site: String,
    pub contract: String,
    pub level: Level,
    pub reason: String,
}

/// A contract the repository holds, before the index gives its site an identity.
pub struct Found {
    pub role: Role,
    pub site: Site,
    /// The contract identifier; `None` for a consumer Meada could not resolve.
    pub contract: Option<String>,
    /// How a consumer names the provider's repository, such as `host:api.example.com`; for a
    /// binding or a publish, the exchange.
    pub via: Option<String>,
    /// For an unresolved consumer, the method it calls with when Meada could read it; for a
    /// binding, the pattern; for a publish, the routing key.
    pub method: Option<String>,
    /// For an unresolved consumer, the literal fragments of its URL path Meada could
    /// evaluate, in order.
    pub fragments: Vec<String>,
    /// The shape the code gives the side (spec #23): for an HTTP consumer, the fields it reads
    /// from the parsed response.
    pub shape: Option<Shape>,
    /// Kind-owned name evidence, stored internally for scoped workload resolution.
    pub identity: Option<ReceiverIdentity>,
    /// For an unresolved consumer whose URL starts with a part Meada could not read, why, and
    /// the known part after it (#801).
    pub lead: Option<Lead>,
    /// The level this side's links are capped at, from where its name came
    /// (`environment_cap`); `None` for no cap but its `via`'s.
    pub cap: Option<Level>,
    /// The declared `call` of the Client declaration that made the side (`[[channel_client]]`).
    pub client: Option<String>,
}

/// What an unresolved consumer's URL starts with that Meada could not read, and the known part
/// appended to it (#801): its candidates are the routes whose path ends with that part.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Lead {
    pub limit: crate::lang::Limit,
    /// The known part, a path as a route's is written (`normalize_path`).
    pub path: String,
}

/// Which side of a contract a site holds.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Provider,
    Consumer,
    /// Neither side: a RabbitMQ binding of a queue (`contract`) to an exchange (`via`) by a
    /// pattern (`method`), which routes a publish to the queue (spec #20).
    Binding,
    /// A RabbitMQ publish to the named exchange `via` with the routing key `method`, no
    /// `contract`: it holds no channel of its own and produces to the queues the bindings
    /// route it to (spec #20).
    Publish,
    /// Neither side: a call through a binding imported from a bare specifier (`via`), naming
    /// `method` of it (`greet`, `default`, `Client.create`), no `contract`. Stored, never
    /// exported; at query time, one that resolves into a package of the workspace becomes a
    /// consumer of that package (spec #22).
    Import,
    /// Neither side: the shape a package's index keeps for a name a file exports (issue #175),
    /// the module-level constant or type `method` of the file, read for the view `via` names
    /// (`shape::Want`). Stored, never exported; at query time it fills the parts of the shapes
    /// that import the name.
    Shape,
    /// Neither side: a Backstage backend plugin or module whose `pluginId` Meada cannot read
    /// (#615, #813), at its `createBackendPlugin` or `createBackendModule` call, no `contract`:
    /// its routers stay at the root. Stored, never
    /// exported; `meada status` reports it.
    Unmounted,
    /// Neither side: a Backstage `$include` Meada did not follow (#689), no `contract`: the
    /// including config file in `via`, the reason in `method` and the include as written in
    /// `fragments`, at the first file of the TS and JavaScript group (it has no code site of its
    /// own). Stored, never exported; `meada status` reports it.
    Unfollowed,
}

impl Role {
    /// Every role, in declaration order: the stored format's golden lists their names.
    #[cfg(test)]
    pub const ALL: [Role; 8] = [
        Role::Provider,
        Role::Consumer,
        Role::Binding,
        Role::Publish,
        Role::Import,
        Role::Shape,
        Role::Unmounted,
        Role::Unfollowed,
    ];

    /// The name the index stores.
    pub fn name(self) -> &'static str {
        match self {
            Role::Provider => "provider",
            Role::Consumer => "consumer",
            Role::Binding => "binding",
            Role::Publish => "publish",
            Role::Import => "import",
            Role::Shape => "shape",
            Role::Unmounted => "unmounted",
            Role::Unfollowed => "unfollowed",
        }
    }
}

/// Where a contract sits; every path is repository-relative.
pub enum Site {
    /// A definition, by qualified name. Inline definitions no kind names fold away from it,
    /// and a name that folds to nothing is the file's top level.
    Def { path: String, name: String },
    /// The file itself.
    File(String),
    /// An inline handler, the `Kind::Inline` definition `def`, which takes `name` (such as
    /// `GET /users/{}` or `kafka orders.created`) under its enclosing symbol.
    Inline {
        path: String,
        def: String,
        name: String,
    },
    /// The call at this position of the file's `Facts::calls`.
    Call { path: String, index: usize },
    /// The use at this position of the file's `Facts::references`, a `calls` row of its kind.
    Reference { path: String, index: usize },
}

impl Site {
    /// The file the contract sits in.
    pub fn path(&self) -> &str {
        match self {
            Site::Def { path, .. }
            | Site::Inline { path, .. }
            | Site::File(path)
            | Site::Call { path, .. }
            | Site::Reference { path, .. } => path,
        }
    }
}

/// How `search` selects a kind with its `kind` argument.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Search {
    /// The word keeps the contracts of the kind's prefix, ranked like all the others.
    Filter(&'static str),
    /// The kind renders the answer itself (`ContractKind::own_search`) for the word.
    Own(&'static str),
}

impl Search {
    /// The `kind` the argument spells.
    pub fn word(self) -> &'static str {
        match self {
            Search::Filter(word) | Search::Own(word) => word,
        }
    }
}

/// How `context` lists a contract of a kind. A contract its kind lists by its providers alone
/// (`consumer` is `None`: its consumers are calls that `trace` and the `contracts:` of their
/// symbols show) is followed by the linked consumers that read fields of the carried shape, with
/// their drift, placed at their call; a contract listed by two named sides is not (`follows_drift`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct View {
    /// The word for a provider side: `writer`, `producer`, `provider`.
    pub provider: &'static str,
    /// The word for a consumer side; `None` when the consumers are calls that `trace` and the
    /// `contracts:` of their symbols show, so `context` leaves them out.
    pub consumer: Option<&'static str>,
    /// What a side's shape carries: `response` for a route, `payload` for the rest.
    pub carried: &'static str,
}

impl View {
    /// Whether the linked consumers that read fields follow the providers (the drift view).
    pub fn follows_drift(&self) -> bool {
        self.consumer.is_none()
    }
}

/// A side that reaches a contract through another name, for `context` to list after the sides
/// that hold it (`ContractKind::related_sides`).
pub struct Related<'e> {
    /// The site of the side.
    pub site: &'e str,
    /// The side the line shows as, which orders it: `Provider`, `Consumer` or `Binding`.
    pub role: Role,
    /// The words that name the side in the line.
    pub words: String,
    /// How the name matched, shown after the line; `None` for a side that holds no tag.
    pub matched: Option<(Level, String)>,
    /// The shape a document gives the side.
    pub shape: Option<&'e Shape>,
}

pub use meada_core::search::Hit;

/// Repository declarations which can change a configuration summary without changing its file.
#[derive(Default, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Declared {
    pub(crate) helm_env: Vec<String>,
    pub(crate) helm_image: Vec<String>,
    pub(crate) helm_host: Vec<String>,
    pub(crate) builders: Vec<crate::config::BuilderTemplate>,
}

impl Declared {
    pub(crate) fn of(config: &crate::config::Config) -> Self {
        let keys =
            |entries: &[crate::config::HelmKey]| entries.iter().map(|e| e.key.clone()).collect();
        Self {
            helm_env: keys(&config.helm_env),
            helm_image: keys(&config.helm_image),
            helm_host: keys(&config.helm_host),
            builders: config.builders.clone(),
        }
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.helm_env.is_empty()
            && self.helm_image.is_empty()
            && self.helm_host.is_empty()
            && self.builders.is_empty()
    }
}

pub struct ConfigFacts<'a> {
    pub(crate) nodes: &'a [&'a crate::iac::Node],
    pub(crate) declared: &'a Declared,
}

impl Default for ConfigFacts<'_> {
    fn default() -> Self {
        static EMPTY: std::sync::LazyLock<Declared> = std::sync::LazyLock::new(Declared::default);
        Self {
            nodes: &[],
            declared: &EMPTY,
        }
    }
}

/// A contract kind: the whole interface of one, so that the engine, the open items, the
/// decisions, the trace and the entry points ask a kind instead of naming it. Every question
/// but `prefix`, `extract` and `link` has a default body; a kind overrides only what it
/// answers differently. The questions are listed in the order the engine asks them.
///
/// The engine fixes the phase order, and the kinds answer in `KINDS` order: `extract` and
/// `entry` when the index is written; then every kind's `declare` over every repository, then
/// every kind's `workspace_step` and then `workspace_ready` over all of them, then `link`,
/// then the decisions replay, then every kind's `after_links`. The decisions are kind-free and a pass over the links must
/// see the decided ones, so they sit between. The queries ask the rest of the questions.
///
/// One rule for "unresolved": a side is unresolved when its contract is absent (a consumer
/// whose contract could not be read: skipped by `link`, an open item whose candidates each
/// provider's kind answers, a dead edge in the trace) or when its kind says so of the
/// identifier (`unresolved`: never linked, never an open item, shown with the unresolved
/// suffix).
///
/// A new kind appends to `KINDS`: the order of the list is the order of the steps and of the
/// output.
pub trait ContractKind {
    /// The identifier prefix: `http` for `http::GET::/users`.
    fn prefix(&self) -> &'static str;

    /// The contracts one language pack's files provide and consume, read from the pack's
    /// facts and the values `code` evaluates. `indexed` is what the index read of the
    /// repository besides: a kind reads it when its contracts depend on what the manifests
    /// say, the others ignore it.
    fn extract(&self, code: &Code, indexed: &Indexed) -> Vec<Found>;

    /// Normalize a workload's literal value using the operation's identity policy.
    fn environment_name(
        &self,
        contract: &str,
        value: &str,
        _operation: Option<&str>,
    ) -> Option<String> {
        environment_name(contract, value)
    }

    /// Whether a typed workload target is compatible with this operation and subtype.
    fn environment_target(&self, contract: &str, target: &str, _operation: Option<&str>) -> bool {
        target
            .rsplit_once("::")
            .is_some_and(|(prefix, _)| prefix == contract)
    }

    /// Resolve companion receiver arguments using only certain values in the same scope.
    /// `Some`, including an empty result, owns the identity and prevents scalar fallback.
    fn environment_identity(
        &self,
        _contract: &str,
        _identity: &ReceiverIdentity,
        _values: &dyn Fn(&str) -> Vec<EnvironmentValue>,
    ) -> Option<Vec<(String, String)>> {
        None
    }

    /// Whether this kind reads configuration independently of a language pack.
    fn config_file(&self, _path: &str) -> bool {
        false
    }

    /// Stored facts of one configuration file, bounded by the shared per-file ceiling. A path it
    /// reads goes through `contract::probe`, so a refresh summarizes the file again when what is
    /// there changes, as when its bytes or the IaC nodes it is given do.
    fn config_summary(
        &self,
        _path: &str,
        _src: &[u8],
        _root: &std::path::Path,
        _facts: &ConfigFacts<'_>,
    ) -> serde_json::Value {
        serde_json::Value::Null
    }

    /// Workloads that run repository code, for the shared trace to cross into it.
    fn executions(
        &self,
        _exports: &[Export],
        _links: &[Link],
    ) -> Vec<meada_core::export::Execution> {
        Vec::new()
    }

    /// Which entry point kind a `role` side of `contract` makes. It is a function of the
    /// contract alone, since entry points are stored when the index is written: changing an
    /// answer needs a reindex.
    fn entry(&self, _role: Role, _contract: &str) -> Option<EntryKind> {
        None
    }

    /// Adds to `export`, the index content of `repo`, the sides `repo` declares for this kind
    /// in its `meada.toml`, keeping the lists sorted: a kind fed by configuration rather than
    /// code. A kind also uses it to mark what `meada.toml` says about the sides it found. They
    /// derive at query time, so an edit to `meada.toml` needs no reindex.
    fn declare(&self, _repo: &Repository, _export: &mut Export) {}

    /// Reads indexed locations needed by declarations before `declare` runs. Query-time
    /// configuration may change independently of the index; server-mode callers use the same
    /// indexed rows and never open source through this hook. This runs before `symbols_read`,
    /// so a declaration may use exact indexed exports to name the symbols it needs.
    fn read_declarations(
        &self,
        _repo: &Repository,
        _db: &rusqlite::Connection,
        _export: &mut Export,
    ) -> crate::Result<()> {
        Ok(())
    }

    /// The symbols of `repo` that `declare`, `workspace_step`, `workspace_ready`, `link` and
    /// `status` look up in its export, given the export's contract rows: a query reads only some code rows of an
    /// index (#396, `partial.rs`), these before any kind declares. `None` is every symbol of
    /// the repository; none by default.
    fn symbols_read(&self, _repo: &Repository, _export: &Export) -> Option<Vec<String>> {
        Some(Vec::new())
    }

    /// Runs once over the index content of every repository of the workspace (in workspace
    /// order), after every kind's `declare` has run on every repository: a step that needs
    /// all of them, such as an index of the providers of the whole workspace.
    fn workspace_step(&self, _exports: &mut [Export], _repositories: &[Repository]) {}

    /// A prepared view that depends on every kind's workspace step, before links are read.
    fn workspace_ready(&self, _exports: &mut [Export], _repositories: &[Repository]) {}

    /// Batch projected uses whose contract is known only after the workspace is prepared.
    /// The tuple identifies the repository holding the real source site; raw sides stay intact.
    fn provision_uses(&self, _exports: &[Export]) -> Vec<(usize, ProvisionUse)> {
        Vec::new()
    }

    /// The links from `consumer`, held by the repository `from`, to the providers of the
    /// workspace (each with the repository holding it) and, for a queue, the publishes the
    /// bindings of the workspace's `exports` route to it. Several fitting providers are all
    /// linked as ambiguous; none leaves the consumer unlinked.
    fn link(
        &self,
        consumer: &Consumer,
        from: &Repository,
        providers: &[(&Repository, &Provider)],
        exports: &[Export],
    ) -> Vec<Link>;

    /// A kind may derive all its links once when its consumers share a routing tree.
    /// `None` keeps the ordinary per-consumer hook and its order unchanged.
    fn workspace_links(
        &self,
        _exports: &[Export],
        _providers: &[(&Repository, &Provider)],
    ) -> Option<Vec<Link>> {
        None
    }

    /// Runs once over the links of the whole workspace, after the decisions replay, so it sees
    /// the decided links: a pass that sets something on them, such as the drift of a link.
    fn after_links(&self, _links: &mut [Link], _exports: &[Export]) {}

    /// Whether a consumer of the kind at a definition (a method of a declarative client, which
    /// has no call of its own) calls on the provider it links to, so `trace` follows from the
    /// definition to it. A channel handler at a definition is where a link ends, not starts.
    fn calls_from_definition(&self) -> bool {
        false
    }

    /// Whether a contract of the kind starts a `trace` at the node that provides it: a contract
    /// that names its one provider. Any other contract is listed by its sides.
    fn starts_at_provider(&self) -> bool {
        false
    }

    /// Whether data travels from the provider to its consumer: a write reaches its reader,
    /// or a message its handler. A consumer at a call is then a receiving operation.
    fn flows_to_consumer(&self) -> bool {
        false
    }

    /// Whether repository-level sites participate in the kind's exported links.
    fn exports_repository_links(&self) -> bool {
        false
    }

    /// Whether the identifier is an unresolved side: one whose name could not be evaluated
    /// (a channel that is only its broker prefix). It never links, is no open item, and is
    /// shown with the unresolved suffix.
    fn unresolved(&self, _contract: &str) -> bool {
        false
    }

    /// Evidence of a directed use when joining a provisioner. Some kinds have both written
    /// operations and explicit declarations, which retain their declared level.
    fn use_level(&self, _via: Option<&str>, _operation: Option<&str>) -> Level {
        Level::Exact
    }

    /// How the identifier is labelled in candidates and entry points. It is a function of the
    /// identifier alone, since entry points are stored when the index is written.
    fn label(&self, contract: &str) -> String {
        shown(contract)
    }

    /// The parts of the identifier `search` ranks against, besides the whole identifier: a kind
    /// and an id, or a broker and a name. A route path ranks as its last part.
    fn parts<'c>(&self, contract: &'c str) -> (Option<&'c str>, Option<&'c str>) {
        (None, last(contract))
    }

    /// The broker or resource kind whose provisioners and uses share an orphan report, when the
    /// type table provisions it (`iac::orphans`). No group for a contract kind IaC never
    /// provisions, or for an unresolved side.
    fn provisioned_group<'c>(&self, _contract: &'c str) -> Option<&'c str> {
        None
    }

    /// Where `site` of `repository` sits when it is neither a symbol, a call, the repository
    /// nor a document's: `None` when this kind does not place it (packages: a manifest or one
    /// of its dependency entries).
    fn place(&self, _repository: &str, _site: &str) -> Option<String> {
        None
    }

    /// The word of `search`'s `kind` that selects this kind: its contracts by the prefix
    /// (default, such as `resource`; HTTP says `route`), or its own rendering. The words must
    /// not collide with the engine's, and the MCP `search` documentation names each of them.
    fn search_word(&self) -> Search {
        Search::Filter(self.prefix())
    }

    /// The hits of this kind's own rendering of `search` (`Search::Own`) for `needle`, already
    /// lower-cased, given the exports and the links of the workspace.
    fn own_search(&self, _exports: &[Export], _links: &[Link], _needle: &str) -> Vec<Hit> {
        Vec::new()
    }

    /// Whether `search` with no `kind` lists this kind's contracts. One whose sides sit on nodes
    /// that only a `kind` finds says no: the kind `contract` and its own word still list them.
    fn in_default_search(&self) -> bool {
        true
    }

    /// Whether the kind reads the indexed commit of a repository that holds one of its
    /// providers (`Export::commit`), which the engine then learns for it.
    fn reads_commit(&self) -> bool {
        false
    }

    /// What the kind adds to the rows `meada export` writes, given the IaC nodes of the
    /// repository: optional fields only (ADR 0004).
    fn written(&self, _nodes: &[crate::iac::Node], _out: &mut meada_core::export::Export) {}

    /// The words for a provider and a consumer of this kind when `context` lists a contract
    /// by its sides, such as `("writer", "reader")`; `None` for a kind it does not (routes).
    fn sides(&self) -> Option<(&'static str, &'static str)> {
        None
    }

    /// How `context` lists `contract`, a contract of this kind, by the words of `sides`
    /// (default); `None` when it lists none (`context` then reads the argument as a symbol).
    fn view(&self, _contract: &str) -> Option<View> {
        self.sides().map(|(provider, consumer)| View {
            provider,
            consumer: Some(consumer),
            carried: "payload",
        })
    }

    /// The sides of `export` that reach `contract` through another name, besides the sides that
    /// hold it, which the engine lists: none by default (channels: wildcard producers and
    /// consumers, the publishes its bindings route to a queue, and the bindings themselves).
    /// `exports` are the workspace's.
    fn related_sides<'e>(
        &self,
        _exports: &'e [Export],
        _export: &'e Export,
        _contract: &str,
    ) -> Vec<Related<'e>> {
        Vec::new()
    }

    /// Optionally group related sides once in workspace order, using links already prepared
    /// for this query. None preserves the ordinary per-repository hook and its order.
    fn workspace_related_sides<'e>(
        &self,
        _exports: &'e [Export],
        _links: &[Link],
        _contract: &str,
    ) -> Option<Vec<Vec<Related<'e>>>> {
        None
    }

    /// The lines that a symbol's `contracts:` gets for the call `call` of `export`, after the
    /// line of each provider sitting at it: none by default (channels: the publish and the
    /// queues its bindings route it to, a publish having no contract of its own). `exports` are
    /// the workspace's.
    fn at_call(&self, _exports: &[Export], _export: &Export, _call: &str) -> Vec<String> {
        Vec::new()
    }

    /// Whether a symbol's `context` explains an inferred link from this call consumer of
    /// repository `from`.
    /// This display policy changes no links; decided links are always explained.
    fn explain_inferred(
        &self,
        _consumer: &Consumer,
        _from: &Repository,
        _link: &Link,
        _exports: &[Export],
    ) -> bool {
        false
    }

    /// The sections a symbol's `context` adds after its callees, as lines (packages:
    /// `consumers:`); none by default. `exports`, `repos` (in the same order) and `links` are
    /// the workspace's, and `symbol` the identity of a symbol of it.
    fn context_sections(
        &self,
        _exports: &[Export],
        _repos: &[Repository],
        _links: &[Link],
        _symbol: &str,
    ) -> Vec<String> {
        Vec::new()
    }

    /// Root-qualified workload context; ordinary symbols have no evaluation root.
    fn context_at(
        &self,
        exports: &[Export],
        repos: &[Repository],
        links: &[Link],
        site: &str,
        _root: Option<&str>,
    ) -> Vec<String> {
        self.context_sections(exports, repos, links, site)
    }

    /// The call sites `context_sections` looks up for `symbol` among `links` (the
    /// workspace's): a query reads them, and the symbols making them, first (#396). None by
    /// default.
    fn context_reads(&self, _links: &[Link], _symbol: &str) -> Vec<String> {
        Vec::new()
    }

    /// The providers a trace start text names, among `providers` (contract, site). The trace
    /// takes the union of every kind's answer.
    fn starts<'a>(&self, _from: &str, _providers: &[(&'a str, &'a str)]) -> Vec<&'a str> {
        Vec::new()
    }

    /// The status lines of `repository` (whose index content is `export`) about this kind,
    /// given the links of the workspace.
    fn status(&self, _repository: &Repository, _export: &Export, _links: &[Link]) -> Vec<String> {
        Vec::new()
    }

    /// Status whose counterpart rule depends on the whole visible workspace.
    fn scope_status(
        &self,
        repository: &Repository,
        export: &Export,
        _exports: &[Export],
        links: &[Link],
    ) -> Vec<String> {
        self.status(repository, export, links)
    }

    /// Optionally prepare status rows once in workspace order. None preserves the ordinary
    /// per-repository status hooks and their call order.
    fn workspace_status(
        &self,
        _repositories: &[Repository],
        _exports: &[Export],
        _links: &[Link],
    ) -> Option<Vec<Vec<String>>> {
        None
    }

    /// A missing counterpart note, when the kind has a two-role orphan rule.
    fn side_note(&self, _exports: &[Export], _contract: &str, _role: Role) -> &'static str {
        ""
    }

    /// Whether the kind's ambiguous links are open items: a call for a person to decide.
    fn decidable(&self) -> bool {
        true
    }

    /// Whether an ambiguous link belongs to a consumer item, rather than a kind-owned
    /// source item (a patterned image builder, for example).
    fn consumer_item(&self, _link: &Link, _exports: &[Export]) -> bool {
        self.decidable()
    }

    /// Decisions for source items that the kind replays itself.
    fn owns_decision(&self, _decision: &crate::decisions::Decision) -> bool {
        false
    }

    fn decision_items(&self, _exports: &[Export]) -> Vec<(crate::items::OpenItem, bool)> {
        Vec::new()
    }

    fn decision_reports(
        &self,
        _workspace: &crate::workspace::Workspace,
        _exports: &[Export],
    ) -> Vec<crate::decisions::Evaluation> {
        Vec::new()
    }

    /// Whether `provider` serves `contract`, aliases included (HTTP: a gateway path, any
    /// method).
    fn serves(&self, provider: &Provider, contract: &str) -> bool {
        provider.contract == contract
    }

    /// Whether this provider is a current candidate of the link, including query-local
    /// selections. The default keeps the kind's ordinary alias matching.
    fn link_candidate(&self, provider: &Provider, link: &Link, _exports: &[Export]) -> bool {
        provider.site == link.provider && serves(provider, &link.contract)
    }

    /// The consumers with no contract that are the kind's own, by site, each with why it is
    /// unresolved. Such a consumer holds no candidate, and its open item says the cause.
    fn unresolved_causes(&self, _exports: &[Export]) -> HashMap<String, &'static str> {
        HashMap::new()
    }

    /// A diagnostic for an unowned item with zero candidates. This is presentation only.
    fn no_candidates(
        &self,
        _consumer: &Consumer,
        _providers: &mut dyn Iterator<Item = &Provider>,
        _missing: &str,
    ) -> Option<String> {
        None
    }

    /// Whether `provider` is a candidate for `consumer`, which has no contract.
    fn candidate(&self, _consumer: &Consumer, _provider: &Provider) -> bool {
        false
    }
}

/// Every contract kind of this release.
pub const KINDS: &[&dyn ContractKind] =
    &[&Http, &Resource, &Channel, &Packages, &Image, &Alert, &Ci];

/// Shared phase order for whole exports and answer-sized reads.
pub(crate) fn workspace_steps(exports: &mut [Export], repositories: &[Repository]) {
    for export in exports.iter_mut() {
        export.provision_uses.clear();
    }
    for kind in KINDS {
        kind.workspace_step(exports, repositories);
    }
    for kind in KINDS {
        kind.workspace_ready(exports, repositories);
    }
    for kind in KINDS {
        for (repository, side) in kind.provision_uses(exports) {
            if let Some(export) = exports.get_mut(repository) {
                export.provision_uses.push(side);
            }
        }
    }
}

/// Contract configurations are read once at indexing time; queries use their stored summaries.
pub(crate) fn config_file(path: &str) -> bool {
    KINDS.iter().any(|k| k.config_file(path))
}

/// What is at a path of the repository, read without following a symbolic link: the fact a
/// configuration summary takes from the disk beside the file's bytes and its IaC nodes, besides the
/// bytes of a file it reads and the entries of a directory it lists (`Seen::reads`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub(crate) enum Probe {
    Missing,
    Link,
    Dir,
    File,
    Other,
}

/// What a summary read of the repository beside the file's bytes and its IaC nodes: what was at
/// each path it probed, and the fingerprint of each file it read or directory it listed.
#[derive(Default)]
pub(crate) struct Seen {
    pub probes: std::collections::BTreeMap<String, Probe>,
    pub reads: std::collections::BTreeMap<String, String>,
}

thread_local! {
    /// What the summary being made saw (`probed`), none outside one.
    static SEEN: std::cell::RefCell<Option<Seen>> = const { std::cell::RefCell::new(None) };
}

/// What `rel` is under `root`, recorded for the summary `probed` is making.
pub(crate) fn probe(root: &std::path::Path, rel: &str) -> Probe {
    let found = match std::fs::symlink_metadata(root.join(rel)) {
        Err(_) => Probe::Missing,
        Ok(m) if m.file_type().is_symlink() => Probe::Link,
        Ok(m) if m.is_dir() => Probe::Dir,
        Ok(m) if m.is_file() => Probe::File,
        Ok(_) => Probe::Other,
    };
    SEEN.with_borrow_mut(|seen| {
        if let Some(seen) = seen {
            seen.probes.insert(rel.to_string(), found);
        }
    });
    found
}

/// The entries of a directory a fingerprint covers, past which it is only "large".
// ponytail: a listing of 4,096 entries names a directory a wildcard source reads; a longer
// directory is not listed (`list` gives `None`, its fingerprint reads `unread`), so the summary
// that wanted it falls back before it depends on it.
pub(crate) const LIST_MAX: usize = 4096;

/// The bytes of the file `rel` under `root`, when it is a file of at most `lang::MAX_BYTES`; the
/// caller has probed the path. A link, a directory or a longer file is `None`.
fn load(root: &std::path::Path, rel: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let path = root.join(rel);
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(crate::lang::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= crate::lang::MAX_BYTES).then_some(bytes)
}

/// The entries of the directory `rel` (`""` for the root) with what each is, sorted by name, or
/// `None` for a link, a missing path, one that is no directory or one past `LIST_MAX` entries.
fn entries(root: &std::path::Path, rel: &str) -> Option<Vec<(String, Probe)>> {
    let path = root.join(rel);
    if !std::fs::symlink_metadata(&path).ok()?.is_dir() {
        return None;
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(path).ok()? {
        let entry = entry.ok()?;
        let kind = match entry.file_type().ok()? {
            t if t.is_symlink() => Probe::Link,
            t if t.is_dir() => Probe::Dir,
            t if t.is_file() => Probe::File,
            _ => Probe::Other,
        };
        out.push((entry.file_name().into_string().ok()?, kind));
        if out.len() > LIST_MAX {
            return None;
        }
    }
    out.sort();
    Some(out)
}

/// The fingerprint a summary recorded for `key`: a file's path gives the BLAKE3 of its bytes, a
/// path with a `/` after it (`""` plus it for the root) the BLAKE3 of its entries' names and
/// kinds. `unread` is what `load` and `entries` refuse.
pub(crate) fn fingerprint(root: &std::path::Path, key: &str) -> String {
    let hash = match key.strip_suffix('/') {
        Some(dir) => entries(root, dir).map(|entries| {
            let mut hasher = blake3::Hasher::new();
            for (name, kind) in entries {
                hasher.update(format!("{name}\0{}\n", kind as u8).as_bytes());
            }
            hasher.finalize()
        }),
        None => load(root, key).map(|bytes| blake3::hash(&bytes)),
    };
    hash.map_or_else(|| "unread".into(), |hash| hash.to_hex().to_string())
}

/// The bytes of the file `rel` (see `load`), recorded for the summary `probed` is making: a
/// refresh summarizes it again when they change.
pub(crate) fn read(root: &std::path::Path, rel: &str) -> Option<Vec<u8>> {
    let bytes = load(root, rel);
    SEEN.with_borrow_mut(|seen| {
        if let Some(seen) = seen {
            seen.reads.insert(rel.to_string(), fingerprint(root, rel));
        }
    });
    bytes
}

/// The entries of the directory `rel` (`""` for the root; see `entries`), recorded the same way.
pub(crate) fn list(root: &std::path::Path, rel: &str) -> Option<Vec<(String, Probe)>> {
    let listed = entries(root, rel);
    SEEN.with_borrow_mut(|seen| {
        if let Some(seen) = seen {
            seen.reads
                .insert(format!("{rel}/"), fingerprint(root, &format!("{rel}/")));
        }
    });
    listed
}

/// What `summarize` returns, with what it saw: a refresh summarizes the file again only when one
/// of the paths it probed or read, its bytes or its nodes changed.
pub(crate) fn probed<T>(summarize: impl FnOnce() -> T) -> (T, Seen) {
    let outer = SEEN.replace(Some(Default::default()));
    let value = summarize();
    (value, SEEN.replace(outer).unwrap_or_default())
}

pub(crate) fn config_summary(
    path: &str,
    src: &[u8],
    root: &std::path::Path,
    nodes: &[&crate::iac::Node],
    declared: &Declared,
) -> serde_json::Value {
    let mut summaries = serde_json::Map::new();
    let facts = ConfigFacts { nodes, declared };
    for kind in KINDS.iter().filter(|k| k.config_file(path)) {
        summaries.insert(
            kind.prefix().into(),
            kind.config_summary(path, src, root, &facts),
        );
    }
    summaries.into()
}

/// The kind of a contract identifier, from its prefix.
pub fn kind_of(contract: &str) -> Option<&'static dyn ContractKind> {
    let (prefix, _) = contract.split_once("::")?;
    KINDS.iter().copied().find(|k| k.prefix() == prefix)
}

/// Existing kind-neutral workload literal rules. Cloud-specific readers override the
/// trait's question; orchestration retains only workload and typed-entry scope.
pub(crate) fn environment_name(prefix: &str, value: &str) -> Option<String> {
    if !(prefix.starts_with("channel::") || prefix.starts_with("resource::")) {
        return None;
    }
    if let Some(contract) = crate::iac::types::identified(value) {
        return (contract.rsplit_once("::")?.0 == prefix).then_some(contract);
    }
    (!value.is_empty()
        && value.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || b"._-".contains(&b)
                || (prefix.starts_with("resource::") && b == b'/')
        }))
    .then(|| format!("{prefix}::{value}"))
}

/// Explanation retained by a side resolved through a workload environment.
pub(crate) fn environment_reason(via: Option<&str>) -> Option<&str> {
    via.filter(|v| v.starts_with("workload:"))
}

/// The level a side's links are capped at, by where its name came from: `cap` when the side
/// carries one (a Helm chart environment, `image::environment`; several app-config values),
/// else `inferred` for a name a workload environment gave (`workload:` via), else none. Every
/// place that caps a link or a use asks it, so no source of a name escapes its cap.
pub(crate) fn environment_cap(cap: Option<Level>, via: Option<&str>) -> Option<Level> {
    cap.or_else(|| environment_reason(via).map(|_| Level::Inferred))
}

pub(crate) fn environment_link(link: &mut Link, cap: Option<Level>, via: Option<&str>) {
    if let Some(level) = environment_cap(cap, via) {
        link.level = link.level.max(level);
    }
    if let Some(reason) = environment_reason(via) {
        let evidence = format!("; {reason}");
        if !link.reason.contains(&evidence) {
            link.reason += &evidence;
        }
    }
}

/// The kind's evidence level for a directed use; unknown kinds cannot establish exact uses.
pub(crate) fn use_level(
    contract: &str,
    cap: Option<Level>,
    via: Option<&str>,
    operation: Option<&str>,
) -> Level {
    let level = kind_of(contract).map_or(Level::Declared, |kind| kind.use_level(via, operation));
    environment_cap(cap, via).map_or(level, |cap| level.max(cap))
}

/// Preserve each kind's export scope, including repository-level builders where supported.
pub(crate) fn link_in_repository(link: &Link, repository: &str) -> bool {
    let prefix = format!("{repository}::");
    link.consumer.starts_with(&prefix)
        || link.provider.starts_with(&prefix)
        || (kind_of(&link.contract).is_some_and(|k| k.exports_repository_links())
            && (link.consumer == repository || link.provider == repository))
}

/// Whether a consumer at a definition calls the provider it links to, by the rule of its kind
/// (`ContractKind::calls_from_definition`). An unresolved consumer has no contract and is read
/// as a route's, the only kind that leaves its contract out.
pub fn calls_from_definition(contract: Option<&str>) -> bool {
    contract.is_none_or(|c| kind_of(c).is_some_and(|k| k.calls_from_definition()))
}

/// The direction of data through a known contract kind, independently of call ownership.
pub fn flows_to_consumer(contract: Option<&str>) -> bool {
    contract
        .and_then(kind_of)
        .is_some_and(|kind| kind.flows_to_consumer())
}

/// Whether the consumer's kind shows its inferred link in a symbol's `context`.
pub(crate) fn explain_inferred(
    consumer: &Consumer,
    from: &Repository,
    link: &Link,
    exports: &[Export],
) -> bool {
    consumer
        .contract
        .as_deref()
        .and_then(kind_of)
        .is_some_and(|kind| kind.explain_inferred(consumer, from, link, exports))
}

/// Whether `contract` is an unresolved side, by the rule of its kind.
pub fn unresolved(contract: &str) -> bool {
    kind_of(contract).is_some_and(|k| k.unresolved(contract))
}

/// `contract` as a person reads it: an unresolved side says so.
pub fn shown(contract: &str) -> String {
    match unresolved(contract) {
        true => format!("{contract} (unresolved)"),
        false => contract.to_string(),
    }
}

/// The contract a person typed as `shown` printed it: `channel::kafka (unresolved)` is
/// `channel::kafka`.
pub fn typed(text: &str) -> &str {
    match text.strip_suffix(" (unresolved)") {
        Some(contract) if unresolved(contract) => contract,
        _ => text,
    }
}

/// `contract` as its kind labels it in candidates and entry points.
pub fn label(contract: &str) -> String {
    kind_of(contract).map_or_else(|| shown(contract), |k| k.label(contract))
}

/// The kind `search` selects with the `kind` word `word`, and how.
pub fn searched(word: &str) -> Option<(&'static dyn ContractKind, Search)> {
    let words = KINDS.iter().map(|k| (*k, k.search_word()));
    words.into_iter().find(|(_, search)| search.word() == word)
}

/// The last `::` part of an identifier.
fn last(contract: &str) -> Option<&str> {
    contract.rsplit_once("::").map(|(_, part)| part)
}

/// The parts of `contract` `search` ranks against, as its kind gives them.
pub fn parts(contract: &str) -> (Option<&str>, Option<&str>) {
    kind_of(contract).map_or_else(|| (None, last(contract)), |k| k.parts(contract))
}

/// Where this contract's kind places `site` of `repository`.
pub fn place(contract: &str, repository: &str, site: &str) -> Option<String> {
    kind_of(contract)?.place(repository, site)
}

/// Whether `provider` serves `contract`, by the rule of the contract's kind, else by equality.
pub fn serves(provider: &Provider, contract: &str) -> bool {
    kind_of(contract).map_or(provider.contract == contract, |k| {
        k.serves(provider, contract)
    })
}

/// Whether an ambiguous link belongs to a consumer item under its kind's current rules.
pub(crate) fn consumer_item(link: &Link, exports: &[Export]) -> bool {
    link.level == Level::Ambiguous
        && kind_of(&link.contract).is_none_or(|kind| kind.consumer_item(link, exports))
}

/// Whether this provider remains a candidate of the link in the current query.
pub(crate) fn link_candidate(provider: &Provider, link: &Link, exports: &[Export]) -> bool {
    kind_of(&link.contract).map_or(
        provider.site == link.provider && provider.contract == link.contract,
        |kind| kind.link_candidate(provider, link, exports),
    )
}

/// Which entry point kind a `role` side of `contract` makes, by the rule of its kind.
pub fn entry(role: Role, contract: &str) -> Option<EntryKind> {
    kind_of(contract)?.entry(role, contract)
}

/// The names of `Kind::Inline` definitions (inline route handlers, spec #3): the name a kind
/// gave, with an ordinal `#<n>` from the second equal name under one enclosing symbol on, in
/// source order. Every other inline definition folds into its enclosing one, as if it were
/// not there.
#[derive(Default)]
pub struct Names {
    /// `(path, "@<offset>")` to the segment that replaces it.
    named: HashMap<(String, String), String>,
    /// The files whose inline definitions these names do not know: a refresh kept their
    /// contracts without extracting them again (#391).
    unknown: HashSet<String>,
    /// Whether an inline definition of an `unknown` file was asked about.
    missed: Cell<bool>,
}

impl Names {
    pub fn new(found: &[Found]) -> Self {
        let mut proposed: Vec<(&str, usize, &str, &str)> = Vec::new();
        for f in found {
            if let Site::Inline { path, def, name } = &f.site {
                let segment = def.rsplit('.').next().unwrap_or(def);
                let offset = segment
                    .trim_start_matches('@')
                    .parse()
                    .unwrap_or(usize::MAX);
                proposed.push((path, offset, def, name));
            }
        }
        // A handler mounted under several prefixes keeps its first name.
        proposed.sort_by_key(|&(path, offset, _, _)| (path, offset));
        proposed.dedup_by_key(|&mut (path, offset, _, _)| (path, offset));
        let mut names = Self::default();
        let mut taken: HashMap<(String, String, String), usize> = HashMap::new();
        // Source order: an enclosing handler is named before the handlers inside it.
        for (path, _, def, name) in proposed {
            let (parent, segment) = def.rsplit_once('.').unwrap_or(("", def));
            let parent = names.scope(path, parent);
            let n = taken.entry((path.into(), parent, name.into())).or_insert(0);
            let named = match *n {
                0 => name.to_string(),
                n => format!("{name}#{n}"),
            };
            *n += 1;
            names.named.insert((path.into(), segment.into()), named);
        }
        names
    }

    /// These names, not knowing the inline definitions of `paths`.
    pub fn without(mut self, paths: HashSet<String>) -> Self {
        self.unknown = paths;
        self
    }

    /// Whether an inline definition of a file these names do not know was asked about: what
    /// was answered about it may be wrong.
    pub fn missed(&self) -> bool {
        self.missed.get()
    }

    /// Marks `missed` when `name` holds an inline definition of a file not known.
    fn note(&self, path: &str, name: &str) {
        if name.contains('@') && self.unknown.contains(path) {
            self.missed.set(true);
        }
    }

    /// The name of the definition `name` of `path`; `None` for an inline one that folds.
    pub fn def(&self, path: &str, name: &str) -> Option<String> {
        self.note(path, name);
        let last = name.rsplit('.').next().unwrap_or(name);
        if last.starts_with('@') && !self.named.contains_key(&(path.into(), last.into())) {
            return None;
        }
        Some(self.scope(path, name))
    }

    /// A qualified name of `path` with each inline definition in it named or folded away.
    pub fn scope(&self, path: &str, scope: &str) -> String {
        self.note(path, scope);
        if !scope.contains('@') {
            return scope.to_string();
        }
        scope
            .split('.')
            .filter_map(|segment| match segment.starts_with('@') {
                true => self.named.get(&(path.into(), segment.into())).cloned(),
                false => Some(segment.to_string()),
            })
            .collect::<Vec<_>>()
            .join(".")
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Channel, ContractKind, Http, KINDS, Level, Link, Packages, Resource, Search, View, place,
        searched, shown, typed, unresolved,
    };
    use crate::config::Config;
    use crate::decisions::Decisions;
    use crate::entry::{EntryKind, EntryPoint};
    use crate::index::Export;
    use crate::workspace::Repository;

    /// The seam shows an unresolved side with its suffix and reads the suffix back off.
    #[test]
    fn shown_and_typed_round_trip_through_the_kind() {
        let broker_only = "channel::kafka";
        assert!(unresolved(broker_only));
        assert_eq!(shown(broker_only), "channel::kafka (unresolved)");
        assert_eq!(typed("channel::kafka (unresolved)"), broker_only);

        let named = "channel::kafka::orders.created";
        assert!(!unresolved(named));
        assert_eq!(shown(named), named);
        assert_eq!(typed(named), named);

        // The suffix means nothing on a resolved side or on a kind with no unresolved sides.
        assert_eq!(
            typed("channel::kafka::x (unresolved)"),
            "channel::kafka::x (unresolved)"
        );
        assert_eq!(shown("http::GET::/users"), "http::GET::/users");
        assert_eq!(shown("not a contract"), "not a contract");
    }

    fn resource_repo(toml: &str) -> Repository {
        Repository {
            root: "".into(),
            identity: "r".into(),
            config: toml::from_str::<Config>(toml).unwrap(),
            decisions: Decisions::default(),
            index: "".into(),
        }
    }

    fn entry(identity: &str, kind: EntryKind) -> EntryPoint {
        EntryPoint {
            identity: identity.into(),
            kind,
            label: identity.into(),
            site: identity.into(),
        }
    }

    /// A resource no link reaches is reported by its kind; a kind with no lines of its own
    /// reports none.
    #[test]
    fn resources_report_status_lines_and_other_kinds_none() {
        let repo =
            resource_repo("[[resource]]\nkind = \"postgres\"\nid = \"orders\"\nrole = \"read\"\n");
        let export = Export::default();
        let lines = Resource.status(&repo, &export, &[]);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("resource::postgres::orders"), "{lines:?}");
        assert!(Http.status(&repo, &export, &[]).is_empty());
        assert!(Channel.status(&repo, &export, &[]).is_empty());
    }

    /// A workspace step over a workspace with no package imports leaves every entry point as
    /// it is, whichever kind runs it (the monorepo rule itself is pinned by the export and
    /// process goldens).
    #[test]
    fn workspace_steps_keep_the_entry_points_of_a_workspace_without_imports() {
        let mut export = Export {
            repository: "r".into(),
            ..Export::default()
        };
        export.entry_points = vec![
            entry("r::a.ts::free", EntryKind::Export),
            entry("r::a.ts::route", EntryKind::Route),
        ];
        let mut exports = vec![export];
        for kind in [&Packages as &dyn ContractKind, &Http, &Resource, &Channel] {
            kind.workspace_step(&mut exports, &[]);
        }
        let kept: Vec<_> = (exports[0].entry_points.iter())
            .map(|e| &e.identity[..])
            .collect();
        assert_eq!(kept, ["r::a.ts::free", "r::a.ts::route"]);
    }

    /// Each kind says how `search` selects it, in kinds order; the packages render their own
    /// answer.
    #[test]
    fn the_kinds_search_words_follow_the_kinds_order() {
        let words: Vec<_> = KINDS.iter().map(|k| k.search_word()).collect();
        assert_eq!(
            words,
            [
                Search::Filter("route"),
                Search::Filter("resource"),
                Search::Filter("channel"),
                Search::Own("package"),
                Search::Filter("image"),
                Search::Filter("alert"),
                Search::Own("ci"),
            ]
        );
        let (kind, search) = searched("package").unwrap();
        assert_eq!((kind.prefix(), search), ("package", Search::Own("package")));
        assert!(searched("http").is_none());
    }

    /// A kind with two named sides is viewed by both, their shape a `payload`; a kind with no
    /// sides has no view.
    #[test]
    fn a_kind_with_sides_is_viewed_by_both_and_one_without_has_no_view() {
        let channel = Channel.view("channel::kafka::orders.created").unwrap();
        let expected = View {
            provider: "producer",
            consumer: Some("consumer"),
            carried: "payload",
        };
        assert_eq!(channel, expected);
        let resource = Resource.view("resource::postgres::orders").unwrap();
        assert_eq!(
            (resource.provider, resource.consumer),
            ("writer", Some("reader"))
        );
        assert_eq!(
            Packages.view("package::npm::kit").unwrap().provider,
            "package"
        );
    }

    /// A kind that adds nothing to `context` (routes, resources, packages as to a call) leaves
    /// the sides, the call and the symbol alone.
    #[test]
    fn a_kind_with_nothing_to_add_leaves_the_sides_the_call_and_the_symbol_alone() {
        let exports = [Export::default()];
        for kind in [&Http as &dyn ContractKind, &Resource, &Packages] {
            let related = kind.related_sides(&exports, &exports[0], "x::y");
            assert!(related.is_empty());
            assert!(
                kind.at_call(&exports, &exports[0], "r::a.ts::f#0")
                    .is_empty()
            );
        }
        for kind in [&Http as &dyn ContractKind, &Resource, &Channel] {
            assert!(
                kind.context_sections(&exports, &[], &[], "r::a.ts::f")
                    .is_empty()
            );
        }
    }

    /// The seam asks the contract's kind to place its site, leaving unrelated sites alone.
    #[test]
    fn the_seam_places_a_manifest_site_and_leaves_any_other_alone() {
        assert_eq!(
            place("package::npm::kit", "r", "r::kit/package.json"),
            Some("kit/package.json".into())
        );
        assert_eq!(place("http::GET::/", "r", "r::src/app.ts::main"), None);
    }

    /// The HTTP pass after links sets nothing on a link with no shapes; a kind with no pass
    /// leaves the links alone.
    #[test]
    fn the_pass_after_links_leaves_a_link_without_shapes_alone() {
        let mut links = vec![Link::new(
            "r::a.ts::c".into(),
            "s::b.ts::p".into(),
            "http::GET::/x".into(),
            Level::Exact,
            "x".into(),
            None,
            None,
            None,
        )];
        Http.after_links(&mut links, &[]);
        Channel.after_links(&mut links, &[]);
        assert!(links[0].drift.is_none());
    }

    /// Names that do not know a file's inline definitions say when one was asked about, and
    /// only then: a name with no inline segment, or a file they know, answers as before.
    #[test]
    fn names_without_a_file_mark_a_question_about_its_inline_definitions() {
        let inline = |path: &str| super::Found {
            identity: None,
            role: super::Role::Provider,
            site: super::Site::Inline {
                path: path.into(),
                def: "app.@40".into(),
                name: "GET /a".into(),
            },
            contract: None,
            via: None,
            method: None,
            fragments: Vec::new(),
            shape: None,
            lead: None,
            cap: None,
            client: None,
        };
        let names = super::Names::new(&[inline("a.ts")]).without(["b.ts".to_string()].into());
        assert_eq!(names.scope("a.ts", "app.@40").as_str(), "app.GET /a");
        assert_eq!(
            names.def("b.ts", "app.handler").as_deref(),
            Some("app.handler")
        );
        assert!(!names.missed());
        assert_eq!(names.def("b.ts", "app.@40"), None);
        assert!(names.missed());
    }
}
