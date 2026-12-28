//! The calls that may reach a symbol and that the graph does not link to it: a place to check, never
//! a caller. One module decides what counts as one.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::Connection;

use super::lookup;
use super::relations::Relations;
use super::unread::unread;
use crate::Result;
use crate::index::leads as index;
use crate::index::{CallSite, Symbol};
use crate::package::Imported;
use crate::render::{Files, callee, label};

/// The most sites with a line each. With more, a line is a file.
pub(super) const SITES: usize = 50;
/// The written forms a file's line names.
pub(super) const FORMS: usize = 3;

pub(super) struct Leads {
    /// `leads:`, when there is a possible caller, a place in unread code or no caller at all.
    pub line: Option<String>,
    /// `possible callers:`, for a symbol with no linked caller, then `unread code:`, or nothing.
    pub section: Vec<String>,
}

/// What may call `symbol` beside its callers in `related`, in the repository that holds it. The
/// calls of `imported` have a target already, through a package import.
pub(super) fn leads(
    db: &Connection,
    identity: &str,
    files: &mut Files,
    symbol: &Symbol,
    related: &Relations,
    imported: &Imported,
) -> Result<Leads> {
    let mut sites: Vec<CallSite> = match lookup::member(&symbol.id) {
        Some(name) => index::possible_calls(db, &symbol.id, name)?,
        None => Vec::new(),
    };
    sites.retain(|c| !imported.linked.contains(c.id.as_str()));
    let mut seen: HashSet<_> = related.sites.union(&related.through).cloned().collect();
    sites.retain(|c| seen.insert((c.span.path.clone(), c.span.start, c.span.end)));
    let found = match (sites.len(), imported.reaching, related.values) {
        (1.., _, _) => Some(format!("{} possible", sites.len())),
        _ if !related.sites.is_empty() => None,
        (_, 1, _) => Some("1 package consumer".to_string()),
        (_, n @ 2.., _) => Some(format!("{n} package consumers")),
        (_, _, 0) if !related.through.is_empty() => None,
        (_, _, 0) => Some("none in the graph".to_string()),
        (_, _, 1) => Some("1 use as a value".to_string()),
        (_, _, n) => Some(format!("{n} uses as a value")),
    };
    let mut section = Vec::new();
    // Beside a linked caller they are counted and not listed: nearly all of them call another
    // function of the name.
    if !sites.is_empty() && related.sites.is_empty() {
        section.push("possible callers:".to_string());
        section.extend(match sites.len() > SITES {
            false => (sites.iter())
                .map(|c| {
                    let at = files.at(&c.span.path, c.span.start);
                    let to = (c.target.as_deref())
                        .map_or(String::new(), |t| format!(", links to {}", label(t)));
                    format!(
                        "{identity} {at} {} (possible: {}{to})",
                        caller(c),
                        callee(&c.id)
                    )
                })
                .collect(),
            true => by_file(db, identity, symbol, &sites)?,
        });
    }
    let unread = unread(db, identity, files, symbol, !related.sites.is_empty())?;
    section.extend(unread.section);
    let through = match related.through.len() {
        0 => None,
        n => Some(format!("{n} through an interface")),
    };
    let mut parts = Vec::from_iter(through.into_iter().chain(found));
    match unread.count {
        0 if !unread.searched || parts.is_empty() && unread.unsearched == 0 => {}
        0 => parts.push("none in unread code".to_string()),
        n => parts.push(format!("{n} in unread code")),
    }
    match unread.unsearched {
        0 => {}
        1 => parts.push("1 file not searched".to_string()),
        n => parts.push(format!("{n} files not searched")),
    }
    Ok(Leads {
        line: (!parts.is_empty()).then(|| format!("leads: {}", parts.join("; "))),
        section,
    })
}

/// The name of the function around a call, as `callers:` prints it.
pub(super) fn caller(call: &CallSite) -> &str {
    // A call at the top level has its file for a caller: `<repository>::<path>`.
    match call.caller.splitn(3, "::").nth(2) {
        Some(_) => label(&call.caller),
        None => "(top level)",
    }
}

/// One line per file: the symbol's own first, then the ones that already link to a symbol of
/// that file, then the rest, each group by path.
fn by_file(
    db: &Connection,
    identity: &str,
    symbol: &Symbol,
    sites: &[CallSite],
) -> Result<Vec<String>> {
    let own = &symbol.span.path;
    let near: HashSet<String> = index::files_linking_to(db, own)?.into_iter().collect();
    let mut files: BTreeMap<(usize, &str), Vec<&CallSite>> = BTreeMap::new();
    for c in sites {
        let path = &c.span.path;
        let rank = match () {
            _ if path == own => 0,
            _ if near.contains(path) => 1,
            _ => 2,
        };
        files.entry((rank, path)).or_default().push(c);
    }
    Ok((files.into_iter())
        .map(|((_, path), sites)| {
            let mut forms: HashMap<&str, usize> = HashMap::new();
            for c in &sites {
                *forms.entry(callee(&c.id)).or_default() += 1;
            }
            let mut forms: Vec<_> = forms.into_iter().collect();
            forms.sort_by_key(|&(form, n)| (std::cmp::Reverse(n), form));
            let forms: Vec<String> = (forms.iter().take(FORMS))
                .map(|(form, n)| format!("{form} {n}"))
                .collect();
            let elsewhere = match sites.iter().filter(|c| c.target.is_some()).count() {
                0 => String::new(),
                1 => ", 1 links elsewhere".to_string(),
                n => format!(", {n} link elsewhere"),
            };
            let noun = if sites.len() == 1 { "site" } else { "sites" };
            let (n, forms) = (sites.len(), forms.join(", "));
            format!("{identity} {path}: {n} {noun}{elsewhere} ({forms})")
        })
        .collect())
}
