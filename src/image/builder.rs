//! Resolve a declared build call using only the inputs written at its site.
use crate::config::BuilderTemplate;
use crate::document::events::Step;
use meada_core::manifest::{BuilderStep, builder_path};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) fn repo_path(text: &str) -> Option<String> {
    if text.is_empty() || text.starts_with('/') || text.contains(['*', '?', '[', '\\', ':', '$']) {
        return None;
    }
    let mut components = Vec::new();
    for segment in text.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                components.pop()?;
            }
            s => components.push(s),
        }
    }
    Some(if components.is_empty() {
        ".".into()
    } else {
        components.join("/")
    })
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn get<'a>(mut value: &'a Value, path: &[BuilderStep]) -> Option<&'a Value> {
    for step in path {
        value = match step {
            BuilderStep::Key(k) => value.get(k)?,
            BuilderStep::Index(i) => value.get(*i)?,
            _ => return None,
        };
    }
    Some(value)
}

fn inputs(value: Option<&Value>) -> BTreeMap<&str, Option<String>> {
    let mut result = BTreeMap::new();
    if let Some(map) = value.and_then(Value::as_object) {
        result.extend(map.iter().map(|(k, v)| (k.as_str(), scalar(v))));
    } else if let Some(list) = value.and_then(Value::as_array) {
        for item in list {
            if let Some(k) = item["name"].as_str() {
                result
                    .entry(k)
                    .and_modify(|v| *v = None)
                    .or_insert_with(|| scalar(&item["value"]));
            }
        }
    }
    result
}

fn render(
    template: &str,
    inputs: &BTreeMap<&str, Option<String>>,
    mask_literal: bool,
) -> Result<String, String> {
    let literal = |s: &str| {
        if mask_literal {
            s.replace('*', "literal")
        } else {
            s.to_owned()
        }
    };
    let mut text = String::new();
    let mut rest = template;
    while let Some((prefix, field)) = rest.split_once('{') {
        let (field, tail) = field.split_once('}').ok_or_else(|| field.to_string())?;
        let (name, default) = field
            .split_once('|')
            .map_or((field, None), |(n, d)| (n, Some(d)));
        text.push_str(&literal(prefix));
        match inputs.get(name) {
            Some(Some(value)) => text.push_str(value),
            None if let Some(default) = default => text.push_str(&literal(default)),
            _ => return Err(name.to_owned()),
        }
        rest = tail;
    }
    text.push_str(&literal(rest));
    Ok(text)
}

pub(super) struct Call {
    pub at: String,
    pub image: Result<String, String>,
    pub inferred: bool,
    pub context: Option<String>,
    pub dockerfile: Option<String>,
}

pub(super) fn calls(
    file: &str,
    docs: &[Value],
    templates: &[BuilderTemplate],
    room: usize,
) -> Vec<Call> {
    let mut result = Vec::new();
    let mut room = room;
    for t in templates {
        if t.files
            .as_deref()
            .is_some_and(|p| !super::dockerfile::file_matches(p, file))
        {
            continue;
        }
        let (Some(at), Some(callee), Some(input)) = (
            builder_path(&t.at, true),
            builder_path(&t.callee, false),
            builder_path(&t.inputs, false),
        ) else {
            continue;
        };
        for (i, doc) in docs.iter().enumerate() {
            let mut path = if docs.len() > 1 {
                vec![Step::Index(i)]
            } else {
                vec![]
            };
            walk(doc, &at, &mut path, &mut |value, path| {
                if room < 128 {
                    return false;
                }
                let Some(called) = get(value, &callee).and_then(Value::as_str) else {
                    return true;
                };
                let called = if t.calls.contains('@') {
                    called
                } else {
                    called.split_once('@').map_or(called, |(name, _)| name)
                };
                if called != t.calls
                    && !(t.calls.contains('*') && crate::iac::pattern::matches(&t.calls, called))
                {
                    return true;
                }
                let vars = inputs(get(value, &input));
                if t.skip.iter().any(|(k, vs)| {
                    vars.get(k.as_str())
                        .and_then(Option::as_ref)
                        .is_some_and(|v| vs.contains(v))
                }) {
                    return true;
                }
                let image = match render(&t.image, &vars, false) {
                    Ok(v) => match super::evaluated(&v) {
                        Some(n) => Ok(n),
                        None => return true,
                    },
                    Err(missing) => Err(missing),
                };
                let inferred = render(&t.image, &vars, true)
                    .ok()
                    .and_then(|s| super::evaluated(&s))
                    .is_some_and(|s| s.contains('*'));
                let path_field = |template: &str| repo_path(&render(template, &vars, false).ok()?);
                let context = path_field(t.context.as_deref().unwrap_or("."));
                let dockerfile = match t.dockerfile.as_deref() {
                    Some(t) => path_field(t),
                    None => context
                        .as_ref()
                        .and_then(|dir| repo_path(&format!("{dir}/Dockerfile"))),
                };
                let at = format!("{file}#{}", crate::config_values::key_path(path));
                let cost = 128
                    + at.len() * 2
                    + image.as_ref().map_or_else(String::len, String::len)
                    + context.as_ref().map_or(0, String::len)
                    + dockerfile.as_ref().map_or(0, String::len);
                if cost > room {
                    return false;
                }
                room -= cost;
                result.push(Call {
                    at,
                    image,
                    inferred,
                    context,
                    dockerfile,
                });
                true
            });
        }
    }
    result
}

fn walk(
    value: &Value,
    steps: &[BuilderStep],
    path: &mut Vec<Step>,
    visit: &mut impl FnMut(&Value, &[Step]) -> bool,
) -> bool {
    let Some((step, rest)) = steps.split_first() else {
        return visit(value, path);
    };
    let mut child = |value: &Value, key: Step| {
        path.push(key);
        let more = walk(value, rest, path, visit);
        path.pop();
        more
    };
    match step {
        BuilderStep::Key(k) => value.get(k).is_none_or(|v| child(v, Step::Key(k.clone()))),
        BuilderStep::Index(i) => value.get(*i).is_none_or(|v| child(v, Step::Index(*i))),
        BuilderStep::AnyKey => value
            .as_object()
            .is_none_or(|map| map.iter().all(|(k, v)| child(v, Step::Key(k.clone())))),
        BuilderStep::AnyIndex => value.as_array().is_none_or(|list| {
            list.iter()
                .enumerate()
                .all(|(i, v)| child(v, Step::Index(i)))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn build_inputs_preserve_provenance_and_do_not_escape_the_repo() {
        let params = serde_json::json!([
            {"name":"name","value":"app"},
            {"name":"replicas","value":2},
            {"name":"x","value":"1"},
            {"name":"x","value":"2"}
        ]);
        let vars = inputs(Some(&params));
        assert_eq!(
            render("*/{name}/{context|.}", &vars, false).unwrap(),
            "*/app/."
        );
        assert_eq!(render("*/{name}", &vars, true).unwrap(), "literal/app");
        assert_eq!(render("{x}", &vars, false), Err("x".into()));
        assert_eq!(render("{x|fallback}", &vars, false), Err("x".into()));
        assert_eq!(repo_path("./a//b/../c/").as_deref(), Some("a/c"));
        for invalid in ["../a", "/a", "a/*", "a/b?", "C:\\src", "a/../../b", "$root"] {
            assert!(repo_path(invalid).is_none());
        }
    }

    #[test]
    fn a_declared_call_keeps_its_own_ref_and_uses_its_inputs() {
        let t: BuilderTemplate = toml::from_str(
            r#"
            at = "jobs.*"
            calls = "acme/build"
            callee = "uses"
            inputs = "with"
            image = "*/{image}"
            context = "{dir|.}"
            dockerfile = "{dir|.}/{file|Dockerfile}"
            skip = { push = ["false"] }
        "#,
        )
        .unwrap();
        let doc = serde_json::json!({"jobs":{"yes":{"uses":"acme/build@v1","with":{"image":"acme/shop","dir":"apps/shop"}},"push":{"uses":"acme/build@v1","with":{"image":"acme/pushed","push":true}},"no":{"uses":"acme/build@v1","with":{"image":"acme/missing","push":false}},"missing":{"uses":"acme/build@v1","with":{}}}});
        let file = "ci/build.yml";
        let rows = calls(
            file,
            std::slice::from_ref(&doc),
            std::slice::from_ref(&t),
            usize::MAX,
        );
        assert_eq!(rows.len(), 3);
        assert!(
            rows.iter()
                .any(|r| r.image.as_deref() == Ok("*/acme/pushed"))
        );
        assert!(rows.iter().any(|r| r.image.as_deref() == Ok("*/acme/shop")
            && r.dockerfile.as_deref() == Some("apps/shop/Dockerfile")));
        assert!(
            rows.iter()
                .any(|r| r.image.as_ref().err().map(String::as_str) == Some("image"))
        );
        let mut pinned = t.clone();
        pinned.calls = "acme/build@v2".into();
        assert!(calls(file, std::slice::from_ref(&doc), &[pinned], usize::MAX).is_empty());
        let mut restricted = t;
        restricted.files = Some(".github/workflows/*".into());
        assert!(calls(file, &[doc], &[restricted], usize::MAX).is_empty());
    }

    #[test]
    fn a_wide_at_pattern_stays_within_the_storage_ceiling() {
        let t: BuilderTemplate = toml::from_str(
            r#"
            at = "tasks[*]"
            callee = "uses"
            calls = "builder"
            inputs = "args"
            image = "{image}"
        "#,
        )
        .unwrap();
        let doc = serde_json::json!({"tasks":vec![serde_json::json!({"uses":"builder","args":{"image":"acme/app"}});10_000]});
        let rows = calls("build.yaml", &[doc], &[t], 64 * 1024);
        assert!((1..10_000).contains(&rows.len()));
        assert!(rows.iter().all(|r| r.at.starts_with("build.yaml#tasks[")));
        assert_eq!(rows[0].context.as_deref(), Some("."));
        assert_eq!(rows[0].dockerfile.as_deref(), Some("Dockerfile"));
    }
}
