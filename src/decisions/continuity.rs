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

pub(crate) fn witness(export: &Export, c: &Consumer, files: &mut Files) -> Option<Witness> {
    if let Some(call) = export.calls.iter().find(|row| row.id == c.site) {
        let name = callee(&call.id);
        let mut rows: Vec<_> = export
            .calls
            .iter()
            .filter(|other| {
                other.caller == call.caller
                    && callee(&other.id) == name
                    && other.span.path == call.span.path
            })
            .collect();
        rows.sort_by_key(|row| (row.span.start, row.span.end));
        let bytes = files.get(&call.span.path)?;
        let mut group = Vec::new();
        let mut expression = None;
        for row in rows {
            let hash =
                digest(
                    [
                        bytes
                            .get(row.span.start.try_into().ok()?..row.span.end.try_into().ok()?)?,
                    ],
                );
            if row.id == call.id {
                expression = Some(hash.clone());
            }
            group.push(hash);
        }
        let expression = expression?;
        let matches = group.iter().filter(|h| **h == expression).count();
        Some(Witness::Expression {
            scope: call.caller.clone(),
            callee: name.into(),
            expression,
            matches,
            group: digest(group),
        })
    } else {
        let mut symbols = export.symbols.iter().filter(|s| s.id == c.site);
        symbols.next()?;
        if symbols.next().is_some() {
            return None;
        }
        Some(Witness::Declaration {
            scope: c.site.clone(),
            binding: digest([
                c.contract.as_deref().unwrap_or(""),
                c.via.as_deref().unwrap_or(""),
                c.method.as_deref().unwrap_or(""),
                &serde_json::to_string(&c.identity).ok()?,
            ]),
        })
    }
}

impl Witness {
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

impl Decision {
    pub(crate) fn current(&self, export: &Export, files: &mut Files) -> Option<(String, Witness)> {
        let saved = self.witness.as_ref()?;
        let mut found = None;
        for c in &export.consumers {
            if c.site != saved.scope()
                && !c
                    .site
                    .strip_prefix(saved.scope())
                    .is_some_and(|s| s.starts_with("::"))
            {
                continue;
            }
            let Some(now) = witness(export, c, files) else {
                continue;
            };
            if !saved.matches(&now) || (saved == &now && c.site != self.call) {
                continue;
            }
            let pair = (c.item_site().into_owned(), now);
            if found.as_ref().is_some_and(|other| other != &pair) {
                return None;
            }
            found = Some(pair);
        }
        found
    }
}

pub(crate) fn eligible<'a>(
    c: &Consumer,
    core: &[Link],
    exports: &'a [Export],
) -> Vec<(&'a Export, &'a Provider)> {
    let side = c.item_site();
    let links: Vec<_> = core
        .iter()
        .filter(|l| l.item_site() == side && Some(&l.contract) == c.contract.as_ref())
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
            for (_, origin) in p.hosts.iter().filter(|(h, _)| h.eq_ignore_ascii_case(host)) {
                add(
                    &mut found,
                    &["host", &e.repository, origin, &p.contract, boundary, host],
                );
            }
        }
        for prepared in exports.iter().filter_map(|e| e.http.as_ref()) {
            for source in prepared.sources(&c.site, &p.site, c.contract.as_deref().unwrap_or("")) {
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
