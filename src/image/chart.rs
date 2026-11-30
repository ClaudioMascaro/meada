//! Values shared by a chart and its environments.
use crate::{config_values, document::events::Step};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(super) fn scopes(chart: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    chart["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|dep| dep["alias"].as_str().or_else(|| dep["name"].as_str()))
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .map(str::to_owned)
        .collect()
}

pub(super) fn merged(base: Option<&Value>, over: &Value) -> Value {
    let Some(map) = over.as_object() else {
        return over.clone();
    };
    let mut out = base.and_then(Value::as_object).cloned().unwrap_or_default();
    for (key, val) in map {
        if val.is_null() {
            out.remove(key);
        } else {
            let v = merged(out.get(key), val);
            out.insert(key.clone(), v);
        }
    }
    Value::Object(out)
}

/// A declared key at the root and under each dependency; a returned path keeps its raw keys.
pub(super) fn at_key<'a>(
    doc: &'a Value,
    scopes: &[String],
    key: &str,
) -> Vec<(Vec<Step>, &'a Value)> {
    std::iter::once(None)
        .chain(scopes.iter().map(Some))
        .filter_map(|scope| {
            let mut path = Vec::new();
            let mut val = doc;
            if let Some(scope) = scope {
                val = val.get(scope)?;
                path.push(Step::Key(scope.clone()));
            }
            for key in key.split('.') {
                val = val.get(key)?;
                path.push(Step::Key(key.into()));
            }
            Some((path, val))
        })
        .collect()
}

fn scope_of<'a>(path: &'a [Step], scopes: &[String]) -> &'a str {
    match path.first() {
        Some(Step::Key(s)) if scopes.contains(s) => s,
        _ => "",
    }
}

pub(super) fn host_bytes(scope: &str, host: &str) -> usize {
    (scope.len() + host.len()) * 2 + 32
}

pub(super) fn hosts(
    doc: &Value,
    scopes: &[String],
    keys: &[String],
    mut room: usize,
) -> Option<Vec<(String, String)>> {
    let mut result = BTreeSet::new();
    for key in keys {
        for (path, val) in at_key(doc, scopes, key) {
            let parent = path[..path.len() - 1]
                .iter()
                .try_fold(doc, |v, step| match step {
                    Step::Key(k) => v.get(k),
                    _ => None,
                });
            if parent.is_some_and(|p| p["enabled"] == false) {
                continue;
            }
            for item in val.as_array().into_iter().flatten() {
                let Some(host) = item.as_str().or_else(|| item["host"].as_str()) else {
                    continue;
                };
                if !host.is_empty()
                    && !host.contains("{{")
                    && !host.contains('$')
                    && !host.chars().any(char::is_whitespace)
                {
                    let scope = scope_of(&path, scopes);
                    let pair = (scope.to_owned(), host.to_ascii_lowercase());
                    if !result.contains(&pair) {
                        room = room.checked_sub(host_bytes(scope, host))?;
                        result.insert(pair);
                    }
                }
            }
        }
    }
    Some(result.into_iter().collect())
}

pub(super) struct Found {
    pub image: String,
    pub key: String,
    pub scope: String,
    pub declared: Option<String>,
}

/// The scalar that names the image, and its key when it comes from a mapping.
fn image(val: &Value, global: Option<&str>) -> Option<(String, Option<&'static str>)> {
    let (repository, field) = if let Some(s) = val.as_str() {
        (s, None)
    } else {
        ["repository", "image", "name"]
            .into_iter()
            .find_map(|k| Some((val.get(k)?.as_str()?, Some(k))))?
    };
    if repository.is_empty() || repository.contains("{{") {
        return None;
    }
    let registry = global
        .filter(|_| field.is_some())
        .or_else(|| val.get("registry").and_then(Value::as_str))
        .unwrap_or("")
        .trim_end_matches('/');
    let named = if registry.is_empty() || repository.starts_with(&format!("{registry}/")) {
        repository.into()
    } else if registry.contains("{{") {
        format!("${{registry}}/{repository}")
    } else {
        format!("{registry}/{repository}")
    };
    Some((super::evaluated(&named)?, field))
}

pub(super) fn images(
    doc: &Value,
    scopes: &[String],
    declared: &[String],
    budget: usize,
) -> (Vec<Found>, bool) {
    let global = doc["global"]["imageRegistry"]
        .as_str()
        .filter(|s| !s.is_empty() && !s.contains("{{") && !s.contains('$'));
    let mut found = BTreeMap::new();
    let mut room = budget;
    let mut truncated = false;
    let mut add = |val: &Value, path: &mut Vec<Step>, declaration: Option<&str>| {
        let Some((image, field)) = image(val, global) else {
            return;
        };
        if let Some(k) = field {
            path.push(Step::Key(k.into()));
        }
        let key = config_values::key_path(path);
        let scope = scope_of(path, scopes);
        let cost =
            192 + key.len() * 2 + image.len() + scope.len() + declaration.map_or(0, str::len);
        if cost > room {
            truncated |= !found.contains_key(&key);
        } else if !found.contains_key(&key) {
            room -= cost;
            found.insert(
                key.clone(),
                Found {
                    key,
                    image,
                    scope: scope.into(),
                    declared: declaration.map(str::to_owned),
                },
            );
        }
        if field.is_some() {
            path.pop();
        }
    };
    for k in declared {
        for (mut path, val) in at_key(doc, scopes, k) {
            add(val, &mut path, Some(k));
        }
    }
    fn visit(
        val: &Value,
        path: &mut Vec<Step>,
        add: &mut impl FnMut(&Value, &mut Vec<Step>, Option<&str>),
    ) {
        match val {
            Value::Object(map) => {
                for (key, v) in map {
                    path.push(Step::Key(key.clone()));
                    if key == "image" || key.ends_with("Image") {
                        add(v, path, None);
                    }
                    visit(v, path, add);
                    path.pop();
                }
            }
            Value::Array(list) => {
                for (i, v) in list.iter().enumerate() {
                    path.push(Step::Index(i));
                    visit(v, path, add);
                    path.pop();
                }
            }
            _ => {}
        }
    }
    visit(doc, &mut Vec::new(), &mut add);
    (found.into_values().collect(), truncated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scopes_and_merge_follow_chart_rules() {
        assert_eq!(
            scopes(
                &json!({"dependencies":[{"name":"app","alias":"api"},{"name":"worker"},{"name":"app","alias":"api"}]})
            ),
            ["api", "worker"]
        );
        assert_eq!(
            merged(
                Some(&json!({"a":{"x":1,"y":2},"b":[1,2]})),
                &json!({"a":{"x":null},"b":[3]})
            ),
            json!({"a":{"y":2},"b":[3]})
        );
    }

    #[test]
    fn only_enabled_literal_hosts_are_read() {
        let val = json!({"api":{"ingress":{"hosts":[{"host":"A.example.com"},"b.example.com","",{"name":"other"},"{{h}}","${H}","$(H)",["x"]]}},"ingress":{"enabled":false,"hosts":["off.example.com"]}});
        let keys = vec!["ingress.hosts".into()];
        assert!(
            hosts(
                &val,
                &["api".into()],
                &keys,
                host_bytes("api", "a.example.com")
            )
            .is_none()
        );
        assert_eq!(
            hosts(&val, &["api".into()], &keys, usize::MAX).unwrap(),
            [
                ("api".into(), "a.example.com".into()),
                ("api".into(), "b.example.com".into())
            ]
        );
    }

    #[test]
    fn a_scalar_path_keeps_its_scope_and_registry_precedence() {
        let d = json!({"global":{"imageRegistry":"example.com"},"orders-api":{"image":{"image":"acme/web","registry":"other.example.com"}, "custom":"example.com/acme/c"}});
        let (list, _) = images(
            &d,
            &["orders-api".into()],
            &["image".into(), "custom".into()],
            usize::MAX,
        );
        assert_eq!(list.len(), 2);
        let row = list
            .iter()
            .find(|v| v.key.ends_with("image.image"))
            .unwrap();
        assert_eq!(
            (&*row.scope, &*row.image, row.declared.as_deref()),
            ("orders-api", "example.com/acme/web", Some("image"))
        );
        assert!(row.key.starts_with("[\"orders-api\"]"));
    }

    #[test]
    fn templates_and_empty_maps_give_nothing_and_variables_are_patterns() {
        let v = json!({"a":{"image":"{{ .Values.r }}"},"b":{"image":{"tag":"1"}},"c":{"image":"${REGISTRY}/acme/x"}});
        let (rows, _) = images(&v, &[], &[], usize::MAX);
        assert_eq!(rows.len(), 1);
        assert_eq!((&*rows[0].key, &*rows[0].image), ("c.image", "*/acme/x"));
    }

    #[test]
    fn a_dependency_name_and_custom_key_select_one_runner_each() {
        let v = json!({"app":{"image":{"repository":"acme/server"},"container":{"repository":"acme/extra"}}});
        let scopes = scopes(&json!({"dependencies":[{"name":"app"}]}));
        let (list, _) = images(
            &v,
            &scopes,
            &["container".into(), "image".into()],
            usize::MAX,
        );
        assert_eq!(list.len(), 2);
        assert!(
            list.iter()
                .all(|r| r.declared.is_some() && r.scope == "app")
        );
        assert_eq!(
            images(&v, &scopes, &["image".into()], usize::MAX).0.len(),
            1
        );
    }
}
