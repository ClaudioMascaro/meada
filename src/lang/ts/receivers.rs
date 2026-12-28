use super::{Parents, callee, children, globals, named, text, types};
use crate::lang::{Class, Facts, Kind, Receiver, TsClass, TsFieldParameter, TsLocal, Ty};
use std::collections::HashMap;
use tree_sitter::Node;

fn annotation(node: Node, src: &[u8], up: &Parents) -> Option<Class> {
    let ty = named(node).find(|n| n.kind() != "comment")?;
    let generic = ty.kind() == "generic_type";
    let head = if generic {
        ty.child_by_field_name("name")?
    } else {
        ty
    };
    if head.kind() != "type_identifier" {
        return None;
    }
    let Ty::Named(name) = types::ty(head, src, up, &mut 0) else {
        return None;
    };
    if (globals::constructor(&name) || globals::namespace(&name))
        && up.global(&name, head.start_byte())
    {
        return Some(Class::TsGlobalType(name));
    }
    if generic {
        return up
            .imported_types
            .contains(&name)
            .then_some(Class::TsGeneric(name));
    }
    Some(Class::Type(name))
}

/// The class of a variable, a parameter or a field from the type written on it.
fn written(node: Node, src: &[u8], up: &Parents) -> Option<Class> {
    annotation(node, src, up).or_else(|| super::shapes::type_name(node, src).map(Class::TsWritten))
}

fn put(facts: &mut Facts, scope: &str, name: &str, class: Class) {
    facts.receivers.push(Receiver {
        scope: scope.to_string(),
        name: name.to_string(),
        class,
    });
}

fn constructed(value: Node, src: &[u8]) -> Option<Class> {
    (value.kind() == "new_expression")
        .then(|| value.child_by_field_name("constructor"))
        .flatten()
        .map(|c| callee(c, src))
        .filter(|c| !c.starts_with('('))
        .map(Class::Named)
}

pub(super) fn record(
    locals: &mut std::collections::BTreeMap<String, Vec<TsLocal>>,
    name: String,
    block: Node,
    declared: usize,
    receiver: Option<usize>,
    constant: Option<usize>,
) {
    locals.entry(name).or_default().push(TsLocal {
        block: block.byte_range(),
        declared,
        receiver,
        constant,
    });
}

pub(super) fn local(
    node: Node,
    name: &str,
    src: &[u8],
    scope: &str,
    up: &Parents,
    facts: &mut Facts,
    results: &mut HashMap<usize, usize>,
) -> Option<usize> {
    let value = node.child_by_field_name("value")?;
    let index = facts.receivers.len();
    let class = match node.child_by_field_name("type") {
        Some(ty) => written(ty, src, up),
        None => constructed(value, src)
            .map(|class| match &class {
                Class::Named(name)
                    if globals::constructor(name) && up.global(name, value.start_byte()) =>
                {
                    Class::TsGlobalValue
                }
                _ => class,
            })
            .or_else(|| {
                let mut call = super::unwrapped(value);
                if call.kind() == "await_expression" {
                    call = super::unwrapped(named(call).find(|n| n.kind() != "comment")?);
                }
                if call.kind() != "call_expression"
                    || callee(super::callee_node(call)?, src).starts_with('(')
                {
                    return None;
                }
                if super::unwrapped(value).kind() == "await_expression"
                    && super::callee_node(call)
                        .is_some_and(|n| n.kind() == "identifier" && text(n, src) == "fetch")
                    && up.global("fetch", call.start_byte())
                {
                    return Some(Class::TsGlobalValue);
                }
                results.insert(call.id(), index);
                Some(Class::Unknown)
            }),
    };
    put(facts, scope, name, class?);
    if super::unwrapped(value).kind() == "object" {
        facts.ts_annotated_literals.insert(node.end_byte());
    }
    Some(index)
}

/// The type written on a variable that may change, `let app: App;`. Only an interface is read from it:
/// whatever it holds has the interface's members.
pub(super) fn variable(
    node: Node,
    name: &str,
    src: &[u8],
    scope: &str,
    facts: &mut Facts,
) -> Option<usize> {
    if node.kind() != "variable_declarator"
        || node.child_by_field_name("name")?.kind() != "identifier"
    {
        return None;
    }
    let ty = super::shapes::type_name(node.child_by_field_name("type")?, src)?;
    put(facts, scope, name, Class::TsWritten(ty));
    Some(facts.receivers.len() - 1)
}

fn result(typed: Node, src: &[u8], up: &Parents) -> (Option<Class>, Option<Class>) {
    let inner = named(typed).find(|n| n.kind() != "comment");
    if let Some(generic) = inner.filter(|n| n.kind() == "generic_type")
        && let Some(head) = generic.child_by_field_name("name")
        && text(head, src) == "Promise"
        && !super::runtime_hidden(&up.promise_shadows, head.start_byte())
        && matches!(types::ty(head, src, up, &mut 0), Ty::Named(n) if n == "Promise")
    {
        let output = generic
            .child_by_field_name("type_arguments")
            .filter(|args| named(*args).filter(|n| n.kind() != "comment").count() == 1)
            .and_then(|args| annotation(args, src, up));
        (None, output)
    } else {
        (annotation(typed, src, up), None)
    }
}

pub(super) fn awaited(call: Node, up: &Parents) -> bool {
    let mut node = call;
    while let Some(parent) = up.of(node) {
        match parent.kind() {
            "await_expression" => return true,
            "parenthesized_expression"
            | "non_null_expression"
            | "as_expression"
            | "satisfies_expression" => node = parent,
            _ => break,
        }
    }
    super::awaited_artifact(call)
}

fn property(param: Node) -> bool {
    children(param).any(|c| {
        matches!(
            c.kind(),
            "accessibility_modifier" | "readonly" | "override_modifier"
        )
    })
}

fn constructor_receivers(
    ctor: Node,
    scope: &str,
    src: &[u8],
    declared: &std::collections::HashSet<String>,
    up: &Parents,
    info: &mut TsClass,
    facts: &mut Facts,
) {
    let parameters: std::collections::HashSet<_> = ctor
        .child_by_field_name("parameters")
        .into_iter()
        .flat_map(named)
        .filter_map(|p| p.child_by_field_name("pattern"))
        .filter(|p| p.kind() == "identifier")
        .map(|p| text(p, src))
        .collect();
    for statement in ctor.child_by_field_name("body").into_iter().flat_map(named) {
        let Some(assign) = named(statement).find(|n| n.kind() != "comment") else {
            continue;
        };
        if statement.kind() != "expression_statement" || assign.kind() != "assignment_expression" {
            continue;
        }
        let Some(left) = assign.child_by_field_name("left") else {
            continue;
        };
        let Some(name) = left.child_by_field_name("property") else {
            continue;
        };
        let name = text(name, src);
        if !left
            .child_by_field_name("object")
            .is_some_and(|o| o.kind() == "this")
        {
            continue;
        }
        let Some(value) = assign.child_by_field_name("right") else {
            continue;
        };
        if value.kind() == "object"
            && !info.initialized.contains_key(name)
            && named(value).filter(|n| n.kind() != "comment").all(|p| {
                p.kind() == "pair"
                    && p.child_by_field_name("value")
                        .is_some_and(|v| v.kind() == "object")
            })
        {
            let ctor = crate::qualify(scope, "constructor");
            let record = super::value(value, src, &ctor, up);
            info.records
                .entry(name.into())
                .or_insert((assign.start_byte(), record));
        }
        let stripped = super::trailing_slash(value, src);
        let argument = stripped.map_or(value, |(object, _)| object);
        if argument.kind() == "identifier"
            && parameters.contains(text(argument, src))
            && !info.initialized.contains_key(name)
        {
            info.parameters
                .entry(name.into())
                .or_insert_with(|| TsFieldParameter {
                    name: text(argument, src).into(),
                    strip: stripped.map(|(_, strip)| strip),
                    assignment: Some(assign.start_byte()),
                });
        }
        if !declared.contains(name)
            && !info.constructed.contains_key(name)
            && let Some(class) = constructed(value, src)
        {
            info.constructed.insert(name.into(), assign.start_byte());
            put(facts, scope, name, class);
        }
    }
}

pub(super) fn definition(node: Node, src: &[u8], scope: &str, up: &Parents, facts: &mut Facts) {
    if let Some(ty) = node.child_by_field_name("return_type")
        && let Some(def) = facts.defs.last_mut()
    {
        (def.result, def.output) = result(ty, src, up);
    }
    if facts.defs.last().is_some_and(|d| d.kind == Kind::Class) {
        let mut info = TsClass::default();
        let heritage = named(node).find(|n| n.kind() == "class_heritage");
        for clause in heritage.into_iter().flat_map(named) {
            if clause.kind() == "extends_clause" {
                let bases = clause.child_by_field_name("value").map(|n| callee(n, src));
                facts.defs.last_mut().unwrap().bases.extend(bases);
            } else if clause.kind() == "implements_clause" {
                info.implements.extend(named(clause).filter_map(|ty| {
                    let name = ty.child_by_field_name("name").unwrap_or(ty);
                    matches!(name.kind(), "type_identifier" | "nested_type_identifier")
                        .then(|| text(name, src).to_string())
                }));
            }
        }
        let mut declared = std::collections::HashSet::new();
        let mut ctor = None;
        for member in node.child_by_field_name("body").into_iter().flat_map(named) {
            let Some(name) = member.child_by_field_name("name") else {
                continue;
            };
            if member.kind() == "public_field_definition" {
                let field = match name.kind() {
                    "computed_property_name" => "*".to_string(),
                    "string" => super::unquote(name, src),
                    _ => text(name, src).to_string(),
                };
                info.fields.push(field);
                if let Some((field, private, _)) = super::instance_field(member, src) {
                    if private {
                        info.private.push(field.clone());
                    }
                    let init = member.child_by_field_name("value");
                    let ty = member.child_by_field_name("type");
                    if let Some(value) = init {
                        info.initialized.insert(field.clone(), value.start_byte());
                    }
                    if ty.is_some() || init.is_some() {
                        declared.insert(field.clone());
                    }
                    let class = match ty {
                        Some(ty) => written(ty, src, up),
                        None => init.and_then(|v| constructed(v, src)),
                    };
                    if let Some(class) = class {
                        put(facts, scope, &field, class);
                        if let Some(value) =
                            init.filter(|v| super::unwrapped(*v).kind() == "object")
                        {
                            facts.ts_annotated_literals.insert(value.start_byte());
                        }
                    }
                }
            } else if children(member).any(|c| c.kind() == "static") {
                info.statics.push(text(name, src).to_string());
            } else if children(member).any(|c| c.kind() == "get") {
                let ty = member.child_by_field_name("return_type");
                if let Some(ty) = ty.and_then(|t| super::shapes::type_name(t, src)) {
                    put(facts, scope, text(name, src), Class::TsWritten(ty));
                }
            } else if member.kind() == "method_definition" && text(name, src) == "constructor" {
                ctor = Some(member);
                for p in member
                    .child_by_field_name("parameters")
                    .into_iter()
                    .flat_map(named)
                    .filter(|p| property(*p))
                {
                    let Some(n) = p
                        .child_by_field_name("pattern")
                        .filter(|n| n.kind() == "identifier")
                    else {
                        continue;
                    };
                    let field = text(n, src);
                    info.fields.push(field.into());
                    declared.insert(field.into());
                    info.parameters.insert(
                        field.into(),
                        TsFieldParameter {
                            name: field.into(),
                            strip: None,
                            assignment: None,
                        },
                    );
                    info.initialized.insert(field.into(), p.start_byte());
                    if children(p)
                        .any(|c| c.kind() == "accessibility_modifier" && text(c, src) == "private")
                    {
                        info.private.push(field.into());
                    }
                    if let Some(class) = p
                        .child_by_field_name("type")
                        .and_then(|t| written(t, src, up))
                    {
                        put(facts, scope, field, class);
                    }
                }
            }
        }
        if let Some(ctor) = ctor {
            constructor_receivers(ctor, scope, src, &declared, up, &mut info, facts);
        }
        if !info.fields.is_empty()
            || !info.implements.is_empty()
            || !info.statics.is_empty()
            || !info.constructed.is_empty()
            || !info.records.is_empty()
            || !info.parameters.is_empty()
        {
            facts.ts_classes.insert(scope.to_string(), info);
        }
    }
    for param in node
        .child_by_field_name("parameters")
        .into_iter()
        .flat_map(named)
    {
        let name = param
            .child_by_field_name("pattern")
            .filter(|n| n.kind() == "identifier");
        let ty = param
            .child_by_field_name("type")
            .and_then(|t| written(t, src, up));
        if let (Some(name), Some(class)) = (name, ty) {
            put(facts, scope, text(name, src), class);
        }
    }
}

pub(super) fn wrapped(function: Node, src: &[u8]) -> Option<(String, bool)> {
    let mut object = function.child_by_field_name("object")?;
    if object.kind() != "parenthesized_expression" {
        return None;
    }
    let mut awaited = false;
    for _ in 0..super::FOLD_DEPTH {
        awaited |= object.kind() == "await_expression";
        object = match object.kind() {
            "parenthesized_expression" | "await_expression" => {
                named(object).find(|n| n.kind() != "comment")?
            }
            "identifier" | "member_expression" | "this" => {
                let name = callee(object, src);
                return (!name.starts_with('(')).then_some((name, awaited));
            }
            _ => return None,
        };
    }
    None
}
