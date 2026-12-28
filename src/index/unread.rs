//! Reads where a name is written in the code that is in no graph: what a pack skipped in a file it
//! read, a file no program of the repository reaches, and the files only their text can answer for.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;

use crate::Result;
use crate::lang::{self, SkipKind, Skipped};
use crate::render::callee;

/// How a place was found, and what it says of itself in an answer.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Seen {
    Skipped(SkipKind),
    /// A call of a file that no program of the repository reaches.
    Outside,
    Text,
}

/// A name in call position. `scope` is the function around it when the file's facts say so.
pub(crate) struct Place {
    pub path: String,
    pub at: usize,
    pub form: String,
    pub seen: Seen,
    pub scope: Option<String>,
}

pub(crate) struct Unread {
    pub places: Vec<Place>,
    /// Each file with a place, and the hash of the bytes its positions count.
    pub hashes: Vec<(String, String)>,
    /// The files that only their text can answer for, each with its hash.
    pub texts: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Written {
    scope: String,
    callee: String,
    range: Range<usize>,
    #[serde(default)]
    by_path: bool,
}

#[derive(Deserialize)]
struct Named {
    name: String,
    range: Range<usize>,
    #[serde(default)]
    params: Vec<Constant>,
}

#[derive(Deserialize)]
struct Constant {
    name: String,
}

/// The part of a file's facts that this module reads.
#[derive(Deserialize, Default)]
struct Held {
    #[serde(default)]
    calls: Vec<Written>,
    #[serde(default)]
    defs: Vec<Named>,
    #[serde(default)]
    locals: Vec<String>,
    #[serde(default)]
    consts: Vec<Constant>,
    #[serde(skip)]
    skipped: Skipped,
}

/// The last name of a written form or callee.
fn last(form: &str) -> &str {
    form.rsplit(['.', ':', '>']).next().unwrap_or(form)
}

/// A stored callee as the source writes it: a path joins its last two names.
fn form(call: &Written) -> String {
    let mut names = call.callee.rsplit('.');
    let name = names.next().unwrap_or(&call.callee);
    match names.next() {
        Some(owner) if call.by_path => format!("{owner}::{name}"),
        Some(_) => format!(".{name}"),
        None => name.to_string(),
    }
}

/// The places of `name` in one file, without the bare names that call what the file, or a function
/// around the place, declares by it.
fn places_of(path: &str, held: &Held, name: &str) -> Vec<Place> {
    let around = |at: usize| {
        let holds = held.defs.iter().filter(|d| d.range.contains(&at));
        (holds.min_by_key(|d| d.range.len())).map(|d| d.name.clone())
    };
    let place = |at, form, seen, scope| Place {
        path: path.to_string(),
        at,
        form,
        seen,
        scope,
    };
    let mut places = Vec::new();
    for (&kind, names) in &held.skipped.0 {
        for (form, held) in names.iter().filter(|(form, _)| last(form) == name) {
            let each = held.iter();
            places.extend(each.map(|&at| place(at, form.clone(), Seen::Skipped(kind), around(at))));
        }
    }
    for call in held.calls.iter().filter(|c| last(&c.callee) == name) {
        let scope = (!call.scope.is_empty()).then(|| call.scope.clone());
        places.push(place(call.range.start, form(call), Seen::Outside, scope));
    }
    let declared: HashSet<&str> = (held.defs.iter().map(|d| d.name.as_str()))
        .chain(held.locals.iter().map(String::as_str))
        .chain(held.consts.iter().map(|c| c.name.as_str()))
        .filter(|declared| last(declared) == name)
        .collect();
    let takes: HashSet<&str> = (held.defs.iter())
        .filter(|d| d.params.iter().any(|p| p.name == name))
        .map(|d| d.name.as_str())
        .collect();
    let local =
        |scope: &str| takes.contains(scope) || declared.contains(&*crate::qualify(scope, name));
    places.retain(|p| {
        let scope = p.scope.as_deref().unwrap_or_default();
        p.form != name || !lang::scopes(scope).any(local)
    });
    places
}

/// Where `name` is written in the files whose language calls the symbols of `language`.
pub(crate) fn unread(db: &Connection, name: &str, language: usize) -> Result<Unread> {
    let of_language =
        |path: &str| lang::pack_for(path).is_some_and(|pack| lang::resolver_of(pack) == language);
    let mut found = Unread {
        places: Vec::new(),
        hashes: Vec::new(),
        texts: Vec::new(),
    };
    // A pack that does not record what it skips leaves its files to their text.
    if !lang::pack(language).records_skipped() {
        let mut statement = db.prepare_cached("SELECT path, hash FROM files ORDER BY path")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let path: String = row.get(0)?;
            if of_language(&path) {
                found.texts.push((path, row.get(1)?));
            }
        }
        return Ok(found);
    }
    // The calls of a file in the graph are in `calls`. Those of a file outside it are in its facts.
    let mut statement = db.prepare_cached(
        "SELECT path, hash, skipped, NULL FROM files \
         WHERE instr(skipped, ?1) > 0 AND resolved != '' \
         UNION ALL SELECT path, hash, skipped, facts FROM files \
         WHERE resolved = '' AND (instr(facts, ?1) > 0 OR instr(skipped, ?1) > 0)",
    )?;
    let mut rows = statement.query(params![name])?;
    while let Some(row) = rows.next()? {
        let path: String = row.get(0)?;
        if !of_language(&path) {
            continue;
        }
        let facts: Option<String> = row.get(3)?;
        let mut held: Held = match facts {
            Some(facts) => serde_json::from_str(&facts)?,
            None => Held::default(),
        };
        if let Some(skipped) = row.get::<_, Option<String>>(2)? {
            held.skipped = serde_json::from_str(&skipped)?;
        }
        let places = places_of(&path, &held, name);
        if !places.is_empty() {
            found.places.extend(places);
            found.hashes.push((path, row.get(1)?));
        }
    }
    Ok(found)
}

/// The calls and the definitions of `name` that the index holds, by file.
pub(crate) fn known(db: &Connection, name: &str) -> Result<HashMap<String, Known>> {
    let mut found: HashMap<String, Known> = HashMap::new();
    let mut each =
        |sql: &str, held: String, put: &dyn Fn(&mut Known, Range<usize>)| -> Result<()> {
            let mut statement = db.prepare_cached(sql)?;
            let mut rows = statement.query(params![held])?;
            while let Some(row) = rows.next()? {
                let (path, id): (String, String) = (row.get(0)?, row.get(1)?);
                let whole = callee(&id);
                if last(whole.split('(').next().unwrap_or(whole)) == name || last(whole) == name {
                    let range = row.get::<_, i64>(2)? as usize..row.get::<_, i64>(3)? as usize;
                    put(found.entry(path).or_default(), range);
                }
            }
            Ok(())
        };
    each(
        "SELECT path, id, start, end FROM calls WHERE instr(id, ?1) > 0",
        format!("{name}#"),
        &|known, range| known.calls.push(range),
    )?;
    each(
        "SELECT path, id, start, end FROM symbols WHERE instr(id, ?1) > 0",
        name.to_string(),
        &|known, range| known.defs.push(range),
    )?;
    let mut statement = db.prepare_cached(
        "SELECT path, facts FROM files WHERE resolved = '' AND instr(facts, ?1) > 0",
    )?;
    let mut rows = statement.query(params![name])?;
    while let Some(row) = rows.next()? {
        let held: Held = serde_json::from_str(&row.get::<_, String>(1)?)?;
        let known = found.entry(row.get(0)?).or_default();
        let calls = held.calls.into_iter().filter(|c| last(&c.callee) == name);
        known.calls.extend(calls.map(|c| c.range));
        let defs = held.defs.into_iter();
        let defs = defs.filter(|d| last(d.name.split('(').next().unwrap_or_default()) == name);
        known.defs.extend(defs.map(|d| d.range));
    }
    Ok(found)
}

#[derive(Default)]
pub(crate) struct Known {
    pub calls: Vec<Range<usize>>,
    pub defs: Vec<Range<usize>>,
}

/// The symbols whose identity holds `name`.
pub(crate) fn named(db: &Connection, name: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare_cached("SELECT id FROM symbols WHERE instr(id, ?1) > 0")?
        .query_map(params![name], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// The innermost symbol of `path` that holds the byte `at`.
pub(crate) fn around(db: &Connection, path: &str, at: usize) -> Result<Option<String>> {
    Ok(db
        .prepare_cached(
            "SELECT id FROM symbols WHERE path = ?1 AND start <= ?2 AND end > ?2 \
             ORDER BY end - start, id LIMIT 1",
        )?
        .query_row(params![path, at as i64], |row| row.get(0))
        .optional()?)
}
