//! The hops of a walk through a trait, an interface or a base class.

use std::collections::HashSet;

use meada_core::trace::Row;

use super::{Walk, held};
use crate::contract::Level;
use crate::index::implementations::{of_the_base, sureness};
use crate::render::label;

impl<'a> Walk<'_, 'a> {
    /// The calls of the members `id` implements. A holder with a row under `id` already has no second one.
    pub(super) fn members_up(
        &mut self,
        id: &'a str,
        depth: usize,
        shown: &mut HashSet<(&'a str, bool)>,
    ) {
        let graph = self.graph;
        let members = graph.implements.get(id).filter(|_| self.pairs);
        for &member in members.into_iter().flatten().filter(|m| **m != id) {
            for &call @ (n, c) in graph.callers.get(member).into_iter().flatten() {
                let from = held(c);
                if c.kind.is_some() || of_the_base(c) || !shown.insert((from, false)) {
                    continue;
                }
                let text = format!("{} {}", self.site(call), self.holder(call));
                let row = self.through((n, text), c.level, member, "via");
                self.enter(from, depth, row);
            }
        }
    }

    /// What implements `id`, when it is a member.
    pub(super) fn implementations_down(
        &mut self,
        id: &'a str,
        depth: usize,
        shown: &mut HashSet<(&'a str, bool)>,
    ) {
        let graph = self.graph;
        let found = graph.implemented.get(id).filter(|_| self.pairs);
        for &own in found.into_iter().flatten().filter(|own| **own != id) {
            if graph.symbols.contains_key(own) && shown.insert((own, false)) {
                let node = self.node(own);
                let row = self.through(node, None, id, "implements");
                self.enter(own, depth, row);
            }
        }
    }

    /// The row of `node`, reached through `member`: at the level of the call, or at how sure the pair is when
    /// that is weaker.
    fn through(
        &mut self,
        (repo, text): (usize, String),
        call: Option<Level>,
        member: &str,
        how: &str,
    ) -> Row {
        let count = self.graph.implemented.get(member).map_or(0, Vec::len);
        let (sure, why) = sureness(count);
        let level = call.map_or(sure, |call| call.max(sure));
        self.through.insert(self.rows.len());
        let text = format!("{text} [{}: {why}] ({how} {})", level.name(), label(member));
        Row::call(text, repo, Some(level))
    }
}
