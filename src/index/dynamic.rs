//! Reads the functions handed over by name and the calls that run what was handed.

use std::collections::HashMap;
use std::rc::Rc;

use rusqlite::{Connection, params};

use meada_core::export as written;

use super::listed;
use crate::Result;

/// A place that hands a function over, and the symbol that receives it.
pub(crate) struct Handed {
    pub path: String,
    pub start: i64,
    pub recipient: String,
}

/// Where the function `id` is an argument of a call, by path and position. The slot of an argument
/// starts with its position, and that of a table is a key: the place that keeps a function in a table
/// is no call. A place that hands it in two slots of one recipient counts once.
pub(crate) fn handed(db: &Connection, id: &str) -> Result<Vec<Handed>> {
    let mut statement = db.prepare_cached(
        "SELECT DISTINCT path, start, recipient FROM handed \
         WHERE function = ?1 AND slot GLOB '[0-9]*' \
         ORDER BY path, start, recipient",
    )?;
    let rows = statement.query_map(params![id], |row| {
        Ok(Handed {
            path: row.get(0)?,
            start: row.get(1)?,
            recipient: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What one slot of a symbol received: some of the functions, by identity, and how many there are.
#[derive(Clone, Default)]
pub(crate) struct Received {
    pub functions: Vec<String>,
    pub count: usize,
}

/// The slot each of `calls` runs and what it received, `limit` functions at most. Calls of one slot
/// share its list, which is read once.
pub(crate) fn received(
    db: &Connection,
    calls: &[&str],
    limit: usize,
) -> Result<Vec<(String, Rc<Received>)>> {
    let mut found = Vec::new();
    let mut lists: HashMap<(String, String), Rc<Received>> = HashMap::new();
    let mut statement = db.prepare_cached(
        "SELECT DISTINCT call, recipient, slot FROM invoked \
         WHERE call IN (SELECT value FROM json_each(?1)) ORDER BY call",
    )?;
    let mut given = db.prepare_cached(
        "SELECT DISTINCT function FROM handed WHERE recipient = ?1 AND slot = ?2 ORDER BY function",
    )?;
    let mut rows = statement.query(params![listed(calls)])?;
    while let Some(row) = rows.next()? {
        let slot: (String, String) = (row.get(1)?, row.get(2)?);
        let list = match lists.get(&slot) {
            Some(list) => Rc::clone(list),
            None => {
                let mut list = Received::default();
                let mut functions = given.query(params![slot.0, slot.1])?;
                while let Some(function) = functions.next()? {
                    if list.functions.len() < limit {
                        list.functions.push(function.get(0)?);
                    }
                    list.count += 1;
                }
                Rc::clone(lists.entry(slot).or_insert(Rc::new(list)))
            }
        };
        found.push((row.get(0)?, list));
    }
    Ok(found)
}

/// Whether `db` has a symbol whose whole name, after its file, is `name`, other than `id`.
pub(crate) fn another_named(db: &Connection, name: &str, id: &str) -> Result<bool> {
    let end = format!("::{name}");
    let mut statement =
        db.prepare_cached("SELECT id FROM symbols WHERE instr(id, ?1) > 0 AND id != ?2")?;
    let mut rows = statement.query(params![end, id])?;
    while let Some(row) = rows.next()? {
        if row.get_ref(0)?.as_str()?.ends_with(&end) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Both tables, as the export writes them: by every field, each row once.
pub(crate) fn whole(db: &Connection) -> Result<(Vec<written::Handed>, Vec<written::Invoked>)> {
    let handed = db
        .prepare(
            "SELECT DISTINCT recipient, slot, function, path, start FROM handed ORDER BY 1, 2, 3, 4, 5",
        )?
        .query_map([], |row| {
            let mut handed = written::Handed::default();
            handed.recipient = row.get(0)?;
            handed.slot = row.get(1)?;
            handed.function = row.get(2)?;
            handed.path = row.get(3)?;
            handed.start = row.get(4)?;
            Ok(handed)
        })?
        .collect::<rusqlite::Result<_>>()?;
    let invoked = db
        .prepare("SELECT DISTINCT recipient, slot, call, path FROM invoked ORDER BY 1, 2, 3, 4")?
        .query_map([], |row| {
            let mut invoked = written::Invoked::default();
            invoked.recipient = row.get(0)?;
            invoked.slot = row.get(1)?;
            invoked.call = row.get(2)?;
            invoked.path = row.get(3)?;
            Ok(invoked)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok((handed, invoked))
}
