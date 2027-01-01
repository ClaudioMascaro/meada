use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;

use super::{Ecosystem, Entry, Flag, MAX_BYTES, Provided, Providers, Summary, nearest, valid_name};
use crate::index::Export;
use crate::lang::Call;
use crate::lang::ts::EXTENSIONS;
use crate::resolve::Code;

mod backstage;

const FIELDS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

const WORKSPACE: &str = "workspace:";

const CONDITIONS: [&str; 4] = ["types", "import", "default", "require"];

// ponytail: real maps nest two or three levels; this bounds the walk over a hostile one.
const MAX_CONDITIONS: usize = 32;

// ponytail: a flat 256 (the crate's own limit for versions); a measured need lifts it.
pub const MAX_RANGE: usize = 256;

pub struct Npm;

impl Ecosystem for Npm {
    fn name(&self) -> &'static str {
        "npm"
    }

    fn is_manifest(&self, file_name: &str) -> bool {
        file_name == "package.json"
    }

    fn read(&self, _path: &str, src: &[u8]) -> Summary {
        if src.len() > MAX_BYTES {
            return Summary::default();
        }
        let Ok(Value::Object(root)) = serde_json::from_slice(src) else {
            return Summary::default();
        };
        let text = |v: Option<&Value>| match v {
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let mut dependencies = Vec::new();
        for field in FIELDS {
            let Some(Value::Object(table)) = root.get(field) else {
                continue;
            };
            for (name, range) in table {
                if valid_name(name) {
                    dependencies.push(Entry {
                        field: field.to_string(),
                        name: name.clone(),
                        range: text(Some(range)),
                        ..Entry::default()
                    });
                }
            }
        }
        dependencies.sort_by(|a, b| (&a.field, &a.name).cmp(&(&b.field, &b.name)));
        Summary {
            name: text(root.get("name")).filter(|n| valid_name(n)),
            version: text(root.get("version")),
            dependencies,
            exports: root.get("exports").filter(|v| !v.is_null()).cloned(),
            types: text(root.get("types")),
            module: text(root.get("module")),
            main: text(root.get("main")),
            ..Summary::default()
        }
    }

    fn sources(&self) -> &'static [&'static str] {
        &EXTENSIONS
    }

    fn names_package(&self, specifier: &str) -> bool {
        split(specifier).is_some()
    }

    fn external<'a>(
        &self,
        code: &Code<'a>,
        path: &'a str,
        index: usize,
        call: &'a Call,
        own: &HashSet<(&str, &str)>,
    ) -> Vec<(String, String)> {
        let outside = match code.files()[path].ts_requires.get(&index) {
            Some(required) => vec![required.clone()],
            None => (code
                .outside_modules(path, &call.scope, &call.callee)
                .into_iter())
            .map(|(module, name)| (module.to_string(), name))
            .collect(),
        };
        // ponytail: an alias of `tsconfig.json` to a file that is not indexed is still named.
        let inside = outside.iter().any(|(module, _)| {
            !self.names_package(module.strip_prefix("node:").unwrap_or(module))
                || split(module).is_some_and(|(name, _)| own.contains(&(self.name(), name)))
                || code.import_file(path, module).is_some()
        });
        if inside {
            return Vec::new();
        }
        (outside.into_iter())
            .map(|(module, name)| match name.is_empty() {
                true => (module, "default".to_string()),
                false => (module, name),
            })
            .collect()
    }

    fn carried<'a>(
        &self,
        code: &Code<'a>,
        path: &'a str,
        index: usize,
        call: &'a Call,
    ) -> Vec<(String, String)> {
        let added = backstage::added_plugin(code, path, index, call);
        let features = backstage::test_features(code, path, index, call);
        (added.into_iter().chain(features))
            .map(|s| (s, "default".to_string()))
            .collect()
    }

    fn entries<'e>(
        &self,
        exports: &'e [Export],
        _providers: &Providers,
        (n, from): (usize, &str),
        specifier: &str,
    ) -> Vec<(&'e Entry, String)> {
        let Some((name, subpath)) = split(specifier) else {
            return Vec::new();
        };
        let entry = (nearest(&exports[n].manifests, from, self))
            .and_then(|m| m.summary.dependencies.iter().find(|e| e.name == name));
        entry.map(|e| (e, subpath)).into_iter().collect()
    }

    fn flag(&self, range: Option<&str>, version: Option<&str>) -> Option<Flag> {
        let (Some(range), Some(version)) = (range, version) else {
            return Some(Flag::Unchecked);
        };
        let parsed = (range.len() <= MAX_RANGE && comparators(range))
            .then(|| nodejs_semver::Range::parse(range).ok())
            .flatten()
            .zip(nodejs_semver::Version::parse(version).ok());
        match parsed {
            None => Some(Flag::Unchecked),
            Some((range, version)) if range.satisfies(&version) => None,
            Some(_) => Some(Flag::Mismatch),
        }
    }

    fn reaches(
        &self,
        (_, range): (Option<&str>, Option<&str>),
        from: (&str, &Path),
        ((to, _), _): ((&str, &Path), &str),
    ) -> bool {
        from.0 == to || !range.is_some_and(|r| r.starts_with(WORKSPACE))
    }

    fn declares<'e>(
        &self,
        _exports: &'e [Export],
        _providers: &Providers,
        _at: &dyn Fn(usize) -> &'e Provided<'e>,
        _from: (usize, &str),
        _import: (&str, &str),
    ) -> bool {
        false
    }

    fn shapes(&self) -> bool {
        true
    }
}

pub(super) fn exported(exports: &Value, subpath: &str) -> Option<String> {
    let map = match exports {
        Value::Object(map) if map.keys().any(|k| k.starts_with('.')) => map,
        _ => return (subpath == ".").then(|| target(exports, None, 0))?,
    };
    if !map.keys().all(|k| k.starts_with('.')) {
        return None;
    }
    if let Some(value) = map.get(subpath) {
        return target(value, None, 0);
    }
    let (_, star, value) = (map.iter())
        .filter_map(|(key, value)| {
            let (prefix, suffix) = key.split_once('*')?;
            let star = subpath.strip_prefix(prefix)?.strip_suffix(suffix)?;
            (!suffix.contains('*') && !star.is_empty()).then_some((
                (prefix.len(), key.len()),
                star,
                value,
            ))
        })
        .max_by_key(|(rank, _, _)| *rank)?;
    target(value, Some(star), 0)
}

fn target(value: &Value, star: Option<&str>, depth: usize) -> Option<String> {
    match value {
        Value::String(t) if t.matches('*').nth(1).is_none() => {
            Some(star.map_or_else(|| t.clone(), |s| t.replace('*', s)))
        }
        Value::Object(conditions) if depth < MAX_CONDITIONS => {
            let taken = CONDITIONS.iter().find_map(|c| conditions.get(*c))?;
            target(taken, star, depth + 1)
        }
        _ => None,
    }
}

pub(crate) fn split(specifier: &str) -> Option<(&str, String)> {
    if specifier.starts_with(['.', '/']) {
        return None;
    }
    let segments = if specifier.starts_with('@') { 2 } else { 1 };
    let end = (specifier.match_indices('/').nth(segments - 1)).map_or(specifier.len(), |(i, _)| i);
    let (name, rest) = specifier.split_at(end);
    (valid_name(name) && (segments == 1 || name.contains('/'))).then(|| (name, format!(".{rest}")))
}

fn comparators(range: &str) -> bool {
    range.split("||").all(|set| {
        let mut tokens = set.split_whitespace().peekable();
        tokens.peek().is_some()
            && tokens.all(|t| {
                let body = t.trim_start_matches(['^', '~', '<', '>', '=', 'v']);
                t == "-"
                    || body.is_empty()
                    || ((body.starts_with(|c: char| c.is_ascii_digit())
                        || matches!(body, "x" | "X" | "*")
                        || body.starts_with(['x', 'X', '*']) && body[1..].starts_with('.'))
                        && body
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || ".+-*".contains(c)))
            })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::MAX_NAME;
    use super::*;
    use crate::lang::LanguagePack;
    use crate::lang::ts::TsJs;
    use crate::resolve::Resolver;

    /// The outside modules of each call of `main.js`, in the order of the source, in a repository that declares
    /// the package `@acme/core`.
    fn outside(main: &str) -> Vec<Vec<String>> {
        let facts = TsJs.parse("main.js", main.as_bytes()).unwrap();
        let files = BTreeMap::from([("main.js", &facts)]);
        let modules = TsJs.modules(&[], &BTreeMap::new()).unwrap();
        let resolver = Resolver::new(&files, modules, &TsJs);
        let code = Code::new(&resolver, &files, &TsJs);
        let own = HashSet::from([("npm", "@acme/core")]);
        let mut calls: Vec<_> = facts.calls.iter().enumerate().collect();
        calls.sort_by_key(|(_, call)| call.range.start);
        (calls.into_iter())
            .filter(|(_, call)| call.callee != "require")
            .map(|(index, call)| {
                (Npm.external(&code, "main.js", index, call, &own).iter())
                    .map(|(module, name)| format!("{module} {name}"))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_relative_path_and_a_package_of_the_repository_name_no_module() {
        let main = "const near = require('./x');\nconst core = require('@acme/core/part');\n\
                    near.go();\ncore.go();\n";
        assert_eq!(outside(main), [[""; 0], [""; 0]]);
    }

    #[test]
    fn a_module_of_node_and_a_scoped_subpath_are_named_as_written() {
        let main = "const fs = require('node:fs');\nimport part from '@scope/name/part';\n\
                    fs.readFile();\npart();\n";
        assert_eq!(
            outside(main),
            [["node:fs readFile"], ["@scope/name/part default"]]
        );
    }

    #[test]
    fn a_workspace_range_reaches_its_own_repository_only() {
        let (a, b) = (("a", Path::new("/w/a")), ("b", Path::new("/w/b")));
        let workspace = (None, Some("workspace:*"));
        assert!(!Npm.reaches(workspace, a, (b, "package.json")));
        assert!(Npm.reaches(workspace, b, (b, "package.json")));
        assert!(Npm.reaches((None, Some("^1")), a, (b, "package.json")));
    }

    #[test]
    fn npm_checks_its_ranges_and_crosses_shapes() {
        assert_eq!(Npm.flag(Some("^2"), Some("1.0.0")), Some(Flag::Mismatch));
        assert_eq!(Npm.flag(Some("^1"), Some("1.0.0")), None);
        assert_eq!(
            Npm.flag(Some("latest"), Some("1.0.0")),
            Some(Flag::Unchecked)
        );
        assert!(Npm.shapes());
    }

    fn entries(s: &Summary) -> Vec<(&str, &str, Option<&str>)> {
        (s.dependencies.iter())
            .map(|e| (e.field.as_str(), e.name.as_str(), e.range.as_deref()))
            .collect()
    }

    const MISMATCH: Option<Flag> = Some(Flag::Mismatch);
    const UNCHECKED: Option<Flag> = Some(Flag::Unchecked);

    #[test]
    fn a_manifest_reads_its_name_version_and_dependency_entries() {
        let src = br#"{"name": "@a/b", "version": "1.0.0",
            "devDependencies": {"z": "^1"}, "dependencies": {"y": "~2", "x": "*"}}"#;
        let s = Npm.read("package.json", src);
        assert_eq!(s.name.as_deref(), Some("@a/b"));
        assert_eq!(s.version.as_deref(), Some("1.0.0"));
        assert_eq!(
            entries(&s),
            [
                ("dependencies", "x", Some("*")),
                ("dependencies", "y", Some("~2")),
                ("devDependencies", "z", Some("^1")),
            ]
        );
    }

    #[test]
    fn a_field_of_another_type_counts_as_absent() {
        let s = Npm.read(
            "package.json",
            br#"{"name": 3, "version": ["1"], "dependencies": {"a": true, "b": null, "c": ""},
                "devDependencies": ["a"], "peerDependencies": "a"}"#,
        );
        assert_eq!((&s.name, &s.version), (&None, &None));
        assert_eq!(
            entries(&s),
            [
                ("dependencies", "a", None),
                ("dependencies", "b", None),
                ("dependencies", "c", None),
            ]
        );
    }

    #[test]
    fn a_name_that_breaks_the_rules_makes_no_provider() {
        let long = "a".repeat(MAX_NAME + 1);
        for name in [long.as_str(), "", "a b", "a\nb", "a\u{7}b", "a::b", "a\tb"] {
            let src = format!(r#"{{"name": {}}}"#, serde_json::to_string(name).unwrap());
            assert_eq!(
                Npm.read("package.json", src.as_bytes()).name,
                None,
                "{name:?}"
            );
        }
        let longest = "a".repeat(MAX_NAME);
        let src = format!(r#"{{"name": "{longest}"}}"#);
        assert_eq!(
            Npm.read("package.json", src.as_bytes()).name.as_deref(),
            Some(longest.as_str())
        );
    }

    #[test]
    fn a_dependency_with_an_invalid_name_is_left_out() {
        let s = Npm.read(
            "package.json",
            br#"{"dependencies": {"a b": "1", "ok": "1"}}"#,
        );
        assert_eq!(entries(&s), [("dependencies", "ok", Some("1"))]);
    }

    #[test]
    fn a_file_too_large_or_not_an_object_reads_as_empty() {
        let pad = " ".repeat(MAX_BYTES);
        let big = format!(r#"{{"name": "a"{pad}}}"#);
        assert_eq!(Npm.read("package.json", big.as_bytes()), Summary::default());
        for src in ["", "not json", "[1]", "\"a\"", "null"] {
            assert_eq!(
                Npm.read("package.json", src.as_bytes()),
                Summary::default(),
                "{src}"
            );
        }
        let at_limit = format!(r#"{{"name": "a"{}}}"#, " ".repeat(MAX_BYTES - 13));
        assert_eq!(at_limit.len(), MAX_BYTES);
        assert_eq!(
            Npm.read("package.json", at_limit.as_bytes())
                .name
                .as_deref(),
            Some("a")
        );
    }

    #[test]
    fn deeply_nested_input_reads_as_empty() {
        let n = 10_000;
        let src = format!(
            r#"{{"name": "a", "x": {}{}}}"#,
            "[".repeat(n),
            "]".repeat(n)
        );
        assert_eq!(Npm.read("package.json", src.as_bytes()), Summary::default());
    }

    #[test]
    fn npm_ranges_are_checked_against_the_local_version() {
        let table = [
            ("^1.0.0", "1.2.0", None),
            ("^1.0.0", "2.0.0", MISMATCH),
            ("^0.2.3", "0.2.9", None),
            ("^0.2.3", "0.3.0", MISMATCH),
            ("~1.1.0", "1.1.9", None),
            ("~1.1.0", "1.2.0", MISMATCH),
            ("1.x", "1.9.0", None),
            ("1.x", "2.0.0", MISMATCH),
            ("*", "7.0.0", None),
            ("1.2.0 - 1.4.0", "1.3.0", None),
            ("1.2.0 - 1.4.0", "1.5.0", MISMATCH),
            ("^1.0.0 || ^3.0.0", "3.1.0", None),
            ("^1.0.0 || ^3.0.0", "2.0.0", MISMATCH),
            (">=1.0.0 <2.0.0", "1.5.0", None),
            (">=1.0.0 <2.0.0", "2.0.0", MISMATCH),
            ("1.2.0", "1.2.0", None),
            ("1.2.0", "1.2.1", MISMATCH),
            ("^1.0.0", "1.2.0-beta.1", MISMATCH),
            ("^1.2.0-beta.0", "1.2.0-beta.1", None),
            ("^1.2.0-beta.0", "1.3.0-beta.1", MISMATCH),
        ];
        for (range, version, want) in table {
            assert_eq!(
                Npm.flag(Some(range), Some(version)),
                want,
                "{range} / {version}"
            );
        }
    }

    #[test]
    fn a_range_that_cannot_be_checked_is_unchecked() {
        let ranges = [
            "workspace:*",
            "workspace:^1.0.0",
            "file:../shared",
            "link:../shared",
            "npm:other@^1.0.0",
            "git+https://example.com/a.git",
            "github:user/repo",
            "user/repo",
            "https://example.com/a.tgz",
            "latest",
            "next",
            "foo 1.2.3",
            "xyz 1.2.3",
            "x-foo",
            "1.2.3 foo",
            "^1.0.0 || bar",
            "",
        ];
        for range in ranges {
            assert_eq!(Npm.flag(Some(range), Some("1.2.0")), UNCHECKED, "{range:?}");
        }
        assert_eq!(Npm.flag(None, Some("1.2.0")), UNCHECKED);
        assert_eq!(Npm.flag(Some("^1.0.0"), None), UNCHECKED);
        assert_eq!(Npm.flag(Some("^1.0.0"), Some("not-a-version")), UNCHECKED);
        let long = "^1.0.0 || ".repeat(MAX_RANGE);
        assert!(long.len() > MAX_RANGE);
        assert_eq!(Npm.flag(Some(&long), Some("1.2.0")), UNCHECKED);
    }

    #[test]
    fn the_exports_map_gives_each_subpath_its_target() {
        let map = serde_json::json!({
            ".": {"types": "./src/index.ts", "require": "./dist/index.cjs"},
            "./format": "./src/format.ts",
            "./conditions": {"node": "./node.ts", "import": "./import.ts", "default": "./d.ts"},
            "./nested": {"default": {"require": "./r.ts", "import": "./i.ts"}},
            "./required": {"require": "./required.ts"},
            "./none": {"node": "./node.ts"},
            "./utils/*": {"import": "./src/utils/*.ts"},
            "./utils/special/*": "./src/special/*.js",
            "./utils/blocked/*": null,
            "./blocked": null,
            "./typed": {"types": null, "default": "./typed.ts"},
            "./fallbacks": ["./a.ts", "./b.ts"],
            "./many/*/x/*": "./many.ts",
            "./two/*": "./src/*/*.ts",
        });
        let cases: [(&str, Option<&str>); 18] = [
            (".", Some("./src/index.ts")),
            ("./format", Some("./src/format.ts")),
            ("./conditions", Some("./import.ts")),
            ("./nested", Some("./i.ts")),
            ("./required", Some("./required.ts")),
            ("./none", None),
            ("./utils/slug", Some("./src/utils/slug.ts")),
            ("./utils/a/b", Some("./src/utils/a/b.ts")),
            ("./utils/special/x", Some("./src/special/x.js")),
            ("./utils/", None),
            ("./utils/blocked/x", None),
            ("./blocked", None),
            ("./typed", None),
            ("./fallbacks", None),
            ("./many/a/x/b", None),
            ("./two/x", None),
            ("./missing", None),
            ("./format/more", None),
        ];
        for (subpath, expected) in cases {
            assert_eq!(exported(&map, subpath).as_deref(), expected, "{subpath}");
        }
        let sugar = serde_json::json!("./main.ts");
        assert_eq!(exported(&sugar, ".").as_deref(), Some("./main.ts"));
        assert_eq!(exported(&sugar, "./x"), None);
        let conditions = serde_json::json!({"import": "./i.ts", "require": "./r.ts"});
        assert_eq!(exported(&conditions, ".").as_deref(), Some("./i.ts"));
        let mixed = serde_json::json!({".": "./a.ts", "import": "./b.ts"});
        assert_eq!(exported(&mixed, "."), None);
    }

    #[test]
    fn a_target_of_many_stars_is_not_expanded() {
        let stars = format!("./{}.ts", "*".repeat(1 << 20));
        let map = serde_json::json!({ "./h/*": stars, ".": stars });
        assert_eq!(exported(&map, &format!("./h/{}", "x".repeat(64))), None);
        assert_eq!(exported(&map, "."), None);
    }

    #[test]
    fn conditions_nested_past_the_limit_give_no_target() {
        let nest = |n: usize| {
            let mut v = serde_json::json!("./deep.ts");
            for _ in 0..n {
                v = serde_json::json!({ "default": v });
            }
            v
        };
        assert_eq!(
            exported(&nest(MAX_CONDITIONS), ".").as_deref(),
            Some("./deep.ts")
        );
        assert_eq!(exported(&nest(MAX_CONDITIONS + 1), "."), None);
    }

    #[test]
    fn a_specifier_splits_into_its_package_and_subpath() {
        assert_eq!(split("x"), Some(("x", ".".into())));
        assert_eq!(split("x/a/b"), Some(("x", "./a/b".into())));
        assert_eq!(split("@a/b"), Some(("@a/b", ".".into())));
        assert_eq!(split("@a/b/c"), Some(("@a/b", "./c".into())));
        for none in ["./x", "../x", "/x", "node:fs", "@a", "a b"] {
            assert_eq!(split(none), None, "{none}");
        }
    }

    #[test]
    fn npm_names_a_package_by_the_split_of_a_bare_specifier() {
        for named in ["x", "x/a/b", "@a/b", "@a/b/c"] {
            assert!(Npm.names_package(named), "{named}");
        }
        for none in ["./x", "/x", "node:fs", "@a"] {
            assert!(!Npm.names_package(none), "{none}");
        }
    }
}
