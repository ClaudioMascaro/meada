//! The canonical export of one repository (`meada export`), as it is written: the binary writes
//! it through these types and the console's graph views read it back with them, so a parsed
//! export written again is the same bytes. What the build needs and never writes (where the
//! repository stands, the manifests read, the gateways of a route) stays in the binary.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::shape::{Drift, Shape};

/// How well a link is established. The order is the strength, strongest first: exact >
/// declared > inferred > decided > ambiguous, so a chain takes its greatest
/// (weakest) level.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Exact,
    /// From a declaration in `meada.toml`, such as a shared resource (spec #19).
    Declared,
    Inferred,
    /// From `meada.decisions.toml`.
    Decided,
    Ambiguous,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Exact => "exact",
            Level::Declared => "declared",
            Level::Inferred => "inferred",
            Level::Decided => "decided",
            Level::Ambiguous => "ambiguous",
        }
    }

    /// The level `name` names, as the index stores call levels.
    pub fn parse(name: &str) -> Option<Self> {
        [
            Level::Exact,
            Level::Declared,
            Level::Inferred,
            Level::Decided,
            Level::Ambiguous,
        ]
        .into_iter()
        .find(|l| l.name() == name)
    }
}

/// One way an item was read: the statement a fact came from (`origin`), how the reading came out
/// (`variant`), what exactly (`detail`: a host, a variable, the table or function that recognised
/// it) and where a person opens to check it (`at`). `origin` and `variant` stay strings, so an
/// older reader parses a pair it does not know; `crate::marks` holds the list and the levels.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reading {
    pub origin: String,
    pub variant: String,
    pub detail: String,
    pub at: String,
}

impl Reading {
    fn key(&self) -> (&str, &str, &str, &str) {
        (&self.origin, &self.variant, &self.at, &self.detail)
    }
}

/// The order an item's marks are written in: origin, variant, `at`, then `detail`.
impl Ord for Reading {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}

impl PartialOrd for Reading {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The shape of the export `meada export` writes (#512). It rises when a reader of
/// the previous shape would misread the new one (a field renamed or removed, a meaning
/// changed), never for an added optional field.
pub const FORMAT: u32 = 1;

/// One repository's index content with the links from its consumers and to its providers, every
/// list sorted. An empty list is left out, but for `files`, `symbols`, `calls`, `providers`,
/// `consumers` and `links`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Export {
    /// The export's shape, [`FORMAT`] as written; required, so an export that predates it is
    /// refused.
    pub format: u32,
    pub repository: String,
    /// The indexed commit: the commit `HEAD` named when the index's content was read, in hex.
    /// Left out when nothing trustworthy is known (outside git, before the first commit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Whether the checkout differed from `commit` (changed, deleted or untracked files; ignored
    /// ones do not count). Present exactly when `commit` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirty: Option<bool>,
    pub files: Vec<File>,
    pub symbols: Vec<Symbol>,
    pub calls: Vec<CallSite>,
    pub providers: Vec<Provider>,
    /// The routes taken out of `providers`, each with what spoke against it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<Excluded>,
    pub consumers: Vec<Consumer>,
    /// The RabbitMQ bindings the repository declares (spec #20), neither side of a channel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<Binding>,
    /// The provider documents read (spec #21), in path order, with their contracts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<Document>,
    /// The RabbitMQ publishes to a named exchange (spec #20), producers of the queues the
    /// bindings route them to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub publishes: Vec<Publish>,
    /// The packages the repository provides, by name, then directory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<Package>,
    /// Optional manifest observations, independent of workspace links and installation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_evidence: Option<PackageEvidence>,
    /// The dependency entries naming a package of the workspace, by manifest, field, name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<Dependency>,
    /// What each dependency of a workspace member resolves to in a Yarn Berry lockfile, by
    /// manifest, then name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resolved: Vec<Resolved>,
    /// The imports resolved into a package of the workspace, by call site, then target.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<Import>,
    /// The repository's communities (spec #31), by name, each with its sorted members.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub communities: Vec<Community>,
    /// The functions handed over by name to a symbol of the repository, by all the fields.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handed: Vec<Handed>,
    /// The calls that run what a symbol received, by all the fields.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invoked: Vec<Invoked>,
    /// The methods that implement a method of the repository, by both identities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implementations: Vec<Implementation>,
    /// The IaC nodes of the repository that hold a contract side (#656), by
    /// identity, then root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub iac_nodes: Vec<IacNode>,
    /// Direct workload paths and the code reached through a local chart runner's image links.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub executions: Vec<Execution>,
    /// The provisioner sides of the repository (#656), by contract, node, root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provisioners: Vec<Provisioner>,
    /// Directionless config uses (#661), by contract and key site. No config value text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<Use>,
    /// Policy grants, by contract and key site, apart from `uses`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub policy_grants: Vec<PolicyGrant>,
    pub links: Vec<Link>,
    /// The provisioning links that touch the repository (#656): from every other
    /// side of a contract to each of its provisioners, by side, provisioner, root, contract.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provisions: Vec<Provision>,
    /// IaC subscriptions, by source, target, node and root. Their consumer links
    /// remain in `links`, as a binding's do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subscriptions: Vec<Subscription>,
    /// The process of each entry point (spec #31), in entry point order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub processes: Vec<Process>,
    /// Open decision items of this repository, sorted by call, with their complete targets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_items: Vec<OpenItem>,
    /// The repository's decisions that do not apply, each with its cause.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale_decisions: Vec<Stale>,
}

impl Default for Export {
    fn default() -> Self {
        Self {
            format: FORMAT,
            repository: String::new(),
            commit: None,
            dirty: None,
            files: Vec::new(),
            symbols: Vec::new(),
            calls: Vec::new(),
            providers: Vec::new(),
            excluded: Vec::new(),
            consumers: Vec::new(),
            bindings: Vec::new(),
            documents: Vec::new(),
            publishes: Vec::new(),
            packages: Vec::new(),
            package_evidence: None,
            dependencies: Vec::new(),
            resolved: Vec::new(),
            imports: Vec::new(),
            communities: Vec::new(),
            handed: Vec::new(),
            invoked: Vec::new(),
            implementations: Vec::new(),
            iac_nodes: Vec::new(),
            executions: Vec::new(),
            provisioners: Vec::new(),
            uses: Vec::new(),
            policy_grants: Vec::new(),
            links: Vec::new(),
            provisions: Vec::new(),
            subscriptions: Vec::new(),
            processes: Vec::new(),
            open_items: Vec::new(),
            stale_decisions: Vec::new(),
        }
    }
}

impl Export {
    /// The export as `meada export` prints it: pretty-printed JSON and a newline.
    pub fn write(&self) -> serde_json::Result<String> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct File {
    pub path: String,
    pub hash: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Span {
    pub path: String,
    pub start: i64,
    pub end: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Symbol {
    pub id: String,
    pub span: Span,
    /// The BLAKE3 of the span's exact bytes, in hex.
    #[serde(default)]
    pub hash: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct CallSite {
    pub id: String,
    pub caller: String,
    pub target: Option<String>,
    pub level: Option<Level>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    pub span: Span,
    /// An `inferred` name match narrowed to one of several definitions of its name, or the method of one
    /// impl of a trait that takes a type.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub narrowed: bool,
    /// The definition an annotation, attribute or decorator call decorates; absent for an
    /// ordinary call. The caller stays the enclosing scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decorates: Option<String>,
    /// How a row that is no call uses its target (TS/JS): `jsx`, `type`, `value`, `member`,
    /// `extends`, `reexport` or `dynamic`; absent for a call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// For a row whose caller is its file, the innermost symbol of the file holding it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    /// The modules from outside the repository that a Python, JavaScript or TypeScript call may mean,
    /// sorted. In the last two, the name `default` is the module as a whole. A call without them is not
    /// shown to stay inside.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub external: Vec<External>,
    /// The line of `span.path`, from 1, on which the call begins; only beside `external`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// A module that a call may mean, and the name it takes from it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct External {
    pub module: String,
    pub name: String,
}

/// The provider side of a contract: a symbol that serves it, a file, a repository, the call
/// that produces to a channel, or a route or channel side only a document lists
/// (`<repository>::<document>::<METHOD> <path>`, or `... <broker> send <name>`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Provider {
    pub contract: String,
    pub site: String,
    /// SDK origin (`sdk:aws`) or an unresolved environment read (`env:NAME`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// Configuration location of a repository-level side, `<file>#<key path>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// The path a gateway serves the route at, when `[serve]` rewrites it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway: Option<String>,
    /// What the route's response or the channel's messages carry: from the first document by
    /// path that gives one, else from the code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    /// How the side was read, sorted, each mark once. An export older than the marks has none.
    #[serde(default)]
    pub marks: Vec<Reading>,
    /// The level the marks give (`crate::marks::level`), left out for a side with no name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    /// Where the reading of the side's name stopped, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<Unread>,
}

/// The consumer side of a contract: a call site that uses it, or the symbol that reads a
/// resource or handles a channel; `contract` is `None` while an HTTP call is unresolved. `via` says
/// how it names the provider's repository, such as `host:api.example.com` or `env:API_URL`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Consumer {
    pub contract: Option<String>,
    pub site: String,
    pub via: Option<String>,
    /// What the messages a channel handler receives carry; for an HTTP call, the fields it
    /// reads from the parsed response (spec #23).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    /// The evaluation root of a workload side. Earlier kinds have no root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// The Git ref a CI call names its provider at, as written after the `@`: a branch, a tag
    /// or a commit id. Never resolved, and no part of the contract.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    /// The keys of `with` a CI call passes, as written, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<String>,
    /// The secrets a CI call passes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secrets: Option<Secrets>,
    /// Whether the path a CI call names holds no provider at the indexed commit of its
    /// repository, so the export holds no link for it. The file may exist at the Git
    /// ref: absent is not broken.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub absent: bool,
    /// The `permissions` block that governs the CI job of a CI call: its own, else its
    /// pipeline's. Left out when neither declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
    /// How the side was read, sorted, each mark once. An export older than the marks has none.
    #[serde(default)]
    pub marks: Vec<Reading>,
    /// The level the marks give (`crate::marks::level`), left out for a side with no name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    /// Where the reading of the side's name stopped, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<Unread>,
    /// Whether the name of the site's file is that of a test file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub test: bool,
}

/// Where the reading of an unread name stopped.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum UnreadCause {
    /// The base is the return value of a call that is not evaluated.
    ReturnedValue,
    /// The base is a parameter no call site binds.
    Parameter,
    /// The base of a client was not read.
    ClientBase,
    /// Another part of an HTTP call was not read.
    OtherPart,
    /// A channel or resource side names its broker alone.
    NameNotRead,
    /// An image name has a pattern no link can use.
    PatternNotSupported,
    /// A composite action runs in the workspace of its caller.
    CompositeAction,
    /// A checkout in a reusable pipeline is of its caller's repository.
    ReusableCheckout,
    /// No checkout comes before the CI step.
    NoCheckout,
    /// A checkout before the CI step names `repository` or `path`.
    CheckoutElsewhere,
    /// The name of the package a script installs is not a literal.
    OpenInstall,
}

/// What the count of the providers that could answer an unread name says.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum UnreadCount {
    /// No part of the path was read, so every route of the method fits.
    NoPathRead,
    /// No provider fits.
    None,
    /// One provider fits.
    One,
    /// Two or more providers fit.
    Several,
    /// The kind of the contract counts no candidates.
    NotCounted,
}

/// Why no provider is a candidate for an unread name.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Unmatched {
    /// No repository serves a route.
    NoRoutes,
    /// No route has the method of the call.
    NoMethod,
    /// No route of the method has the path of the call.
    NoPath,
    /// The call fits a route that was taken out, and no route that was kept.
    FitsExcluded,
}

/// The record of a name that was not read. A field added later is optional.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unread {
    pub cause: UnreadCause,
    /// The name the cause carries: the callee of a returned value, or the parameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// For an HTTP call, the path that was read, with `{}` for each part that was not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// For an HTTP call, whether that path is whole, so that only a base can be missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<bool>,
    pub count: UnreadCount,
    /// When `count` is `none`, why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmatched: Option<Unmatched>,
}

impl Unread {
    /// The record with a cause and a count; every other field starts empty and is set after.
    pub fn new(cause: UnreadCause, count: UnreadCount) -> Self {
        Self {
            cause,
            detail: None,
            path: None,
            whole: None,
            count,
            unmatched: None,
        }
    }
}

/// What speaks against a route that was taken out.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Contradiction {
    /// The language's own rule: the name of the file ends in `_test.go`.
    GoTestFile,
    /// A naming convention for test files.
    TestFileName,
}

/// A route taken out: the provider as it was when taken out, what speaks against it and the name
/// that matched. No later pass reaches the entry (an API document, a gateway form, the mark
/// `handler`/`absent`), and a document that lists the same route still gives a provider of that
/// contract.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Excluded {
    #[serde(flatten)]
    pub provider: Provider,
    pub contradiction: Contradiction,
    /// The test file name that matched, such as `_test.go`.
    pub pattern: String,
}

impl Excluded {
    /// Every current field, in declaration order. A field added later is optional: it starts
    /// empty and is set after `new`.
    pub fn new(provider: Provider, contradiction: Contradiction, pattern: String) -> Self {
        Self {
            provider,
            contradiction,
            pattern,
        }
    }
}

/// A `permissions` block as a pipeline file declares it: one of the words
/// `read-all` and `write-all` (`"permissions": "read-all"`), or the permissions it names with
/// their levels (`"permissions": {"contents": "read"}`). The block is closed: a permission it
/// does not name is `none`. Declared, never granted: no setting of a repository or of an
/// organization is read.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum Permissions {
    All(AllPermissions),
    Named(BTreeMap<String, Access>),
}

impl Permissions {
    /// The level the block gives every permission it does not name.
    pub fn rest(&self) -> Access {
        match self {
            Self::All(AllPermissions::ReadAll) => Access::Read,
            Self::All(AllPermissions::WriteAll) => Access::Write,
            Self::Named(_) => Access::None,
        }
    }

    /// The level the block gives `permission`.
    pub fn level(&self, permission: &str) -> Access {
        match self {
            Self::Named(named) => named.get(permission).copied().unwrap_or(Access::None),
            Self::All(_) => self.rest(),
        }
    }
}

/// The words that give every permission one level.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum AllPermissions {
    ReadAll,
    WriteAll,
}

/// The level of a permission, in GitHub's order: `none`, `read`, `write`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    None,
    Read,
    Write,
}

impl Access {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

/// The secrets a CI job passes to the reusable pipeline it calls: the word `inherit`
/// (`"secrets": "inherit"`), or the keys it names, as written, sorted (`"secrets": ["token"]`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum Secrets {
    Inherit(Inherit),
    Keys(Vec<String>),
}

/// The word of `secrets: inherit`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Inherit {
    Inherit,
}

/// A queue bound to an exchange by a pattern: the call `site` (a call site) that binds the
/// queue channel `contract`. A publish to the exchange reaches the queue when the pattern
/// matches its routing key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Binding {
    pub contract: String,
    pub exchange: String,
    pub pattern: String,
    pub site: String,
}

/// A publish to the named exchange `exchange` with the routing key `key`, at the call `site`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Publish {
    pub exchange: String,
    pub key: String,
    pub site: String,
}

/// The kind of a document read, named by its top-level field: `openapi` or `asyncapi`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Openapi,
    Asyncapi,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Openapi => "openapi",
            Format::Asyncapi => "asyncapi",
        }
    }
}

/// A provider document read: its path, format, version and contracts, sorted.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Document {
    pub path: String,
    pub format: Format,
    pub version: Option<String>,
    pub contracts: BTreeSet<String>,
}

impl Document {
    /// Every current field, in declaration order. A field added later is optional: it starts
    /// empty and is set after `new`.
    pub fn new(
        path: String,
        format: Format,
        version: Option<String>,
        contracts: BTreeSet<String>,
    ) -> Self {
        Self {
            path,
            format,
            version,
            contracts,
        }
    }
}

/// A package a repository provides.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Package {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub repository: String,
    /// The directory of the manifest, relative to the repository root: `.` for the root.
    pub directory: String,
    /// Its ecosystem, given only when it is not npm's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecosystem: Option<String>,
}

/// Indexed inputs only. Missing entries never establish absence or completeness.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct PackageEvidence {
    pub schema: u32,
    pub manifests: Vec<PackageManifest>,
    pub lockfiles: Vec<PackageLock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<PackageImport>,
}

/// A file with a literal JS/TS import or load of a declared name.
/// This includes type imports and does not establish module resolution or execution.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct PackageImport {
    pub manifest: String,
    pub name: String,
    pub path: String,
}

/// One indexed manifest, with no fingerprint when its bytes exceeded the reader's limit.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct PackageManifest {
    pub path: String,
    pub ecosystem: String,
    pub blake3: Option<String>,
    /// Empty also covers unrecognized input and parse failures.
    pub declarations: Vec<PackageDeclaration>,
}

/// A name observed in a manifest field, never an installed version or an import.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct PackageDeclaration {
    pub field: String,
    pub name: String,
    /// The reader saw an alias, special source, substitution or other indirection.
    pub qualified: bool,
}

/// An indexed lockfile and the reader's outcome. Oversized files have no full digest.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct PackageLock {
    pub path: String,
    pub blake3: Option<String>,
    pub state: String,
    /// Direct registry pins compatible with the indexed manifest, if available.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct: Vec<DirectPin>,
}

/// A lockfile observation scoped to an importer. It does not prove installation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct DirectPin {
    pub manifest: String,
    pub name: String,
    pub version: String,
}

/// A dependency entry that names a package of the workspace.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Dependency {
    /// The path of the manifest holding the entry.
    pub manifest: String,
    pub field: String,
    pub name: String,
    /// Cargo only: the key the entry renames the package to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
}

/// The resolved version of a workspace member's dependency: the version its lockfile installs
/// and where it comes from, beside the range the member's manifest declares.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Resolved {
    /// The path of the member's `package.json`.
    pub manifest: String,
    /// The dependency's key in that manifest.
    pub name: String,
    /// The range the manifest declares; absent when it has no entry by that name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    /// Where the version comes from: the lockfile's protocol (`npm`, `workspace`, `patch`...).
    pub origin: String,
    pub version: String,
}

/// What resolved an import in a provider: the declared field or rule that named the entry, or
/// `OutDir` when the output-to-source mapping found the file. For an `ambiguous` import, the
/// field or rule whose entry could not be followed to a source file. A PyPI import is named by
/// the module it imports: the distribution's own name (`ModuleName`) or one of its top-level
/// modules (`TopLevel`); a Rust `use` by the crate's name (`CrateName`); a Go import by the
/// module path it starts with (`ModulePath`); a Java import by the package that declares its
/// class (`Package`); a C# `using` by the namespace that declares its type (`Namespace`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum How {
    Exports,
    Types,
    Module,
    Main,
    Path,
    OutDir,
    ModuleName,
    TopLevel,
    CrateName,
    ModulePath,
    Package,
    Namespace,
}

impl How {
    pub fn name(self) -> &'static str {
        match self {
            How::Exports => "exports",
            How::Types => "types",
            How::Module => "module",
            How::Main => "main",
            How::Path => "path",
            How::OutDir => "outDir",
            How::ModuleName => "module name",
            How::TopLevel => "top-level module",
            How::CrateName => "crate name",
            How::ModulePath => "module path",
            How::Package => "package",
            How::Namespace => "namespace",
        }
    }
}

/// An import resolved into a package of the workspace.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Import {
    /// The call through the imported binding.
    pub site: String,
    pub specifier: String,
    /// What the call names of the import.
    pub name: String,
    pub level: Level,
    pub how: How,
    pub target: String,
}

impl Import {
    /// Every current field, in declaration order. A field added later is optional: it starts
    /// empty and is set after `new`.
    pub fn new(
        site: String,
        specifier: String,
        name: String,
        level: Level,
        how: How,
        target: String,
    ) -> Self {
        Self {
            site,
            specifier,
            name,
            level,
            how,
            target,
        }
    }
}

/// A community of one repository: its name and its members, sorted.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Community {
    pub name: String,
    pub members: Vec<String>,
}

/// A function given by name and not called: who receives it, in which slot, and where. A slot is the
/// position of an argument (`1`, the receiver not counted), a key of an object given there (`0.done`)
/// or a key of a table (`save`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct Handed {
    pub recipient: String,
    pub slot: String,
    pub function: String,
    pub path: String,
    pub start: i64,
}

/// A call that runs what `recipient` received in `slot`. It may run any function handed there, and
/// `candidates` of a call says nothing of them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct Invoked {
    pub recipient: String,
    pub slot: String,
    pub call: String,
    pub path: String,
}

/// A method of a trait, an interface or a base class, and one that implements it: a call of `member` may
/// run `implementation`. A member with a body, which has another implementation, is also its own.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct Implementation {
    pub member: String,
    pub implementation: String,
}

/// An IaC node that holds a contract side: its identity
/// (`<repository>::<path>::<address>`), its address, its type, the label of the root module that
/// roots its evaluation and its span, by line (`line` to `end_line`, 1-based, in `path`). A
/// local module two roots instantiate gives one node per root, of the same identity.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct IacNode {
    pub identity: String,
    pub address: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub root: String,
    pub path: String,
    pub line: usize,
    pub end_line: usize,
}

/// A workload runs code in a repository. Chart image paths are derived at query time.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Execution {
    pub workload: String,
    pub root: String,
    pub repository: String,
    pub path: String,
    pub level: Level,
    pub reason: String,
}

/// A provisioner side: the IaC node `node` (an [`IacNode`]'s identity) of the root
/// `root` creates what the contract `contract` names.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct Provisioner {
    pub contract: String,
    pub node: String,
    pub root: String,
}

/// A subscription read from IaC: source and target channel contracts and the declaring node.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct Subscription {
    pub source: String,
    pub target: String,
    pub node: String,
    pub root: String,
}

/// A provisioning link: the side `side` of the contract `contract` (a producer,
/// consumer, writer or reader: a call site, a symbol or a repository) to its provisioner
/// `provisioner` of the root `root`, with a level and a reason like any link. Never a consumer
/// to provider link, so it has an array of its own.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub struct Provision {
    pub side: String,
    pub provisioner: String,
    pub root: String,
    pub contract: String,
    pub level: Level,
    pub reason: String,
    /// The key locator of a directionless config use; absent for directed sides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

impl Provision {
    /// Every current field, in declaration order. A field added later is optional: it starts
    /// empty and is set after `new`.
    pub fn new(
        side: String,
        provisioner: String,
        root: String,
        contract: String,
        level: Level,
        reason: String,
    ) -> Self {
        Self {
            at: None,
            side,
            provisioner,
            root,
            contract,
            level,
            reason,
        }
    }
}

/// A config use has no direction. Its repository-level site is located by `at`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct Use {
    pub contract: String,
    pub site: String,
    pub at: String,
    /// `exact` for a structured identifier, `inferred` for a plain name under a key that names
    /// the type; absent in an export an older version wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
}

/// A structured identifier in the resource list of an IAM policy statement: who may touch the
/// resource, with no direction and no link. Its repository-level site
/// is located by `at`, as a use's is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub struct PolicyGrant {
    pub contract: String,
    pub site: String,
    pub at: String,
}

/// A consumer linked to a provider through a contract. Each side is a call site, a symbol, a
/// file or a whole repository, as its kind places it: an HTTP consumer is a call and its
/// provider a symbol; a channel consumer is its handler and its producer a call.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Link {
    pub consumer: String,
    pub provider: String,
    pub contract: String,
    pub level: Level,
    pub reason: String,
    /// Who decided a `decided` link: `human` or a model id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// The probability a model stated for a `decided` link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p: Option<f64>,
    /// The shape drift of an HTTP link with a shape on both sides (spec #23).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<Drift>,
    /// The OpenAPI operation selected by a documentary decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    /// The workload side's evaluation root, retained when a decision is replayed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// How the link was read (`crate::marks`): `level` is the weakest of these and of its two
    /// ends, or `ambiguous` when two or more candidates remain.
    #[serde(default)]
    pub marks: Vec<Reading>,
}

/// A workload's independent image sides share its location, but have separate decisions.
pub fn side_id<'a>(site: &'a str, contract: &str, root: Option<&str>) -> std::borrow::Cow<'a, str> {
    match root {
        Some(root) => format!("{site}::{contract} (root {root})").into(),
        None => site.into(),
    }
}

impl Link {
    pub fn item_site(&self) -> std::borrow::Cow<'_, str> {
        side_id(&self.consumer, &self.contract, self.root.as_deref())
    }
    /// A link whose level its marks and its two ends give (`marks::link_level`): no caller
    /// names a level. The fields after `reason` start empty.
    pub fn read(
        consumer: String,
        provider: String,
        contract: String,
        mut marks: Vec<Reading>,
        ends: crate::marks::Ends,
        reason: String,
    ) -> Self {
        crate::marks::settle(&mut marks);
        Self {
            consumer,
            provider,
            contract,
            level: crate::marks::link_level(&marks, ends),
            reason,
            by: None,
            p: None,
            drift: None,
            document: None,
            root: None,
            marks,
        }
    }

    /// One more mark, after the link is built. The level only falls: the weaker of the level the
    /// link had and the level its own marks now give.
    pub fn add(&mut self, mark: Reading) {
        self.marks.push(mark);
        crate::marks::settle(&mut self.marks);
        if let Some(level) = crate::marks::level(&self.marks) {
            self.level = self.level.max(level);
        }
    }

    /// Two or more candidates remain: the level is `ambiguous`.
    pub fn contest(&mut self) {
        self.level = Level::Ambiguous;
    }
}

/// What kind of door an entry point is (spec #31).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    /// A route an HTTP handler serves.
    Route,
    /// An exported function or method nothing in its repository calls.
    Export,
    /// A channel a consumer handler consumes, one entry point per channel.
    Channel,
    /// A program's start, as its language pack declares it.
    Program,
}

impl EntryKind {
    /// Every kind, in the order a symbol's process summary lists them.
    pub const ALL: [EntryKind; 4] = [
        EntryKind::Route,
        EntryKind::Export,
        EntryKind::Channel,
        EntryKind::Program,
    ];

    /// The name the index stores and the export shows.
    pub fn name(self) -> &'static str {
        match self {
            EntryKind::Route => "route",
            EntryKind::Export => "export",
            EntryKind::Channel => "channel",
            EntryKind::Program => "program",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// The process of one entry point: the steps `trace` shows for it, depth first.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Process {
    pub entry_point: String,
    pub kind: EntryKind,
    pub label: String,
    pub steps: Vec<Step>,
}

impl Process {
    /// Every current field, in declaration order. A field added later is optional: it starts
    /// empty and is set after `new`.
    pub fn new(entry_point: String, kind: EntryKind, label: String, steps: Vec<Step>) -> Self {
        Self {
            entry_point,
            kind,
            label,
            steps,
        }
    }
}

/// One step of a process.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Step {
    pub depth: usize,
    pub repository: String,
    /// The level of the call or link that reached it.
    pub level: Option<Level>,
    pub via: Via,
    /// What the step is at: a symbol, a file, a repository or a side only a document lists, or
    /// for a note, the call site or symbol it is about.
    pub node: String,
    /// The reason of the link that reached the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<Mark>,
    /// The candidates of an ambiguous call or link.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<String>,
}

impl Step {
    /// Every current field, in declaration order. A field added later is optional: it starts
    /// empty and is set after `new`.
    #[expect(clippy::too_many_arguments)]
    pub fn new(
        depth: usize,
        repository: String,
        level: Option<Level>,
        via: Via,
        node: String,
        reason: Option<String>,
        mark: Option<Mark>,
        candidates: Vec<String>,
        contract: Option<String>,
    ) -> Self {
        Self {
            depth,
            repository,
            level,
            via,
            node,
            reason,
            mark,
            candidates,
            contract,
        }
    }
}

/// How a step of a process was reached.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    /// It is the entry point itself.
    Entry,
    /// A call inside a repository, or a note under one.
    Call,
    Link,
}

/// What sets a step apart from a plain node followed once.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Mark {
    /// The node is already on the current branch: shown, not expanded.
    Cycle,
    /// The node was expanded earlier in the process: shown as a reference.
    Seen,
    /// An ambiguous call or link: one step listing its candidates, not expanded.
    Ambiguous,
    /// A consumer whose contract Meada could not read (`node` is its call site).
    Unresolved,
    /// A consumer of `contract` that no provider serves (`node` is its call site).
    NoProvider,
    /// A channel side Meada could not name, which links to nothing (`node` is its site).
    Produces,
    Consumes,
    /// The branch is at the process depth limit: shown, not expanded.
    DepthLimit,
}

impl Mark {
    /// The verb of the channel side a mark stands for, `Produces` or `Consumes`.
    pub fn verb(self) -> &'static str {
        match self {
            Mark::Produces => "produces",
            _ => "consumes",
        }
    }
}

/// The CLI and TOML names of the two kinds of decision.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum DecisionKind {
    AmbiguousLink,
    DynamicUrl,
}

impl DecisionKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::AmbiguousLink => "ambiguous-link",
            Self::DynamicUrl => "dynamic-url",
        }
    }
}

/// A decision can use the call, kind and one candidate target verbatim.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct OpenItem {
    pub call: String,
    pub kind: DecisionKind,
    pub candidates: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub candidate_sites: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub candidate_documents: BTreeMap<String, Vec<String>>,
    /// Why the call's base could not be read, where the index has that evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
}

impl OpenItem {
    pub fn new(call: String, kind: DecisionKind, candidates: Vec<String>) -> Self {
        Self {
            call,
            kind,
            candidates,
            candidate_sites: BTreeMap::new(),
            candidate_documents: BTreeMap::new(),
            limit: None,
        }
    }
}

/// Why a decision does not apply. A decision that waits on a missing peer has none: it is
/// neither applied nor stale.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Cause {
    /// No call with the decision's `call` id is in the repository.
    CallGone,
    /// The call is there but no longer has an open decision item.
    ItemNotOpen,
    /// The open item takes a different decision kind.
    WrongKind,
    /// No listed repository or declared peer has the target's identity.
    UnknownRepository,
    /// The workspace repository named by the decision no longer serves the contract.
    TargetGone,
    /// The open item has no candidate for any decision.
    NoCandidates,
    /// The target is served and the item has candidates, but that target is outside them.
    NotCandidate,
}

/// A decision that does not apply.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Stale {
    pub call: String,
    pub target: String,
    pub cause: Cause,
    /// The TOML kind the item takes if the stored decision used a different one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_kind: Option<DecisionKind>,
}

impl Stale {
    /// Every current field, in declaration order. A field added later is optional: it starts
    /// empty and is set after `new`.
    pub fn new(call: String, target: String, cause: Cause) -> Self {
        Self {
            call,
            target,
            cause,
            expected_kind: None,
        }
    }
}

/// The export written as `text`, or why it does not fit the export types: where in the document,
/// then serde's reason, such as ``calls[3].span: missing field `start` `` or
/// ``files[0].hash: invalid type: integer `7`, expected a string``.
pub fn parse(text: &str) -> Result<Export, String> {
    serde_json::from_str(text).map_err(|e| {
        let reason = e.to_string();
        if !e.is_data() {
            return reason;
        }
        let reason = reason.rsplit_once(" at line ").map_or(&*reason, |(r, _)| r);
        match place(text, offset(text, e.line(), e.column())) {
            place if place.is_empty() => reason.to_string(),
            place => format!("{place}: {reason}"),
        }
    })
}

fn offset(text: &str, line: usize, column: usize) -> usize {
    let before: usize = (text.split_inclusive('\n').take(line.saturating_sub(1)))
        .map(str::len)
        .sum();
    (before + column).min(text.len())
}

fn place(text: &str, end: usize) -> String {
    enum Open {
        Object(Option<String>),
        Array(usize),
    }
    let mut stack: Vec<Open> = Vec::new();
    let bytes = text.as_bytes();
    let mut key_next = false;
    let mut i = 0;
    while i < end.min(bytes.len()) {
        match bytes[i] {
            b'"' => {
                let start = i + 1;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                if let (true, Some(Open::Object(key))) = (key_next, stack.last_mut()) {
                    let raw = text.get(start..i).unwrap_or_default();
                    let unescaped = serde_json::from_str(&format!("\"{raw}\""));
                    *key = Some(unescaped.unwrap_or_else(|_| raw.to_string()));
                }
                key_next = false;
            }
            b'{' => {
                stack.push(Open::Object(None));
                key_next = true;
            }
            b'[' => stack.push(Open::Array(0)),
            b'}' | b']' => {
                stack.pop();
                key_next = false;
            }
            b',' => match stack.last_mut() {
                Some(Open::Array(n)) => *n += 1,
                Some(Open::Object(_)) => key_next = true,
                None => {}
            },
            _ => {}
        }
        i += 1;
    }
    let mut path = String::new();
    for open in &stack {
        match open {
            Open::Object(Some(key)) if path.is_empty() => path += key,
            Open::Object(Some(key)) => path += &format!(".{key}"),
            Open::Object(None) => {}
            Open::Array(n) => path += &format!("[{n}]"),
        }
    }
    path
}
