//! What a name that finds nothing as it is written may still mean: a member by its own name, or
//! by its type and name, after its path or not. `context`, `trace` and `search` ask here once their
//! own lookups found nothing in the whole workspace, so a name that answers today answers the same.

use rusqlite::Connection;

use crate::index::{self, Symbol};
use crate::{Result, contract};

/// A symbol's name in its file, with no parameter list: `Cart.save` for
/// `<repository>::<path>::Cart.save(string)`. `None` for a name that is no path of identifiers,
/// such as a route's.
fn name(id: &str) -> Option<&str> {
    let name = id.splitn(3, "::").nth(2)?;
    let name = name.split('(').next().unwrap_or(name);
    (!name.contains([' ', '/', '@'])).then_some(name)
}

/// The last part of a symbol's name, when it is an identifier: what a call of it is written with.
pub(super) fn member(id: &str) -> Option<&str> {
    let last = name(id)?.rsplit('.').next()?;
    let whole = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    (!last.is_empty() && last.chars().all(whole)).then_some(last)
}

/// What `asked` says of the symbol `id` after the repository and the path it is in, when it
/// writes them: `Cart::save` of `src/cart.ts::Cart::save`. A path that is not the symbol's stays,
/// so it fits no name.
fn within<'a>(id: &str, asked: &'a str) -> &'a str {
    let mut parts = id.splitn(3, "::");
    let (repository, path) = (parts.next(), parts.next());
    let after = |asked: &'a str, part: Option<&str>| {
        part.and_then(|part| asked.strip_prefix(part)?.strip_prefix("::"))
    };
    let asked = after(asked, repository).unwrap_or(asked);
    after(asked, path).unwrap_or(asked)
}

/// How `path`, a member as it was asked for, reads a symbol's `name`, the closest reading first:
/// `Type.member` as it is, the same through a trait (`Type.Trait.member`), and a bare `member` of
/// any type. `None` when it does not.
fn reading(path: &str, name: &str) -> Option<u8> {
    if name == path {
        return Some(0);
    }
    let asked: Vec<&str> = path.split('.').collect();
    let held: Vec<&str> = name.split('.').collect();
    match (&asked[..], &held[..]) {
        ([of, member], [t, _, m]) if of == t && member == m => Some(1),
        ([member], [.., m]) if member == m => Some(2),
        _ => None,
    }
}

/// The symbols `asked` may mean, each with the position of its repository, by the closest
/// `reading` that any repository has. A path or a type that is written is never dropped:
/// `Wrong.save` finds nothing, even where one `save` exists.
pub(super) fn widened(dbs: &[Connection], asked: &str) -> Result<Vec<(usize, Symbol)>> {
    let member = asked.rsplit(['.', ':']).next().unwrap_or(asked);
    let whole = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
    let written = member.is_empty() || !member.chars().all(whole);
    if written || asked.starts_with("process::") || contract::kind_of(asked).is_some() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for (n, db) in dbs.iter().enumerate() {
        for symbol in index::symbols_ending(db, member)? {
            let path = within(&symbol.id, asked).replace("::", ".");
            if let Some(read) = name(&symbol.id).and_then(|name| reading(&path, name)) {
                found.push((read, n, symbol));
            }
        }
    }
    let closest = found.iter().map(|(read, ..)| *read).min();
    found.retain(|(read, ..)| Some(*read) == closest);
    Ok(found
        .into_iter()
        .map(|(_, n, symbol)| (n, symbol))
        .collect())
}
