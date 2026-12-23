//! Reads the calls whose written name is a symbol's and that the graph does not link to it.

use rusqlite::{Connection, params};

use super::{CallSite, calls_where, listed};
use crate::Result;
use crate::render::callee;

/// The name a call is written with, last: `save` for `this.cart.save` and for `Cart::save`.
fn written(callee: &str) -> &str {
    let ends = |c: char| matches!(c, '.' | ':' | '>');
    callee.rsplit(ends).next().unwrap_or(callee)
}

/// The calls written with the whole last name `name` that may reach the symbol `id`: one with no
/// target and no candidate, or one linked to another symbol by its name alone. A use that is no
/// call is never one, and neither is an ambiguous call, whose candidates are known. By path and
/// position.
pub(crate) fn possible_calls(db: &Connection, id: &str, name: &str) -> Result<Vec<CallSite>> {
    // An identity ends with the written name and `#<n>`: a scan, but of one column.
    let filter = "WHERE kind IS NULL AND instr(id, json_extract(?1, '$[1]')) > 0 \
                  AND CASE WHEN target IS NULL \
                  THEN NOT EXISTS (SELECT 1 FROM candidates WHERE call = calls.id) \
                  ELSE level = 'inferred' AND target <> json_extract(?1, '$[0]') END";
    let end = format!("{name}#");
    let mut calls = calls_where(db, filter, &listed(&[id, &end]), &|_| false)?;
    calls.retain(|c| written(callee(&c.id)) == name);
    calls.sort_by(|a, b| {
        let at = |c: &CallSite| (c.span.path.clone(), c.span.start, c.span.end);
        at(a).cmp(&at(b))
    });
    Ok(calls)
}

/// The files with a call or a use linked to a symbol of `path`.
pub(crate) fn files_linking_to(db: &Connection, path: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare_cached(
            "SELECT DISTINCT path FROM calls \
             WHERE target IN (SELECT id FROM symbols WHERE path = ?1)",
        )?
        .query_map(params![path], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::written;

    #[test]
    fn the_last_name_is_the_whole_one_after_the_last_separator() {
        for (callee, name) in [
            ("save", "save"),
            ("next.save", "save"),
            ("this.cart?.save", "save"),
            ("Cart::save", "save"),
            ("cart->save", "save"),
            ("resave", "resave"),
        ] {
            assert_eq!(written(callee), name);
        }
    }
}
