//! Functions given by name and not called: `run(check)`, `Hooks { done: check }`, `.map(Cart::total)`.
//! And the calls that run what a parameter received: `check()`, `(hooks.done)()`.

use std::ops::Range;

use tree_sitter::Node;

use super::{field, named, text};

/// The expressions under `node` that may name a function as a value. What `node` calls, a path's parts
/// and a pattern are none, and the arguments of a call are read by `given`.
pub(super) fn values(node: Node) -> Vec<Node> {
    let of = |name: &str| field(node, name).into_iter().collect();
    match node.kind() {
        "let_declaration"
        | "field_initializer"
        | "type_cast_expression"
        | "match_arm"
        | "const_item"
        | "static_item" => of("value"),
        "assignment_expression" => of("right"),
        "closure_expression" => of("body"),
        "shorthand_field_initializer"
        | "array_expression"
        | "tuple_expression"
        | "return_expression"
        | "break_expression" => named(node).collect(),
        "reference_expression" => of("value"),
        // The value of a block is its last expression.
        "block" => named(node).last().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The patterns `node` binds, each with the range in which its names hide a function: after its `let`
/// in the block, in the body of an `if let` or of a loop, in the arm or in the closure.
pub(super) fn bindings<'t>(node: Node<'t>) -> Vec<(Node<'t>, Range<usize>)> {
    fn pattern<'t>(of: Node<'t>, range: Range<usize>) -> Option<(Node<'t>, Range<usize>)> {
        Some((field(of, "pattern")?, range))
    }
    let end = |name: &str| field(node, name).map_or(node.end_byte(), |body| body.end_byte());
    match node.kind() {
        "block" => {
            let lets = named(node).filter(|n| n.kind() == "let_declaration");
            lets.filter_map(|n| pattern(n, n.end_byte()..node.end_byte()))
                .collect()
        }
        "if_expression" | "while_expression" => {
            let end = end("consequence");
            let condition = field(node, "condition").into_iter();
            let lets = condition.flat_map(|c| match c.kind() {
                "let_chain" => named(c).collect(),
                _ => vec![c],
            });
            lets.filter(|n| n.kind() == "let_condition")
                .filter_map(|n| pattern(n, n.end_byte()..end))
                .collect()
        }
        "for_expression" => {
            let body = field(node, "body").map(|b| b.byte_range());
            (body.and_then(|body| pattern(node, body)))
                .into_iter()
                .collect()
        }
        "match_arm" => pattern(node, node.byte_range()).into_iter().collect(),
        "closure_expression" => {
            let taken = field(node, "parameters").map(|p| (p, node.byte_range()));
            taken.into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// The name `value` writes, past parentheses and type arguments, when it is a path: `check`,
/// `Cart::total`. Parentheses are read from outside, since in `(check)()` they hold what is called.
pub(super) fn path(mut value: Node) -> Option<Node> {
    while value.kind() == "parenthesized_expression" {
        value = named(value).next()?;
    }
    match value.kind() {
        "identifier" | "scoped_identifier" => Some(value),
        "generic_function" => field(value, "function").filter(|f| f.kind() != "field_expression"),
        _ => None,
    }
}

/// Whether the last name of a path is written as Rust writes a function: a type, a variant and a
/// constant start with a capital.
pub(super) fn function(name: &str) -> bool {
    let name = name.trim_start_matches("r#");
    name != "self" && name.starts_with(|c: char| c.is_lowercase() || c == '_')
}

/// What the arguments of a call give by name, each with its slot: its position, or its position and the
/// field of a struct written there (`0.done`).
pub(super) fn given<'t>(call: Node<'t>, src: &[u8]) -> Vec<(String, Node<'t>)> {
    let Some(list) = field(call, "arguments") else {
        return Vec::new();
    };
    let arguments = named(list)
        .filter(|a| !a.kind().ends_with("_comment") && !a.kind().starts_with("attribute"));
    let mut found = Vec::new();
    for (at, argument) in arguments.enumerate() {
        let argument = match argument.kind() {
            "reference_expression" => field(argument, "value").unwrap_or(argument),
            _ => argument,
        };
        if argument.kind() != "struct_expression" {
            found.push((at.to_string(), argument));
            continue;
        }
        for item in field(argument, "body").into_iter().flat_map(named) {
            match item.kind() {
                "field_initializer" => {
                    if let (Some(key), Some(value)) = (field(item, "field"), field(item, "value")) {
                        found.push((format!("{at}.{}", text(key, src)), value));
                    }
                }
                "shorthand_field_initializer" => {
                    let value = named(item).last();
                    found.extend(value.map(|v| (format!("{at}.{}", text(v, src)), v)));
                }
                _ => {}
            }
        }
    }
    found
}

/// The local name a call runs, and the field of it: `check()` and `(hooks.done)()`.
pub(super) fn run<'s>(function: Node, src: &'s [u8]) -> Option<(&'s str, Option<&'s str>)> {
    match function.kind() {
        "identifier" => Some((text(function, src), None)),
        "parenthesized_expression" => {
            let inner = named(function).next()?;
            match inner.kind() {
                "identifier" => Some((text(inner, src), None)),
                "field_expression" => {
                    let head = field(inner, "value").filter(|v| v.kind() == "identifier")?;
                    Some((text(head, src), Some(text(field(inner, "field")?, src))))
                }
                _ => None,
            }
        }
        _ => None,
    }
}
