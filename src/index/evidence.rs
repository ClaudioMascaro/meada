//! Project local stored inputs before workspace inheritance or linking.
use crate::{Result, lang, package};
use meada_core::export::DirectPin;
use meada_core::export::{PackageDeclaration, PackageEvidence, PackageLock, PackageManifest};
use rusqlite::Connection;
use std::collections::BTreeMap;

pub(crate) fn read(db: &Connection) -> Result<PackageEvidence> {
    let mut inputs = PackageEvidence::default();
    inputs.schema = 1;
    let mut ranges = BTreeMap::new();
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
    let mut pins = db.prepare("SELECT manifest,name,version FROM resolved WHERE lockfile=?1 ORDER BY manifest,name,version")?;
    let mut query = db.prepare("SELECT path,hash,size,state FROM lockfiles ORDER BY path")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let mut lock = PackageLock::default();
        lock.path = row.get(0)?;
        if row.get::<_, i64>(2)? <= package::lock::MAX_LOCK_BYTES as i64 {
            lock.blake3 = Some(row.get(1)?);
        }
        lock.state = row.get(3)?;
        if lock.state == "read" && lock.blake3.is_some() && package::importers::supports(&lock.path)
        {
            let mut rows = pins.query([&lock.path])?;
            while let Some(row) = rows.next()? {
                let key: (String, String) = (row.get(0)?, row.get(1)?);
                let version: String = row.get(2)?;
                if let Some(Some(range)) = ranges.get(&key)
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
    Ok(inputs)
}
