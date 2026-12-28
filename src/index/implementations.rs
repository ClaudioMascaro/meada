//! Reads the pairs of a method of a trait, an interface or a base class and what implements it.

use rusqlite::{Connection, params};

use meada_core::export as written;

use super::{CallSite, calls_where, listed};
use crate::Result;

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

/// The calls that reach `member`, by its link or as one of its candidates.
pub(crate) fn calls_of(db: &Connection, member: &str) -> Result<Vec<CallSite>> {
    let filter = "WHERE kind IS NULL AND (target IN (SELECT value FROM json_each(?1)) \
                  OR id IN (SELECT call FROM candidates WHERE target IN (SELECT value FROM json_each(?1))))";
    calls_where(db, filter, &listed(&[member]), &|_| false)
}

/// The table, as the export writes it: by both fields, each pair once.
pub(crate) fn whole(db: &Connection) -> Result<Vec<written::Implementation>> {
    let pairs = db
        .prepare("SELECT DISTINCT member, implementation FROM implementations ORDER BY 1, 2")?
        .query_map([], |row| {
            let mut pair = written::Implementation::default();
            pair.member = row.get(0)?;
            pair.implementation = row.get(1)?;
            Ok(pair)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(pairs)
}
