//! What a name that finds nothing as it is written may still mean: a member by its own name, or
//! by its type and name. `context` and `trace` ask here once their own lookups found nothing in
//! the whole workspace, so a name that answers today answers the same.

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

/// The symbols `asked` may mean, each with the position of its repository, from the first of
/// these readings that any repository has: `Type::member` or `Type.member` as `Type.member`, the
/// same through a trait (`Type.Trait.member`), and a bare `member` of any type. A type that is
/// written is never dropped: `Wrong.save` finds nothing, even where one `save` exists.
pub(super) fn widened(dbs: &[Connection], asked: &str) -> Result<Vec<(usize, Symbol)>> {
    let path = asked.replace("::", ".");
    let parts: Vec<&str> = path.split('.').collect();
    let written = asked.contains(['/', '(', '#', ' ', '@']) || parts.contains(&"");
    if written || asked.starts_with("process::") || contract::kind_of(asked).is_some() {
        return Ok(Vec::new());
    }
    let member = parts[parts.len() - 1];
    let mut found = Vec::new();
    for (n, db) in dbs.iter().enumerate() {
        let ending = index::symbols_ending(db, member)?;
        found.extend(ending.into_iter().map(|s| (n, s)));
    }
    let readings: [&dyn Fn(&str) -> bool; 3] = [
        &|name| name == path,
        &|name| match (&parts[..], &name.split('.').collect::<Vec<_>>()[..]) {
            ([of, member], [t, _, m]) => of == t && member == m,
            _ => false,
        },
        &|name| parts.len() == 1 && name.rsplit('.').next() == Some(member),
    ];
    for fits in readings {
        let fit = |s: &Symbol| name(&s.id).is_some_and(fits);
        if found.iter().any(|(_, s)| fit(s)) {
            found.retain(|(_, s)| fit(s));
            return Ok(found);
        }
    }
    Ok(Vec::new())
}
