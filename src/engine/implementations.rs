//! The calls that reach a method through the trait, the interface or the base class it implements.

use std::collections::HashSet;

use rusqlite::Connection;

use super::relations::Relations;
use crate::Result;
use crate::contract::Level;
use crate::index::CallSite;
use crate::index::implementations as index;
use crate::render::{Files, label};

/// `through an interface:`, a line for each call of a method that `id` implements. The call reaches that
/// method for certain and `id` only perhaps, so the level is never above `inferred`. A call that
/// `callers:` lists already has no second line.
pub(super) fn through(
    db: &Connection,
    identity: &str,
    files: &mut Files,
    id: &str,
    related: &mut Relations,
) -> Result<()> {
    let mut found: Vec<(Level, CallSite, String)> = Vec::new();
    for member in index::members(db, id)? {
        let (level, which) = index::sureness(member.implementations);
        let why = format!("through {}, {which}", label(&member.id));
        let calls = index::calls_of(db, &member.id)?;
        for call in calls.into_iter().filter(|call| !index::of_the_base(call)) {
            let level = call.level.map_or(level, |own| own.max(level));
            found.push((level, call, why.clone()));
        }
    }
    let at = |c: &CallSite| (c.span.path.clone(), c.span.start, c.span.end);
    found.sort_by(|a, b| (a.0, at(&a.1), &a.2).cmp(&(b.0, at(&b.1), &b.2)));
    let mut seen: HashSet<_> = related.sites.clone();
    found.retain(|(_, call, _)| seen.insert(at(call)));
    if found.is_empty() {
        return Ok(());
    }
    let mut rows = vec!["through an interface:".to_string()];
    for (level, call, why) in &found {
        let place = files.at(&call.span.path, call.span.start);
        let caller = super::leads::caller(call);
        let level = level.name();
        rows.push(format!("{identity} {place} {caller} [{level}: {why}]"));
    }
    // After `callers:`, whose lines come first in `sections`.
    let callees = |line: &String| line.starts_with("callees:");
    let after = related.sections.iter().position(callees);
    let after = after.unwrap_or(related.sections.len());
    related.sections.splice(after..after, rows);
    related.through = found.iter().map(|(_, call, _)| at(call)).collect();
    Ok(())
}
