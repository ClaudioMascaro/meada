//! The names written in call position where the pack does not read: the arguments of a macro, the body of a
//! `macro_rules!`, an item left out by a false `cfg`, an attribute, and a callee whose name the pack loses.

use std::collections::HashMap;

use tree_sitter::Node;

use super::{cfg_condition, children, field, named, text};
use crate::lang::{SkipKind, Skipped};

type Opened = HashMap<usize, usize>;

/// The variants every program has: no symbol of a repository is called through them.
const VARIANTS: [&str; 4] = ["Some", "Ok", "Err", "None"];

fn note(out: &mut Skipped, kind: SkipKind, form: String, name: &str, at: usize) {
    if form != name || !VARIANTS.contains(&name) {
        out.add(kind, form, at);
    }
}

fn is_name(node: Node) -> bool {
    let kinds = ["identifier", "field_identifier", "type_identifier"];
    kinds.contains(&node.kind()) || node.kind() == "metavariable"
}

fn bare<'s>(node: Node, src: &'s [u8]) -> &'s str {
    text(node, src).trim_start_matches("r#")
}

/// For each token that closes type arguments, the index of the one that opens them.
fn opened(kids: &[Node], src: &[u8]) -> Opened {
    let (mut open, mut found) = (Vec::new(), HashMap::new());
    for (at, kid) in kids.iter().enumerate() {
        let word = match kid.child_count() {
            0 => text(*kid, src),
            _ => continue,
        };
        if matches!(word, "->" | "=>") {
            continue;
        }
        open.extend(word.matches('<').map(|_| at));
        for _ in word.matches('>') {
            match open.pop() {
                Some(from) => found.insert(at, from),
                None => found.remove(&at),
            };
        }
    }
    found
}

/// The index of the name before the token at `end`, past the type arguments that end there.
fn named_before(kids: &[Node], end: usize, opened: &Opened, src: &[u8]) -> Option<usize> {
    if !text(kids[end], src).ends_with('>') {
        return Some(end);
    }
    let before = opened.get(&end)?.checked_sub(1)?;
    match text(kids[before], src) {
        "::" => before.checked_sub(1),
        _ => Some(before),
    }
}

/// The name at `at` as it is written: `.save`, `Cart::save` or `save`.
fn form(kids: &[Node], at: usize, opened: &Opened, src: &[u8]) -> String {
    let name = bare(kids[at], src);
    let token = |back: usize| at.checked_sub(back).map(|i| text(kids[i], src));
    match token(1) {
        Some(".") => format!(".{name}"),
        Some("::") => {
            // `Vec::<u8>::new` has the name before its types, and `<T as Trait>::new` has none.
            let owner = at
                .checked_sub(2)
                .and_then(|i| named_before(kids, i, opened, src));
            let owner = owner.map(|i| kids[i]).filter(|n| {
                is_name(*n) || matches!(n.kind(), "self" | "super" | "crate" | "primitive_type")
            });
            format!("{}::{name}", owner.map_or("", |n| bare(n, src)))
        }
        _ => name.to_string(),
    }
}

/// Every name before an argument list in the tokens of `tree`, at any depth, and every name of a group that
/// is itself called, as in `(target)()`.
pub(super) fn tokens(tree: Node, kind: SkipKind, src: &[u8], out: &mut Skipped) {
    let mut stack = vec![tree];
    while let Some(tree) = stack.pop() {
        let kids: Vec<Node> = children(tree).collect();
        let opened = opened(&kids, src);
        for (at, kid) in kids.iter().enumerate() {
            if kid.kind() != "token_tree" {
                continue;
            }
            stack.push(*kid);
            let end = at.checked_sub(1).filter(|_| opens(*kid, src));
            let Some(before) = end.and_then(|end| named_before(&kids, end, &opened, src)) else {
                continue;
            };
            let callee = kids[before];
            let defined = before > 0 && text(kids[before - 1], src) == "fn";
            if is_name(callee) && !defined {
                let form = form(&kids, before, &opened, src);
                note(out, kind, form, bare(callee, src), callee.start_byte());
            } else if callee.kind() == "token_tree" && opens(callee, src) {
                group(callee, src, out);
            }
        }
    }
}

fn opens(tree: Node, src: &[u8]) -> bool {
    text(tree, src).starts_with('(')
}

/// Every name in the tokens of a called group: which one runs is not read.
fn group(tree: Node, src: &[u8], out: &mut Skipped) {
    let mut stack = vec![tree];
    while let Some(tree) = stack.pop() {
        let kids: Vec<Node> = children(tree).collect();
        let opened = opened(&kids, src);
        for (at, kid) in kids.iter().enumerate() {
            if is_name(*kid) {
                let form = form(&kids, at, &opened, src);
                note(
                    out,
                    SkipKind::Callee,
                    form,
                    bare(*kid, src),
                    kid.start_byte(),
                );
            } else if kid.kind() == "token_tree" {
                stack.push(*kid);
            }
        }
    }
}

/// The names of the expression `node`, when it is what a call calls: `<T as Tr>::f`, `(target)`,
/// `table[0]`.
pub(super) fn callee(node: Node, kind: SkipKind, src: &[u8], out: &mut Skipped) {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        let (form, name) = match node.kind() {
            "generic_function" => {
                stack.extend(field(node, "function"));
                continue;
            }
            "identifier" => (bare(node, src).to_string(), node),
            "field_expression" => match field(node, "field") {
                Some(name) => (format!(".{}", bare(name, src)), name),
                None => continue,
            },
            "scoped_identifier" => match field(node, "name") {
                Some(name) => {
                    let mut path = field(node, "path");
                    if let Some(inner) = path.filter(|p| p.kind() == "scoped_identifier") {
                        path = field(inner, "name");
                    }
                    if let Some(typed) = path.filter(|p| p.kind() == "generic_type") {
                        path = field(typed, "type");
                    }
                    let owner = path.filter(|p| p.kind() != "bracketed_type");
                    let owner = owner.map_or("", |p| bare(p, src));
                    (format!("{owner}::{}", bare(name, src)), name)
                }
                None => continue,
            },
            // What these call is a call of its own, or tokens.
            "call_expression" | "macro_invocation" | "closure_expression" => continue,
            _ => {
                stack.extend(named(node));
                continue;
            }
        };
        note(out, kind, form, bare(name, src), name.start_byte());
    }
}

/// The calls of `item`, which a false `cfg` leaves out, its macros included.
pub(super) fn left_out(item: Node, src: &[u8], out: &mut Skipped) {
    let mut stack = vec![item];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "token_tree" => {
                tokens(node, SkipKind::Cfg, src, out);
                continue;
            }
            "attribute_item" | "inner_attribute_item" => {
                attribute(node, src, out);
                continue;
            }
            "call_expression" => {
                if let Some(function) = field(node, "function") {
                    callee(function, SkipKind::Cfg, src, out);
                }
            }
            _ => {}
        }
        stack.extend(named(node));
    }
}

/// The paths an attribute gives a key: `#[serde(default = "limits::all")]`, `#[arg(value_parser = port)]`.
/// The condition of a `cfg` names features, and no function.
pub(super) fn attribute(item: Node, src: &[u8], out: &mut Skipped) {
    if cfg_condition(item, src).is_some() {
        return;
    }
    let mut stack = vec![item];
    while let Some(node) = stack.pop() {
        let kids: Vec<Node> = children(node).collect();
        let opened = opened(&kids, src);
        for (at, kid) in kids.iter().enumerate() {
            if kid.child_count() > 0 && kid.kind() != "string_literal" {
                stack.push(*kid);
            }
            let key = at.checked_sub(1).map_or("", |i| text(kids[i], src));
            if text(*kid, src) != "=" || key == "feature" {
                continue;
            }
            let Some(value) = kids.get(at + 1) else {
                continue;
            };
            if value.kind() == "string_literal" {
                written(*value, src, out);
                continue;
            }
            let path = |i: &usize| {
                is_name(kids[*i])
                    || matches!(text(kids[*i], src), "::" | "crate" | "self" | "super")
            };
            let last = (at + 1..kids.len()).take_while(path).last();
            if let Some(last) = last.filter(|&i| is_name(kids[i])) {
                let form = form(&kids, last, &opened, src);
                let name = kids[last];
                note(
                    out,
                    SkipKind::Attribute,
                    form,
                    bare(name, src),
                    name.start_byte(),
                );
            }
        }
    }
}

/// The path a string holds, when a path is all it holds.
fn written(string: Node, src: &[u8], out: &mut Skipped) {
    let path = text(string, src).trim_start_matches(['r', '#']);
    let path = path.trim_end_matches('#').trim_matches('"');
    let segment = |s: &str| {
        s.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && s.chars().all(|c| c.is_alphanumeric() || c == '_')
    };
    if !path.split("::").all(segment) {
        return;
    }
    let mut names = path.rsplit("::");
    let last = names.next().unwrap_or(path);
    let form = match names.next() {
        Some(owner) => format!("{owner}::{last}"),
        None => last.to_string(),
    };
    let quote = text(string, src).rfind('"').unwrap_or_default();
    note(
        out,
        SkipKind::Attribute,
        form,
        last,
        string.start_byte() + quote - last.len(),
    );
}

fn is_type(name: &str) -> bool {
    name.starts_with(char::is_uppercase)
}

/// Whether a name written as `form` may be the function whose name comes after `owners`. A method is
/// never called by its bare name, nor a function after a dot. `Vec::new` calls no `new` of another
/// type, while `Self` and a parameter such as `T` can stand for any.
pub(super) fn may_call(form: &str, owners: &[&str]) -> bool {
    let method = owners.last().is_some_and(|owner| is_type(owner));
    match form.split_once("::") {
        Some((owner, _)) if is_type(owner) => {
            method && (owner == "Self" || owner.len() == 1 || owners.contains(&owner))
        }
        Some(("", _)) => true,
        Some(_) => !method,
        None => form.starts_with('.') == method,
    }
}

#[cfg(test)]
mod tests {
    use crate::lang::{LanguagePack, SkipKind, rust::Rust};

    /// The names of `kind` in `src`, each with the text at its place.
    fn names(kind: SkipKind, src: &str) -> Vec<String> {
        let facts = Rust.parse("a.rs", src.as_bytes()).unwrap();
        let held = facts.skipped.0.get(&kind).cloned().unwrap_or_default();
        for (form, places) in &held {
            let name = form.rsplit([':', '.']).next().unwrap();
            for &at in places {
                assert!(
                    src[at..].starts_with(name) || src.contains(" as "),
                    "{form} at {at}"
                );
            }
        }
        held.into_keys().collect()
    }

    #[test]
    fn a_call_in_a_macro_is_kept_as_it_is_written() {
        for (body, found) in [
            ("vec![save(1)]", &["save"][..]),
            ("vec![cart.save()]", &[".save"]),
            ("vec![Cart::save(&c)]", &["Cart::save"]),
            ("vec![crate::cart::save(1)]", &["cart::save"]),
            ("vec![Vec::<u8>::new()]", &["Vec::new"]),
            ("vec![read::<Vec<Vec<u8>>>(x)]", &["read"]),
            ("vec![<T as Tr>::make(1)]", &["::make"]),
            ("vec![Some(save(1)), Ok(2)]", &["save"]),
            ("vec![{ if a { deep(b.get(0)) } }]", &[".get", "deep"]),
            ("println!(\"{}\", \"save(1)\")", &[]),
            ("vec![1 /* save(1) */]", &[]),
            ("vec![save, cart.save, format!(x)]", &[]),
            ("vec![|a: &str| -> u8 { a > (b) }]", &[]),
        ] {
            let src = format!("fn f() {{ {body}; }}");
            assert_eq!(names(SkipKind::Macro, &src), found, "{body}");
        }
    }

    #[test]
    fn the_body_of_a_macro_definition_is_kept_and_a_function_it_defines_is_not_a_call() {
        let src = "macro_rules! m { ($x:expr) => { fn made() { save($x); $crate::a::run() } }; }";
        assert_eq!(names(SkipKind::Macro, src), ["a::run", "save"]);
    }

    #[test]
    fn a_called_group_keeps_every_name_in_it() {
        for (body, found) in [
            ("vec![(target)()]", &["target"][..]),
            ("(cart.save)()", &[".save"]),
            ("<T as Tr>::make(1)", &["::make"]),
            ("(if a { left } else { right })()", &["a", "left", "right"]),
            ("table[0](1)", &["table"]),
            ("make(1)(2)", &[]),
            ("cart.save()", &[]),
        ] {
            let src = format!("fn f() {{ {body}; }}");
            assert_eq!(names(SkipKind::Callee, &src), found, "{body}");
        }
    }

    #[test]
    fn an_item_a_false_cfg_leaves_out_keeps_its_calls() {
        let src =
            "#[cfg(feature = \"off\")] fn f() { save(1); vec![cart.save()]; } fn g() { kept(); }";
        assert_eq!(names(SkipKind::Cfg, src), [".save", "save"]);
        let file = "#![cfg(feature = \"off\")] fn f() { Cart::save(1); }";
        assert_eq!(names(SkipKind::Cfg, file), ["Cart::save"]);
        assert!(names(SkipKind::Cfg, "#[inline] fn f() { save(1); }").is_empty());
    }

    #[test]
    fn a_path_an_attribute_gives_a_key_is_kept() {
        for (attribute, found) in [
            ("#[serde(default = \"limits::all\")]", &["limits::all"][..]),
            ("#[serde(default = \"all\")]", &["all"]),
            ("#[arg(value_parser = parse::port, long)]", &["parse::port"]),
            ("#[doc = \"it saves all\"]", &[]),
            ("#[serde(rename = \"a-b\", default)]", &[]),
            ("#[cfg(any(unix, feature = \"off\"))]", &[]),
            (
                "#[cfg_attr(feature = \"off\", serde(default = \"all\"))]",
                &["all"],
            ),
        ] {
            let src = format!("struct S {{ {attribute} a: u8 }}");
            assert_eq!(names(SkipKind::Attribute, &src), found, "{attribute}");
        }
    }

    #[test]
    fn a_name_imported_under_another_is_kept_by_its_own() {
        let src = "use a::build as b; use a::Cart as C; fn f() { vec![b(), C::save(1), c()]; }";
        assert_eq!(names(SkipKind::Macro, src), ["Cart::save", "build", "c"]);
    }

    #[test]
    fn a_name_declared_in_the_function_around_is_not_another_function() {
        for (src, found) in [
            ("fn f() { let save = |x| x; vec![save(1)]; }", &[][..]),
            ("fn f() { fn save(x: u8) {} vec![save(1)]; }", &[]),
            ("fn f(save: fn(u8)) { vec![save(1)]; }", &[]),
            (
                "fn f() { let save = 1; } fn g() { vec![save(1)]; }",
                &["save"],
            ),
            (
                "fn f() { let save = 1; vec![cart.save(), Cart::save(1)]; }",
                &[".save", "Cart::save"],
            ),
        ] {
            assert_eq!(names(SkipKind::Macro, src), found, "{src}");
        }
    }

    #[test]
    fn unmatched_and_deep_tokens_end() {
        let open = format!("fn f() {{ m!({}) }}", "a > (b) ".repeat(20_000));
        let deep = format!(
            "fn f() {{ m!({}save(1){}) }}",
            "(".repeat(20_000),
            ")".repeat(20_000)
        );
        for src in [open, deep] {
            let began = std::time::Instant::now();
            Rust.parse("a.rs", src.as_bytes()).unwrap();
            assert!(began.elapsed().as_secs() < 20);
        }
    }

    #[test]
    fn a_form_calls_only_what_it_can_name() {
        for (form, owners, may) in [
            ("save", &[][..], true),
            ("cart::save", &[], true),
            (".save", &[], false),
            ("Cart::save", &[], false),
            ("save", &["Cart"], false),
            (".save", &["Cart"], true),
            ("Cart::save", &["Cart"], true),
            ("Keep::save", &["Cart", "Keep"], true),
            ("Vec::save", &["Cart"], false),
            ("Self::save", &["Cart"], true),
            ("T::save", &["Cart"], true),
            ("::save", &["Cart"], true),
            ("save", &["outer"], true),
        ] {
            assert_eq!(super::may_call(form, owners), may, "{form} of {owners:?}");
        }
    }
}
