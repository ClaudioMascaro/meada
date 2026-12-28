use super::{Association, Decision, Witness};
use crate::contract::{self, Link};
use crate::index::{Consumer, Export, Provider};
use crate::render::{Files, callee};

pub(crate) fn digest(fields: impl IntoIterator<Item = impl AsRef<[u8]>>) -> String {
    let mut hash = blake3::Hasher::new();
    for field in fields {
        let bytes = field.as_ref();
        hash.update(&(bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    hash.finalize().to_hex().to_string()
}

/// One source read and one ordered digest per relevant group in this index snapshot.
pub(crate) struct Witnesses {
    by_id: std::collections::HashMap<String, Witness>,
    unique: std::collections::HashMap<(String, String, String), String>,
    /// The scopes that lost calls to a function of an object they build, with the witnesses as
    /// they were before: a choice saved then is looked for among all the calls the scope had.
    before: Option<Box<Before>>,
}

struct Before {
    scopes: std::collections::HashSet<String>,
    /// The identity before, to the one of today.
    ids: std::collections::HashMap<String, String>,
    witnesses: Witnesses,
}

/// Starts the group of a witness taken in a scope whose built functions are symbols, so that one
/// saved before they were is told apart. It is still a digest to an older reader, which finds no
/// match and asks.
const SPLIT: &str = "5e90a7ed";

impl Witnesses {
    pub(crate) fn new(export: &Export, for_picker: bool, files: &mut Files) -> Self {
        let mut out = Self::in_scopes(export, for_picker, files, &Default::default());
        if export.built_calls.is_empty() {
            return out;
        }
        let scope = |id: &str| id.rsplit_once("::").map(|(s, _)| s.to_owned());
        let projected: std::collections::HashMap<&str, &str> = (export.built_calls.iter())
            .filter_map(|(id, old)| Some((id.as_str(), old.rsplit_once("::")?.0)))
            .collect();
        let scopes: std::collections::HashSet<String> = (export.built_calls.iter())
            .filter(|(id, old)| scope(id) != scope(old))
            .filter_map(|(_, old)| scope(old))
            .collect();
        for w in out.by_id.values_mut() {
            if let Witness::Expression { scope, group, .. } = w
                && scopes.contains(scope)
            {
                group.replace_range(..SPLIT.len(), SPLIT);
            }
        }
        out.before = Some(Box::new(Before {
            ids: (export.built_calls.iter())
                .map(|(id, old)| (old.clone(), id.clone()))
                .collect(),
            witnesses: Self::in_scopes(export, for_picker, files, &projected),
            scopes,
        }));
        out
    }

    /// A legacy ordinal counted calls in the factory and its returned handlers together.
    pub(crate) fn legacy(export: &Export, files: &mut Files) -> Self {
        let scopes = export
            .legacy_calls
            .iter()
            .filter_map(|(old, current)| Some((current.as_str(), old.rsplit_once("::")?.0)))
            .collect();
        Self::in_scopes(export, true, files, &scopes)
    }

    fn in_scopes<'a>(
        export: &'a Export,
        for_picker: bool,
        files: &mut Files,
        projected: &std::collections::HashMap<&str, &'a str>,
    ) -> Self {
        use std::collections::{HashMap, HashSet};
        let caller = |row: &'a crate::index::CallSite| {
            projected
                .get(row.id.as_str())
                .copied()
                .unwrap_or(row.caller.as_str())
        };
        let mut out = Self {
            by_id: HashMap::new(),
            unique: HashMap::new(),
            before: None,
        };
        let scopes: HashSet<_> = export
            .decisions
            .items
            .iter()
            .filter_map(|d| d.witness.as_ref().map(Witness::scope))
            .collect();
        if !for_picker && scopes.is_empty() {
            return out;
        }
        let mut consumers: HashMap<_, Vec<_>> = HashMap::new();
        for c in &export.consumers {
            consumers.entry(c.site.as_str()).or_default().push(c);
        }
        let groups: HashSet<_> = export
            .calls
            .iter()
            .filter(|r| {
                consumers.contains_key(r.id.as_str()) && (for_picker || scopes.contains(caller(r)))
            })
            .map(|r| (caller(r), callee(&r.id), r.span.path.as_str()))
            .collect();
        let mut rows: HashMap<_, Vec<_>> = HashMap::new();
        for row in &export.calls {
            let key = (caller(row), callee(&row.id), row.span.path.as_str());
            if groups.contains(&key) {
                rows.entry(key).or_default().push(row);
            }
        }
        for ((scope, name, path), mut rows) in rows {
            let Some(bytes) = files.get(path) else {
                continue;
            };
            rows.sort_by_key(|r| (r.span.start, r.span.end));
            let Some(hashes) = rows
                .iter()
                .map(|r| {
                    Some(digest([bytes.get(
                        r.span.start.try_into().ok()?..r.span.end.try_into().ok()?,
                    )?]))
                })
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let group = digest(&hashes);
            let mut counts = HashMap::new();
            for h in &hashes {
                *counts.entry(h.as_str()).or_insert(0usize) += 1;
            }
            for (r, expression) in rows.into_iter().zip(&hashes) {
                if !consumers.contains_key(r.id.as_str()) {
                    continue;
                }
                let matches = counts[expression.as_str()];
                out.by_id.insert(
                    r.id.clone(),
                    Witness::Expression {
                        scope: scope.into(),
                        callee: name.into(),
                        expression: expression.clone(),
                        matches,
                        group: group.clone(),
                    },
                );
                if matches == 1 {
                    out.unique.insert(
                        (scope.into(), name.into(), expression.clone()),
                        r.id.clone(),
                    );
                }
            }
        }
        let mut declarations = HashMap::new();
        for sym in &export.symbols {
            if consumers.contains_key(sym.id.as_str())
                && (for_picker || scopes.contains(sym.id.as_str()))
            {
                *declarations.entry(sym.id.as_str()).or_insert(0usize) += 1;
            }
        }
        for (id, count) in declarations {
            if count != 1 || out.by_id.contains_key(id) {
                continue;
            }
            let bindings: HashSet<_> = consumers[id]
                .iter()
                .map(|c| {
                    digest([
                        c.contract.as_deref().unwrap_or(""),
                        c.via.as_deref().unwrap_or(""),
                        c.method.as_deref().unwrap_or(""),
                        &serde_json::to_string(&c.identity).expect("serializable HTTP binding"),
                    ])
                })
                .collect();
            if bindings.len() == 1 {
                out.by_id.insert(
                    id.into(),
                    Witness::Declaration {
                        scope: id.into(),
                        binding: bindings.into_iter().next().unwrap(),
                    },
                );
            }
        }
        out
    }

    pub(crate) fn get(&self, c: &Consumer) -> Option<Witness> {
        self.by_id.get(&c.site).cloned()
    }

    pub(crate) fn current(&self, d: &Decision) -> Option<(String, Witness)> {
        let saved = d.witness.as_ref()?;
        if let Some(before) = &self.before
            && let Witness::Expression { scope, group, .. } = saved
            && before.scopes.contains(scope)
            && !group.starts_with(SPLIT)
        {
            let id = before.ids.get(&d.call).unwrap_or(&d.call);
            let mut then = d.clone();
            then.call.clone_from(id);
            return before.witnesses.current(&then);
        }
        if let Some(w) = self.by_id.get(&d.call)
            && saved.matches(w)
        {
            return Some((d.call.clone(), w.clone()));
        }
        let Witness::Expression {
            scope,
            callee,
            expression,
            matches: 1,
            ..
        } = saved
        else {
            return None;
        };
        let id = self
            .unique
            .get(&(scope.clone(), callee.clone(), expression.clone()))?;
        let now = self.by_id.get(id)?;
        (saved != now && saved.matches(now)).then(|| (id.clone(), now.clone()))
    }
}
impl Witness {
    /// Compare the tracked source in memory so mirror readers never create a checkout or index.
    pub(crate) fn tracked_caller(
        &self,
        site: &str,
        path: &str,
        facts: &crate::lang::Facts,
        names: &crate::contract::Names,
        bytes: &[u8],
        export: &Export,
    ) -> Option<bool> {
        let (_, rest) = self.scope().split_once("::")?;
        let name = rest.strip_prefix(path)?.trim_start_matches("::");
        match self {
            Self::Expression {
                callee,
                expression,
                matches,
                group,
                ..
            } => {
                let (caller, suffix) = site.rsplit_once("::")?;
                let name = caller
                    .split_once("::")?
                    .1
                    .strip_prefix(path)?
                    .trim_start_matches("::");
                let ordinal = suffix.rsplit_once('#')?.1.parse::<usize>().ok()?;
                let mut calls: Vec<_> = facts
                    .calls
                    .iter()
                    .filter(|c| {
                        let old = facts.before_built(name) == name;
                        &c.callee == callee
                            && match old {
                                true => names.scope(path, &facts.before_built(&c.scope)) == name,
                                false => names.scope(path, &c.scope) == name,
                            }
                    })
                    .collect();
                let selected = bytes.get(calls.get(ordinal)?.range.clone())?;
                if digest([selected]) != *expression {
                    return Some(false);
                }
                calls.sort_by_key(|c| (c.range.start, c.range.end));
                let expressions = calls
                    .iter()
                    .map(|c| Some(digest([bytes.get(c.range.clone())?])))
                    .collect::<Option<Vec<_>>>()?;
                Some(
                    (*matches == 1 && expressions.iter().filter(|h| *h == expression).count() == 1)
                        || digest(&expressions) == *group,
                )
            }
            Self::Declaration { .. } => {
                let symbol = export.symbols.iter().find(|s| s.id == site)?;
                let mut spans = facts
                    .defs
                    .iter()
                    .map(|d| (&d.name, &d.range))
                    .chain(facts.declarations.iter().map(|d| (&d.name, &d.range)))
                    .filter(|(n, _)| names.def(path, n).as_deref() == Some(name));
                let old = bytes.get(spans.next()?.1.clone())?;
                spans
                    .next()
                    .is_none()
                    .then(|| blake3::hash(old).to_hex().as_str() == symbol.hash)
            }
        }
    }

    pub(crate) fn scope(&self) -> &str {
        match self {
            Self::Expression { scope, .. } | Self::Declaration { scope, .. } => scope,
        }
    }

    pub(crate) fn matches(&self, current: &Self) -> bool {
        self == current
            || matches!((self, current), (
            Self::Expression { scope, callee, expression, matches: 1, .. },
            Self::Expression { scope: s, callee: c, expression: e, matches: 1, .. }
        ) if scope == s && callee == c && expression == e)
    }
}

pub(crate) fn grouped(exports: &[Export], link: &Link) -> bool {
    exports
        .iter()
        .filter_map(|e| e.http.as_ref())
        .any(|p| p.conflict(link))
}

pub(crate) fn eligible<'a>(
    c: &Consumer,
    core: &[Link],
    exports: &'a [Export],
) -> Vec<(&'a Export, &'a Provider)> {
    let side = c.item_site();
    let links: Vec<_> = core
        .iter()
        .filter(|l| {
            l.item_site() == side
                && (Some(&l.contract) == c.contract.as_ref() || grouped(exports, l))
        })
        .collect();
    exports
        .iter()
        .flat_map(|e| e.providers.iter().map(move |p| (e, p)))
        .filter(|(_, p)| {
            contract::site_choices(&p.contract)
                && contract::eligible_site(&p.contract, exports, &p.site)
                && match &c.contract {
                    Some(_) => links
                        .iter()
                        .any(|l| contract::link_candidate(p, l, exports)),
                    None => crate::items::fits(c, p),
                }
        })
        .collect()
}

pub(crate) fn associations(
    c: &Consumer,
    core: &[Link],
    exports: &[Export],
    repo: &crate::workspace::Repository,
) -> Vec<Association> {
    let mut found = Vec::new();
    for (e, p) in eligible(c, core, exports) {
        let path = p
            .site
            .split_once("::")
            .and_then(|(_, rest)| rest.split_once("::"))
            .map(|(file, _)| file)
            .unwrap_or("");
        let boundary =
            crate::package::owner_of(&e.manifests, path).map_or(".", |m| m.path.as_str());
        let add = |out: &mut Vec<Association>, fields: &[&str]| {
            out.push(Association {
                site: p.site.clone(),
                source: digest(fields),
            })
        };
        add(
            &mut found,
            &[
                "registration",
                &e.repository,
                &p.contract,
                boundary,
                p.via.as_deref().unwrap_or(""),
            ],
        );
        for origin in &p.registrations {
            add(
                &mut found,
                &["iac-route", &e.repository, origin, &p.contract, boundary],
            );
        }
        let via = c.via.as_deref().unwrap_or("");
        if let Some(var) = via
            .strip_prefix("env:")
            .and_then(|s| s.split_whitespace().next())
            && let Some(dir) = repo.config.declared_dir(var)
            && e.repository == repo.identity
            && (dir == "."
                || path
                    .strip_prefix(dir)
                    .is_some_and(|rest| rest.starts_with('/')))
        {
            add(
                &mut found,
                &[
                    "base_url",
                    &repo.identity,
                    "meada.toml",
                    var,
                    &p.contract,
                    dir,
                ],
            );
        }
        if let Some(host) = via
            .split_whitespace()
            .next()
            .and_then(|v| v.strip_prefix("host:"))
        {
            for origin in crate::http::documents::host_origins(c, repo, e, p, host) {
                add(
                    &mut found,
                    &["host", &e.repository, origin, &p.contract, boundary, host],
                );
            }
        }
        for prepared in exports.iter().filter_map(|e| e.http.as_ref()) {
            for source in core
                .iter()
                .filter(|l| l.consumer == c.site && l.provider == p.site)
                .flat_map(|l| prepared.sources(&c.site, &p.site, &l.contract))
            {
                found.push(Association {
                    site: p.site.clone(),
                    source: source.clone(),
                });
            }
        }
    }
    found.sort();
    found.dedup();
    found
}
