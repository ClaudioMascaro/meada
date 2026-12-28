//! What has the shape of an interface: the members of each interface, and the objects written under a type,
//! whose functions are symbols of the function that builds them.

use std::collections::{BTreeMap, HashMap, HashSet};

use tree_sitter::Node;

use super::{BODIES, FUNCTIONS, Parents, children, literal_name, named, text, unquote};
use crate::lang::{Declaration, Facts, TsInterface};

/// The functions of objects a function builds under a written type, by the node of the member, with the
/// type. A name the function around already has, in another function or in another object, gives none.
pub(super) fn built(root: Node, src: &[u8], up: &Parents) -> HashMap<usize, String> {
    let mut found: Vec<(Node, usize, String)> = Vec::new();
    let mut taken: HashSet<(usize, &str)> = HashSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let kids: Vec<Node> = named(node).collect();
        stack.extend(kids.into_iter().rev());
        match node.kind() {
            "function_declaration"
            | "generator_function_declaration"
            | "class_declaration"
            | "abstract_class_declaration" => {
                let name = node.child_by_field_name("name");
                taken.extend(around(node, up).zip(name.map(|n| text(n, src))));
            }
            "variable_declarator" => {
                let held = node.child_by_field_name("value").is_some_and(|value| {
                    FUNCTIONS.contains(&value.kind()) || value.kind() == "class"
                });
                let name = node.child_by_field_name("name").filter(|_| held);
                taken.extend(around(node, up).zip(name.map(|n| text(n, src))));
            }
            "object" => {
                if let Some((function, ty)) = written_type(node, src, up) {
                    let members = named(node).filter(|member| key(*member, src).is_some());
                    found.extend(members.map(|member| (member, function, ty.clone())));
                }
            }
            _ => {}
        }
    }
    let mut built = HashMap::new();
    for (member, function, ty) in found {
        if key(member, src).is_some_and(|key| taken.insert((function, key))) {
            built.insert(member.id(), ty);
        }
    }
    built
}

/// The key of a member that is a function: `area() {}` or `area: () => 1`.
fn key<'s>(member: Node, src: &'s [u8]) -> Option<&'s str> {
    let key = match member.kind() {
        "method_definition" if !children(member).any(|c| matches!(c.kind(), "get" | "set")) => {
            member.child_by_field_name("name")?
        }
        "pair" => {
            let value = member.child_by_field_name("value")?;
            member
                .child_by_field_name("key")
                .filter(|_| FUNCTIONS.contains(&value.kind()))?
        }
        _ => return None,
    };
    (key.kind() == "property_identifier").then(|| text(key, src))
}

/// The function around `node` that is a symbol, so an identity starts with it.
fn around(node: Node, up: &Parents) -> Option<usize> {
    let mut at = up.of(node);
    while let Some(function) = at {
        at = up.of(function);
        let named = match function.kind() {
            kind if FUNCTIONS.contains(&kind) => at.is_some_and(|holder| {
                matches!(
                    holder.kind(),
                    "variable_declarator" | "pair" | "export_statement" | "assignment_expression"
                )
            }),
            kind => BODIES.contains(&kind),
        };
        if named {
            return Some(function.id());
        }
    }
    None
}

/// The type written on an object that a function builds, and that function: the return type of the
/// function that returns it, or the type of the local variable that holds it.
fn written_type(object: Node, src: &[u8], up: &Parents) -> Option<(usize, String)> {
    let mut at = object;
    let holder = loop {
        at = up.of(at)?;
        if at.kind() != "parenthesized_expression" {
            break at;
        }
    };
    let around = around(object, up)?;
    let ty = match holder.kind() {
        "variable_declarator" => holder.child_by_field_name("type")?,
        "return_statement" | "arrow_function" => {
            let mut function = holder;
            while !BODIES.contains(&function.kind()) {
                function = up.of(function)?;
            }
            function.child_by_field_name("return_type")?
        }
        _ => return None,
    };
    Some((around, type_name(ty, src)?))
}

/// The name of a written type, without its arguments: `Shape` of `Shape<T>`, of `Promise<Shape>` and of
/// `Shape | undefined`. A type with no name, or with several, gives none.
pub(super) fn type_name(ty: Node, src: &[u8]) -> Option<String> {
    let only = |node: Node| {
        named(node)
            .find(|n| n.kind() != "comment")
            .and_then(|n| type_name(n, src))
    };
    match ty.kind() {
        "type_annotation" | "parenthesized_type" => only(ty),
        "readonly_type" => only(ty),
        "type_identifier" | "nested_type_identifier" => {
            Some(text(ty, src).split_whitespace().collect())
        }
        "generic_type" => {
            let name = type_name(ty.child_by_field_name("name")?, src)?;
            match name.as_str() {
                "Promise" | "Readonly" => only(ty.child_by_field_name("type_arguments")?),
                _ => Some(name),
            }
        }
        "union_type" => {
            let empty = |n: &Node| {
                n.kind() == "comment"
                    || n.kind() == "literal_type" && matches!(text(*n, src), "null" | "undefined")
            };
            let mut parts = named(ty).filter(|n| !empty(n));
            let part = parts.next()?;
            match parts.next() {
                None => type_name(part, src),
                Some(_) => None,
            }
        }
        _ => None,
    }
}

/// The names a member is read from, past `!` and parentheses: `a.b` of `a!.b!.c`.
pub(super) fn receiver(function: Node, src: &[u8]) -> Option<String> {
    let mut at = function.child_by_field_name("object")?;
    let mut names = Vec::new();
    let mut marked = false;
    for _ in 0..super::FOLD_DEPTH {
        let after = std::mem::replace(&mut marked, at.kind() == "non_null_expression");
        at = match at.kind() {
            "non_null_expression" | "parenthesized_expression" => {
                named(at).find(|n| n.kind() != "comment")?
            }
            // The grammar reads `1 + a!.b()` as `(1 + a)!.b()`.
            "binary_expression" | "unary_expression" | "await_expression" if after => {
                named(at).last()?
            }
            "member_expression" => {
                names.push(text(at.child_by_field_name("property")?, src));
                at.child_by_field_name("object")?
            }
            "identifier" | "this" => {
                names.push(text(at, src));
                names.reverse();
                return Some(names.join("."));
            }
            _ => return None,
        };
    }
    None
}

/// Records the interfaces of the file, with a declaration for each member that is a function, and the
/// type written on each top-level constant that holds an object.
pub(super) fn read(root: Node, src: &[u8], up: &Parents, facts: &mut Facts) {
    let mut interfaces: BTreeMap<String, TsInterface> = BTreeMap::new();
    let mut members: Vec<Declaration> = Vec::new();
    for statement in named(root) {
        let node = match statement.kind() {
            "export_statement" => match statement.child_by_field_name("declaration") {
                Some(declaration) => declaration,
                None => continue,
            },
            _ => statement,
        };
        match node.kind() {
            "interface_declaration" => {
                let (Some(name), Some(body)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("body"),
                ) else {
                    continue;
                };
                let name = text(name, src);
                let interface = interfaces.entry(name.to_string()).or_default();
                let extended = named(node).filter(|c| c.kind() == "extends_type_clause");
                interface
                    .extends
                    .extend(extended.flat_map(named).filter_map(|t| type_name(t, src)));
                for member in named(body) {
                    let Some(key) = member.child_by_field_name("name") else {
                        continue;
                    };
                    let key = match key.kind() {
                        "property_identifier" => text(key, src).to_string(),
                        "string" => unquote(key, src),
                        _ => continue,
                    };
                    let ty = member.child_by_field_name("type");
                    let function = match member.kind() {
                        "method_signature" => true,
                        "property_signature" => ty.is_some_and(runs),
                        _ => continue,
                    };
                    if !function {
                        if let Some(ty) = ty.and_then(|t| type_name(t, src)) {
                            interface.properties.insert(key, ty);
                        }
                        continue;
                    }
                    let declared = format!("{name}.{key}");
                    // The overloads of a member are one symbol, at the first.
                    interface.members.entry(key).or_insert_with(|| {
                        members.push(Declaration {
                            name: declared,
                            range: member.byte_range(),
                            hash: String::new(),
                        });
                        members.len() - 1
                    });
                }
            }
            "lexical_declaration" => {
                for declarator in named(node).filter(|n| n.kind() == "variable_declarator") {
                    let object = (declarator.child_by_field_name("value"))
                        .map(super::unwrapped)
                        .filter(|value| value.kind() == "object");
                    let ty = declarator.child_by_field_name("type");
                    if let (Some(object), Some(ty)) = (object, ty.and_then(|t| type_name(t, src)))
                        && let Some(name) = literal_name(object, src, up)
                    {
                        facts.ts_shaped.insert(name, ty);
                    }
                }
            }
            _ => {}
        }
    }
    // A class or a constant with the name of the interface may have a member of the same name already.
    let taken: HashSet<&str> = facts.defs.iter().map(|d| d.name.as_str()).collect();
    let first = facts.declarations.len();
    for member in &mut members {
        if taken.contains(member.name.as_str())
            && let Some((interface, key)) = member.name.split_once('.')
        {
            member.name = format!("{interface}#2.{key}");
        }
    }
    for at in interfaces.values_mut().flat_map(|i| i.members.values_mut()) {
        *at += first;
    }
    facts.declarations.extend(members);
    facts.ts_interfaces = interfaces;
}

/// Whether a property holds a function: `area: () => number`.
fn runs(annotation: Node) -> bool {
    let mut at = named(annotation).next();
    while let Some(ty) = at.filter(|t| t.kind() == "parenthesized_type") {
        at = named(ty).next();
    }
    at.is_some_and(|t| t.kind() == "function_type")
}

#[cfg(test)]
mod tests {
    use crate::lang::LanguagePack;

    #[test]
    fn the_receiver_of_a_call_written_with_a_mark_keeps_its_names() {
        let src = "function f(a?: Shape) {\n  a!.area();\n  (a!.b)!.c!.area();\n  a.area();\n  \
                   (1 + a)!.area();\n  return 1 + a!.area();\n  g()!.area();\n}\n";
        let facts = super::super::TsJs.parse("a.ts", src.as_bytes()).unwrap();
        let found: Vec<_> = (facts.ts_receivers.iter())
            .map(|(at, name)| (facts.calls[*at].callee.as_str(), name.as_str()))
            .collect();
        let callee = "(non_null_expression).area";
        // The last one is `1 + a!.area()`, and `(1 + a)!` and `g()!` have no name.
        assert_eq!(found, [(callee, "a"), (callee, "a.b.c"), (callee, "a")]);
    }
}
