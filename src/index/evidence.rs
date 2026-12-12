//! Project local stored inputs before workspace inheritance or linking.
use crate::{Result, lang, package};
use meada_core::export::{PackageDeclaration, PackageEvidence, PackageLock, PackageManifest};
use rusqlite::Connection;

pub(crate) fn read(db: &Connection) -> Result<PackageEvidence> {
    let mut inputs = PackageEvidence::default();
    inputs.schema = 1;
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
                manifest.declarations.push(declaration);
            }
            manifest.declarations.sort();
            manifest.declarations.dedup();
        }
        inputs.manifests.push(manifest);
    }
    let mut query = db.prepare("SELECT path,hash,size,state FROM lockfiles ORDER BY path")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let mut lock = PackageLock::default();
        lock.path = row.get(0)?;
        if row.get::<_, i64>(2)? <= package::lock::MAX_LOCK_BYTES as i64 {
            lock.blake3 = Some(row.get(1)?);
        }
        lock.state = row.get(3)?;
        inputs.lockfiles.push(lock);
    }
    inputs.imports = source_imports(db, &inputs.manifests)?;
    Ok(inputs)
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
