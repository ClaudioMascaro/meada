//! A workspace manifest's `[[repository]]` entries (ADR 0011) and every check their text
//! decides: the shapes of `serve`, `resource` and `peer` (those of `meada.toml`, the peer without
//! `path`), unknown keys, and the identities. Errors name the file, the line and the dotted key.
//! The checks that need a mirror, and the module sections, are the binary's.

use std::collections::HashSet;
use std::ops::Range;

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::Value as Json;
use toml::de::{DeTable, DeValue};

use crate::ids::VersionEntry;
use crate::msg::{Kind, Msg};
use crate::{parent, qualify};

#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct Serve {
    #[serde(default)]
    pub hosts: Vec<String>,
    /// What a gateway adds in front of every path this repository serves.
    #[serde(default, deserialize_with = "gateway_key")]
    pub prefix: Option<String>,
    /// What a gateway removes from the start of every path this repository serves.
    #[serde(default, deserialize_with = "gateway_key")]
    pub strip: Option<String>,
    /// Documents (spec #21) besides those found by file name, repository-relative. One that
    /// `.gitignore` ignores is read all the same.
    #[serde(default, deserialize_with = "repo_paths")]
    pub documents: Vec<String>,
    /// Whether `meada.toml` has a `[serve]` table, even an empty one: only then are the
    /// repository's documents provider sources (spec #21).
    #[serde(skip)]
    pub declared: bool,
}

/// A `[[base_url]]` entry of `meada.toml` (a Base URL declaration): a consumer whose base URL
/// comes from one of `env` calls the routes served under `dir`, a directory of the same
/// repository.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct BaseUrl {
    #[serde(deserialize_with = "variables")]
    pub env: Vec<String>,
    /// Repository-relative, `/` separated, without a trailing `/`.
    #[serde(deserialize_with = "repo_dir")]
    pub dir: String,
}

/// An image, host or environment key in a chart's values.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct HelmKey {
    #[serde(deserialize_with = "dotted_key")]
    pub key: String,
}

pub type HelmEnv = HelmKey;

/// A call that builds an image from inputs written in the same document.
#[derive(Deserialize, serde::Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BuilderTemplate {
    pub files: Option<String>,
    #[serde(deserialize_with = "pattern_path")]
    pub at: String,
    #[serde(deserialize_with = "plain_path")]
    pub callee: String,
    pub calls: String,
    #[serde(deserialize_with = "plain_path")]
    pub inputs: String,
    #[serde(deserialize_with = "template")]
    pub image: String,
    #[serde(default, deserialize_with = "optional_template")]
    pub context: Option<String>,
    #[serde(default, deserialize_with = "optional_template")]
    pub dockerfile: Option<String>,
    #[serde(default)]
    pub skip: std::collections::BTreeMap<String, Vec<String>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BuilderStep {
    Key(String),
    Index(usize),
    AnyKey,
    AnyIndex,
}

/// A config-values path, with optional wildcards for a builder's match.
pub fn builder_path(mut path: &str, wildcards: bool) -> Option<Vec<BuilderStep>> {
    let mut steps = Vec::new();
    while !path.is_empty() {
        if let Some(rest) = path.strip_prefix('[') {
            if rest.starts_with('"') {
                let mut strings = serde_json::Deserializer::from_str(rest).into_iter::<String>();
                let key = strings.next()?.ok()?;
                path = rest[strings.byte_offset()..].strip_prefix(']')?;
                steps.push(BuilderStep::Key(key));
            } else {
                let (index, rest) = rest.split_once(']')?;
                steps.push(if wildcards && index == "*" {
                    BuilderStep::AnyIndex
                } else {
                    if !index.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    BuilderStep::Index(index.parse().ok()?)
                });
                path = rest;
            }
        } else {
            let end = path.find(['.', '[']).unwrap_or(path.len());
            let key = &path[..end];
            steps.push(if wildcards && key == "*" {
                BuilderStep::AnyKey
            } else {
                if key.is_empty() || key.contains(['*', ']']) {
                    return None;
                }
                BuilderStep::Key(key.into())
            });
            path = &path[end..];
        }
        if let Some(rest) = path.strip_prefix('.') {
            if rest.is_empty() || rest.starts_with('[') {
                return None;
            }
            path = rest;
        } else if !path.is_empty() && !path.starts_with('[') {
            return None;
        }
    }
    (!steps.is_empty()).then_some(steps)
}

fn read_path<'de, D: Deserializer<'de>>(d: D, wildcards: bool) -> Result<String, D::Error> {
    let path = String::deserialize(d)?;
    builder_path(&path, wildcards)
        .map(|_| path)
        .ok_or_else(|| D::Error::custom(Msg::NotBuilderPath.text()))
}
fn pattern_path<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    read_path(d, true)
}
fn plain_path<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    read_path(d, false)
}

fn template<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let text = String::deserialize(d)?;
    let mut rest = text.as_str();
    while let Some(at) = rest.find(['{', '}']) {
        let field = rest[at..].strip_prefix('{').and_then(|s| s.split_once('}'));
        let Some((field, tail)) = field else {
            return Err(D::Error::custom(Msg::NotBuilderTemplate.text()));
        };
        if field.contains('{') || field.split('|').next().unwrap_or("").is_empty() {
            return Err(D::Error::custom(Msg::NotBuilderTemplate.text()));
        }
        rest = tail;
    }
    Ok(text)
}
fn optional_template<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    template(d).map(Some)
}

/// A path of keys written `a.b`: no segment empty or holding `*`.
fn dotted_key<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let key = String::deserialize(d)?;
    match key.split('.').any(|s| s.is_empty() || s.contains('*')) {
        true => Err(D::Error::custom(Msg::NotDottedKey.text())),
        false => Ok(key),
    }
}

/// A `[[channel_client]]` entry of `meada.toml` (a Client declaration): a call that resolves to
/// `call` produces to or consumes from a channel of `broker`, named by the value at `topic`.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ChannelClient {
    /// An external function by its import path and name (`example.com/acme/flow.NewProducer`),
    /// or a definition of the repository by its file and qualified name
    /// (`svc/kafka/client.go::Client.Consume`).
    #[serde(deserialize_with = "client_call")]
    pub call: String,
    pub role: ClientRole,
    pub broker: Broker,
    pub topic: TopicAt,
}

impl ChannelClient {
    /// The definition of the repository `call` names: its file and qualified name.
    pub fn definition(&self) -> Option<(&str, &str)> {
        self.call.split_once("::")
    }

    /// The external function `call` names: its import path and name.
    pub fn external(&self) -> Option<(&str, &str)> {
        external_call(&self.call)
    }
}

/// `<import path>.<Name>`: the path holds a `/`, the name none and is not empty.
fn external_call(call: &str) -> Option<(&str, &str)> {
    let (path, name) = call.rsplit_once('.')?;
    (path.contains('/') && !name.is_empty() && !name.contains('/') && !call.contains("::"))
        .then_some((path, name))
}

/// A `call` in one of its two forms; a bare `Type.method` names no package and is refused.
fn client_call<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let call = String::deserialize(d)?;
    let defined = call
        .split_once("::")
        .is_some_and(|(file, name)| !file.is_empty() && !name.is_empty());
    match defined || external_call(&call).is_some() {
        true => Ok(call),
        false => Err(D::Error::custom(Msg::NotClientCall.text())),
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum ClientRole {
    Producer,
    Consumer,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Broker {
    Kafka,
}

impl Broker {
    /// The broker kind as a channel contract names it.
    pub fn name(self) -> &'static str {
        match self {
            Broker::Kafka => "kafka",
        }
    }
}

/// Where a declared call holds its topic: argument `arg`, or its field `field` when the
/// argument is a composite literal. Written `"<n>"` or `"<n>.<Field>"`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TopicAt {
    pub arg: usize,
    pub field: Option<String>,
}

impl<'de> Deserialize<'de> for TopicAt {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let written = String::deserialize(d)?;
        let (arg, field) = match written.split_once('.') {
            Some((arg, field)) => (arg, Some(field)),
            None => (written.as_str(), None),
        };
        let identifier = |f: &str| {
            let mut chars = f.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        let arg = (!arg.is_empty() && arg.bytes().all(|b| b.is_ascii_digit()))
            .then(|| arg.parse::<usize>().ok())
            .flatten();
        match (arg, field) {
            (Some(arg), None) => Ok(TopicAt { arg, field: None }),
            (Some(arg), Some(field)) if identifier(field) => Ok(TopicAt {
                arg,
                field: Some(field.into()),
            }),
            _ => Err(D::Error::custom(Msg::NotTopicPosition.text())),
        }
    }
}

/// One or more variable names.
fn variables<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let names = Vec::<String>::deserialize(d)?;
    match names.is_empty() || names.iter().any(String::is_empty) {
        true => Err(D::Error::custom(Msg::Empty.text())),
        false => Ok(names),
    }
}

/// A directory of the repository written as `a/b`: one trailing `/` is dropped; empty, `.`,
/// `..` or empty segments, a leading `/` and `\` are refused (`.` alone would be the whole
/// repository, which `[serve]` covers).
fn repo_dir<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let written = String::deserialize(d)?;
    let dir = written.strip_suffix('/').unwrap_or(&written);
    if dir.is_empty() {
        return Err(D::Error::custom(Msg::Empty.text()));
    }
    let loose = |s: &str| matches!(s, "" | "." | "..");
    match dir.starts_with('/') || dir.contains('\\') || dir.split('/').any(loose) {
        true => Err(D::Error::custom(Msg::NotRepoDir.text())),
        false => Ok(dir.into()),
    }
}

/// A `[serve]` table that is present: `declared` is set.
pub fn declared<'de, D: Deserializer<'de>>(d: D) -> Result<Serve, D::Error> {
    let serve = Serve::deserialize(d)?;
    Ok(Serve {
        declared: true,
        ..serve
    })
}

impl Serve {
    /// The path a gateway serves a route at, with the reason (see `gateway_path`), for the
    /// repository's `[serve]` prefix and strip.
    pub fn gateway_path(&self, code_path: &str) -> Option<(String, String)> {
        gateway_path(self.prefix.as_deref(), self.strip.as_deref(), code_path)
    }
}

/// The path a gateway serves a route at, with the reason: `prefix` followed by the route's
/// `code_path` without `strip` (only when it starts with `strip`, whole segments). `None`
/// when no rewrite applies. Code routes use the `[serve]` pair; the routes of a document
/// (spec #21) use the path of a `servers` URL as the prefix and the `[serve]` strip.
pub fn gateway_path(
    prefix: Option<&str>,
    strip: Option<&str>,
    code_path: &str,
) -> Option<(String, String)> {
    let prefix = prefix.filter(|p| !p.is_empty());
    let strip = strip.filter(|s| !s.is_empty());
    let stripped = strip.and_then(|s| {
        let rest = code_path.strip_prefix(s)?;
        (rest.is_empty() || rest.starts_with('/')).then_some((s, rest))
    });
    let rest = stripped.map_or(code_path, |(_, rest)| rest);
    let path = format!("{}{rest}", prefix.unwrap_or(""));
    let path = if path.is_empty() { "/".into() } else { path };
    let reasons: Vec<String> = [
        prefix.map(|p| format!("gateway prefix {p}")),
        stripped.map(|(s, _)| format!("gateway strip {s}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!reasons.is_empty() && path != code_path).then(|| (path, reasons.join(", ")))
}

/// Repository-relative paths: none may be absolute or climb out with `..`. `.` segments and
/// doubled `/` are dropped.
fn repo_paths<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let mut paths = Vec::new();
    for path in Vec::<String>::deserialize(d)? {
        let segments: Vec<&str> = path.split('/').collect();
        if path.starts_with('/') || segments.contains(&"..") {
            return Err(D::Error::custom(Msg::NotInRepository.text()));
        }
        paths.push(
            segments
                .into_iter()
                .filter(|s| !matches!(*s, "" | "."))
                .collect::<Vec<_>>()
                .join("/"),
        );
    }
    Ok(paths)
}

/// A `[serve]` rewrite: it must start with `/`, and is normalized like a path with its
/// trailing `/` dropped; `/` alone is no rewrite.
fn gateway_key<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let Some(value) = Option::<String>::deserialize(d)? else {
        return Ok(None);
    };
    if !value.starts_with('/') {
        return Err(D::Error::custom(Msg::NoLeadingSlash.text()));
    }
    Ok(Some(
        crate::http::normalize_path(&value)
            .trim_end_matches('/')
            .into(),
    ))
}

/// A shared thing the repository reads or writes, such as a database table or a bucket.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    /// A lowercase identifier with no meaning to Meada: `postgres`, `s3-bucket`.
    #[serde(deserialize_with = "kind")]
    pub kind: String,
    #[serde(deserialize_with = "not_empty")]
    pub id: String,
    pub role: Role,
    /// The symbols that do the access, as `<path>::<qualified name>` of this repository.
    #[serde(default)]
    pub via: Vec<String>,
}

#[derive(Deserialize, serde::Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Read,
    Write,
    ReadWrite,
}

impl Role {
    /// Every role, in the order a form lists them.
    pub const ALL: [Role; 3] = [Role::Read, Role::Write, Role::ReadWrite];

    pub fn writes(self) -> bool {
        self != Role::Read
    }

    pub fn reads(self) -> bool {
        self != Role::Write
    }
}

/// Lowercase ASCII letters, digits and hyphens, starting with a letter.
fn kind<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let kind = String::deserialize(d)?;
    let mut chars = kind.chars();
    let valid = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    match valid {
        true => Ok(kind),
        false => Err(D::Error::custom(Msg::NotLowercase.text())),
    }
}

fn not_empty<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = String::deserialize(d)?;
    match value.is_empty() {
        true => Err(D::Error::custom(Msg::Empty.text())),
        false => Ok(value),
    }
}

/// The most characters an entry's `owner` may hold.
// ponytail: an owner names one OIDC group, so 256 characters is ample; a longer name is refused
// where it is read (ADR 0015).
pub const OWNER_MAX: usize = 256;

/// What an `owner` may not be (ADR 0015): empty, over `OWNER_MAX` characters, holding a control
/// character (Unicode category Cc) or with whitespace at either end.
pub fn owner_problem(name: &str) -> Option<Msg<'static>> {
    let padded = name.chars().next().is_some_and(char::is_whitespace)
        || name.chars().next_back().is_some_and(char::is_whitespace);
    if name.is_empty() {
        Some(Msg::Empty)
    } else if name.chars().count() > OWNER_MAX {
        Some(Msg::OwnerTooLong)
    } else if name.chars().any(char::is_control) {
        Some(Msg::OwnerControl)
    } else if padded {
        Some(Msg::OwnerPadded)
    } else {
        None
    }
}

/// One string that `owner_problem` accepts; an array or a number is not an owner.
fn owner<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let toml::Value::String(name) = toml::Value::deserialize(d)? else {
        return Err(D::Error::custom(Msg::OwnerNotString.text()));
    };
    match owner_problem(&name) {
        Some(problem) => Err(D::Error::custom(problem.text())),
        None => Ok(Some(name)),
    }
}

/// The most characters a GitHub login holds.
// ponytail: GitHub's own bound on a login.
pub const ADDED_BY_MAX: usize = 39;

/// What an `added_by` may not be (#330): empty, over `ADDED_BY_MAX` characters or holding
/// anything but lowercase ASCII letters, digits, `-` and `_`, so a login has one canonical text.
pub fn added_by_problem(login: &str) -> Option<Msg<'static>> {
    if login.is_empty() {
        Some(Msg::Empty)
    } else if login.chars().count() > ADDED_BY_MAX {
        Some(Msg::AddedByTooLong)
    } else if !login
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
    {
        Some(Msg::AddedByChars)
    } else {
        None
    }
}

/// One string that `added_by_problem` accepts; an array or a number is not a login.
fn added_by<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let toml::Value::String(login) = toml::Value::deserialize(d)? else {
        return Err(D::Error::custom(Msg::AddedByNotString.text()));
    };
    match added_by_problem(&login) {
        Some(problem) => Err(D::Error::custom(problem.text())),
        None => Ok(Some(login)),
    }
}

/// Whether `text` is a time as a version records it: `YYYY-MM-DDTHH:MM:SSZ`.
pub fn is_time(text: &str) -> bool {
    let shape = "dddd-dd-ddTdd:dd:ddZ";
    text.len() == shape.len()
        && (text.bytes().zip(shape.bytes())).all(|(b, s)| {
            if s == b'd' {
                b.is_ascii_digit()
            } else {
                b == s
            }
        })
}

/// One string that `is_time` accepts; a TOML date-time is not one.
fn added_by_time<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    match toml::Value::deserialize(d)? {
        toml::Value::String(time) if is_time(&time) => Ok(Some(time)),
        _ => Err(D::Error::custom(Msg::AddedByTimeShape.text())),
    }
}

/// A `[[repository]]`: `serve` and `resource` take the shapes of `meada.toml`'s, `peer` that
/// of its `[[peer]]` without `path` (the manifest locates every repository).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryFile {
    pub repo: String,
    pub path: String,
    /// The OIDC group that answers for the repository (ADR 0015): entry metadata of a workspace
    /// version, not a block; nothing here reads it to decide anything.
    #[serde(default, deserialize_with = "owner")]
    pub owner: Option<String>,
    /// The GitHub login that added the entry (#330): metadata like `owner`, attribution and no
    /// grant. Under the GitHub grant provider `authorize` reads it to decide a write (#333) and
    /// the role check excludes an addition whose adder holds no accepted role (#331).
    #[serde(default, deserialize_with = "added_by")]
    pub added_by: Option<String>,
    /// When the console wrote `added_by` (#454), `YYYY-MM-DDTHH:MM:SSZ`: `compose_entries` stamps
    /// it, and the role check treats an `added_by` without one, or written before the GitHub
    /// grant provider's first permissions set, as `unattributed`.
    #[serde(default, deserialize_with = "added_by_time")]
    pub added_by_time: Option<String>,
    #[serde(default, deserialize_with = "declared")]
    pub serve: Serve,
    #[serde(default, rename = "resource")]
    pub resources: Vec<Resource>,
    #[serde(default, rename = "peer")]
    pub peers: Vec<EntryPeer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryPeer {
    pub repo: String,
    #[serde(default)]
    pub base_url_env: Vec<String>,
}

impl EntryFile {
    /// Its fields as `workspace_version_id` hashes them, `blocks` being its blocks
    /// (`entry_blocks`): the one place the tuple's order is written.
    pub fn version_entry<'a>(&'a self, blocks: &'a Json) -> VersionEntry<'a> {
        (
            &self.repo,
            &self.path,
            blocks,
            self.owner.as_deref(),
            self.added_by.as_deref(),
            self.added_by_time.as_deref(),
        )
    }

    /// Its blocks, as `status` names those a mirror's own `meada.toml` overrides:
    /// `[repository.serve]`, `[[repository.resource]] <kind> <id>`, `[[repository.peer]] <repo>`.
    pub fn blocks(&self) -> Vec<String> {
        let serve = self
            .serve
            .declared
            .then(|| "[repository.serve]".to_string());
        let resources =
            (self.resources.iter()).map(|r| format!("[[repository.resource]] {} {}", r.kind, r.id));
        let peers = (self.peers.iter()).map(|p| format!("[[repository.peer]] {}", p.repo));
        serve.into_iter().chain(resources).chain(peers).collect()
    }
}

/// Why `repo` cannot be the identity of a served repository, checked before any path is built
/// from it: a segment that would leave the directory it is joined to (empty, `.` or `..`), or a
/// `local/` identity. A manifest entry and a generation document (`meada snapshot pull`) share
/// it; each also refuses an identity listed twice.
pub fn identity_problem(repo: &str) -> Option<String> {
    if repo.split('/').any(|s| matches!(s, "" | "." | "..")) {
        return Some(Msg::UnsafeIdentity.text());
    }
    if repo.starts_with("local/") {
        return Some(Msg::LocalIdentity.text());
    }
    None
}

/// Each entry's problem that its identity alone decides, in manifest order: `identity_problem`,
/// else an identity an earlier entry lists already.
pub fn entry_problems<'a>(repos: impl IntoIterator<Item = &'a str>) -> Vec<Option<String>> {
    let mut seen = HashSet::new();
    (repos.into_iter())
        .map(|repo| {
            let twice = !seen.insert(repo);
            identity_problem(repo).or_else(|| twice.then(|| Msg::ListedTwice.text()))
        })
        .collect()
}

/// A named workspace's `[[repository]]` (ADR 0021): the blocks of an entry and nothing the platform
/// owns, so no `path`, `owner`, `added_by` or `added_by_time`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedEntry {
    repo: String,
    #[serde(default, deserialize_with = "declared")]
    serve: Serve,
    #[serde(default, rename = "resource")]
    resources: Vec<Resource>,
    #[serde(default, rename = "peer")]
    peers: Vec<EntryPeer>,
}

/// The text of a named workspace: its `[[repository]]` entries and nothing else.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedEntries {
    #[serde(default, rename = "repository")]
    repositories: Vec<NamedEntry>,
}

/// The keys a named workspace's entry may not set (ADR 0021), as dotted keys of the text.
const NAMED_RESERVED: [&str; 5] = [
    "repository.path",
    "repository.owner",
    "repository.added_by",
    "repository.added_by_time",
    "repository.serve.documents",
];

// ponytail: the longest environment-variable reference a peer's `base_url_env` may hold, in
// bytes.
const ENV_NAME_MAX: usize = 128;

fn env_name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.len() <= ENV_NAME_MAX
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The entries of a named workspace's text `src`, shown as `file` (ADR 0021), at most
/// `max_entries` and `TEXT_MAX` bytes: every problem as the CLI prints them. Each entry's `path`
/// is empty and its `owner` and `added_by` none: a named entry holds neither. `path`, `owner`,
/// `added_by` and `serve.documents` are refused, a peer's `base_url_env` holds names of
/// variables and never a value.
pub fn validate_named(
    file: &str,
    src: &str,
    max_entries: usize,
) -> Result<Vec<EntryFile>, Vec<String>> {
    if src.len() > crate::named::TEXT_MAX {
        let what = Msg::NamedTextTooLong(crate::named::TEXT_MAX).text();
        return Err(vec![format!("{file}: {what}")]);
    }
    if let Ok(table) = DeTable::parse(src) {
        let mut keys = Vec::new();
        flatten(table.get_ref(), "", &mut keys);
        let reserved: Vec<String> = (keys.iter())
            .filter(|(name, _, _)| NAMED_RESERVED.contains(&name.as_str()))
            .map(|(name, _, _)| {
                let key = name.rsplit('.').next().unwrap_or(name);
                error_at(file, src, name, &Msg::NamedReserved(key).text())
            })
            .collect();
        if !reserved.is_empty() {
            return Err(reserved);
        }
    }
    let parsed: NamedEntries = parse(file, src, "meada.workspace.toml").map_err(|e| vec![e])?;
    if parsed.repositories.len() > max_entries {
        let what = Msg::NamedTooMany(max_entries).text();
        return Err(vec![format!("{file}: {what}")]);
    }
    let mut problems = Vec::new();
    for entry in &parsed.repositories {
        if entry.repo.split('/').next() == Some("-") {
            let what = Msg::NamedDashSegment.text();
            problems.push(format!("{file}: {}: {what}", entry.repo));
        }
        for peer in &entry.peers {
            for name in peer.base_url_env.iter().filter(|n| !env_name_ok(n)) {
                let what = Msg::NamedEnvName(name).text();
                problems.push(format!("{file}: {}: {what}", entry.repo));
            }
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let entries = (parsed.repositories.into_iter())
        .map(|e| EntryFile {
            repo: e.repo,
            path: String::new(),
            owner: None,
            added_by: None,
            added_by_time: None,
            serve: e.serve,
            resources: e.resources,
            peers: e.peers,
        })
        .collect();
    checked(entries)
}

/// The text of a workspace: its `[[repository]]` entries and nothing else.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entries {
    #[serde(default, rename = "repository")]
    repositories: Vec<EntryFile>,
}

/// The `[[repository]]` entries of a whole manifest's text, every other key left unread: what
/// `meada workspace import` takes from a file.
#[derive(Deserialize)]
struct Imported {
    #[serde(default, rename = "repository")]
    repositories: Vec<EntryFile>,
}

/// The entries of the workspace text `src`, shown as `file`, or every problem its text decides
/// as the CLI prints them: the parse error (`<file>:<line>: <what>`), or each entry's
/// `<repo>: <problem>`.
pub fn validate(file: &str, src: &str) -> Result<Vec<EntryFile>, Vec<String>> {
    let parsed: Entries = parse(file, src, "meada.workspace.toml").map_err(|e| vec![e])?;
    checked(parsed.repositories)
}

/// `validate` over the `[[repository]]` entries of the manifest text `src` alone: its other
/// top-level keys and sections are not read (`meada workspace import`).
pub fn validate_entries(file: &str, src: &str) -> Result<Vec<EntryFile>, Vec<String>> {
    let parsed: Imported = parse(file, src, "meada.workspace.toml").map_err(|e| vec![e])?;
    checked(parsed.repositories)
}

/// The entry-only validation of `meada workspace import`, including the file prefix on
/// identity errors. Other top-level keys are ignored; the CLI separately reports its notes.
pub fn validate_import(file: &str, src: &str) -> Result<Vec<EntryFile>, Vec<String>> {
    validate_entries(file, src).map_err(|problems| {
        problems
            .into_iter()
            .map(|problem| {
                if problem.starts_with(file) {
                    problem
                } else {
                    format!("{file}: {problem}")
                }
            })
            .collect()
    })
}

/// `entries`, or each one's `<repo>: <problem>` that its identity decides.
fn checked(entries: Vec<EntryFile>) -> Result<Vec<EntryFile>, Vec<String>> {
    let problems = entry_problems(entries.iter().map(|e| e.repo.as_str()));
    let problems: Vec<String> = (entries.iter().zip(problems))
        .filter_map(|(e, problem)| Some(format!("{}: {}", e.repo, problem?)))
        .collect();
    match problems.is_empty() {
        true => Ok(entries),
        false => Err(problems),
    }
}

/// `src`, the content of `file`, parsed as `T`; an error names the file, the line and the key,
/// `name` being the kind of file the key belongs to (`meada.toml`, `meada.workspace.toml`).
pub fn parse<T: DeserializeOwned>(file: &str, src: &str, name: &str) -> Result<T, String> {
    toml::from_str(src).map_err(|e| {
        let at = e.span().map_or(0, |s| s.start);
        let line = line_of(src, at);
        let what = describe(src, at, e.message(), name);
        format!("{file}:{line}: {what}")
    })
}

/// The 1-based line of the byte offset `at` in `src`.
pub fn line_of(src: &str, at: usize) -> usize {
    src[..at.min(src.len())].matches('\n').count() + 1
}

/// An error about the dotted `key` of `src`, the content of `file`, as `parse` words one: the
/// file, the line of the key (of its table when the key is absent, its default being the
/// problem; of the file when neither is there), the key and the message.
pub fn error_at(file: &str, src: &str, key: &str, message: &str) -> String {
    let mut keys = Vec::new();
    if let Ok(table) = DeTable::parse(src) {
        flatten(table.get_ref(), "", &mut keys);
    }
    let start = |key: &str| {
        let found = keys.iter().find(|(name, _, _)| name == key);
        found.map(|(_, span, _)| span.start)
    };
    let at = start(key).or_else(|| start(parent(key))).unwrap_or(0);
    format!("{file}:{}: `{key}`: {message}", line_of(src, at))
}

/// The error message with the dotted key it is about.
fn describe(src: &str, at: usize, message: &str, file: &str) -> String {
    // A syntax error leaves no table to find the key in.
    let Ok(table) = DeTable::parse(src) else {
        return message.to_string();
    };
    let mut keys = Vec::new();
    flatten(table.get_ref(), "", &mut keys);
    // Parents come before their children, so the last key around `at` is the innermost.
    let around = keys
        .iter()
        .rfind(|(_, key, value)| key.contains(&at) || value.contains(&at))
        .map(|(name, _, _)| name.as_str());
    let field = message
        .split('`')
        .nth(1)
        .filter(|_| message.starts_with("unknown field") || message.starts_with("missing field"));
    match (field, around) {
        (Some(field), parent) if message.starts_with("missing field") => {
            Msg::KeyMissing(&qualify(parent.unwrap_or(""), field)).text()
        }
        (Some(_), Some(key)) => Msg::KeyUnknown { key, file }.text(),
        // Serde quotes the written value in `invalid type`, `invalid value` and `unknown
        // variant`; a secret pasted under the wrong key must not reach a log. Meada's own rule
        // errors name the key and the rule only, so what reaches the fallback quotes nothing.
        (_, Some(key)) if message.starts_with("invalid type") => Msg::WrongType {
            key,
            expected: expected_kind(message),
        }
        .text(),
        (_, Some(key)) if message.starts_with("invalid value") => Msg::InvalidValue(key).text(),
        (_, Some(key)) if message.starts_with("unknown variant") => Msg::UnknownVariant {
            key,
            accepted: &accepted_variants(message),
        }
        .text(),
        (_, Some(key)) => format!("`{key}`: {message}"),
        (_, None) => Msg::NoKey.text(),
    }
}

/// The variants serde's `unknown variant` message lists after `, expected `: the schema's own
/// names, never the written value (which comes first, and may itself hold a backtick).
fn accepted_variants(message: &str) -> Vec<&str> {
    let Some((_, expected)) = message.rsplit_once(", expected ") else {
        return Vec::new();
    };
    expected.split('`').skip(1).step_by(2).collect()
}

/// The kind of value serde's `invalid type` message expected, in words that carry no value.
fn expected_kind(message: &str) -> Kind {
    let expected = message.rsplit_once(", expected ").map_or("", |(_, e)| e);
    let number = |prefix: char| {
        expected
            .strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    match expected {
        e if e.starts_with("struct") || e.starts_with("a map") || e == "map" => Kind::Table,
        e if e.contains("sequence") || e.starts_with("a tuple") => Kind::Array,
        "a string" | "a borrowed string" | "a character" => Kind::String,
        "a boolean" => Kind::Boolean,
        "f32" | "f64" => Kind::Float,
        "usize" | "isize" => Kind::Integer,
        _ if number('i') || number('u') => Kind::Integer,
        _ => Kind::Other,
    }
}

/// Every key of `table` with its dotted name, key span and value span; a table's keys follow
/// the table itself.
fn flatten(table: &DeTable, prefix: &str, out: &mut Vec<(String, Range<usize>, Range<usize>)>) {
    for (key, value) in table.iter() {
        let name = qualify(prefix, key.get_ref());
        out.push((name.clone(), key.span(), value.span()));
        match value.get_ref() {
            DeValue::Table(inner) => flatten(inner, &name, out),
            DeValue::Array(items) => {
                for item in items.iter() {
                    if let DeValue::Table(inner) = item.get_ref() {
                        flatten(inner, &name, out);
                    }
                }
            }
            _ => {}
        }
    }
}
