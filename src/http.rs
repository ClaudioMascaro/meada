use std::collections::{BTreeMap, HashMap, HashSet};

use crate::config::gateway_path;
use crate::contract::{
    ContractKind, Ends, Found, Lead, Level, Link, Pair, Reading, Role, Search, Site, View, shown,
};
use crate::entry::EntryKind;
use crate::index::{self, Consumer, Export as IndexExport, Gateway, Indexed, Provider};
use crate::lang::{Depends, Limit, Part, Value, literal, property};
use crate::literals::Literals;
use crate::msg::Msg;
use crate::resolve::Code;
use crate::shape::{self, Shape};
use crate::workspace::Repository;
use meada_core::export::Unmatched;

mod csharp;
pub(crate) mod documents;
mod go;
mod iac;
mod infrastructure;
mod java;
mod join;
mod kotlin;
mod python;
mod rust;
mod swift;
mod ts;
pub(crate) use infrastructure::{Prepared, base_url};
pub(crate) use ts::Config as AppConfig;
#[cfg(test)]
pub(crate) use ts::app_config_probe;
pub(crate) use ts::{INCLUDE_DEPTH, INCLUDES, IncludeReason, config_inputs};

pub use meada_core::http::{PARAM, normalize_path};

const ANY: &str = "ANY";

pub struct Http;

fn handler(exports: &[IndexExport], site: &str) -> bool {
    let Some((repo, rest)) = site.split_once("::") else {
        return false;
    };
    rest.split_once("::")
        .is_some_and(|(_, handler)| !handler.is_empty())
        && exports
            .iter()
            .find(|e| e.repository == repo)
            .is_some_and(|e| e.document_of(site).is_none())
}

pub fn contract(method: &str, path: &str) -> String {
    format!("http::{}::{}", method.to_uppercase(), normalize_path(path))
}

const METHODS: &[&str] = &["GET", "HEAD", "POST", "PUT", "DELETE", "PATCH", "OPTIONS"];

#[derive(Default)]
struct Read {
    contract: Option<String>,
    via: Option<String>,
    method: Option<String>,
    fragments: Vec<String>,
    lead: Option<Lead>,
    bare_env: bool,
}

fn fetch(args: &[Value]) -> Option<Read> {
    let mut read = locate(args)?;
    if read.contract.is_none() {
        read.method = self::method(args.get(1))
            .ok()
            .flatten()
            .map(|m| m.to_uppercase());
        if let Some(Value::Str(parts)) = args.first() {
            read.fragments = fragments(parts);
        }
    }
    Some(read)
}

fn fetches(args: &[Value]) -> Option<Vec<Read>> {
    let Some(Value::Str(parts)) = args.first() else {
        return Some(vec![fetch(args)?]);
    };
    let Some((Part::EnvOr(var, default), tail)) = parts.split_first() else {
        return Some(vec![fetch(args)?]);
    };
    let with = |mut head: Vec<Part>| {
        head.extend(tail.iter().cloned());
        let mut args = args.to_vec();
        args[0] = Value::Str(head);
        args
    };
    let mut through = fetch(&with(vec![Part::Env(var.clone())]))?;
    let mut default = default.clone();
    if let (Some(Part::Text(end)), Some(Part::Text(next))) = (default.last_mut(), tail.first())
        && next.starts_with('/')
    {
        *end = end.trim_end_matches('/').to_string();
    }
    let by_default =
        fetch(&with(default)).filter(|d| d.via.as_deref().is_some_and(|v| v.starts_with("host:")));
    Some(match by_default {
        Some(host) => {
            let via = (through.via.as_deref()).zip(host.via.as_deref());
            through.via = via.map(|(env, host)| format!("{env}|{host}"));
            let mut host = host;
            host.via = host.via.map(|v| format!("{v}{DEFAULT}"));
            vec![through, host]
        }
        None => vec![through],
    })
}

const CLIENT_VIA: &str = "client:";

const PROXY_VIA: &str = " through proxy endpoint ";

const DEFAULT: &str = "|default";

/// `handler`/`absent` on every route whose site is no handler: it needs every document of the
/// workspace, which a reader does not have.
fn absent_handlers(exports: &mut [IndexExport]) {
    let absent: Vec<(usize, usize)> = (exports.iter().enumerate())
        .flat_map(|(e, export)| {
            let routes = export.providers.iter().enumerate();
            let routes = routes.filter(|(_, p)| route(&p.contract).is_some());
            let absent = routes.filter(|(_, p)| !handler(exports, &p.site));
            absent.map(move |(p, _)| (e, p))
        })
        .collect();
    for (e, p) in absent {
        let provider = &mut exports[e].providers[p];
        let mark = Pair::HandlerAbsent.read("", &provider.site);
        provider.marks.push(mark);
    }
}

fn keep_applicable(exports: &mut [IndexExport]) {
    let served: HashSet<String> = (exports.iter().flat_map(|e| &e.providers))
        .flat_map(|p| &p.hosts)
        .map(|(host, _)| host.to_lowercase())
        .collect();
    let served = |host: &str| {
        host.strip_prefix("host:")
            .is_some_and(|h| served.contains(h))
    };
    let twin = |via: &str| via.ends_with(DEFAULT) || via.contains('|');
    for export in exports {
        // The twin that stays carries the marks of the one that leaves.
        let mut marks: HashMap<String, Vec<Reading>> = HashMap::new();
        for c in &export.consumers {
            if c.via.as_deref().is_some_and(twin) {
                let joined = marks.entry(c.site.clone()).or_default();
                joined.extend(c.marks.iter().cloned());
            }
        }
        export.consumers.retain_mut(|c| {
            let Some(via) = c.via.as_deref() else {
                return true;
            };
            let (keep, via) = match (via.strip_suffix(DEFAULT), via.split_once('|')) {
                (Some(host), _) => (served(host), host.to_string()),
                (None, Some((env, host))) => (!served(host), env.to_string()),
                (None, None) => return true,
            };
            c.via = Some(via);
            if keep && let Some(joined) = marks.get(&c.site) {
                c.marks.extend(joined.iter().cloned());
                meada_core::marks::settle(&mut c.marks);
            }
            keep
        });
        (export.consumers)
            .sort_by(|a, b| (&a.site, &a.contract, &a.via).cmp(&(&b.site, &b.contract, &b.via)));
    }
}

fn fragments(parts: &[Part]) -> Vec<String> {
    const GAP: &str = "\0";
    let text: String = parts
        .iter()
        .map(|p| match p {
            Part::Text(t) => t.as_str(),
            _ => GAP,
        })
        .collect();
    let path = match text.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("", |at| &rest[at..]),
        None => &text,
    };
    let path = path.split(['?', '#']).next().unwrap_or("");
    let path = match path.ends_with(GAP) {
        true => path,
        false => path.trim_end_matches('/'),
    };
    (path.split(GAP).filter(|f| !f.is_empty()))
        .map(str::to_string)
        .collect()
}

/// The test file name `path` matches, `None` for any other file. A file two names match takes
/// the first, in the order they are listed here.
// ponytail: only the conventions the ticket names (#620), not `*Test.java` or `*Tests.cs`; add
// one when a repository needs it, or let it set `test_routes`.
pub(crate) fn is_test_file(path: &str) -> Option<&'static str> {
    let parts: Vec<&str> = path.split('/').collect();
    let (name, dirs) = parts.split_last()?;
    let python = name.ends_with(".py");
    [
        ("_test.go", name.ends_with("_test.go")),
        (".test.", name.contains(".test.")),
        (".spec.", name.contains(".spec.")),
        ("test_*.py", python && name.starts_with("test_")),
        ("*_test.py", name.ends_with("_test.py")),
        ("tests/", dirs.contains(&"tests")),
        ("__tests__/", dirs.contains(&"__tests__")),
        ("src/test/", dirs.windows(2).any(|w| w == ["src", "test"])),
    ]
    .into_iter()
    .find_map(|(pattern, matched)| matched.then_some(pattern))
}

/// The test file name the file of `site`, a site of `repository`, matches.
pub(crate) fn test_file(site: &str, repository: &str) -> Option<&'static str> {
    path_of(site, repository).and_then(is_test_file)
}

/// Moves each route in a test file out of `providers` into `excluded`.
// ponytail: the entry holds what the provider held here: no later pass (a document's shape and
// operations, the gateway forms, `absent_handlers`) reaches it, so its level can differ from a kept
// route's, and a call that fits it only through a gateway form does not read `fits-excluded`; run
// those passes over `excluded` too when a repository behind a gateway needs that word.
fn drop_test_providers(repo: &Repository, export: &mut IndexExport) {
    let mut dropped = HashSet::new();
    export.providers.retain(|p| {
        let taken = route(&p.contract).and_then(|_| test_file(&p.site, &repo.identity));
        if let Some(pattern) = taken {
            dropped.insert(format!("{}::{}", p.site, p.contract));
            export.excluded.push((p.clone(), pattern));
        }
        taken.is_none()
    });
    export
        .entry_points
        .retain(|e| !dropped.contains(&e.identity));
}

pub(crate) fn base_variable(c: &Consumer) -> Option<&str> {
    if c.contract.as_deref().and_then(route).is_none()
        && !matches!(
            c.identity,
            Some(crate::contract::ReceiverIdentity::HttpBase { .. })
        )
    {
        return None;
    }
    let via = c.via.as_deref()?;
    via.split_once(PROXY_VIA)
        .map_or(via, |(v, _)| v)
        .strip_prefix("env:")
}

fn route(contract: &str) -> Option<(&str, &str)> {
    contract.strip_prefix("http::")?.split_once("::")
}

/// Where `meada.toml` sets the gateway a route is served behind: the `at` of its form.
const SERVE_AT: &str = "meada.toml#serve";

fn gateway_contracts(provider: &Provider) -> impl Iterator<Item = (String, &Gateway)> {
    let method = route(&provider.contract).map(|(method, _)| method);
    (provider.gateways.iter()).filter_map(move |g| Some((contract(method?, &g.path), g)))
}

fn fits(provided: &str, wanted: &str) -> bool {
    provided == wanted
        || matches!((route(provided), route(wanted)), (Some((ANY, p)), Some((_, w))) if p == w)
}

fn serves(provider: &Provider, contract: &str) -> bool {
    fits(&provider.contract, contract)
        || gateway_contracts(provider).any(|(g, _)| fits(&g, contract))
}

fn drift(links: &mut [Link], exports: &[IndexExport]) {
    let mut consumers: HashMap<(&str, Option<&str>), Vec<Option<&Shape>>> = HashMap::new();
    for c in exports.iter().flat_map(|e| &e.consumers) {
        let key = (c.site.as_str(), c.contract.as_deref());
        consumers.entry(key).or_default().push(c.shape.as_ref());
    }
    let read = |site, contract| match consumers.get(&(site, contract))?.as_slice() {
        [first, rest @ ..] if rest.iter().all(|s| s == first) => *first,
        _ => None,
    };
    let mut providers: HashMap<&str, Vec<&Provider>> = HashMap::new();
    for p in exports.iter().flat_map(|e| &e.providers) {
        if p.shape.is_some() && route(&p.contract).is_some() {
            providers.entry(p.site.as_str()).or_default().push(p);
        }
    }
    for link in links {
        if link.level == Level::Ambiguous || route(&link.contract).is_none() {
            continue;
        }
        let site = link.consumer.as_str();
        let Some(consumer) = read(site, Some(&link.contract)).or_else(|| read(site, None)) else {
            continue;
        };
        let served = (providers.get(link.provider.as_str()).into_iter().flatten())
            .find(|p| serves(p, &link.contract));
        if let Some(provider) = served.and_then(|p| p.shape.as_ref()) {
            link.drift = shape::drift(provider, consumer);
        }
    }
}

fn route_path<'a>(contract: &'a str, method: Option<&str>) -> Option<&'a str> {
    let (route_method, path) = route(contract)?;
    method
        .is_none_or(|m| m == route_method || route_method == ANY)
        .then_some(path)
}

fn route_fits(contract: &str, method: Option<&str>, fragments: &[String]) -> bool {
    let Some(mut path) = route_path(contract, method) else {
        return false;
    };
    for fragment in fragments {
        match path.find(fragment.as_str()) {
            Some(at) => path = &path[at + fragment.len()..],
            None => return false,
        }
    }
    true
}

fn tail_fits(contract: &str, method: Option<&str>, known: &str) -> bool {
    let Some(path) = route_path(contract, method) else {
        return false;
    };
    known == "/" || path.match_indices('/').any(|(at, _)| path[at..] == *known)
}

fn locate(args: &[Value]) -> Option<Read> {
    let method = method(args.get(1)).ok()?;
    let parts = match args.first() {
        Some(Value::Str(parts)) if parts.iter().any(|p| p.parameter().is_some()) => return None,
        Some(Value::Str(parts)) => parts,
        Some(Value::Ref(_)) => return None,
        _ => return Some(Read::default()),
    };
    if parts.iter().any(|p| {
        matches!(
            p,
            Part::StripStart | Part::StripEnd(_) | Part::RecordValues { .. }
        )
    }) {
        return Some(Read::default());
    }
    let end = parts.iter().rposition(|p| {
        !matches!(p, Part::QuerySuffix) && !matches!(p, Part::Text(t) if t.is_empty())
    });
    let path_parts = end.map_or(&[][..], |end| &parts[..=end]);
    if path_parts.is_empty() || path_parts.iter().any(|p| matches!(p, Part::QuerySuffix)) {
        return Some(Read::default());
    }
    let (via, path, lead) = match path_parts.split_first() {
        Some((Part::Env(var) | Part::EnvOr(var, _), rest)) => {
            let via = Some(format!("env:{var}"));
            let path = render(rest);
            if path.is_empty() || path.starts_with(['?', '#']) {
                return Some(Read {
                    via,
                    bare_env: true,
                    ..Read::default()
                });
            }
            (via, Some(path), None)
        }
        _ => {
            let url = render(path_parts);
            match url.split_once("://") {
                Some((_, rest)) => {
                    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
                    let host = &rest[..end];
                    if host.contains(PARAM) || host.is_empty() {
                        (None, None, None)
                    } else {
                        let via = format!("host:{}", host.to_lowercase());
                        (Some(via), Some(rest[end..].to_string()), None)
                    }
                }
                None if !matches!(parts.first(), Some(p) if unknown(p)) => (None, Some(url), None),
                None => {
                    let rest =
                        render(&path_parts[path_parts.iter().take_while(|p| unknown(p)).count()..]);
                    let lead = rest.is_empty() || rest.starts_with(['/', '?', '#']);
                    let lead = lead.then(|| Lead {
                        limit: match &path_parts[0] {
                            Part::Limit(limit) => limit.clone(),
                            _ => Limit::Other,
                        },
                        path: normalize_path(&rest),
                    });
                    (None, None, lead)
                }
            }
        }
    };
    let path = path.filter(|p| p.is_empty() || p.starts_with(['/', '?', '#']));
    Some(Read {
        contract: method
            .zip(path)
            .map(|(method, path)| contract(&method, &path)),
        via,
        lead,
        ..Read::default()
    })
}

fn unknown(part: &Part) -> bool {
    matches!(
        part,
        Part::Hole | Part::Read { .. } | Part::Invoke { .. } | Part::Limit(_)
    )
}

pub(in crate::http) fn client_base() -> Vec<Part> {
    vec![Part::Limit(Limit::ClientBase)]
}

pub(in crate::http) fn rooted_over_unread(base: &[Part], url: &Value) -> bool {
    let rooted = |t: &str| t.starts_with('/') && !t.starts_with("//");
    matches!(url, Value::Str(parts) if matches!(parts.first(), Some(Part::Text(t)) if rooted(t)))
        && base.first().is_some_and(unknown)
        && !(base.iter()).any(|p| matches!(p, Part::Text(t) if t.contains("://")))
}

fn method(init: Option<&Value>) -> Result<Option<String>, Depends> {
    let Some(init) = init else {
        return Ok(Some("GET".into()));
    };
    let value = match init {
        Value::Object(properties) => match property(properties, "method")? {
            Some(value) => value,
            None => return Ok(Some("GET".into())),
        },
        value => value,
    };
    match value {
        Value::Str(parts) if parts.iter().any(|p| p.parameter().is_some()) => Err(Depends),
        Value::Str(parts) => Ok(literal(parts)),
        Value::Ref(_) => Err(Depends),
        Value::Undefined => Ok(Some("GET".into())),
        _ => Ok(None),
    }
}

fn based(base: Option<&[Part]>, url: &Value) -> Value {
    let (Some(base), Value::Str(parts)) = (base, url) else {
        return url.clone();
    };
    let lead: String = (parts.iter())
        .map_while(|p| match p {
            Part::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    if !parts.is_empty() && (lead.is_empty() || lead.contains("://")) {
        return url.clone();
    }
    let mut out = base.to_vec();
    if let Some(Part::Text(t)) = out.last_mut() {
        *t = t.trim_end_matches('/').to_string();
    }
    out.push(Part::Text("/".into()));
    let mut path = parts.clone();
    if let Some(Part::Text(t)) = path.first_mut() {
        *t = t.trim_start_matches('/').to_string();
    }
    out.extend(path);
    Value::Str(out)
}

fn methods(list: Value) -> Vec<String> {
    let Value::List(items) = list else {
        return Vec::new();
    };
    (items.into_iter())
        .filter_map(|m| match m {
            Value::Str(parts) => literal(&parts).map(|m| m.to_uppercase()),
            _ => None,
        })
        .collect()
}

/// A route the code registers. `framework` is the one the reader recognised. `registered` is the
/// call that registers the route, where the site is its handler and the reader holds that call.
fn provider(
    site: Site,
    contract: String,
    framework: &str,
    registered: Option<(&str, usize)>,
) -> Found {
    Found {
        identity: None,
        role: Role::Provider,
        site,
        contract: Some(contract),
        via: None,
        method: None,
        fragments: Vec::new(),
        shape: None,
        lead: None,
        client: None,
        marks: vec![Pair::RouteTable.read(framework, "")],
        registered: registered.map(|(path, index)| (path.into(), index)),
    }
}

/// A client call at `path`'s call `index`, its callee the mark's detail.
fn consumer(code: &Code, path: &str, index: usize, read: Read, shape: Option<Shape>) -> Found {
    let callee = code.files()[path].calls[index].callee.clone();
    let site = Site::Call {
        path: path.into(),
        index,
    };
    consumer_at(site, read, shape, &callee)
}

/// A client side; `callee` says what recognised it: the call as written, or the declarative
/// client's form.
fn consumer_at(site: Site, read: Read, shape: Option<Shape>, callee: &str) -> Found {
    Found {
        identity: read
            .bare_env
            .then(|| crate::contract::ReceiverIdentity::HttpBase {
                strips: Vec::new(),
                suffix: String::new(),
            }),
        role: Role::Consumer,
        site,
        contract: read.contract,
        via: read.via,
        method: read.method,
        fragments: read.fragments,
        lead: read.lead,
        shape,
        client: None,
        marks: vec![Pair::CallTable.read(callee, "")],
        registered: None,
    }
}

fn render(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| match p {
            Part::Text(t) => t.as_str(),
            Part::Env(_)
            | Part::EnvOr(..)
            | Part::Read { .. }
            | Part::Invoke { .. }
            | Part::EnvKey { .. }
            | Part::RecordStart { .. }
            | Part::RecordEnd
            | Part::RecordValues { .. }
            | Part::StripStart
            | Part::StripEnd(_)
            | Part::QuerySuffix
            | Part::Ref(_)
            | Part::Limit(_)
            | Part::Hole => PARAM,
        })
        .collect()
}

const HTTP_METHODS: &[&str] = &["get", "post", "put", "delete", "patch", "options", "head"];

struct Library {
    modules: &'static [&'static str],
    clients: &'static [&'static str],
}

type CallAt<'a> = (&'a str, usize);

type Mounts<'a, N = CallAt<'a>> = BTreeMap<N, Vec<(N, Option<String>)>>;

fn join(prefix: &str, path: &str) -> String {
    let prefix = prefix.trim_end_matches('/');
    match path.starts_with('/') {
        true => format!("{prefix}{path}"),
        false => format!("{prefix}/{path}"),
    }
}

fn balanced(path: &str) -> bool {
    path.split('/').all(|segment| {
        let mut depth = 0usize;
        for c in segment.chars() {
            match c {
                '{' => depth += 1,
                '}' => match depth.checked_sub(1) {
                    Some(d) => depth = d,
                    None => return false,
                },
                _ => {}
            }
        }
        depth == 0
    })
}

// ponytail: a router nested deeper than this is served nowhere; the stack is not Meada's to spend.
const PREFIX_DEPTH: usize = 64;

// ponytail: a router whose mounts fan out past this (one router nested twice, 40 levels up) is
// served nowhere rather than under a part of its prefixes; memoizing the walk would lift it.
const PREFIX_WORK: usize = 4096;

fn prefixes<'a, N: Copy + Ord>(
    router: N,
    mounts: &Mounts<'a, N>,
    root: &dyn Fn(N) -> Option<String>,
    seen: &mut Vec<N>,
) -> Vec<String> {
    let mut work = PREFIX_WORK;
    prefixes_within(router, mounts, root, seen, &mut work).unwrap_or_default()
}

fn prefixes_within<'a, N: Copy + Ord>(
    router: N,
    mounts: &Mounts<'a, N>,
    root: &dyn Fn(N) -> Option<String>,
    seen: &mut Vec<N>,
    work: &mut usize,
) -> Option<Vec<String>> {
    let Some(parents) = mounts.get(&router) else {
        return Some(root(router).into_iter().collect());
    };
    if seen.contains(&router) {
        return Some(Vec::new());
    }
    if seen.len() >= PREFIX_DEPTH {
        return None;
    }
    seen.push(router);
    let mut out = Vec::new();
    for (parent, segment) in parents {
        *work = work.checked_sub(1)?;
        let Some(segment) = segment else {
            continue;
        };
        for above in prefixes_within(*parent, mounts, root, seen, work)? {
            out.push(join(&above, segment));
        }
    }
    seen.pop();
    out.sort();
    out.dedup();
    Some(out)
}

// ponytail: a prefix or path that depends on a parameter is not read through the callers, as
// `Code::expand` reads a client wrapper's URL; it yields no route.
fn path_literal(value: Value) -> Option<String> {
    match value {
        Value::Str(parts) => literal(&parts),
        _ => None,
    }
}

fn handler_site<'a>(
    code: &Code<'a>,
    path: &'a str,
    scope: &'a str,
    handler: Option<&'a Value>,
    method: &str,
    full: &str,
) -> Site {
    match handler {
        Some(Value::Function(def)) => Site::Inline {
            path: path.into(),
            def: def.clone(),
            name: format!("{method} {full}"),
        },
        Some(Value::Ref(name)) => match code.definition(path, scope, name) {
            Some(t) => Site::Def {
                path: t.path.into(),
                name: t.name.into(),
            },
            None => Site::File(path.into()),
        },
        _ => Site::File(path.into()),
    }
}

fn match_routes(
    consumer: &Consumer,
    from: &Repository,
    providers: &[(&Repository, &Provider)],
    exports: &[IndexExport],
    chart: Option<&crate::image::pairing::Pair>,
) -> Vec<Link> {
    let Some(contract) = &consumer.contract else {
        return Vec::new();
    };
    let (via, endpoint) = match consumer.via.as_deref().map(|v| v.split_once(PROXY_VIA)) {
        Some(Some((via, endpoint))) => (Some(via), Some(endpoint)),
        _ => (consumer.via.as_deref(), None),
    };
    let through = endpoint.map(|e| format!(" through the proxy endpoint {e}"));
    let through = through.as_deref().unwrap_or_default();
    let var = via.and_then(|v| v.strip_prefix("env:"));
    let dir = chart
        .map(|p| p.directory.as_str())
        .or_else(|| var.and_then(|var| from.config.declared_dir(var)));
    let mut serving: Vec<_> = (providers.iter())
        .filter(|(m, p)| {
            dir.is_none_or(|dir| m.identity == from.identity && under(&p.site, &m.identity, dir))
        })
        .filter_map(|&(m, p)| {
            if fits(&p.contract, contract) {
                return Some((m, p, None));
            }
            let (_, gateway) = gateway_contracts(p).find(|(g, _)| fits(g, contract))?;
            Some((m, p, Some(gateway)))
        })
        .collect();
    if via.is_none() {
        let manifests = (exports.iter())
            .find(|e| e.repository == from.identity)
            .map_or(&[][..], |e| &e.manifests[..]);
        let package = |site: &str, identity: &str| {
            let owner = crate::package::owner_of(manifests, path_of(site, identity)?)?;
            Some(owner.path.as_str())
        };
        if let Some(own) = package(&consumer.site, &from.identity) {
            let mine = |(m, p, _): &(&Repository, &Provider, Option<&Gateway>)| {
                m.identity == from.identity && package(&p.site, &m.identity) == Some(own)
            };
            if serving.iter().any(mine) {
                serving.retain(mine);
            }
        }
    }
    let host = via.and_then(|v| v.strip_prefix("host:"));
    if let Some(host) = host {
        serving.retain(|(repo, p, _)| {
            exports
                .iter()
                .find(|e| e.repository == repo.identity)
                .is_some_and(|e| {
                    documents::host_origins(consumer, from, e, p, host)
                        .next()
                        .is_some()
                })
        });
    }
    let direct: Vec<&str> = (serving.iter())
        .filter(|(.., gateway)| gateway.is_none())
        .map(|&(m, ..)| m.identity.as_str())
        .collect();
    serving.retain(|(m, _, gateway)| gateway.is_none() || !direct.contains(&m.identity.as_str()));
    let serving = serving.into_iter();
    let peers: Vec<&str> = var
        .map(|var| from.config.peers_reading(var).collect())
        .unwrap_or_default();
    // The target mark: what names the provider the call reaches. It rests on the call's base, so
    // its place is the call.
    let target = |pair: Pair, detail: &str| pair.read(detail, &consumer.site);
    let (fits, target, reason): (Vec<_>, _, _) = if let Some(host) = host {
        (
            serving.collect(),
            target(Pair::HostLiteral, host),
            format!("host {host}{through} is served by"),
        )
    } else if let Some(chart) = chart {
        (
            serving.collect(),
            target(Pair::ChartPairTable, var.unwrap_or(&chart.directory)),
            format!("{}{through}; served by", chart.reason),
        )
    } else if let (Some(var), Some(dir)) = (var, dir) {
        (
            serving.collect(),
            target(Pair::BaseUrlLiteral, var),
            format!("base URL from {var}{through}, declared for {dir}/ in meada.toml; served by"),
        )
    } else if let (Some(var), false) = (var, peers.is_empty()) {
        let fits = serving
            .filter(|(m, ..)| peers.contains(&m.identity.as_str()))
            .collect();
        (
            fits,
            target(Pair::PeerEnvLiteral, var),
            format!("base URL from {var}{through}, a base_url_env of peer"),
        )
    } else {
        let fits: Vec<_> = serving.collect();
        let mut repos: Vec<&str> = fits.iter().map(|(m, ..)| m.identity.as_str()).collect();
        repos.sort();
        repos.dedup();
        let client = via.and_then(|v| v.strip_prefix(CLIENT_VIA));
        let why = match (var, client) {
            (Some(var), _) => format!("base URL from {var}{through}, no peer's base_url_env"),
            (None, Some(client)) => format!("host unresolved ({client})"),
            (None, None) => "host unresolved".to_string(),
        };
        let reason = match repos.len() {
            1 => format!("{why}; the only repository serving it is"),
            _ => format!("{why}; served by"),
        };
        let path = route(contract).map_or(contract.as_str(), |(_, path)| path);
        (fits, target(Pair::MatchPathOnly, path), reason)
    };
    let ambiguous = fits.len() > 1;
    let bound = meada_core::marks::level(&consumer.marks);
    fits.iter()
        .map(|(repo, provider, gateway)| {
            let n = fits.len();
            let mut reason = match (gateway, ambiguous) {
                (Some(g), true) => format!("{n} providers fit; {}", g.reason),
                (Some(g), false) => g.reason.clone(),
                (None, true) => format!("{n} providers fit; {reason} {}", repo.identity),
                (None, false) => format!("{reason} {}", repo.identity),
            };
            if route(&provider.contract).is_some_and(|(method, _)| method == ANY) {
                reason.push_str("; any method");
            }
            if let Some(evidence) = &provider.evidence {
                reason.push_str("; ");
                reason.push_str(evidence);
            }
            // The form: the two names are equal, or the route is reached through a gateway's.
            let form = match gateway {
                Some(g) => g.mark(),
                None => Pair::NameEqual.read(contract, &consumer.site),
            };
            // An overridable deployment route and a site that is no handler are the provider's
            // marks, and reach the link through its end.
            let ends = Ends {
                provider: meada_core::marks::level(&provider.marks),
                consumer: bound,
            };
            let marks = vec![target.clone(), form];
            let mut link = Link::read(
                consumer.site.clone(),
                provider.site.clone(),
                contract.clone(),
                marks,
                ends,
                reason,
            );
            if ambiguous {
                link.contest();
            }
            link
        })
        .collect()
}

impl ContractKind for Http {
    fn prefix(&self) -> &'static str {
        "http"
    }

    fn search_word(&self) -> Search {
        Search::Filter("route")
    }

    fn config_file(&self, path: &str) -> bool {
        iac::is_file(path)
    }

    fn config_summary(
        &self,
        path: &str,
        src: &[u8],
        root: &std::path::Path,
        facts: &crate::contract::ConfigFacts<'_>,
    ) -> serde_json::Value {
        iac::summary(path, src, root, facts)
    }

    fn symbols_read(&self, repo: &Repository, export: &IndexExport) -> Option<Vec<String>> {
        Some(iac::symbols(repo, export))
    }

    fn read_declarations(
        &self,
        _: &Repository,
        db: &rusqlite::Connection,
        export: &mut IndexExport,
    ) -> crate::Result<()> {
        iac::read(db, export)
    }

    fn exports_repository_links(&self) -> bool {
        true
    }

    fn view(&self, contract: &str) -> Option<View> {
        route(contract).map(|_| View {
            provider: "provider",
            consumer: None,
            carried: "response",
        })
    }

    fn explain_inferred(
        &self,
        consumer: &Consumer,
        from: &Repository,
        link: &Link,
        exports: &[IndexExport],
    ) -> bool {
        let via = consumer.via.as_deref().unwrap_or_default();
        let via = via.split_once(PROXY_VIA).map_or(via, |(via, _)| via);
        via.strip_prefix("env:")
            .is_some_and(|var| from.config.peers_reading(var).next().is_some())
            || exports
                .iter()
                .filter_map(|e| e.http.as_ref())
                .any(|p| p.explains(link))
    }

    fn extract(&self, code: &Code, indexed: &Indexed) -> Vec<Found> {
        code.with_returned_strings(|| {
            let mut found = Vec::new();
            let mut literals = Literals::default();
            let config = ts::Config::new(indexed);
            let mut consumers = ts::consumers(code, &config, &mut literals);
            let (providers, mounted) = ts::providers(code, &mut literals);
            ts::name(&mut consumers, &mounted);
            found.extend(consumers);
            found.extend(providers);
            found.extend(ts::unfollowed(code, &config));
            found.extend(python::consumers(code));
            found.extend(rust::providers(code));
            found.extend(go::providers(code));
            found.extend(go::consumers(code));
            found.extend(python::providers(code));
            found.extend(java::providers(code));
            found.extend(csharp::providers(code));
            found.extend(csharp::minimal_providers(code));
            found.extend(kotlin::providers(code));
            found.extend(swift::providers(code));
            found.extend(kotlin::consumers(code, indexed));
            found.extend(java::consumers(code, indexed));
            found.extend(csharp::consumers(code, indexed));
            found.extend(swift::consumers(code));
            found
        })
    }

    fn workspace_step(&self, exports: &mut [IndexExport], _: &[Repository]) {
        keep_applicable(exports);
        absent_handlers(exports);
    }

    fn workspace_ready(&self, exports: &mut [IndexExport], repositories: &[Repository]) {
        infrastructure::prepare(exports, repositories);
    }

    fn workspace_links(
        &self,
        exports: &[IndexExport],
        _: &[(&Repository, &Provider)],
    ) -> Option<Vec<Link>> {
        exports.iter().any(|e| e.http.is_some()).then(|| {
            exports
                .iter()
                .filter_map(|e| e.http.as_ref())
                .flat_map(|p| p.links.iter().cloned())
                .collect()
        })
    }

    fn declare(&self, repo: &Repository, export: &mut IndexExport) {
        if !repo.config.test_routes {
            drop_test_providers(repo, export);
        }
        iac::declare(repo, export);
        let serve = &repo.config.serve;
        let code: HashSet<String> = (export.providers.iter())
            .map(|p| p.contract.clone())
            .collect();
        let mut listed = code.clone();
        let mut documented = Vec::new();
        let mut forms: HashMap<String, Vec<Gateway>> = HashMap::new();
        let mut shapes = HashMap::new();
        let mut operations: HashMap<String, Vec<Reading>> = HashMap::new();
        for doc in &export.documents {
            for route in &doc.summary.routes {
                let prefixes: Vec<_> = route
                    .servers(&doc.summary)
                    .iter()
                    .map(|s| s.path.as_str())
                    .filter(|p| !p.is_empty())
                    .collect();
                let contract = route.contract();
                shapes.entry(contract.clone()).or_insert(&route.shape);
                let found: Vec<(String, String)> = match prefixes.is_empty() {
                    true => serve.gateway_path(&route.path).into_iter().collect(),
                    false => (prefixes.iter())
                        .filter_map(|p| gateway_path(Some(p), serve.strip.as_deref(), &route.path))
                        .collect(),
                };
                let (origin, at) = match prefixes.is_empty() {
                    true => (Pair::ServeGatewayLiteral, SERVE_AT.to_string()),
                    false => (Pair::OpenapiServerLiteral, format!("{}#servers", doc.path)),
                };
                let own = forms.entry(contract.clone()).or_default();
                for (path, reason) in found {
                    let at = at.clone();
                    let form = Gateway {
                        path,
                        reason,
                        origin,
                        at,
                    };
                    if !own.contains(&form) {
                        own.push(form);
                    }
                }
                let site = format!("{}::{}::{}", repo.identity, doc.path, route.label());
                let operation = Pair::OpenapiOperationLiteral.read(route.label(), &site);
                operations
                    .entry(contract.clone())
                    .or_default()
                    .push(operation);
                if listed.insert(contract.clone()) {
                    documented.push(Provider {
                        contract,
                        site,
                        ..Provider::default()
                    });
                }
            }
        }
        let mut route_files = export
            .providers
            .iter()
            .filter(|p| route(&p.contract).is_some())
            .filter_map(|p| path_of(&p.site, &repo.identity));
        let single_route_file = route_files
            .next()
            .filter(|file| route_files.all(|other| other == *file))
            .map(str::to_owned);
        export.providers.extend(documented);
        index::sort_providers(&mut export.providers);
        // A package without a build manifest can still contain the entire application.
        let flat_source_dir = export
            .files
            .first()
            .map(|f| directory(&f.path))
            .filter(|dir| {
                !dir.is_empty()
                    && !dir.contains('/')
                    && export.files.iter().all(|f| directory(&f.path) == *dir)
                    && ((*dir == "Sources"
                        && export.files.iter().all(|f| f.path.ends_with(".swift")))
                        || export
                            .files
                            .iter()
                            .any(|f| f.path.ends_with("/__init__.py"))
                            && export.files.iter().all(|f| f.path.ends_with(".py")))
            });
        let owner = |path: &str| crate::package::owner_of(&export.manifests, path);
        let builds: Vec<_> = export
            .iac
            .iter()
            .filter(|n| n.ty == "service")
            .filter_map(|n| {
                let build = n.build.as_ref()?;
                let dir = n.path.rsplit_once('/').map_or("", |(dir, _)| dir);
                crate::repo::relative(dir, &build.text)
            })
            .collect();
        let boundary = |file: &str| {
            builds
                .iter()
                .filter(|dir| {
                    dir.is_empty()
                        || file == *dir
                        || file
                            .strip_prefix(dir.as_str())
                            .is_some_and(|s| s.starts_with('/'))
                })
                .max_by_key(|s| s.len())
        };
        let service = |file: &str| (owner(file).map(|m| m.path.as_str()), boundary(file));
        let mut applications = HashMap::new();
        for p in &export.providers {
            if let Some(crate::contract::ReceiverIdentity::HttpApplication {
                application_file,
                single_application,
            }) = &p.identity
            {
                let unique = applications
                    .entry(service(application_file))
                    .or_insert_with(|| Some(application_file.clone()));
                if !single_application || unique.as_ref() != Some(application_file) {
                    *unique = None;
                }
            }
        }
        export.documented_http = documents::Index::new(repo, &export.documents, |path| {
            let unit = service(path);
            unit == service("meada.toml")
                && !applications.get(&unit).is_some_and(Option::is_none)
                && if builds.is_empty() {
                    matches!(directory(path), "" | "src")
                } else {
                    unit.1.is_some()
                }
        });
        for p in &mut export.providers {
            let Some((_, path)) = route(&p.contract) else {
                continue;
            };
            if let Some(Some(shape)) = shapes.get(&p.contract) {
                p.shape = Some(shape.clone());
            }
            // A document's operation is a mark of the provider that serves it, from code or not.
            p.marks
                .extend(operations.get(&p.contract).into_iter().flatten().cloned());
            let served = serve.gateway_path(path).map(|(path, reason)| Gateway {
                path,
                reason,
                origin: Pair::ServeGatewayLiteral,
                at: SERVE_AT.into(),
            });
            let from_documents = forms.get(&p.contract).cloned().unwrap_or_default();
            let served =
                served.filter(|s| code.contains(&p.contract) || from_documents.contains(s));
            p.gateway = served.as_ref().map(|s| s.path.clone());
            p.gateways = served.into_iter().collect();
            for form in from_documents {
                if !p.gateways.contains(&form) {
                    p.gateways.push(form);
                }
            }
            let Some(file) = path_of(&p.site, &repo.identity)
                .or_else(|| (p.site == repo.identity).then_some("meada.toml"))
            else {
                continue;
            };
            let unit = boundary(file);
            let project = owner(file);
            let shares_unit = |origin: &str| {
                let local = (project.map(|m| m.path.as_str()), unit);
                if service(origin) != local || applications.get(&local).is_some_and(Option::is_none)
                {
                    return false;
                }
                if let Some(crate::contract::ReceiverIdentity::HttpApplication {
                    application_file,
                    ..
                }) = &p.identity
                    && service(application_file) != local
                {
                    return false;
                }
                if !builds.is_empty() {
                    return unit.is_some();
                }
                let origin_dir = directory(origin);
                if p.registrations.iter().any(|r| directory(r) == origin_dir) {
                    return true;
                }
                if origin_dir.is_empty() && ts::next_route(file).is_some() {
                    return true;
                }
                // A common ancestor manifest cannot assign unrelated nested servers to one unit.
                let source_dir = directory(file);
                if source_dir == origin_dir
                    || source_dir.strip_suffix("/src") == Some(origin_dir)
                    || origin_dir.is_empty() && source_dir == "src"
                {
                    return true;
                }
                if !origin_dir.is_empty() || single_route_file.as_deref() != Some(file) {
                    return false;
                }
                match file.rsplit_once('.').map(|(_, ext)| ext) {
                    Some("java" | "kt") => project.is_some_and(|m| {
                        directory(&m.path).is_empty() && m.jvm_test_source(file) == Some(false)
                    }),
                    Some("cs") => {
                        source_dir == "Controllers"
                            && project
                                .is_some_and(|m| directory(&m.path).is_empty() && m.summary.project)
                    }
                    Some("py" | "swift") => {
                        flat_source_dir == Some(source_dir)
                            && matches!(
                                p.identity,
                                Some(crate::contract::ReceiverIdentity::HttpApplication {
                                    single_application: true,
                                    ..
                                })
                            )
                    }
                    _ => false,
                }
            };
            if shares_unit("meada.toml") {
                p.hosts.extend(
                    serve
                        .hosts
                        .iter()
                        .map(|h| (h.to_lowercase(), "meada.toml".into())),
                );
            }
            for doc in &export.documents {
                if shares_unit(&doc.path) {
                    p.hosts.extend(
                        doc.summary
                            .routes
                            .iter()
                            .filter(|r| r.contract() == p.contract)
                            .flat_map(|r| r.servers(&doc.summary))
                            .filter_map(|s| Some((s.host.clone()?, doc.path.clone()))),
                    );
                }
            }
            p.hosts.sort();
            p.hosts.dedup();
        }
    }

    fn link(
        &self,
        consumer: &Consumer,
        from: &Repository,
        providers: &[(&Repository, &Provider)],
        exports: &[IndexExport],
    ) -> Vec<Link> {
        infrastructure::ordinary(consumer, from, providers, exports)
    }

    fn site_choices(&self) -> bool {
        true
    }

    fn eligible_site(&self, exports: &[IndexExport], site: &str) -> bool {
        handler(exports, site)
    }

    fn calls_from_definition(&self) -> bool {
        true
    }

    fn status(&self, repo: &Repository, export: &IndexExport, _links: &[Link]) -> Vec<String> {
        let prefix = format!("{}::", repo.identity);
        let mut lines: Vec<String> = (export.unmounted.iter())
            .map(|site| {
                let site = site.strip_prefix(&prefix).unwrap_or(site);
                Msg::BackstageUnmounted { site }.text()
            })
            .collect();
        let mut unread = std::collections::BTreeMap::new();
        for endpoint in export
            .consumers
            .iter()
            .filter_map(|c| ts::unread(c.via.as_deref()?))
        {
            *unread.entry(endpoint).or_insert(0) += 1;
        }
        lines.extend(
            (unread.into_iter())
                .map(|(endpoint, calls)| Msg::BackstageProxyTarget { endpoint, calls }.text()),
        );
        lines.extend(ts::unfollowed_of(&export.unfollowed).iter().map(|u| {
            Msg::BackstageInclude {
                file: &u.file,
                include: &u.include,
                reason: u.reason,
            }
            .text()
        }));
        lines.extend(
            export
                .unpaired
                .iter()
                .map(|(variable, cause)| Msg::BaseUrlUnpaired { variable, cause }.text()),
        );
        lines
    }

    fn after_links(&self, links: &mut [Link], exports: &[IndexExport]) {
        drift(links, exports);
    }

    fn label(&self, contract: &str) -> String {
        match route(contract) {
            Some((method, path)) => format!("{method} {path}"),
            None => shown(contract),
        }
    }

    fn serves(&self, provider: &Provider, contract: &str) -> bool {
        serves(provider, contract)
    }

    fn no_candidates(
        &self,
        consumer: &Consumer,
        providers: &mut dyn Iterator<Item = &Provider>,
        excluded: &mut dyn Iterator<Item = &Provider>,
        missing: &str,
    ) -> Option<(Unmatched, String)> {
        let kept: Vec<&Provider> = providers.collect();
        // A kept route can fit and still be no candidate (a document that lists no operation
        // for it): that call fits more than what was taken out.
        // ponytail: a call with no path read fits every route of its method, so the text of an
        // item with only such a route taken out still speaks of "the path read"; give that case
        // its own text when someone meets it.
        if Iterator::any(&mut { excluded }, |p| self.candidate(consumer, p))
            && !kept.iter().any(|p| self.candidate(consumer, p))
        {
            let text = crate::msg::Msg::UrlFitsExcluded.text();
            return Some((Unmatched::FitsExcluded, text));
        }
        let routes: Vec<_> = kept.iter().filter_map(|p| route(&p.contract)).collect();
        if routes.is_empty() {
            let text = crate::msg::Msg::UrlNoRoutes(missing).text();
            return Some((Unmatched::NoRoutes, text));
        }
        let method = consumer.method.as_deref();
        let mut paths = (routes.iter())
            .filter(|(served, _)| method.is_none_or(|m| m == *served || *served == ANY))
            .map(|(_, path)| *path)
            .peekable();
        if paths.peek().is_none() {
            let text = crate::msg::Msg::UrlNoMethod(method.unwrap_or_default()).text();
            return Some((Unmatched::NoMethod, text));
        }
        let written = consumer.lead.as_ref().map(|l| l.path.as_str()).or(
            match consumer.fragments.as_slice() {
                [one] => Some(one.as_str()),
                _ => None,
            },
        );
        let prefix = written.is_some_and(|written| {
            paths.any(|path| path != "/" && written.len() > path.len() && written.ends_with(path))
        });
        let text = crate::msg::Msg::UrlNoPath { prefix }.text();
        Some((Unmatched::NoPath, text))
    }

    fn candidate(&self, consumer: &Consumer, provider: &Provider) -> bool {
        let method = consumer.method.as_deref();
        let fits = |c: &str| match &consumer.lead {
            Some(lead) => tail_fits(c, method, &lead.path),
            None => route_fits(c, method, &consumer.fragments),
        };
        fits(&provider.contract) || gateway_contracts(provider).any(|(g, _)| fits(&g))
    }

    fn starts<'a>(&self, from: &str, providers: &[(&'a str, &'a str)]) -> Vec<&'a str> {
        let (contract, path) = if route(from).is_some() {
            (Some(from.to_string()), None)
        } else if let Some((method, path)) = from.split_once(' ')
            && path.starts_with('/')
            && method.chars().all(|c| c.is_ascii_alphabetic())
        {
            (Some(self::contract(method, path)), None)
        } else if from.starts_with('/') {
            (None, Some(format!("::{}", normalize_path(from))))
        } else {
            (None, None)
        };
        (providers.iter())
            .filter(|(c, _)| {
                contract.as_deref().is_some_and(|w| fits(c, w))
                    || path.as_deref().is_some_and(|p| c.ends_with(p))
            })
            .map(|&(_, site)| site)
            .collect()
    }

    fn entry(&self, role: Role, contract: &str) -> Option<EntryKind> {
        (role == Role::Provider && route(contract).is_some()).then_some(EntryKind::Route)
    }
}

fn under(site: &str, identity: &str, dir: &str) -> bool {
    (path_of(site, identity).and_then(|p| p.strip_prefix(dir)))
        .is_some_and(|rest| rest.starts_with('/'))
}

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn path_of<'s>(site: &'s str, identity: &str) -> Option<&'s str> {
    let rest = site.strip_prefix(identity)?.strip_prefix("::")?;
    Some(rest.split_once("::").map_or(rest, |(path, _)| path))
}

#[cfg(test)]
mod tests {
    use super::{
        CallAt, Http, Mounts, PREFIX_DEPTH, fragments, normalize_path, prefixes, route_fits,
        tail_fits, under,
    };
    use crate::contract::{ContractKind, Role, Search, View};
    use crate::entry::EntryKind;
    use crate::index::{Consumer, Gateway, Provider};
    use crate::lang::{Limit, Part, Value};
    use meada_core::export::Unmatched;

    #[test]
    fn fits_excluded_comes_before_the_other_words_unless_a_kept_route_fits() {
        let route = |contract: &str| Provider {
            contract: contract.into(),
            ..Provider::default()
        };
        let taken_out = route("http::GET::/test");
        let call = Consumer {
            identity: None,
            contract: None,
            site: "r::a.ts::f::g#0".into(),
            via: None,
            shape: None,
            method: Some("GET".into()),
            fragments: vec!["/test".into()],
            hops: Vec::new(),
            root: None,
            lead: None,
            client: None,
            marks: Vec::new(),
        };
        let why = |kept: &[Provider]| {
            let (mut kept, mut excluded) = (kept.iter(), std::iter::once(&taken_out));
            let (word, _) = Http
                .no_candidates(&call, &mut kept, &mut excluded, "")
                .unwrap();
            word
        };

        assert_eq!(why(&[]), Unmatched::FitsExcluded, "before no-routes");
        let other_method = [route("http::POST::/orders")];
        assert_eq!(
            why(&other_method),
            Unmatched::FitsExcluded,
            "before no-method"
        );
        let other_path = [route("http::GET::/orders")];
        assert_eq!(why(&other_path), Unmatched::FitsExcluded, "before no-path");
        assert_ne!(
            why(&[route("http::GET::/test")]),
            Unmatched::FitsExcluded,
            "a kept route fits"
        );
    }

    #[test]
    fn a_whole_file_site_lies_under_its_directory() {
        assert!(under("acme::svc-b/main.go", "acme", "svc-b"));
        assert!(under("acme::svc-b/routes.go::Routes.run", "acme", "svc-b"));
        assert!(!under("acme::svc-bx/main.go", "acme", "svc-b"));
        assert!(!under("other::svc-b/main.go", "acme", "svc-b"));
    }

    #[test]
    fn a_base_meada_could_not_read_leaves_the_consumer_unresolved_with_its_lead() {
        let read = Part::Read {
            scope: "".into(),
            callee: "c[]".into(),
            key: "K".into(),
            parameter: false,
            then: Vec::new(),
        };
        let text = |t: &str| Value::Str(vec![Part::Text(t.into())]);
        let call = Limit::Returned("c.base".into());
        for (lead, limit) in [
            (Part::Hole, Limit::Other),
            (read, Limit::Other),
            (Part::Limit(call.clone()), call),
            (Part::Limit(Limit::ClientBase), Limit::ClientBase),
        ] {
            let parts = vec![lead, Part::Text("/a/".into()), Part::Hole];
            let found = super::fetches(&[Value::Str(parts), text("GET")]).unwrap();
            assert_eq!(found[0].contract, None);
            assert_eq!(found[0].via, None);
            let lead = found[0].lead.as_ref().unwrap();
            assert_eq!((&lead.limit, lead.path.as_str()), (&limit, "/a/{}"));
        }
        let found = super::fetches(&[text("/a"), text("GET")]).unwrap();
        assert_eq!(found[0].contract.as_deref(), Some("http::GET::/a"));
        assert!(found[0].lead.is_none());
    }

    #[test]
    fn a_route_fits_a_known_end_by_a_suffix_of_its_path_at_a_slash() {
        for (contract, method, known, expected) in [
            ("http::GET::/items", Some("GET"), "/items", true),
            ("http::GET::/api/orders/items", Some("GET"), "/items", true),
            ("http::GET::/api/items/export", Some("GET"), "/items", false),
            ("http::GET::/api/lineitems", Some("GET"), "/items", false),
            ("http::GET::/v2/orders/{}", None, "/orders/{}", true),
            ("http::GET::/v2/orders/{}", None, "/orders", false),
            ("http::POST::/v2/orders", Some("GET"), "/orders", false),
            ("http::ANY::/v2/orders", Some("GET"), "/orders", true),
            ("http::GET::/v2/orders", None, "/", true),
            ("channel::orders", None, "/", false),
        ] {
            assert_eq!(
                tail_fits(contract, method, known),
                expected,
                "{contract} {method:?} {known}"
            );
        }
    }

    #[test]
    fn a_file_two_names_match_takes_the_first() {
        for (path, pattern) in [
            ("client/client_test.go", "_test.go"),
            ("src/orders.test.ts", ".test."),
            ("src/orders.spec.js", ".spec."),
            ("app/test_api.py", "test_*.py"),
            ("app/api_test.py", "*_test.py"),
            ("svc/tests/it/main.rs", "tests/"),
            ("web/__tests__/orders.ts", "__tests__/"),
            ("svc/src/test/java/example/A.java", "src/test/"),
            ("tests/client_test.go", "_test.go"),
            ("tests/test_api.py", "test_*.py"),
            ("web/__tests__/orders.spec.ts", ".spec."),
            // One path for each two names that follow each other in the table.
            ("src/a.test.b_test.go", "_test.go"),
            ("src/a.test.spec.ts", ".test."),
            ("app/test_a.spec.py", ".spec."),
            ("app/test_a_test.py", "test_*.py"),
            ("tests/a_test.py", "*_test.py"),
            ("tests/__tests__/a.ts", "tests/"),
            ("svc/src/test/__tests__/a.ts", "__tests__/"),
        ] {
            assert_eq!(super::is_test_file(path), Some(pattern), "{path}");
        }
        for path in [
            "main.go",
            "src/orders.ts",
            "src/contest.ts",
            "app/testing.py",
            "app/latest_api.py",
            "src/main/java/example/A.java",
            "src/testdata/a.go",
            "mytests/a.go",
        ] {
            assert_eq!(super::is_test_file(path), None, "{path}");
        }
    }

    fn provider(contract: &str) -> Provider {
        Provider {
            contract: contract.into(),
            ..Provider::default()
        }
    }

    #[test]
    fn routes_are_selected_by_the_route_word() {
        assert_eq!(Http.search_word(), Search::Filter("route"));
    }

    #[test]
    fn a_route_is_viewed_by_its_providers_with_a_response_and_a_non_route_not_at_all() {
        let view = Http.view("http::GET::/users/{}").unwrap();
        let expected = View {
            provider: "provider",
            consumer: None,
            carried: "response",
        };
        assert_eq!(view, expected);
        assert_eq!(Http.view("http::orders"), None);
        assert_eq!(Http.view("resource::db::orders"), None);
    }

    #[test]
    fn a_route_ranks_against_its_path_alone() {
        assert_eq!(Http.parts("http::get::/users"), (None, Some("/users")));
    }

    #[test]
    fn a_provider_serves_its_route_any_method_and_its_gateway_path_and_nothing_else() {
        let get = provider("http::GET::/users");
        assert!(Http.serves(&get, "http::GET::/users"));
        assert!(!Http.serves(&get, "http::POST::/users"));
        let any = provider("http::ANY::/users");
        assert!(Http.serves(&any, "http::DELETE::/users"));
        assert!(!Http.serves(&any, "http::DELETE::/other"));
        let gateway = Provider {
            gateways: vec![Gateway {
                path: "/shop/users".into(),
                reason: "gateway prefix /shop".into(),
                origin: crate::contract::Pair::ServeGatewayLiteral,
                at: "meada.toml#serve".into(),
            }],
            ..get
        };
        assert!(Http.serves(&gateway, "http::GET::/shop/users"));
    }

    #[test]
    fn a_route_is_a_candidate_for_a_dynamic_url_through_its_gateway_path() {
        let consumer = Consumer {
            identity: None,
            contract: None,
            site: "r::a.ts::f::g#0".into(),
            via: None,
            shape: None,
            method: Some("GET".into()),
            fragments: vec!["/shop/".into()],
            hops: Vec::new(),
            root: None,
            lead: None,
            client: None,
            marks: Vec::new(),
        };
        let direct = provider("http::GET::/shop/users");
        let gateway = Provider {
            gateways: vec![Gateway {
                path: "/shop/users".into(),
                reason: "gateway prefix /shop".into(),
                origin: crate::contract::Pair::ServeGatewayLiteral,
                at: "meada.toml#serve".into(),
            }],
            ..provider("http::GET::/users")
        };
        assert!(Http.candidate(&consumer, &direct));
        assert!(Http.candidate(&consumer, &gateway));
        assert!(!Http.candidate(&consumer, &provider("http::GET::/users")));
        assert!(!Http.candidate(&consumer, &provider("resource::db::orders")));
    }

    #[test]
    fn a_route_is_labelled_by_its_method_and_path_and_anything_else_as_it_is_shown() {
        assert_eq!(Http.label("http::GET::/users/{}"), "GET /users/{}");
        assert_eq!(Http.label("resource::db::orders"), "resource::db::orders");
    }

    fn nested(n: usize, ways: usize) -> (Mounts<'static>, CallAt<'static>) {
        let mut mounts = Mounts::new();
        for i in 0..n {
            let parents = (0..ways).map(|w| (("f.rs", i + 1), Some(format!("/{i}{w}"))));
            mounts.insert(("f.rs", i), parents.collect());
        }
        (mounts, ("f.rs", 0))
    }

    #[test]
    fn a_router_nested_within_the_limits_has_every_prefix() {
        let (mounts, router) = nested(PREFIX_DEPTH - 1, 1);
        let found = prefixes(router, &mounts, &|_| Some(String::new()), &mut Vec::new());
        assert_eq!(found.len(), 1);
        let (mounts, router) = nested(10, 2);
        let found = prefixes(router, &mounts, &|_| Some(String::new()), &mut Vec::new());
        assert_eq!(found.len(), 1 << 10);
    }

    #[test]
    fn a_router_nested_past_the_depth_or_the_work_limit_is_served_nowhere() {
        let root = |_: CallAt| Some(String::new());
        let (mounts, router) = nested(PREFIX_DEPTH + 1, 1);
        assert!(prefixes(router, &mounts, &root, &mut Vec::new()).is_empty());
        let (mounts, router) = nested(40, 2);
        assert!(prefixes(router, &mounts, &root, &mut Vec::new()).is_empty());
    }

    #[test]
    fn paths_normalize_alike_on_both_sides() {
        for (path, normalized) in [
            ("/api/users", "/api/users"),
            ("/api/users/", "/api/users"),
            ("/api/users?page=2", "/api/users"),
            ("/api/users#top", "/api/users"),
            ("/api/users/?page=2#top", "/api/users"),
            ("/api/users/[id]", "/api/users/{}"),
            ("/api/users/:id/posts", "/api/users/{}/posts"),
            ("/api/users/{}", "/api/users/{}"),
            ("/api/users/u-{}", "/api/users/{}"),
            ("/api/users/{user_id}", "/api/users/{}"),
            ("/api/users/<id>", "/api/users/{}"),
            ("/api/users/<int:id>/posts", "/api/users/{}/posts"),
            ("/docs/[...slug]", "/docs/{}"),
            ("/docs/[[...slug]]", "/docs/{}"),
            ("/api/v1/Users", "/api/v1/Users"),
            ("/api/v2/users", "/api/v2/users"),
            ("/", "/"),
            ("", "/"),
            ("?q=1", "/"),
        ] {
            assert_eq!(normalize_path(path), normalized, "{path}");
        }
    }

    #[test]
    fn a_route_fits_a_dynamic_url_by_method_and_ordered_literal_fragments() {
        let fits = |contract, method, fragments: &[&str]| {
            let fragments: Vec<String> = fragments.iter().map(|f| f.to_string()).collect();
            route_fits(contract, method, &fragments)
        };
        for (contract, method, parts, expected) in [
            ("http::GET::/api/users", None, &[][..], true),
            ("http::GET::/api/users", Some("GET"), &[][..], true),
            ("http::POST::/api/users", Some("GET"), &[][..], false),
            ("http::ANY::/api/users", Some("DELETE"), &[][..], true),
            ("http::GET::/api/users/{}", None, &["/api/"][..], true),
            (
                "http::GET::/api/users/{}",
                None,
                &["/api", "/users/"][..],
                true,
            ),
            (
                "http::GET::/api/users/{}",
                None,
                &["/users/", "/api/"][..],
                false,
            ),
            (
                "http::GET::/api/users",
                None,
                &["/api/users", "/users"][..],
                false,
            ),
            (
                "http::GET::/api/users/{}/posts",
                None,
                &["/api/", "/posts"][..],
                true,
            ),
            ("http::GET::/api/orders", None, &["/users"][..], false),
            ("http::GET::/api/users", None, &["/api/users"][..], true),
            (
                "http::DELETE::/api/users/{}",
                Some("GET"),
                &["/api/"][..],
                false,
            ),
            ("channel::orders", None, &[][..], false),
        ] {
            assert_eq!(
                fits(contract, method, parts),
                expected,
                "{contract} {method:?} {parts:?}"
            );
        }
    }

    #[test]
    fn the_fragments_of_a_url_are_its_literal_path_parts_without_scheme_host_and_query() {
        use crate::lang::Part::{Hole, Text};
        let text = |t: &str| Text(t.to_string());
        for (parts, expected) in [
            (vec![text("/api/users")], vec!["/api/users"]),
            (
                vec![text("/api/"), Hole, text("/posts")],
                vec!["/api/", "/posts"],
            ),
            (vec![Hole, text("api/users")], vec!["api/users"]),
            (
                vec![text("https://"), Hole, text(".example.com/api/v2/"), Hole],
                vec!["/api/v2/"],
            ),
            (vec![text("https://example.com")], vec![]),
            (
                vec![text("/api/users?page="), Hole, text("&x=1")],
                vec!["/api/users"],
            ),
            (vec![Hole, Hole], vec![]),
            (vec![text("/api/users/?page="), Hole], vec!["/api/users"]),
            (
                vec![text("/api/users/"), Hole, text("/")],
                vec!["/api/users/"],
            ),
            (vec![text("/api/users/"), Hole], vec!["/api/users/"]),
        ] {
            assert_eq!(fragments(&parts), expected);
        }
    }

    #[test]
    fn a_trace_start_names_the_providers_of_a_route_in_three_forms_and_of_nothing_else() {
        let providers = [
            ("http::GET::/users/{}", "r::a.ts::get"),
            ("http::POST::/users/{}", "r::a.ts::post"),
            ("http::GET::/other", "r::a.ts::other"),
            ("channel::kafka::users", "r::a.ts::handle"),
        ];
        let starts = |from| Http.starts(from, &providers);
        assert_eq!(starts("http::GET::/users/{}"), ["r::a.ts::get"]);
        assert_eq!(starts("GET /users/{}"), ["r::a.ts::get"]);
        assert_eq!(starts("/users/{}"), ["r::a.ts::get", "r::a.ts::post"]);
        assert!(starts("get").is_empty());
        assert!(starts("GET users").is_empty());
    }

    #[test]
    fn a_provider_of_a_route_is_an_entry_point_and_a_consumer_is_not() {
        let route = "http::GET::/users";
        assert_eq!(Http.entry(Role::Provider, route), Some(EntryKind::Route));
        assert_eq!(Http.entry(Role::Consumer, route), None);
        assert_eq!(Http.entry(Role::Provider, "http::nonsense"), None);
    }
}
