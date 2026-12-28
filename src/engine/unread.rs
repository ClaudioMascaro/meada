//! Where the name of a symbol is called in the code that no graph holds: a macro's arguments, code left
//! out of the build, a file no program reaches. A place to check, never a caller.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use regex::bytes::Regex;
use rusqlite::Connection;

use super::leads::{FORMS, SITES};
use super::lookup;
use crate::Result;
use crate::index::Symbol;
use crate::index::unread::{self as index, Place, Seen};
use crate::lang::{self, SkipKind};
use crate::render::{self, Files, label};

#[derive(Default)]
pub(super) struct Unread {
    /// Every place found, listed or not.
    pub count: usize,
    /// Every file that could hold one was searched, apart from `unsearched`.
    pub searched: bool,
    /// The files whose text changed since it was indexed, or that cannot be read.
    pub unsearched: usize,
    /// `unread code:` and its lines, or nothing.
    pub section: Vec<String>,
}

/// The places that may call `symbol`. With `called`, a symbol that has a linked caller, only the ones
/// that name it for certain are listed: any other one mostly calls something else of the name.
pub(super) fn unread(
    db: &Connection,
    identity: &str,
    files: &mut Files,
    symbol: &Symbol,
    called: bool,
) -> Result<Unread> {
    let path = &symbol.span.path;
    let (Some(name), Some(pack)) = (lookup::member(&symbol.id), lang::pack_for(path)) else {
        return Ok(Unread::default());
    };
    let language = lang::resolver_of(pack);
    let whole = label(&symbol.id);
    let mut owners: Vec<&str> = whole
        .split('(')
        .next()
        .unwrap_or(whole)
        .split('.')
        .collect();
    owners.pop();
    // Beside a linked caller a match in text would only be counted, and most are comments.
    if called && !lang::pack(language).records_skipped() {
        return Ok(Unread::default());
    }
    let mut found = index::unread(db, name, language)?;
    (found.places).retain(|p| lang::pack(pack).may_call(&p.form, &owners));
    let mut same_name = index::named(db, name)?;
    same_name.retain(|id| lookup::member(id) == Some(name));
    // The bare name in a file that defines a function of its own by it calls that one.
    let own: HashSet<&str> = (same_name.iter().filter(|id| **id != symbol.id))
        .filter_map(|id| id.rsplit_once("::"))
        .filter(|(_, whole)| *whole == name)
        .filter_map(|(file, _)| file.split_once("::"))
        .map(|(_, path)| path)
        .collect();
    found
        .places
        .retain(|p| p.form != name || !own.contains(p.path.as_str()));
    let mut unsearched: HashSet<String> = HashSet::new();
    let kept: HashSet<&str> = found.places.iter().map(|p| p.path.as_str()).collect();
    for (path, hash) in (found.hashes.iter()).filter(|(path, _)| kept.contains(path.as_str())) {
        if !(files.get(path)).is_some_and(|src| same(src, hash)) {
            unsearched.insert(path.clone());
        }
    }
    if !found.texts.is_empty() {
        let known = index::known(db, name)?;
        for (path, hits) in in_texts(files.root(), &found.texts, name)? {
            let Some(hits) = hits else {
                unsearched.insert(path.to_string());
                continue;
            };
            let (none, held) = (index::Known::default(), known.get(path));
            let held = held.unwrap_or(&none);
            // The first one inside a definition of the name is the definition's own.
            let own: HashSet<usize> = (held.defs.iter())
                .filter_map(|d| hits.iter().map(|h| h.0).find(|at| d.contains(at)))
                .collect();
            (found.places).extend(
                (hits.into_iter())
                    .filter(|(at, _)| !own.contains(at))
                    .filter(|(at, _)| !held.calls.iter().any(|c| c.contains(at)))
                    .map(|(at, form)| Place {
                        path: path.to_string(),
                        at,
                        form,
                        seen: Seen::Text,
                        scope: None,
                    }),
            );
        }
    }
    let mut places = found.places;
    places.retain(|p| !unsearched.contains(&p.path));
    places.sort_by(|a, b| (&a.path, a.at, a.seen).cmp(&(&b.path, b.at, b.seen)));
    places.dedup_by(|a, b| a.path == b.path && a.at == b.at);
    let mut out = Unread {
        count: places.len(),
        searched: true,
        unsearched: unsearched.len(),
        section: Vec::new(),
    };
    if called && !places.is_empty() {
        places.retain(|p| certain(p, &owners, same_name.len() == 1));
    }
    if places.is_empty() {
        return Ok(out);
    }
    out.section.push("unread code:".to_string());
    if places.len() > SITES {
        out.section.extend(by_file(identity, &places));
        return Ok(out);
    }
    for place in &places {
        let at = files.at(&place.path, place.at as i64);
        let around = match &place.scope {
            Some(scope) => Some(scope.clone()),
            None => index::around(db, &place.path, place.at)?.map(|id| label(&id).to_string()),
        };
        let around = around.as_deref().unwrap_or("(top level)");
        let (seen, form) = (word(place.seen), &place.form);
        (out.section).push(format!("{identity} {at} {around} ({seen}: {form})"));
    }
    Ok(out)
}

fn same(src: &[u8], hash: &str) -> bool {
    blake3::hash(src).to_hex().as_str() == hash
}

/// Whether a place can only mean the symbol: it writes the symbol's type, or it writes the name of a
/// function that no other symbol has. A text is never certain, as it can be a comment.
fn certain(place: &Place, owners: &[&str], alone: bool) -> bool {
    let of_type = |owner: &&str| owner.starts_with(char::is_uppercase);
    match place.form.split_once("::") {
        _ if place.seen == Seen::Text => false,
        Some((owner, _)) if owners.contains(&owner) => true,
        _ => alone && !place.form.starts_with('.') && !owners.iter().any(of_type),
    }
}

/// What the row says of a place.
fn word(seen: Seen) -> &'static str {
    match seen {
        Seen::Skipped(SkipKind::Macro) => "macro",
        Seen::Skipped(SkipKind::Cfg) => "cfg",
        Seen::Skipped(SkipKind::Attribute) => "attribute",
        Seen::Skipped(SkipKind::Callee) => "callee",
        Seen::Outside => "outside the graph",
        Seen::Text => "text",
    }
}

fn by_file(identity: &str, places: &[Place]) -> Vec<String> {
    let mut files: BTreeMap<&str, Vec<&Place>> = BTreeMap::new();
    for place in places {
        files.entry(&place.path).or_default().push(place);
    }
    (files.into_iter())
        .map(|(path, places)| {
            let mut forms: HashMap<(&str, &str), usize> = HashMap::new();
            for place in &places {
                *forms.entry((word(place.seen), &place.form)).or_default() += 1;
            }
            let mut forms: Vec<_> = forms.into_iter().collect();
            forms.sort_by_key(|&(form, n)| (std::cmp::Reverse(n), form));
            let forms: Vec<String> = (forms.iter().take(FORMS))
                .map(|((seen, form), n)| format!("{seen}: {form} {n}"))
                .collect();
            let noun = if places.len() == 1 { "place" } else { "places" };
            let (n, forms) = (places.len(), forms.join(", "));
            format!("{identity} {path}: {n} {noun} ({forms})")
        })
        .collect()
}

/// The places in one file, or `None` when its text cannot be read or changed since it was indexed.
type Hits<'t> = (&'t str, Option<Vec<(usize, String)>>);

/// The files of `texts` that hold a call of `name`, or that cannot answer.
fn in_texts<'t>(root: &Path, texts: &'t [(String, String)], name: &str) -> Result<Vec<Hits<'t>>> {
    let call = call_of(name)?;
    let read = |(path, hash): &'t (String, String)| -> Option<Hits<'t>> {
        let Some(src) = render::source(root, path) else {
            return Some((path, None));
        };
        let hits = called_in(&src, &call, name);
        (!hits.is_empty()).then(|| (path.as_str(), same(&src, hash).then_some(hits)))
    };
    // ponytail: four readers, each over its own part. Reading is most of the time of a query here.
    let part = texts.len().div_ceil(4).max(1);
    Ok(std::thread::scope(|scope| {
        let readers: Vec<_> = (texts.chunks(part))
            .map(|part| scope.spawn(move || part.iter().filter_map(read).collect::<Vec<_>>()))
            .collect();
        (readers.into_iter())
            .flat_map(|reader| {
                reader
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    }))
}

/// Each place in `src` where the whole word `name` comes before an argument list, with its form.
fn called_in(src: &[u8], call: &Regex, name: &str) -> Vec<(usize, String)> {
    let word = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$' | 0x80..);
    (call.find_iter(src))
        .map(|found| (found.start(), found.start().checked_sub(1).map(|i| src[i])))
        .filter(|&(_, before)| !before.is_some_and(word))
        .map(|(at, before)| match before {
            Some(b'.' | b'>' | b':') => (at, format!(".{name}")),
            _ => (at, name.to_string()),
        })
        .collect()
}

/// The name, then the parenthesis that opens its arguments.
fn call_of(name: &str) -> Result<Regex> {
    Ok(Regex::new(&format!(r"{}\s*\(", regex::escape(name)))?)
}

#[cfg(test)]
mod tests {
    use super::{call_of, called_in};

    #[test]
    fn a_text_holds_a_call_where_the_whole_name_comes_before_an_argument_list() {
        for (src, found) in [
            ("save(1)", &[(0, "save")][..]),
            ("cart.save (1)", &[(5, ".save")]),
            ("cart->save(1); resave(1)", &[(6, ".save")]),
            ("save; save_all(1); save", &[]),
            ("é save(save(1))", &[(3, "save"), (8, "save")]),
        ] {
            let held = called_in(src.as_bytes(), &call_of("save").unwrap(), "save");
            let held: Vec<_> = held.iter().map(|(at, form)| (*at, form.as_str())).collect();
            assert_eq!(held, found, "{src}");
        }
    }
}
