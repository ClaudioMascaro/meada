//! The lines `context` prints for a symbol's calls and uses inside its repository.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::dynamic::Dynamic;
use crate::contract::Level;
use crate::index::{CallSite, Export, Symbol};
use crate::render::{self, Files, callee, label, mark, section};

/// What `context` prints for the calls and uses of a symbol.
pub(super) struct Relations {
    /// `callers by level:` with how many callers each level has, when there is a caller.
    pub by_level: Option<String>,
    /// `callers:`, `callees:` and the sections after them.
    pub sections: Vec<String>,
    /// Where each caller's call is: its path, start and end.
    pub sites: HashSet<(String, i64, i64)>,
    /// Where each call that may reach it through an interface is, in the same way.
    pub through: HashSet<(String, i64, i64)>,
    /// How many uses read the symbol as a value.
    pub values: usize,
}

/// The callers come strongest level first, so a cut answer keeps the ones it is surest of.
pub(super) fn relations(
    identity: &str,
    export: &Export,
    files: &mut Files,
    id: &str,
    dynamic: &Dynamic,
) -> Relations {
    let symbols: HashMap<&str, &Symbol> =
        export.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let (mut callers, mut used_by): (Vec<_>, Vec<_>) = export
        .calls
        .iter()
        .filter(|c| c.target.as_deref() == Some(id) || c.candidates.iter().any(|t| t == id))
        .partition(|c| c.kind.is_none());
    callers.sort_by_key(|c| (c.level, &c.span.path, c.span.start));
    let sites = (callers.iter())
        .map(|c| (c.span.path.clone(), c.span.start, c.span.end))
        .collect();
    // A use kept as a value and handed to a symbol has the row that says to whom.
    let handed = |c: &&CallSite| {
        (dynamic.handed.iter()).any(|h| h.path == c.span.path && h.start == c.span.start)
    };
    used_by.retain(|c| c.kind.as_deref() != Some("value") || !handed(c));
    let values = dynamic.handed.len()
        + (used_by.iter())
            .filter(|c| c.kind.as_deref() == Some("value"))
            .count();
    let mut levels: BTreeMap<Level, usize> = BTreeMap::new();
    for level in callers.iter().filter_map(|c| c.level) {
        *levels.entry(level).or_default() += 1;
    }
    let counted: Vec<String> = (levels.iter())
        .map(|(level, n)| format!("{n} {}", level.name()))
        .collect();
    let by_level =
        (!counted.is_empty()).then(|| format!("callers by level: {}", counted.join(", ")));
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
    let mut rows: Vec<(&str, i64, String)> = (dynamic.handed.iter())
        .map(|h| {
            let location = files.at(&h.path, h.start);
            let name = h.around.as_deref().unwrap_or("(top level)");
            let row = format!("{identity} {location} {name} (value) to {}", h.to);
            (h.path.as_str(), h.start, row)
        })
        .collect();
    rows.extend(used_by.iter().map(|c| {
        let name = match c.holder.as_deref() {
            Some(holder) => Some(label(holder)),
            None => symbols
                .contains_key(c.caller.as_str())
                .then(|| label(&c.caller)),
        };
        let location = files.at(&c.span.path, c.span.start);
        let kind = c.kind.as_deref().unwrap_or_default();
        let name = name.unwrap_or("(top level)");
        let row = format!("{identity} {location} {name} ({kind})");
        (c.span.path.as_str(), c.span.start, row)
    }));
    rows.sort();
    let used_by: Vec<String> = rows.into_iter().map(|(_, _, row)| row).collect();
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
                let targets: Vec<&Symbol> = c
                    .target
                    .iter()
                    .chain(&c.candidates)
                    .filter_map(|t| symbols.get(t.as_str()).copied())
                    .collect();
                let on = c
                    .decorates
                    .as_deref()
                    .map_or(String::new(), |d| format!(" on {}", label(d)));
                let runs = dynamic.runs.get(&c.id).map_or("", String::as_str);
                if targets.is_empty() {
                    let callee = callee(&c.id);
                    let location = files.at(&c.span.path, c.span.start);
                    let line = format!("{identity} {location} (unresolved) {callee}{on}{runs}");
                    return vec![line];
                }
                let mut rows: Vec<String> = render::overload_sets(targets, |t| &t.id)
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
                    .collect();
                if let Some(last) = rows.last_mut() {
                    last.push_str(runs);
                }
                rows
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
    if !used_by.is_empty() {
        lines.extend(section("used by", used_by));
    }
    if !uses.is_empty() {
        lines.extend(section("uses", uses));
    }
    Relations {
        by_level,
        sections: lines,
        sites,
        through: HashSet::new(),
        values,
    }
}

pub(super) fn line(identity: &str, files: &mut Files, symbol: &Symbol, name: &str) -> String {
    let location = files.at(&symbol.span.path, symbol.span.start);
    format!("{identity} {location} {name}")
}
