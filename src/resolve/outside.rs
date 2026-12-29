//! The modules from outside the repository that a call may mean through an import.

use super::Code;
use crate::lang::{Imported, Kind};

impl<'a> Code<'a> {
    /// Each module that `chain` may name in `scope`, with the name taken from it, sorted. Empty when the call may
    /// stay inside the repository.
    pub fn outside_modules(
        &self,
        path: &'a str,
        scope: &'a str,
        chain: &'a str,
    ) -> Vec<(&'a str, String)> {
        // A parameter, a local or a definition of the file hides the import.
        if self.imported(path, scope, chain).is_none() {
            return Vec::new();
        }
        let resolver = self.resolver;
        let (head, members) = chain
            .split_once('.')
            .map_or((chain, None), |(h, m)| (h, Some(m)));
        let named = &resolver.by_local[path];
        // Outward from the call, past the class bodies around it, as `lexical_as` reads a name.
        let binding =
            std::iter::successors(Some(scope), |s| (!s.is_empty()).then(|| crate::parent(s)))
                .enumerate()
                .filter(|&(depth, s)| {
                    depth == 0
                        || resolver.members_in_scope
                        || (resolver.defs[path].get(s)).is_none_or(|d| d.kind != Kind::Class)
                })
                .map(|(_, s)| (s, named.of(&crate::qualify(s, head))))
                .find(|(_, at)| !at.is_empty());
        let Some((bound_in, imports)) = binding else {
            return Vec::new();
        };
        let last = imports.iter().max();
        let stars = (named.stars.iter()).filter(|&at| bound_in.is_empty() && Some(at) > last);
        let facts = resolver.files[path];
        let mut found = Vec::new();
        for &at in imports.iter().chain(stars) {
            let import = &facts.imports[at];
            let name = match &import.name {
                Imported::All => chain.to_string(),
                Imported::Namespace => members.unwrap_or_default().to_string(),
                Imported::Name(name) | Imported::Member { name, .. } => dotted(name, members),
                Imported::Qualified | Imported::Path(_) | Imported::Glob { .. } => {
                    return Vec::new();
                }
            };
            // `import pkg.tools` or `from pkg import tools` may name a file of a folder that is no module itself.
            let whole = format!("{}.{name}", import.source);
            let mut prefixes =
                (whole.match_indices('.').map(|(end, _)| &whole[..end])).chain([whole.as_str()]);
            if prefixes.any(|prefix| resolver.module(path, prefix).is_some()) {
                return Vec::new();
            }
            found.push((import.source.as_str(), name));
        }
        found.sort();
        found.dedup();
        found
    }
}

fn dotted(name: &str, members: Option<&str>) -> String {
    members.map_or_else(|| name.to_string(), |members| format!("{name}.{members}"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::{Code, Resolver};
    use crate::lang::python::Python;
    use crate::lang::{Facts, LanguagePack};

    /// The outside modules of each call of `main.py`, in the order of the source.
    fn outside(main: &str) -> Vec<Vec<String>> {
        let go = "def go():\n    pass\n";
        let facts = [("main.py", main), ("local.py", go), ("pkg/tools.py", go)]
            .map(|(path, src)| (path, Python.parse(path, src.as_bytes()).unwrap()));
        let files: BTreeMap<&str, &Facts> = facts.iter().map(|(p, f)| (*p, f)).collect();
        let modules = Python.modules(&[], &BTreeMap::new()).unwrap();
        let resolver = Resolver::new(&files, modules, &Python);
        let code = Code::new(&resolver, &files, &Python);
        let mut calls: Vec<_> = files["main.py"].calls.iter().collect();
        calls.sort_by_key(|call| call.range.start);
        (calls.iter())
            .map(|call| {
                (code
                    .outside_modules("main.py", &call.scope, &call.callee)
                    .iter())
                .map(|(module, name)| format!("{module} {name}"))
                .collect()
            })
            .collect()
    }

    #[test]
    fn an_alias_and_a_from_import_are_spelled_from_their_module() {
        let main = "import numpy as np\nfrom os import path\n\nnp.array()\npath.join()\n";
        assert_eq!(outside(main), [["numpy array"], ["os path.join"]]);
    }

    #[test]
    fn every_import_of_a_name_in_the_binding_scope_counts_once() {
        let main = "import json\n\ndef f():\n    try:\n        import quick as json\n    \
                    except ImportError:\n        import slow as json\n    json.dumps()\n\ntry:\n    \
                    import numpy\nexcept ImportError:\n    import numpy\nnumpy.array()\n";
        assert_eq!(
            outside(main),
            [vec!["quick dumps", "slow dumps"], vec!["numpy array"]]
        );
    }

    #[test]
    fn a_star_counts_only_after_the_import() {
        let main = "from early import *\nfrom numpy import array\nfrom late import *\narray()\n";
        assert_eq!(outside(main), [["late array", "numpy array"]]);
    }

    #[test]
    fn a_dotted_import_of_a_file_of_the_repository_has_no_module() {
        let main = "import pkg.tools\npkg.tools.gone()\npkg.tools.LOG.info()\n";
        assert_eq!(outside(main), [[""; 0], [""; 0]]);
    }

    #[test]
    fn a_name_that_may_stay_inside_has_no_module() {
        let main = "import numpy as np\ntry:\n    import turbo\nexcept ImportError:\n    turbo = None\n\
                    try:\n    import local as impl\nexcept ImportError:\n    import speedups as impl\n\
                    def f(np):\n    np.array()\nturbo.go()\nimpl.go()\n";
        assert_eq!(outside(main), [[""; 0], [""; 0], [""; 0]]);
    }
}
