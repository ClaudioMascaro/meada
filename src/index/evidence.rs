//! Project local stored inputs before workspace inheritance or linking.
use crate::{Result, lang, package};
use meada_core::export::DirectPin;
use meada_core::export::{PackageDeclaration, PackageEvidence, PackageLock, PackageManifest};
use rusqlite::Connection;
use std::collections::BTreeMap;

pub(crate) fn read(db: &Connection, checkout: Option<&std::path::Path>) -> Result<PackageEvidence> {
    let mut inputs = PackageEvidence::default();
    inputs.schema = 1;
    let mut ranges = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut query = db.prepare("SELECT path,hash,size,summary FROM manifests ORDER BY path")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let path: String = row.get(0)?;
        let Some(ecosystem) = package::manifest_ecosystem(&path) else {
            continue;
        };
        let mut manifest = PackageManifest::default();
        manifest.path = path;
        manifest.ecosystem = ecosystem.into();
        // The index hashes only a prefix of an oversized file.
        if row.get::<_, i64>(2)? <= lang::MAX_BYTES as i64 {
            manifest.blake3 = Some(row.get(1)?);
            let summary: package::Summary = serde_json::from_str(row.get_ref(3)?.as_str()?)?;
            if ecosystem == "npm"
                && let Some(name) = summary.name
            {
                owners.insert(manifest.path.clone(), name);
            }
            for entry in summary.dependencies {
                let mut declaration = PackageDeclaration::default();
                declaration.field = entry.field;
                declaration.name = entry.name;
                // Never export a source URL, path or raw version expression here.
                declaration.qualified = entry.alias.is_some()
                    || entry.via.is_some()
                    || entry.inherits
                    || entry.template.is_some()
                    || declaration.name.contains('*')
                    || entry
                        .range
                        .as_deref()
                        .is_some_and(|r| r.contains([':', '/', '@', '$']));
                if ecosystem == "npm" && declaration.field != "peerDependencies" {
                    let range = entry.range.filter(|_| !declaration.qualified);
                    ranges
                        .entry((manifest.path.clone(), declaration.name.clone()))
                        .and_modify(|previous| *previous = None)
                        .or_insert(range);
                }
                manifest.declarations.push(declaration);
            }
            manifest.declarations.sort();
            manifest.declarations.dedup();
        }
        inputs.manifests.push(manifest);
    }
    let mut pins = db.prepare("SELECT manifest,name,version FROM resolved WHERE lockfile=?1 AND origin='npm' ORDER BY manifest,name,version")?;
    let mut query = db.prepare("SELECT path,hash,size,state FROM lockfiles ORDER BY path")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let mut lock = PackageLock::default();
        lock.path = row.get(0)?;
        if row.get::<_, i64>(2)? <= package::lock::MAX_LOCK_BYTES as i64 {
            lock.blake3 = Some(row.get(1)?);
        }
        lock.state = row.get(3)?;
        if lock.state == "fingerprinted"
            && lock.path.rsplit('/').next() == Some("bun.lock")
            && let Some(src) = checkout.and_then(|root| checked_bytes(root, &lock))
            && let Some(candidates) = package::importers::bun(&src)
        {
            lock.state = "read".into();
            let folder = lock.path.rsplit_once('/').map_or("", |(f, _)| f);
            for candidate in candidates {
                let Some(path) =
                    crate::repo::relative(folder, &format!("{}/package.json", candidate.dir))
                else {
                    continue;
                };
                if owners.get(&path) != Some(&candidate.owner) {
                    continue;
                }
                let key = (path, candidate.name);
                if ranges.get(&key).and_then(Option::as_ref) == Some(&candidate.range) {
                    let mut pin = DirectPin::default();
                    (pin.manifest, pin.name) = key;
                    pin.version = candidate.version;
                    lock.direct.push(pin);
                }
            }
            lock.direct
                .sort_by(|a, b| (&a.manifest, &a.name).cmp(&(&b.manifest, &b.name)));
        } else if lock.state == "read" && lock.blake3.is_some() {
            let checked = match lock.path.rsplit('/').next() {
                Some("yarn.lock") => checkout.and_then(|root| berry_pins(root, &lock)),
                _ => None,
            };
            if checked.is_none() && !package::importers::supports(&lock.path) {
                inputs.lockfiles.push(lock);
                continue;
            }
            let mut rows = pins.query([&lock.path])?;
            while let Some(row) = rows.next()? {
                let key: (String, String) = (row.get(0)?, row.get(1)?);
                let version: String = row.get(2)?;
                if checked
                    .as_ref()
                    .is_none_or(|pins| pins.get(&key) == Some(&version))
                    && let Some(Some(range)) = ranges.get(&key)
                    && package::importers::accepts(range, &version)
                {
                    let mut pin = DirectPin::default();
                    (pin.manifest, pin.name) = key;
                    pin.version = version;
                    lock.direct.push(pin);
                }
            }
        }
        inputs.lockfiles.push(lock);
    }
    inputs.imports = source_imports(db, &inputs.manifests)?;
    Ok(inputs)
}

/// Recheck only identical bytes on a local checkout. A read-only index
/// must never consult a working tree.
fn checked_bytes(root: &std::path::Path, lock: &PackageLock) -> Option<Vec<u8>> {
    let path = std::path::Path::new(&lock.path);
    let mut file = root.to_path_buf();
    for part in path.components() {
        let std::path::Component::Normal(name) = part else {
            return None;
        };
        file.push(name);
        if file.symlink_metadata().ok()?.is_symlink() {
            return None;
        }
    }
    let src = crate::repo::regular(&file, package::lock::MAX_LOCK_BYTES)?;
    if blake3::hash(&src).to_hex().as_str() != lock.blake3.as_deref()? {
        return None;
    }
    Some(src)
}

/// Stored Berry rows lose descriptor provenance.
fn berry_pins(
    root: &std::path::Path,
    lock: &PackageLock,
) -> Option<BTreeMap<(String, String), String>> {
    let path = std::path::Path::new(&lock.path);
    let src = checked_bytes(root, lock)?;
    let folder = path.parent()?.to_str()?;
    let mut checked = BTreeMap::new();
    for pin in package::importers::berry(&src)? {
        let manifest = crate::repo::relative(folder, &format!("{}/package.json", pin.dir))?;
        checked.insert((manifest, pin.name), pin.version);
    }
    Some(checked)
}

/// Match literal specifiers within the nearest indexed npm boundary, even when
/// that boundary has no usable declarations. Never resolve modules from disk.
fn source_imports(
    db: &Connection,
    manifests: &[PackageManifest],
) -> Result<Vec<meada_core::export::PackageImport>> {
    use meada_core::export::PackageImport;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    let mut owners = BTreeMap::new();
    for m in manifests.iter().filter(|m| m.ecosystem == "npm") {
        let names: BTreeSet<_> = m
            .declarations
            .iter()
            .filter(|d| !d.qualified)
            .map(|d| d.name.as_str())
            .collect();
        if let Some(dir) = Path::new(&m.path).parent() {
            owners.insert(dir, (&m.path, names));
        }
    }
    if owners.is_empty() {
        return Ok(Vec::new());
    }

    #[derive(serde::Deserialize)]
    struct Sources {
        imports: Vec<Binding>,
        #[serde(default)]
        loads: Vec<String>,
    }
    #[derive(serde::Deserialize)]
    struct Binding {
        source: String,
    }

    let mut found = BTreeSet::new();
    let mut query = db.prepare("SELECT path, facts FROM files")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let path = row.get_ref(0)?.as_str()?;
        if !path
            .rsplit_once('.')
            .is_some_and(|(_, ext)| lang::ts::EXTENSIONS.contains(&ext))
        {
            continue;
        }
        let Some((manifest, names)) = Path::new(path)
            .ancestors()
            .skip(1)
            .find_map(|dir| owners.get(dir))
        else {
            continue;
        };
        let sources: Sources = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
        for source in sources
            .imports
            .into_iter()
            .map(|binding| binding.source)
            .chain(sources.loads)
        {
            if let Some((name, _)) = package::npm::split(&source)
                && names.contains(name)
            {
                let mut item = PackageImport::default();
                item.manifest = (*manifest).clone();
                item.name = name.to_owned();
                item.path = path.to_owned();
                found.insert(item);
            }
        }
    }
    Ok(found.into_iter().collect())
}
