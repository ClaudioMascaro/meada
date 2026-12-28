//! Who receives a function handed over by name, and in which slot.

use std::borrow::Cow;
use std::collections::HashSet;

use super::{Resolution, Resolver};
use crate::lang::{Binds, Def, Handed, Holder, Kind};

/// The tables a file writes a key of outside their literal, and every slot some function is handed in:
/// the path and the name of the recipient, then the slot.
#[derive(Default)]
pub struct Slots<'a> {
    written: HashSet<&'a str>,
    filled: HashSet<(&'a str, &'a str, Cow<'a, str>)>,
}

impl Slots<'_> {
    /// Whether some function is handed to `name` of `path` in `slot`.
    pub fn filled(&self, path: &str, name: &str, slot: &str) -> bool {
        self.filled.contains(&(path, name, Cow::Borrowed(slot)))
    }
}

/// A function handed over: who receives it and in which slot.
pub struct Received<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub slot: Cow<'a, str>,
}

impl<'a> Resolver<'a> {
    /// The slots of every file of the group.
    pub fn slots(&self) -> Slots<'a> {
        let mut slots = Slots {
            written: (self.files.values())
                .flat_map(|f| f.written_tables.iter().map(String::as_str))
                .collect(),
            filled: HashSet::new(),
        };
        for (&path, facts) in self.files {
            for handed in &facts.handed {
                if let Some(to) = self.receives(path, handed, &slots) {
                    slots.filled.insert((to.path, to.name, to.slot));
                }
            }
        }
        slots
    }

    /// Who receives `handed`, when it is a function or a method and the call reaches one symbol.
    pub fn receives(
        &self,
        path: &'a str,
        handed: &'a Handed,
        slots: &Slots<'a>,
    ) -> Option<Received<'a>> {
        let Handed(holder, slot, used, _) = handed;
        let (at, name) = self.reference(path, *used)??;
        if !self.runs(at, name) {
            return None;
        }
        let slot = Cow::Borrowed(slot.as_str());
        match holder {
            Holder::Table(table) => {
                let kept = !slots.written.contains(table.as_str());
                kept.then_some(Received {
                    path,
                    name: table,
                    slot,
                })
            }
            Holder::Call(call) => {
                let to = match self.resolved_at(path, *call) {
                    Resolution::Exact(t) | Resolution::Inferred(t) | Resolution::Narrowed(t) => t,
                    _ => return None,
                };
                // `Cart::each(&cart, check)` writes the receiver among the arguments, and a slot does not
                // count it.
                let by_path = self.files[path].calls[*call].by_path;
                let own = (self.definition(to.path, to.name)?.params.first())
                    .is_some_and(|p| p.binds == Binds::Instance);
                let slot = match by_path && own {
                    true => Cow::Owned(before(&slot)?),
                    false => slot,
                };
                Some(Received {
                    path: to.path,
                    name: to.name,
                    slot,
                })
            }
        }
    }

    fn definition(&self, path: &str, name: &str) -> Option<&'a Def> {
        self.defs.get(path)?.get(name).copied()
    }

    /// Whether a target is a function or a method.
    fn runs(&self, path: &str, name: &str) -> bool {
        (self.definition(path, name))
            .is_some_and(|d| matches!(d.kind, Kind::Function | Kind::Method))
    }
}

/// `slot` one position before: `1.done` of `2.done`. The first one has none before.
fn before(slot: &str) -> Option<String> {
    let (at, part) = slot
        .split_once('.')
        .map_or((slot, None), |(at, p)| (at, Some(p)));
    let at = at.parse::<usize>().ok()?.checked_sub(1)?;
    Some(part.map_or(at.to_string(), |part| format!("{at}.{part}")))
}
