//! What a local name takes from a `require`, and the module that a call reaches through one.

use std::collections::HashMap;

use tree_sitter::Node;

use super::{FOLD_DEPTH, Parents, loads_from, unwrapped};
use crate::lang::{named, text};

/// What a local name holds: a module, and the dotted name taken from it, empty for the whole of it.
pub(super) struct Required {
    module: String,
    taken: String,
}

/// By name and by the id of the scope that declares it, for each name that some declaration binds to a `require`.
/// `None` is a declaration of the name that holds no module.
pub(super) fn names<'t>(
    bindings: &HashMap<String, Vec<Node<'t>>>,
    up: &Parents<'t>,
    src: &[u8],
) -> HashMap<String, HashMap<usize, Option<Required>>> {
    let mut out = HashMap::new();
    'names: for (name, nodes) in bindings {
        if up.assigned.contains(name) {
            continue;
        }
        let found: Vec<_> = (nodes.iter())
            .map(|&node| (node, declared(node, name, src, up)))
            .collect();
        if found.iter().all(|(_, required)| required.is_none()) {
            continue;
        }
        let mut scopes = HashMap::new();
        for (node, required) in found {
            let Some(scope) = up.binding_scope(node, src) else {
                continue 'names;
            };
            // Two declarations of one scope are no module, not two.
            scopes
                .entry(scope.id())
                .and_modify(|held| *held = None)
                .or_insert(required.flatten());
        }
        out.insert(name.clone(), scopes);
    }
    out
}

/// The outer `Option` says whether `node` binds `name` to a `require`, the inner one whether that gives it a module.
fn declared(node: Node, name: &str, src: &[u8], up: &Parents) -> Option<Option<Required>> {
    if node.kind() != "variable_declarator" {
        return None;
    }
    let (from, members) = base(node.child_by_field_name("value")?, src)?;
    let module = required(from, src, up)?;
    let pattern = node.child_by_field_name("name")?;
    let property = match pattern.kind() {
        "identifier" => None,
        "object_pattern" => match property(pattern, name, src) {
            Some(property) => Some(property),
            None => return Some(None),
        },
        _ => return Some(None),
    };
    // A property of the pattern is taken after the members of the value.
    let taken: Vec<&str> = members.into_iter().chain(property).collect();
    Some(Some(Required {
        module,
        taken: taken.join("."),
    }))
}

/// The property that an object pattern gives to the local `name`, when it is written as a plain one.
fn property<'s>(pattern: Node, name: &str, src: &'s [u8]) -> Option<&'s str> {
    named(pattern).find_map(|part| match part.kind() {
        "shorthand_property_identifier_pattern" => {
            Some(text(part, src)).filter(|&local| local == name)
        }
        "pair_pattern" => {
            let local = part.child_by_field_name("value")?;
            let key = part.child_by_field_name("key")?;
            (local.kind() == "identifier"
                && text(local, src) == name
                && key.kind() == "property_identifier")
                .then(|| text(key, src))
        }
        _ => None,
    })
}

/// Down from an expression to what it is a member of, with the members in the order of the source.
fn base<'t, 's>(mut node: Node<'t>, src: &'s [u8]) -> Option<(Node<'t>, Vec<&'s str>)> {
    let mut members = Vec::new();
    loop {
        node = unwrapped(node);
        if node.kind() != "member_expression" {
            break;
        }
        let property = node.child_by_field_name("property")?;
        if property.kind() != "property_identifier" {
            return None;
        }
        members.push(text(property, src));
        node = node.child_by_field_name("object")?;
    }
    members.reverse();
    Some((node, members))
}

/// The module of a `require(..)` call. `import(..)` gives a promise, not the module.
fn required(node: Node, src: &[u8], up: &Parents) -> Option<String> {
    let function = (node.kind() == "call_expression")
        .then(|| node.child_by_field_name("function"))
        .flatten()?;
    (function.kind() == "identifier" && text(function, src) == "require")
        .then(|| loads_from(node, src, up))
        .flatten()
}

/// The module that a callee reaches through `require`, and the dotted name it takes from it.
pub(super) fn called(function: Node, src: &[u8], up: &Parents) -> Option<(String, String)> {
    let (from, members) = base(function, src)?;
    let (module, taken) = match from.kind() {
        "call_expression" => (required(from, src, up)?, ""),
        "identifier" => {
            let held = lookup(from, src, up)?;
            (held.module.clone(), held.taken.as_str())
        }
        _ => return None,
    };
    let name: Vec<&str> = (Some(taken).filter(|t| !t.is_empty()).into_iter())
        .chain(members)
        .collect();
    Some((module, name.join(".")))
}

/// Outward from the use of a name: the first scope that declares it decides.
fn lookup<'u>(name: Node, src: &[u8], up: &'u Parents) -> Option<&'u Required> {
    let scopes = up.required.get(text(name, src))?;
    let mut scope = Some(name);
    for _ in 0..FOLD_DEPTH {
        let node = scope?;
        if node.kind() == "with_statement" {
            return None;
        }
        if let Some(declaration) = scopes.get(&node.id()) {
            return declaration.as_ref();
        }
        scope = up.of(node);
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::lang::{LanguagePack, ts::TsJs};

    /// Each call that reaches a module through `require`, in the order of the source: its callee, the module and
    /// the name taken from it.
    fn reached(source: &str) -> Vec<String> {
        let facts = TsJs.parse("a.ts", source.as_bytes()).unwrap();
        let mut rows: Vec<_> = (facts.ts_requires.iter())
            .map(|(&at, (module, name))| {
                let call = &facts.calls[at];
                let row = format!("{} = {module} {name}", call.callee);
                (call.range.start, call.range.end, row.trim_end().to_string())
            })
            .collect();
        rows.sort();
        rows.into_iter().map(|(_, _, row)| row).collect()
    }

    #[test]
    fn a_name_holds_the_whole_module_or_what_was_taken_from_it() {
        let source = "const a = require('a');
const { z, pick: take } = require('b');
const E = require('c').E;
const { f } = require('d').deep;
a(); a.go(); z.literal(); take(); new E(); f();
";
        assert_eq!(
            reached(source),
            [
                "a = a",
                "a.go = a go",
                "z.literal = b z.literal",
                "take = b pick",
                "E = c E",
                "f = d deep.f",
            ]
        );
    }

    #[test]
    fn a_require_can_be_called_where_it_is_written() {
        assert_eq!(reached("require('a')();"), ["(call_expression) = a"]);
        assert_eq!(
            reached("require('a').go();"),
            ["(call_expression).go = a go"]
        );
        // What a call gave is not the module.
        assert_eq!(
            reached("require('a')().go(); const b = require('b')(); b.go();"),
            ["(call_expression) = a", "(call_expression) = b"]
        );
    }

    #[test]
    fn a_parameter_a_catch_and_a_local_hide_the_name_in_their_scope_only() {
        let source = "const a = require('a');
function f(a) { a.param(); }
try { a.tried(); } catch (a) { a.caught(); }
if (x) { const a = x; a.local(); }
a.outer();
";
        assert_eq!(reached(source), ["a.tried = a tried", "a.outer = a outer"]);
    }

    #[test]
    fn a_name_counts_only_where_one_declaration_holds_it() {
        for source in [
            "if (x) { const a = require('a'); } a.go();",
            "let a = require('a'); a = null; a.go();",
            "var a = require('a'); var a = require('b'); a.go();",
            "const { a = x } = require('a'); a.go();",
            "const { ...a } = require('a'); a.go();",
            "const { d: { a } } = require('a'); a.go();",
            "const { 'k': a } = require('a'); a.go();",
            "const require = make(); const a = require('a'); a.go();",
            "const a = require(`a`); a.go();",
            "const a = require('a', 1); a.go();",
            "const a = await import('a'); a.go();",
            "const a = require('a')['k']; a.go();",
        ] {
            assert_eq!(reached(source), [""; 0], "{source}");
        }
    }

    #[test]
    fn the_other_names_of_a_pattern_keep_their_module() {
        let source = "const { l = x, r } = require('a'); l.go(); r.go();";
        assert_eq!(reached(source), ["r.go = a r.go"]);
    }

    #[test]
    fn a_call_over_two_lines_begins_on_the_first() {
        let source = "const a = require('a');\na\n  .go();\n";
        let facts = TsJs.parse("a.ts", source.as_bytes()).unwrap();
        assert_eq!(reached(source), ["a.go = a go"]);
        assert_eq!(facts.calls.last().and_then(|call| call.line), Some(2));
    }
}
