//! The outside modules of a call in the export, and the line it begins on, both as the index holds them.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use meada_core::export as written;

use super::CallSite;
use crate::Result;
use crate::contract::Role;

/// Puts on each call the outside modules the index holds for it, sorted, each once, and its line.
pub(super) fn read(db: &Connection, calls: &mut [CallSite]) -> Result<()> {
    let mut statement = db.prepare(
        "SELECT DISTINCT site, via, method, fragments FROM contracts WHERE role = ?1 \
         ORDER BY site, via, method",
    )?;
    let mut by_call: HashMap<String, (usize, Vec<written::External>)> = HashMap::new();
    let mut rows = statement.query([Role::External.name()])?;
    while let Some(row) = rows.next()? {
        let [line]: [String; 1] = serde_json::from_str(&row.get::<_, String>(3)?)?;
        let mut external = written::External::default();
        (external.module, external.name) = (row.get(1)?, row.get(2)?);
        let line = line.parse()?;
        let (_, modules) = by_call.entry(row.get(0)?).or_insert((line, Vec::new()));
        modules.push(external);
    }
    for call in calls {
        if let Some((line, external)) = by_call.remove(&call.id) {
            (call.line, call.external) = (Some(line), external);
        }
    }
    Ok(())
}

/// Clears the modules and the line of a call that the links keep inside the repository.
pub(crate) fn settle(export: &mut written::Export) {
    let here = format!("{}::", export.repository);
    let inside: HashSet<&str> = (export.imports.iter())
        .filter(|import| import.target.starts_with(&here))
        .map(|import| import.site.as_str())
        .collect();
    for call in export.calls.iter_mut().filter(|c| !c.external.is_empty()) {
        if call.target.is_some() || !call.candidates.is_empty() || inside.contains(call.id.as_str())
        {
            call.external.clear();
            call.line = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;
    use crate::contract::Level;
    use crate::engine::Engine;

    #[test]
    fn a_call_the_links_keep_inside_loses_its_modules() {
        let mut export = written::Export::default();
        export.repository = "example.com/acme/app".into();
        for id in ["target", "candidates", "here", "elsewhere"] {
            let mut call = CallSite::default();
            call.id = id.into();
            call.line = Some(2);
            call.external = vec![written::External::default()];
            export.calls.push(call);
        }
        export.calls[0].target = Some("example.com/acme/app::main.py::go".into());
        export.calls[1].candidates = vec!["example.com/acme/app::main.py::go".into()];
        for (site, repository) in [("here", "app"), ("elsewhere", "core")] {
            export.imports.push(written::Import::new(
                site.into(),
                "numpy".into(),
                "array".into(),
                Level::Exact,
                written::How::Package,
                format!("example.com/acme/{repository}::main.py::array"),
            ));
        }
        settle(&mut export);

        let kept: Vec<_> = (export.calls.iter())
            .map(|c| (c.id.as_str(), c.external.len(), c.line))
            .collect();
        assert_eq!(
            kept,
            [
                ("target", 0, None),
                ("candidates", 0, None),
                ("here", 0, None),
                ("elsewhere", 1, Some(2)),
            ]
        );
    }

    #[test]
    fn the_line_follows_the_indexed_file() {
        let root = std::env::temp_dir().join(format!("meada-external-line-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let git = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .status();
        assert!(git.unwrap().success());
        let line = |source: &str| {
            fs::write(root.join("main.py"), source).unwrap();
            let export = Engine::open(&root).unwrap().export().unwrap();
            written::parse(&export).unwrap().calls[0].line
        };

        let source = "import numpy\nnumpy.array()\n";
        let lines = [line(source), line(&format!("\n\n{source}"))];
        let _ = fs::remove_dir_all(&root);

        assert_eq!(lines, [Some(2), Some(4)]);
    }

    #[test]
    fn a_file_beside_the_caller_keeps_the_call_inside() {
        let root =
            std::env::temp_dir().join(format!("meada-external-beside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("svc")).unwrap();
        let main = "import redis\nimport requests\nrequests.get()\nredis.Redis()\n";
        fs::write(root.join("svc/main.py"), main).unwrap();
        fs::write(root.join("svc/requests.py"), "TIMEOUT = 1\n").unwrap();
        let git = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&root)
            .status();
        assert!(git.unwrap().success());

        let export = Engine::open(&root).unwrap().export().unwrap();
        let _ = fs::remove_dir_all(&root);

        let export = written::parse(&export).unwrap();
        let modules: Vec<_> = (export.calls.iter())
            .flat_map(|c| &c.external)
            .map(|external| external.module.as_str())
            .collect();
        assert_eq!(modules, ["redis"]);
    }
}
