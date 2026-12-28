//! Pairs a method of a trait, an interface or a base class with the methods that implement it. A call
//! linked to the first may run any of the second.

use std::collections::{BTreeSet, HashMap};

use super::{Ancestor, Resolver, Target};
use crate::lang::{Def, Kind, Pairs};

/// A member and one implementation of it. A member with a body is one of its own implementations when it
/// has another, because the call may run it.
pub type Pair<'a> = (Target<'a>, Target<'a>);

/// A method's scope and its name with its parameter types: `Shop.Cart` and `add(a.b.Item)`. The scope can
/// have parentheses of its own, `(tuple_type).Shape` or `Shop.run(int).Local`.
fn split(name: &str) -> Option<(&str, &str)> {
    let mut open = 0;
    let types = name.bytes().enumerate().rev().find(|(_, byte)| {
        match byte {
            b')' => open += 1,
            b'(' => open -= 1,
            _ => {}
        }
        open <= 0
    });
    let end = match name.ends_with(')') {
        true => types?.0,
        false => name.len(),
    };
    let dot = name[..end].rfind('.')?;
    Some((&name[..dot], &name[dot + 1..]))
}

impl<'a> Resolver<'a> {
    pub fn implementations(&self) -> Vec<Pair<'a>> {
        let mut pairs = match self.pairs {
            Pairs::None => return Vec::new(),
            Pairs::Traits => self.of_traits(),
            Pairs::Signatures | Pairs::Overrides => self.of_ancestors(),
            Pairs::Written => self.of_interfaces(),
        };
        let members: BTreeSet<Target> = pairs.iter().map(|(member, _)| *member).collect();
        let with_body = |t: &Target| self.method(t.path, t.name).is_some_and(|d| !d.bodiless);
        pairs.extend(members.into_iter().filter(with_body).map(|t| (t, t)));
        pairs.into_iter().collect()
    }

    fn method(&self, path: &str, name: &str) -> Option<&'a Def> {
        (self.defs.get(path)?.get(name).copied()).filter(|d| d.kind == Kind::Method)
    }

    fn of_traits(&self) -> BTreeSet<Pair<'a>> {
        let mut pairs = BTreeSet::new();
        for (&path, facts) in self.files {
            for def in facts.defs.iter().filter(|d| d.kind == Kind::Method) {
                if let Some((scope, method)) = split(&def.name)
                    && let Some(of) = self.implemented.get(&(path, scope))
                    && let Some(member) = self.method(of.path, &format!("{}.{method}", of.name))
                {
                    let member = Target {
                        path: of.path,
                        name: &member.name,
                    };
                    let name = &def.name;
                    pairs.insert((member, Target { path, name }));
                }
            }
        }
        pairs
    }

    fn of_ancestors(&self) -> BTreeSet<Pair<'a>> {
        let mut pairs = BTreeSet::new();
        for (&path, facts) in self.files {
            let mut methods: HashMap<&'a str, Vec<(&str, &'a Def)>> = HashMap::new();
            for def in facts.defs.iter().filter(|d| d.kind == Kind::Method) {
                // A method declared again with no body, in an interface below, is no implementation.
                if !def.bodiless
                    && self.replaces(path, def)
                    && let Some((class, method)) = split(&def.name)
                {
                    methods.entry(class).or_default().push((method, def));
                }
            }
            for (class, methods) in methods {
                let class = Target { path, name: class };
                let ancestors = self.above(class);
                for (method, def) in methods {
                    let implementation = Target {
                        path,
                        name: &def.name,
                    };
                    let found = self.implemented_by(&ancestors, class, method, def);
                    pairs.extend(found.into_iter().map(|member| (member, implementation)));
                }
            }
        }
        pairs
    }

    /// Whether a method can take the place of another: one that is private or static, or that makes an
    /// object, never does.
    fn replaces(&self, path: &str, def: &Def) -> bool {
        // ponytail: a Java method with no access modifier replaces nothing in another package, and here it
        // counts, because its access is no fact yet.
        !def.private && !self.fixed.contains(&(path, def.name.as_str()))
    }

    /// The classes and interfaces above `class`, those of every part of it included.
    fn above(&self, class: Target<'a>) -> Vec<Target<'a>> {
        let parts = self.parts(class);
        let mut found: Vec<Target> = Vec::new();
        for part in &parts {
            let family = self.families.get(part).and_then(Option::as_ref);
            for ancestor in self.with_parts(family.map_or(&[], Vec::as_slice)).iter() {
                if let Ancestor::Class(c) = ancestor
                    && !parts.contains(c)
                    && !found.contains(c)
                {
                    found.push(*c);
                }
            }
        }
        found
    }

    fn implemented_by(
        &self,
        ancestors: &[Target<'a>],
        class: Target<'a>,
        method: &str,
        def: &Def,
    ) -> Vec<Target<'a>> {
        let interface = |t: &Target| self.files[t.path].interfaces.iter().any(|i| i == t.name);
        let members = ancestors.iter().filter_map(|ancestor| {
            let member = self.method(ancestor.path, &format!("{}.{method}", ancestor.name))?;
            let path = ancestor.path;
            let of_interface = interface(ancestor);
            let name = member.name.as_str();
            (self.replaces(path, member)).then_some((Target { path, name }, of_interface))
        });
        let members: Vec<(Target, bool)> = members.collect();
        if self.pairs != Pairs::Overrides || def.overrides {
            return members.into_iter().map(|(member, _)| member).collect();
        }
        // In C# a method with no `override` hides the one of a base class. It implements the one of an
        // interface, unless a base class has it already or the class gives the interface another one.
        let own = format!("{}.{method}", class.name);
        let given = self.explicit.contains(own.as_str());
        let hides = members.iter().any(|(_, of_interface)| !of_interface) || interface(&class);
        if given || hides {
            return Vec::new();
        }
        members.into_iter().map(|(member, _)| member).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn a_method_is_split_at_the_dot_before_its_own_name() {
        for (name, parts) in [
            ("Cart.add", Some(("Cart", "add"))),
            (
                "Shop.Cart.add(a.b.Item)",
                Some(("Shop.Cart", "add(a.b.Item)")),
            ),
            (
                "Cart.each((Int) -> Unit)",
                Some(("Cart", "each((Int) -> Unit)")),
            ),
            (
                "Shop.run(int).Local.go(a.B)",
                Some(("Shop.run(int).Local", "go(a.B)")),
            ),
            (
                "(tuple_type).Shape.area",
                Some(("(tuple_type).Shape", "area")),
            ),
            ("main", None),
            ("main()", None),
            (")", None),
        ] {
            assert_eq!(split(name), parts, "{name}");
        }
    }
}
