//! Functions handed over by name, and the calls that run what was handed: `each(tick)` with `cb()` in
//! `each`, and `handlers['save']()` with `save` in the object `handlers`.

use std::collections::{BTreeSet, HashMap, HashSet};

use tree_sitter::Node;

use super::{children, named, text, unquote};
use crate::lang::{Facts, Handed, Holder, Invoked, Use};

type Refs = HashMap<(String, String), usize>;

/// A block or a function around a call, with the names it binds. The walk carries it down, because
/// climbing from each call with `Node::parent` starts again at the root of the file.
struct Frame<'s> {
    names: HashSet<&'s str>,
    /// Of a function: the range of the definition that may hold it, its own or its parent's.
    function: Option<[Option<(usize, usize)>; 2]>,
    around: Option<usize>,
}

fn frame<'s>(
    node: Node,
    parent: Option<Node>,
    around: Option<usize>,
    src: &'s [u8],
) -> Option<Frame<'s>> {
    let mut names = HashSet::new();
    let mut function = None;
    match node.kind() {
        "statement_block" => {
            for statement in named(node) {
                match statement.kind() {
                    "lexical_declaration" | "variable_declaration" => {
                        for declarator in named(statement) {
                            let name = declarator.child_by_field_name("name");
                            name.into_iter().for_each(|n| binds(n, src, &mut names));
                        }
                    }
                    "function_declaration" | "class_declaration" => {
                        let name = statement.child_by_field_name("name");
                        names.extend(name.map(|n| text(n, src)));
                    }
                    _ => {}
                }
            }
        }
        "for_in_statement" => binds(node.child_by_field_name("left")?, src, &mut names),
        _ => {
            let list = (node.child_by_field_name("parameters"))
                .or_else(|| node.child_by_field_name("parameter"))?;
            binds(list, src, &mut names);
            let range = |n: Node| (n.start_byte(), n.end_byte());
            function = Some([Some(range(node)), parent.map(range)]);
        }
    }
    (!names.is_empty()).then_some(Frame {
        names,
        function,
        around,
    })
}

pub(super) fn read(root: Node, src: &[u8], facts: &mut Facts) {
    // A local value or a parameter is no function to name: a definition of the file or an import may be.
    let mut heads: HashSet<&str> = (facts.defs.iter())
        .filter_map(|d| d.name.rsplit('.').next())
        .chain(facts.declarations.iter().map(|d| d.name.as_str()))
        .collect();
    let near = |source: &str| source.starts_with(['.', '@', '~', '#']);
    heads.extend(
        (facts.imports.iter())
            .filter(|i| near(&i.source))
            .map(|i| i.local.as_str()),
    );
    let mut refs: Refs = HashMap::new();
    for (at, r) in facts.references.iter().enumerate() {
        if matches!(r.kind, Use::Value | Use::Member)
            && heads.contains(r.name.split('.').next().unwrap_or(&r.name))
        {
            let kept = refs.entry((r.scope.clone(), r.name.clone())).or_insert(at);
            if r.kind == Use::Value && facts.references[*kept].kind != Use::Value {
                *kept = at;
            }
        }
    }
    let calls: HashMap<usize, Vec<usize>> =
        facts
            .calls
            .iter()
            .enumerate()
            .fold(HashMap::new(), |mut by, (at, c)| {
                by.entry(c.range.end).or_insert_with(Vec::new).push(at);
                by
            });
    let mut defs: HashMap<(usize, usize), usize> = HashMap::new();
    for (at, def) in facts.defs.iter().enumerate() {
        defs.entry((def.range.start, def.range.end)).or_insert(at);
    }
    let (mut handed, mut invoked) = (Vec::new(), Vec::new());
    let mut written = BTreeSet::new();
    let mut frames: Vec<Frame> = Vec::new();
    let mut stack: Vec<(Node, Option<Node>, Option<usize>)> = vec![(root, None, None)];
    while let Some((node, parent, around)) = stack.pop() {
        let within = match frame(node, parent, around, src) {
            Some(frame) => {
                frames.push(frame);
                Some(frames.len() - 1)
            }
            None => around,
        };
        stack.extend(named(node).map(|n| (n, Some(node), within)));
        match node.kind() {
            "call_expression" | "new_expression" => {
                let Some(&call) = calls.get(&node.end_byte()).and_then(|c| c.first()) else {
                    continue;
                };
                let scope = facts.calls[call].scope.clone();
                if let Some(args) = node.child_by_field_name("arguments") {
                    for (at, arg) in named(args).filter(|a| a.kind() != "comment").enumerate() {
                        give(
                            arg,
                            &at.to_string(),
                            &scope,
                            src,
                            &refs,
                            &mut |slot, r, start| {
                                handed.push(Handed(Holder::Call(call), slot, r, start));
                            },
                        );
                    }
                }
                if let Some(function) = node.child_by_field_name("function") {
                    let run = Run {
                        call,
                        scope: &scope,
                        around,
                    };
                    invoked.extend(runs(function, run, src, facts, &refs, &frames, &defs));
                }
            }
            "program" | "export_statement" => {
                let declared =
                    |n: &Node| matches!(n.kind(), "lexical_declaration" | "variable_declaration");
                for declarator in named(node).filter(declared).flat_map(named) {
                    if let (Some(name), Some(value)) = (
                        declarator.child_by_field_name("name"),
                        declarator.child_by_field_name("value"),
                    ) && name.kind() == "identifier"
                        && value.kind() == "object"
                    {
                        let table = text(name, src).to_string();
                        fields(value, "", "", src, &refs, &mut |slot, r, start| {
                            handed.push(Handed(Holder::Table(table.clone()), slot, r, start));
                        });
                    }
                }
            }
            "assignment_expression" | "augmented_assignment_expression" => {
                // The table is known by the name it is declared by, wherever it is: a write drops every table
                // of that name.
                if let Some(left) = node.child_by_field_name("left")
                    && matches!(left.kind(), "member_expression" | "subscript_expression")
                    && let Some(object) = left.child_by_field_name("object")
                {
                    let name = match object.kind() {
                        "identifier" => text(object, src),
                        "member_expression" => object
                            .child_by_field_name("property")
                            .map_or("", |p| text(p, src)),
                        _ => "",
                    };
                    let import = facts.imports.iter().find(|i| i.local == name);
                    let name = match import.map(|i| &i.name) {
                        Some(crate::lang::Imported::Name(n)) => n.as_str(),
                        _ => name,
                    };
                    if !name.is_empty() && !matches!(name, "exports" | "module" | "prototype") {
                        written.insert(name.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    handed.sort_by_key(|h: &Handed| (h.3, h.1.clone()));
    invoked.sort_by_key(|r: &Invoked| (r.2, r.1.clone()));
    (facts.handed, facts.invoked) = (handed, invoked);
    facts.written_tables = written.into_iter().collect();
}

fn give(
    arg: Node,
    slot: &str,
    scope: &str,
    src: &[u8],
    refs: &Refs,
    out: &mut impl FnMut(String, usize, usize),
) {
    match arg.kind() {
        "identifier" | "member_expression" => {
            if let Some(&r) = refs.get(&(scope.into(), super::callee(arg, src))) {
                out(slot.into(), r, arg.start_byte());
            }
        }
        "object" => fields(arg, &format!("{slot}."), scope, src, refs, out),
        _ => {}
    }
}

fn fields(
    object: Node,
    prefix: &str,
    scope: &str,
    src: &[u8],
    refs: &Refs,
    out: &mut impl FnMut(String, usize, usize),
) {
    for member in named(object) {
        let (key, value) = match member.kind() {
            "shorthand_property_identifier" => (text(member, src).to_string(), member),
            "pair" => {
                let (Some(key), Some(value)) = (
                    member.child_by_field_name("key"),
                    member.child_by_field_name("value"),
                ) else {
                    continue;
                };
                let key = match key.kind() {
                    "property_identifier" => text(key, src).to_string(),
                    "string" => unquote(key, src),
                    _ => continue,
                };
                (key, value)
            }
            _ => continue,
        };
        if matches!(
            value.kind(),
            "identifier" | "member_expression" | "shorthand_property_identifier"
        ) {
            let name = match value.kind() {
                "shorthand_property_identifier" => key.clone(),
                _ => super::callee(value, src),
            };
            if let Some(&r) = refs.get(&(scope.into(), name)) {
                out(format!("{prefix}{key}"), r, value.start_byte());
            }
        }
    }
}

struct Run<'a> {
    call: usize,
    scope: &'a str,
    around: Option<usize>,
}

/// What a call runs: the slot of a parameter, or a written key of a table.
fn runs(
    function: Node,
    run: Run,
    src: &[u8],
    facts: &Facts,
    refs: &Refs,
    frames: &[Frame],
    defs: &HashMap<(usize, usize), usize>,
) -> Option<Invoked> {
    let (head, key) = match function.kind() {
        "identifier" => (function, None),
        "member_expression" => (
            function.child_by_field_name("object")?,
            Some(text(function.child_by_field_name("property")?, src).to_string()),
        ),
        "subscript_expression" => {
            let index = function
                .child_by_field_name("index")
                .filter(|i| i.kind() == "string")?;
            (
                function.child_by_field_name("object")?,
                Some(unquote(index, src)),
            )
        }
        _ => return None,
    };
    if head.kind() != "identifier" {
        return None;
    }
    let name = text(head, src);
    let mut at = run.around;
    while let Some(frame) = at.map(|at| &frames[at]) {
        at = frame.around;
        if !frame.names.contains(name) {
            continue;
        }
        // Of the two ranges the definition written first is taken, as the pack writes them.
        let held = frame.function?.into_iter().flatten();
        let def = &facts.defs[held.filter_map(|range| defs.get(&range)).min().copied()?];
        if def.reassigned_params.iter().any(|p| p == name) {
            return None;
        }
        let slot = def.params.iter().enumerate().find_map(|(i, p)| {
            if p.name == name {
                return Some(key.as_ref().map_or(i.to_string(), |k| format!("{i}.{k}")));
            }
            let field = p.fields.iter().find(|f| f.name == name)?;
            key.is_none().then(|| format!("{i}.{}", field.key))
        })?;
        return Some(Invoked(Holder::Table(def.name.clone()), slot, run.call));
    }
    let reference = *refs.get(&(run.scope.into(), name.into()))?;
    Some(Invoked(Holder::Call(reference), key?, run.call))
}

/// Adds to `names` what a pattern or a parameter list binds.
fn binds<'s>(pattern: Node, src: &'s [u8], names: &mut HashSet<&'s str>) {
    let mut stack = vec![pattern];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "identifier" | "shorthand_property_identifier_pattern" => {
                names.insert(text(node, src));
            }
            "type_annotation" => continue,
            "assignment_pattern" | "object_assignment_pattern" => {
                stack.extend(node.child_by_field_name("left"))
            }
            "required_parameter" | "optional_parameter" => {
                stack.extend(node.child_by_field_name("pattern"))
            }
            "pair_pattern" => stack.extend(node.child_by_field_name("value")),
            _ => stack.extend(children(node)),
        }
    }
}
