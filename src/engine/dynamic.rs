//! Functions that run without their name at the call: who a function is handed to, and what a call of
//! a parameter or of a written key may run.

use std::collections::HashMap;
use std::rc::Rc;

use rusqlite::Connection;

use crate::Result;
use crate::index::{Export, dynamic as index, unread};
use crate::render::{DEFAULT_BUDGET, label};

/// The most functions a call lists under the default budget. A larger budget lists more, in proportion.
const CANDIDATES: usize = 20;

/// A place that hands the symbol over: its path and position, the function around it and the name of
/// who receives it.
pub(super) struct Handed {
    pub path: String,
    pub start: i64,
    pub around: Option<String>,
    pub to: String,
}

#[derive(Default)]
pub(super) struct Dynamic {
    pub handed: Vec<Handed>,
    /// By call, what its line says of the functions it may run.
    pub runs: HashMap<String, String>,
}

/// What the tables of `dbs[n]` say of the symbol `id` and of `calls`, the calls it makes.
pub(super) fn dynamic(
    dbs: &[Connection],
    n: usize,
    id: &str,
    calls: &[&str],
    budget: Option<usize>,
) -> Result<Dynamic> {
    let mut found = Dynamic::default();
    for place in index::handed(&dbs[n], id)? {
        let around = unread::around(&dbs[n], &place.path, place.start as usize)?;
        found.handed.push(Handed {
            around: around.map(|id| label(&id).to_string()),
            to: name(dbs, &place.recipient)?,
            path: place.path,
            start: place.start,
        });
    }
    found.runs = runs_of(dbs, n, calls, budget)?;
    Ok(found)
}

/// What every call that `exports` hold may run, by call.
pub(super) fn runs(
    dbs: &[Connection],
    exports: &[Export],
    budget: Option<usize>,
) -> Result<HashMap<String, String>> {
    let mut found = HashMap::new();
    for (n, export) in exports.iter().enumerate() {
        let calls = export.calls.iter().filter(|c| c.kind.is_none());
        let calls: Vec<&str> = calls.map(|c| c.id.as_str()).collect();
        found.extend(runs_of(dbs, n, &calls, budget)?);
    }
    Ok(found)
}

fn runs_of(
    dbs: &[Connection],
    n: usize,
    calls: &[&str],
    budget: Option<usize>,
) -> Result<HashMap<String, String>> {
    let mut found = HashMap::new();
    let budget = budget.unwrap_or(DEFAULT_BUDGET);
    let limit = CANDIDATES.max(CANDIDATES.saturating_mul(budget) / DEFAULT_BUDGET);
    // Calls of one slot share its list, and its text.
    let mut told: HashMap<*const index::Received, String> = HashMap::new();
    for (call, list) in index::received(&dbs[n], calls, limit)? {
        let key = Rc::as_ptr(&list);
        if !told.contains_key(&key) && list.count > 0 {
            let names: Vec<String> = (list.functions.iter())
                .map(|id| name(dbs, id))
                .collect::<Result<_>>()?;
            let more = match list.count - names.len() {
                0 => String::new(),
                left => format!(", +{left} more"),
            };
            told.insert(key, format!("; candidates: {}{more}", names.join(", ")));
        }
        found.extend(told.get(&key).map(|text| (call, text.clone())));
    }
    Ok(found)
}

/// The shortest name that `context` reads as the symbol `id` alone: its own, or after its path, or its
/// whole identity.
pub(super) fn name(dbs: &[Connection], id: &str) -> Result<String> {
    let own = label(id);
    let path = id.split_once("::").map_or(id, |(_, rest)| rest);
    for name in [own, path] {
        let mut others = dbs.iter().map(|db| index::another_named(db, name, id));
        if !others.try_fold(false, |found, other| other.map(|other| found || other))? {
            return Ok(name.to_string());
        }
    }
    Ok(id.to_string())
}
