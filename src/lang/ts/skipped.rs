//! The names of a call whose own name `callee` cannot fold, as in `(cart.save)()` and `cart['save']()`.

use tree_sitter::Node;

use crate::lang::{SkipKind, Skipped, named, text};

/// Every name the expression `node`, which a call calls, may stand for.
pub(super) fn callee(node: Node, src: &[u8], out: &mut Skipped) {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        let (dot, name) = match node.kind() {
            "identifier" => ("", Some(node)),
            "member_expression" => (".", node.child_by_field_name("property")),
            "subscript_expression" => {
                let key = node.child_by_field_name("index");
                let key = key.filter(|k| k.kind() == "string");
                (".", key.and_then(|k| named(k).next()))
            }
            // What these call is a call of its own.
            "call_expression"
            | "new_expression"
            | "arrow_function"
            | "function_expression"
            | "class" => continue,
            _ => {
                stack.extend(named(node));
                continue;
            }
        };
        if let Some(name) = name {
            let form = format!("{dot}{}", text(name, src));
            out.add(SkipKind::Callee, form, name.start_byte());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::lang::{LanguagePack, SkipKind, ts::TsJs};

    #[test]
    fn a_call_whose_name_is_lost_keeps_the_names_it_may_stand_for() {
        for (body, found) in [
            ("(cart.save)()", &[".save"][..]),
            ("(save as any)()", &["save"]),
            ("save!()", &["save"]),
            ("(0, cart.save)(1)", &[".save"]),
            ("(a ? left : right)()", &["a", "left", "right"]),
            ("cart['save']()", &[".save"]),
            ("cart[key]()", &[]),
            ("make()()", &[]),
            ("(() => save())()", &[]),
            ("cart.save()", &[]),
            ("cart?.save()", &[]),
            ("make().save()", &[]),
        ] {
            let src = format!("function f() {{ {body}; }}");
            let facts = TsJs.parse("a.ts", src.as_bytes()).unwrap();
            let held = facts.skipped.0.get(&SkipKind::Callee);
            let held = held.cloned().unwrap_or_default();
            for (form, places) in &held {
                let name = form.trim_start_matches('.');
                assert!(places.iter().all(|&at| src[at..].starts_with(name)));
            }
            assert_eq!(Vec::from_iter(held.into_keys()), found, "{body}");
        }
    }
}
