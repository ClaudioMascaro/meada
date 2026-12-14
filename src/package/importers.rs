//! Direct registry resolutions for the optional package evidence export.
use super::{
    Ecosystem,
    lock::{MAX_LOCK_BYTES, Resolved, Unread},
    npm::Npm,
};
use crate::document::events::{self, Syntax};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn supports(path: &str) -> bool {
    matches!(
        path.rsplit('/').next(),
        Some("package-lock.json" | "npm-shrinkwrap.json" | "pnpm-lock.yaml")
    )
}

pub(crate) fn accepts(range: &str, version: &str) -> bool {
    Npm.flag(Some(range), Some(version)).is_none()
}

fn plain_name(name: &str) -> bool {
    let part = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    };
    name.len() <= super::MAX_NAME
        && match name.strip_prefix('@') {
            Some(scoped) => scoped
                .split_once('/')
                .is_some_and(|(scope, package)| part(scope) && part(package)),
            None => part(name),
        }
}

// ponytail: stop a hostile importer from multiplying ancestor lookups past a filesystem path.
const MAX_IMPORTER_BYTES: usize = 4096;

fn member(dir: &str) -> bool {
    dir.len() <= MAX_IMPORTER_BYTES
        && dir.split('/').all(|s| {
            !matches!(s, "" | "." | ".." | "node_modules")
                && !s.contains(['\\', ':'])
                && !s.chars().any(char::is_control)
        })
}

type Table = Map<String, Value>;

fn npm<'a>(packages: &'a Table, dir: &str, name: &str) -> Option<&'a str> {
    let mut folder = dir;
    loop {
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        if let Some(pin) = packages.get(&format!("{prefix}node_modules/{name}")) {
            // A nearer link, alias or unsupported source shadows any hoisted version.
            if pin.get("link").is_some() || pin.get("name").is_some_and(|v| v != name) {
                return None;
            }
            let version = pin.get("version")?.as_str()?;
            let leaf = name.rsplit('/').next()?;
            let tarball = format!("https://registry.npmjs.org/{name}/-/{leaf}-{version}.tgz");
            return (pin.get("resolved")?.as_str()? == tarball).then_some(version);
        }
        if folder.is_empty() {
            return None;
        }
        folder = folder.rsplit_once('/').map_or("", |(parent, _)| parent);
    }
}

fn pnpm<'a>(doc: &Value, name: &str, reference: &'a Value) -> Option<&'a str> {
    let locator = reference.get("version")?.as_str()?;
    let version = match locator.split_once('(') {
        None => locator,
        Some((version, peers)) if peers.ends_with(')') && peers.contains('@') => version,
        _ => return None,
    };
    if locator.contains("patch_hash=")
        || !doc
            .get("snapshots")?
            .get(format!("{name}@{locator}"))?
            .is_object()
    {
        return None;
    }
    let resolution = doc
        .get("packages")?
        .get(format!("{name}@{version}"))?
        .get("resolution")?;
    let integrity = resolution.get("integrity")?.as_str()?;
    (resolution.as_object()?.len() == 1 && !integrity.is_empty()).then_some(version)
}

pub(crate) fn read(path: &str, src: &[u8]) -> Result<Vec<Resolved>, Unread> {
    if src.len() > MAX_LOCK_BYTES {
        return Err(Unread::TooLarge);
    }
    let syntax = Syntax::of(path);
    let doc = events::unique(syntax, src).map_err(|_| Unread::Unparsable)?;
    let npm_lock = syntax == Syntax::Json;
    let importers = if npm_lock {
        if !matches!(doc["lockfileVersion"].as_u64(), Some(2 | 3))
            || !doc["packages"][""].is_object()
        {
            return Err(Unread::Format);
        }
        doc["packages"].as_object()
    } else {
        if doc["lockfileVersion"] != "9.0"
            || !doc["packages"].is_object()
            || !doc["snapshots"].is_object()
        {
            return Err(Unread::Format);
        }
        doc["importers"].as_object()
    }
    .ok_or(Unread::Format)?;
    let root = if npm_lock { "" } else { "." };
    let mut out = BTreeSet::new();
    for (key, importer) in importers {
        let dir = if key == root {
            "."
        } else if member(key) {
            key
        } else {
            continue;
        };
        let mut entries = BTreeMap::new();
        for field in ["dependencies", "devDependencies", "optionalDependencies"] {
            for (name, entry) in importer[field].as_object().into_iter().flatten() {
                entries
                    .entry(name)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(entry));
            }
        }
        for (name, entry) in entries {
            let Some(entry) = entry.filter(|_| plain_name(name)) else {
                continue;
            };
            let (range, version) = if npm_lock {
                (entry.as_str(), npm(importers, key, name))
            } else {
                (entry["specifier"].as_str(), pnpm(&doc, name, entry))
            };
            let (Some(range), Some(version)) = (range, version) else {
                continue;
            };
            if !accepts(range, version)
                || !nodejs_semver::Version::parse(version).is_ok_and(|v| v.to_string() == version)
            {
                continue;
            }
            out.insert(Resolved {
                dir: dir.into(),
                name: name.clone(),
                origin: "npm".into(),
                version: version.into(),
            });
        }
    }
    Ok(out.into_iter().collect())
}

/// The ordinary Berry graph also includes name-only fallbacks, redirects and
/// patches. Require an explicit workspace edge and its exact registry locator.
pub(crate) fn berry(src: &[u8]) -> Option<BTreeSet<Resolved>> {
    let doc = events::unique(Syntax::Yaml, src).ok()?;
    let top = doc.as_object()?;
    top.get("__metadata")?.as_object()?.get("version")?;
    let mut descriptors = BTreeMap::new();
    let mut workspaces = BTreeMap::new();
    for (group, entry) in top {
        if group == "__metadata" {
            continue;
        }
        let locator = entry.get("resolution")?.as_str()?;
        for key in group.split(", ") {
            if descriptors.insert(key, entry).is_some() {
                return None;
            }
        }
        if let Some((name, dir)) = locator.split_once("@workspace:")
            && plain_name(name)
            && (dir == "." || member(dir))
            && (!group.split(", ").any(|key| key == locator)
                || workspaces.insert(dir, entry).is_some())
        {
            return None;
        }
    }
    let mut pins = BTreeSet::new();
    for (dir, workspace) in workspaces {
        for (name, range) in workspace["dependencies"].as_object().into_iter().flatten() {
            let Some(range) = range.as_str().and_then(|s| s.strip_prefix("npm:")) else {
                continue;
            };
            let key = format!("{name}@npm:{range}");
            if plain_name(name)
                && let Some(entry) = descriptors.get(key.as_str())
                && let Some(version) = entry["version"].as_str()
                && entry["resolution"] == format!("{name}@npm:{version}")
                && nodejs_semver::Version::parse(version).is_ok_and(|v| v.to_string() == version)
                && accepts(range, version)
            {
                pins.insert(Resolved {
                    dir: dir.into(),
                    name: name.clone(),
                    origin: "npm".into(),
                    version: version.into(),
                });
            }
        }
    }
    Some(pins)
}

/// One named member from Bun's text lock. Only the optional export reads it.
pub(crate) struct BunPin {
    pub dir: String,
    pub owner: String,
    pub name: String,
    pub range: String,
    pub version: String,
}

/// Bun writes trailing commas. Remove only these, preserving quoted bytes
/// and leaving malformed input and duplicate keys for the strict JSON reader.
fn bun_json(src: &[u8]) -> Option<Value> {
    if src.len() > MAX_LOCK_BYTES {
        return None;
    }
    let mut bytes = src.to_vec();
    let mut quoted = false;
    let mut escaped = false;
    let mut previous = None;
    let mut before = None;
    for i in 0..bytes.len() {
        let c = bytes[i];
        if quoted {
            if !escaped && c == b'"' {
                quoted = false;
            }
            escaped = !escaped && c == b'\\';
        } else if c == b'"' {
            quoted = true;
        } else if matches!(c, b'}' | b']')
            && let Some(j) = previous
            && bytes[j] == b','
        {
            if before.is_none_or(|k: usize| matches!(bytes[k], b'{' | b'[' | b',' | b':')) {
                return None;
            }
            bytes[j] = b' ';
        }
        if !c.is_ascii_whitespace() {
            before = previous;
            previous = Some(i);
        }
    }
    events::unique(Syntax::Json, &bytes).ok()
}

fn bun_version<'a>(entry: &'a Value, name: &str) -> Option<&'a str> {
    let [locator, registry, meta, integrity] = entry.as_array()?.as_slice() else {
        return None;
    };
    let version = locator.as_str()?.strip_prefix(name)?.strip_prefix('@')?;
    let sum = integrity
        .as_str()?
        .strip_prefix("sha512-")?
        .strip_suffix("==")?;
    (registry == ""
        && meta.is_object()
        && sum.len() == 86
        && sum
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/".contains(&b))
        && version.len() <= super::MAX_NAME
        && nodejs_semver::Version::parse(version).is_ok_and(|v| v.to_string() == version))
    .then_some(version)
}

pub(crate) fn bun(src: &[u8]) -> Option<Vec<BunPin>> {
    let doc = bun_json(src)?;
    if doc["lockfileVersion"].as_u64() != Some(1)
        || doc.as_object()?.keys().any(|k| {
            !matches!(
                k.as_str(),
                "lockfileVersion" | "configVersion" | "packages" | "workspaces"
            )
        })
        || doc
            .get("configVersion")
            .is_some_and(|v| !matches!(v.as_u64(), Some(0 | 1)))
    {
        return None;
    }
    let workspaces = doc["workspaces"].as_object()?;
    let packages = doc["packages"].as_object()?;
    workspaces.get("")?.as_object()?;
    let mut names = BTreeSet::new();
    for workspace in workspaces.values() {
        if let Some(id) = workspace.get("name")
            && !names.insert(id.as_str()?)
        {
            return None;
        }
    }
    // ponytail: any nested locator for this name leaves ownership unresolved.
    // Index suffixes once, including a possible scoped name.
    let mut shadowed = BTreeSet::new();
    for key in packages.keys() {
        if let Some((prefix, leaf)) = key.rsplit_once('/') {
            if !plain_name(key) {
                shadowed.insert(leaf);
            }
            if let Some((_, scope)) = prefix.rsplit_once('/')
                && scope.starts_with('@')
            {
                shadowed.insert(&key[prefix.len() - scope.len()..]);
            }
        }
    }
    let mut pins = Vec::new();
    // Bound amplification from copying one long workspace path per dependency.
    let mut remaining = MAX_LOCK_BYTES;
    for (dir, item) in workspaces {
        if !member(dir) {
            continue;
        }
        let Some(owner) = item["name"].as_str().filter(|n| plain_name(n)) else {
            continue;
        };
        let Some([link]) = packages
            .get(owner)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        else {
            continue;
        };
        if link.as_str()? != format!("{owner}@workspace:{dir}") {
            continue;
        }
        let mut entries = BTreeMap::new();
        for field in ["dependencies", "devDependencies", "optionalDependencies"] {
            if let Some(table) = item.get(field) {
                for (name, spec) in table.as_object()? {
                    entries
                        .entry(name)
                        .and_modify(|e| *e = None)
                        .or_insert(spec.as_str());
                }
            }
        }
        for (name, range) in entries {
            let Some(range) = range else { continue };
            if !plain_name(name)
                || range.trim().is_empty()
                || shadowed.contains(name.as_str())
                || names.contains(name.as_str())
                || range.contains([':', '/', '@', '$'])
            {
                continue;
            }
            let Some(version) = packages.get(name).and_then(|r| bun_version(r, name)) else {
                continue;
            };
            if accepts(range, version) {
                remaining = remaining.checked_sub(
                    dir.len() + owner.len() + name.len() + range.len() + version.len(),
                )?;
                pins.push(BunPin {
                    dir: dir.clone(),
                    owner: owner.into(),
                    name: name.clone(),
                    range: range.into(),
                    version: version.into(),
                });
            }
        }
    }
    Some(pins)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bun_requires_a_unique_workspace_and_a_single_plain_registry_source() {
        let source = r#"{
            "lockfileVersion":1,
            "workspaces":{"":{},"apps/web":{"name":"web","devDependencies":{"@org/sample":"^1"}}},
            "packages":{"web":["web@workspace:apps/web"],
                        "@org/sample":["@org/sample@1.2.3","",{},"sha512-Gi/53OQysI30RQ+9AO6lCjhFhV9QdnnxPZlkjbS3noGNET6K7tZO8nNgnSEu8cULFhmysgjTb3JgDPac2nLfMA=="]}
        }"#;
        let pins = bun(source.as_bytes()).unwrap();
        let [pin] = pins.as_slice() else {
            panic!("expected one Bun workspace pin")
        };
        assert_eq!(
            (
                &*pin.dir,
                &*pin.owner,
                &*pin.name,
                &*pin.range,
                &*pin.version
            ),
            ("apps/web", "web", "@org/sample", "^1", "1.2.3")
        );
        for (config, supported) in [("0", true), ("1", true), ("2", false), ("null", false)] {
            let input = source.replacen('{', &format!(r#"{{"configVersion":{config},"#), 1);
            assert_eq!(
                bun(input.as_bytes()).is_some_and(|p| p.len() == 1),
                supported
            );
        }
        for changed in [
            source.replace("apps/web", "../web"),
            source.replace("web@workspace:apps/web", "web@workspace:apps/other"),
            source.replace("devDependencies", "peerDependencies"),
            source.replace(
                "\"devDependencies\"",
                r#""dependencies":{"@org/sample":"^1"},"devDependencies""#,
            ),
            source.replace("@org/sample@1", "alias@1"),
            source.replace("^1", "npm:other@1"),
            source.replace("^1", "^5"),
            source.replace("1.2.3", "v1.2.3"),
            source.replace("sha512-", "sha1-"),
            source.replace("\"\",{}", "\"https://registry.example/\",{}"),
            source.replace(
                "\"packages\":{",
                r#""packages":{"web/@org/sample":["other@1"],"#,
            ),
            source.replace(
                "\"workspaces\":{",
                r#""workspaces":{"other":{"name":"web"},"#,
            ),
            source.replace("\"packages\":{", r#""packages":{},"packages":{"#),
            source.replace("\"packages\":{", r#""overrides":{},"packages":{"#),
            source.replace("\"lockfileVersion\":1", "\"lockfileVersion\":2"),
        ] {
            assert!(
                bun(changed.as_bytes()).is_none_or(|pins| pins.is_empty()),
                "{changed}"
            );
        }
        assert!(bun(&vec![b' '; MAX_LOCK_BYTES + 1]).is_none());
        assert!(bun_json(br#"{"a":[,]}"#).is_none());
        assert_eq!(
            bun_json(br#"{"a":[",}",",]",],}"#).unwrap()["a"],
            serde_json::json!([",}", ",]"])
        );
    }

    #[test]
    fn npm_uses_the_nearest_entry_and_never_walks_through_a_link_or_alias() {
        let src = br#"{"lockfileVersion":2,"packages":{
          "":{},
          "apps/web":{"dependencies":{"@org/core":"^1","shadowed":"*","alias":"npm:real@1","url":"*","moved":"^2"}},
          "node_modules/@org/core":{"version":"1.0.0","resolved":"https://registry.npmjs.org/@org/core/-/core-1.0.0.tgz"},
          "node_modules/shadowed":{"version":"1.0.0","resolved":"https://registry.npmjs.org/shadowed/-/shadowed-1.0.0.tgz"},
          "apps/node_modules/shadowed":{"link":true,"resolved":"local"},
          "node_modules/alias":{"name":"real","version":"1.0.0","resolved":"https://registry.npmjs.org/real/-/real-1.0.0.tgz"},
          "node_modules/url":{"version":"1.0.0","resolved":"file:./a.tgz"},
          "node_modules/moved":{"version":"1.0.0","resolved":"https://registry.npmjs.org/moved/-/moved-1.0.0.tgz"},
          "../bad":{"dependencies":{"@org/core":"^1"}}
        }}"#;
        assert_eq!(
            read("npm-shrinkwrap.json", src).unwrap(),
            [Resolved {
                dir: "apps/web".into(),
                origin: "npm".into(),
                name: "@org/core".into(),
                version: "1.0.0".into()
            }]
        );
    }

    #[test]
    fn pnpm_requires_the_matching_snapshot_and_excludes_patches_and_links() {
        let src = br#"lockfileVersion: '9.0'
importers:
  apps/web:
    dependencies:
      sample: {specifier: '^1', version: '1.0.0(peer@2.0.0)'}
      patch: {specifier: '^1', version: '1.0.0(patch_hash=abc)'}
      other: {specifier: '^1', version: 1.0.0}
      local: {specifier: 'workspace:*', version: 'link:../../local'}
packages:
  sample@1.0.0: {resolution: {integrity: sha512-test}}
  patch@1.0.0: {resolution: {integrity: sha512-test}}
  other@1.0.0: {resolution: {integrity: sha512-test}}
snapshots:
  sample@1.0.0(peer@2.0.0): {}
  patch@1.0.0(patch_hash=abc): {}
"#;
        assert_eq!(
            read("pnpm-lock.yaml", src).unwrap(),
            [Resolved {
                dir: "apps/web".into(),
                origin: "npm".into(),
                name: "sample".into(),
                version: "1.0.0".into()
            }]
        );
    }

    #[test]
    fn ambiguous_documents_and_unknown_versions_have_no_pins() {
        for (file, src) in [
            (
                "package-lock.json",
                r#"{"lockfileVersion":3,"packages":{"":{},"":{}}}"#,
            ),
            (
                "pnpm-lock.yaml",
                "lockfileVersion: '9.0'\nimporters: {}\nimporters: {}",
            ),
            (
                "pnpm-lock.yaml",
                "lockfileVersion: '9.0'\n---\nimporters: {}",
            ),
        ] {
            assert_eq!(read(file, src.as_bytes()), Err(Unread::Unparsable));
        }
        assert_eq!(
            read(
                "package-lock.json",
                br#"{"lockfileVersion":1,"packages":{"":{}}}"#
            ),
            Err(Unread::Format)
        );
        assert_eq!(
            read("pnpm-lock.yaml", b"lockfileVersion: '6.0'"),
            Err(Unread::Format)
        );
    }
}
