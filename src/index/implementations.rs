//! Reads the pairs of a method of a trait, an interface or a base class and what implements it.

use rusqlite::{Connection, params};

use meada_core::export as written;

use super::{CallSite, calls_where, listed};
use crate::Result;
use crate::contract::Level;
use crate::lang;
use crate::render::callee;

/// A method that another one implements, and how many methods do, itself included when it has a body.
pub(crate) struct Member {
    pub id: String,
    pub implementations: usize,
}

/// What `id` implements. Every implementation of the member is counted, also those of other files, so
/// "the only one" is said of the whole index.
pub(crate) fn members(db: &Connection, id: &str) -> Result<Vec<Member>> {
    let mut statement = db.prepare_cached(
        "SELECT member, (SELECT count(DISTINCT o.implementation) FROM implementations o \
                         WHERE o.member = i.member) \
         FROM implementations i WHERE implementation = ?1 AND member <> ?1 \
         GROUP BY member ORDER BY member",
    )?;
    let rows = statement.query_map(params![id], |row| {
        Ok(Member {
            id: row.get(0)?,
            implementations: row.get::<_, i64>(1)? as usize,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Every pair of the members that `ids` implement, or that `ids` are when `down`, so the implementations of
/// each can be counted.
pub(crate) fn pairs<S: AsRef<str>>(
    db: &Connection,
    ids: &[S],
    down: bool,
) -> Result<Vec<written::Implementation>> {
    let members = match down {
        true => "SELECT value FROM json_each(?1)",
        false => {
            "SELECT member FROM implementations \
             WHERE implementation IN (SELECT value FROM json_each(?1))"
        }
    };
    let filter = format!("WHERE member IN ({members})");
    pairs_where(db, &filter, &listed(ids))
}

/// How sure it is that a call of a member runs one of its `count` implementations, and why.
pub(crate) fn sureness(count: usize) -> (Level, String) {
    match count {
        1 => (
            Level::Inferred,
            "the only indexed implementation".to_string(),
        ),
        n => (Level::Ambiguous, format!("{n} implementations")),
    }
}

/// Whether a call names the base class itself, `super.touch()` or `base.Ship()`: it runs the method there,
/// and never the one that takes its place.
pub(crate) fn of_the_base(call: &CallSite) -> bool {
    let pack = lang::pack_for(&call.span.path).map(|pack| lang::pack(lang::resolver_of(pack)));
    let Some(base) = pack.and_then(|pack| pack.base_receiver()) else {
        return false;
    };
    // ponytail: Kotlin's `super<Store>.touch()` is kept as `(expression).touch`, so it has a row. Its own
    // form would change the identity of calls already saved.
    let rest = callee(&call.id).strip_prefix(base);
    rest.is_some_and(|rest| rest.starts_with('.'))
}

/// The calls that reach `member`, by its link or as one of its candidates.
pub(crate) fn calls_of(db: &Connection, member: &str) -> Result<Vec<CallSite>> {
    let filter = "WHERE kind IS NULL AND (target IN (SELECT value FROM json_each(?1)) \
                  OR id IN (SELECT call FROM candidates WHERE target IN (SELECT value FROM json_each(?1))))";
    calls_where(db, filter, &listed(&[member]), &|_| false)
}

/// The table, as the export writes it: by both fields, each pair once.
pub(crate) fn whole(db: &Connection) -> Result<Vec<written::Implementation>> {
    pairs_where(db, "", "[]")
}

fn pairs_where(db: &Connection, filter: &str, list: &str) -> Result<Vec<written::Implementation>> {
    let mut statement = db.prepare_cached(&format!(
        "SELECT DISTINCT member, implementation FROM implementations {filter} ORDER BY 1, 2"
    ))?;
    let mut rows = match statement.parameter_count() {
        0 => statement.query([])?,
        _ => statement.query(params![list])?,
    };
    let mut pairs = Vec::new();
    while let Some(row) = rows.next()? {
        let mut pair = written::Implementation::default();
        pair.member = row.get(0)?;
        pair.implementation = row.get(1)?;
        pairs.push(pair);
    }
    Ok(pairs)
}
