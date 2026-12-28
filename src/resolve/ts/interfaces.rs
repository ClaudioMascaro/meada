//! Calls of an interface's member, by the type written on the receiver, and what implements the member.

use std::collections::{BTreeSet, HashSet};

use super::super::implementations::Pair;
use super::super::{
    Ancestor, Binding, Reading, Resolution, Resolver, Seen, Target, Through, Work, own_name,
};
use crate::lang::{Class, Kind, TsInterface};

/// The interfaces a walk of `extends` reads at most.
const EXTENDS: usize = 64;

/// The declaration a written type names.
#[derive(Clone, Copy)]
enum Type<'a> {
    Interface(&'a str, &'a str),
    Class(Target<'a>),
}

/// The name of a type and the file it is written in.
type Written<'a> = (&'a str, &'a str);

impl<'a> Resolver<'a> {
    /// The interface member that the call at `index` reaches: the receiver has the interface for a written
    /// type, and the name of the type binds to one declaration of the repository.
    pub fn interface_member(&self, path: &'a str, index: usize) -> Option<Target<'a>> {
        let facts = self.files[path];
        let call = facts
            .calls
            .get(index)
            .filter(|c| self.ts && !c.constructs)?;
        let (head, member) = call.callee.rsplit_once('.')?;
        let head = (facts.ts_receivers.get(&index).or(call.root.as_ref())).map_or(head, |r| r);
        self.at_ts_site(path, call.range.start, || {
            let (file, name) = self.written_type(path, &call.scope, head)?;
            match self.type_named(file, name)? {
                Type::Interface(file, name) => self.member_of(file, name, member),
                Type::Class(_) => None,
            }
        })
    }

    /// The type written on `a.b.c` as `path` reads it in `scope`: on the variable, the parameter or the
    /// field that `a` is, then on each property.
    fn written_type(&self, path: &'a str, scope: &'a str, head: &'a str) -> Option<Written<'a>> {
        let mut parts = head.split('.');
        let first = parts.next().filter(|p| !p.starts_with('('))?;
        let mut at = if first == "this" {
            let Binding::Def(class) = self.class(path, scope) else {
                return None;
            };
            self.field_type(class, parts.next()?)?
        } else {
            let binding = self.lexical(path, scope, first, &mut self.seen(path, scope));
            let (file, scope, name) = self.holder(&binding)?;
            let class = self.receiver_class(file, scope, name)?;
            self.type_of(file, class)?
        };
        for part in parts {
            at = match self.type_named(at.0, at.1)? {
                Type::Class(class) => self.field_type(class, part)?,
                Type::Interface(file, name) => self.property_type(file, name, part)?,
            };
        }
        Some(at)
    }

    /// The type written on a field of `class`, or on the nearest one it inherits.
    fn field_type(&self, class: Target<'a>, field: &str) -> Option<Written<'a>> {
        self.line_of(class).into_iter().find_map(|class| {
            let found = self.receiver_class(class.path, class.name, field)?;
            Some(self.type_of(class.path, found))
        })?
    }

    /// `class`, then the classes above it, the nearest first.
    fn line_of(&self, class: Target<'a>) -> Vec<Target<'a>> {
        let mut line = vec![class];
        let family = self.families.get(&class).and_then(Option::as_ref);
        for ancestor in family.into_iter().flatten() {
            if let Ancestor::Class(c) = ancestor
                && !line.contains(c)
            {
                line.push(*c);
            }
        }
        line
    }

    fn type_of(&self, path: &'a str, class: &'a Class) -> Option<Written<'a>> {
        match class {
            Class::Type(name) | Class::TsGeneric(name) | Class::TsWritten(name) => {
                Some((path, name))
            }
            Class::Result(made) => {
                let call = self.files[path].calls.get(*made)?;
                let found = self.resolved(path, call, false, &mut Work::default());
                let Resolution::Exact(target) = found else {
                    return None;
                };
                let through = Through {
                    awaited: call.awaited,
                    ..Through::default()
                };
                match self.written_result(target, through)? {
                    Class::Type(name) | Class::TsGeneric(name) | Class::TsWritten(name) => {
                        Some((target.path, name))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The declaration that `name` binds to at the top level of `path`, also through imports.
    fn type_named(&self, path: &'a str, name: &'a str) -> Option<Type<'a>> {
        let mut seen = Seen {
            rows: true,
            ..self.seen(path, "")
        };
        let work = &mut Work::default();
        let found = self.resolve_labelled(path, "", name, &mut seen, work, Reading::Type, None);
        let interface = |path: &'a str, name: &str| {
            let (name, _) = self.files.get(path)?.ts_interfaces.get_key_value(name)?;
            Some(Type::Interface(path, name))
        };
        match found {
            Binding::Def(t) if self.is_class(t) => Some(Type::Class(t)),
            Binding::Const(path, name) => interface(path, name),
            Binding::Unknown if !name.contains('.') => interface(path, name),
            _ => None,
        }
    }

    /// The interfaces above `name`, one step.
    fn interfaces_above(
        &self,
        path: &'a str,
        interface: &'a TsInterface,
    ) -> Vec<(&'a str, &'a str)> {
        let above = interface.extends.iter();
        above
            .filter_map(|name| match self.type_named(path, name)? {
                Type::Interface(path, name) => Some((path, name)),
                Type::Class(_) => None,
            })
            .collect()
    }

    /// What `read` finds in the interface, or in the ones it extends. Two of them that differ give none.
    fn read_above<T: PartialEq>(
        &self,
        path: &'a str,
        name: &'a str,
        read: impl Fn(&'a str, &'a TsInterface) -> Option<T>,
    ) -> Option<T> {
        let mut seen = HashSet::new();
        let mut pending = vec![(path, name)];
        let mut found = None;
        while let Some((path, name)) = pending.pop() {
            if seen.len() >= EXTENDS || !seen.insert((path, name)) {
                continue;
            }
            let interface = &self.files[path].ts_interfaces[name];
            match read(path, interface) {
                Some(answer) if found.as_ref().is_some_and(|f| *f != answer) => return None,
                Some(answer) => found = Some(answer),
                None => pending.extend(self.interfaces_above(path, interface)),
            }
        }
        found
    }

    fn member_of(&self, path: &'a str, name: &'a str, member: &str) -> Option<Target<'a>> {
        self.read_above(path, name, |path, interface| {
            let declared = &self.files[path].declarations[*interface.members.get(member)?];
            let name = declared.name.as_str();
            Some(Target { path, name })
        })
    }

    fn property_type(&self, path: &'a str, name: &'a str, key: &str) -> Option<Written<'a>> {
        self.read_above(path, name, |path, interface| {
            Some((path, interface.properties.get(key)?.as_str()))
        })
    }

    /// The members of an interface and of the ones it extends, by key. The nearest hides the others.
    fn members_of(&self, path: &'a str, name: &'a str) -> Vec<(&'a str, Target<'a>)> {
        let mut seen = HashSet::new();
        let mut pending = vec![(path, name)];
        let mut found = Vec::new();
        while let Some((path, name)) = pending.pop() {
            if seen.len() >= EXTENDS || !seen.insert((path, name)) {
                continue;
            }
            let interface = &self.files[path].ts_interfaces[name];
            found.extend(interface.members.iter().map(|(key, at)| {
                let name = self.files[path].declarations[*at].name.as_str();
                (key.as_str(), Target { path, name })
            }));
            pending.extend(self.interfaces_above(path, interface));
        }
        found
    }

    /// The pairs of TypeScript: a class that writes `implements`, a constant with a written type and an
    /// object built under one.
    pub(in crate::resolve) fn of_interfaces(&self) -> BTreeSet<Pair<'a>> {
        let mut pairs = BTreeSet::new();
        for (&path, facts) in self.files {
            for (name, ty) in &facts.ts_shaped {
                self.pair_object(path, ty, &mut pairs, |key| format!("{name}.{key}"));
            }
            for (name, ty) in &facts.built {
                let key = own_name(name);
                if let Some(Type::Interface(file, interface)) = self.type_named(path, ty) {
                    let members = self.members_of(file, interface);
                    let of = members.into_iter().filter(|(member, _)| *member == key);
                    pairs.extend(of.map(|(_, member)| (member, Target { path, name })));
                }
            }
            for def in facts.defs.iter().filter(|d| d.kind == Kind::Class) {
                self.pair_class(
                    Target {
                        path,
                        name: &def.name,
                    },
                    &mut pairs,
                );
            }
        }
        pairs
    }

    fn pair_object(
        &self,
        path: &'a str,
        ty: &'a str,
        pairs: &mut BTreeSet<Pair<'a>>,
        name: impl Fn(&str) -> String,
    ) {
        let Some(Type::Interface(file, interface)) = self.type_named(path, ty) else {
            return;
        };
        for (key, member) in self.members_of(file, interface) {
            if let Some((name, _)) = self.defs[path].get_key_value(name(key).as_str()) {
                pairs.insert((member, Target { path, name }));
            }
        }
    }

    /// The methods that run for the interfaces of `class` and of the classes above it: its own, or the
    /// nearest one it inherits.
    fn pair_class(&self, class: Target<'a>, pairs: &mut BTreeSet<Pair<'a>>) {
        let line = self.line_of(class);
        let written = |c: &Target<'a>| self.files[c.path].ts_classes.get(c.name);
        for (at, info) in line.iter().filter_map(|c| Some((c, written(c)?))) {
            for ty in &info.implements {
                let Some(Type::Interface(file, interface)) = self.type_named(at.path, ty) else {
                    continue;
                };
                for (key, member) in self.members_of(file, interface) {
                    let method = line.iter().find_map(|c| {
                        let name = format!("{}.{key}", c.name);
                        let (name, def) = self.defs[c.path].get_key_value(name.as_str())?;
                        Some((*c, Target { path: c.path, name }, *def))
                    });
                    if let Some((owner, method, def)) = method
                        && !def.private
                        && !def.bodiless
                        && !written(&owner).is_some_and(|c| c.statics.iter().any(|s| s == key))
                    {
                        pairs.insert((member, method));
                    }
                }
            }
        }
    }
}
