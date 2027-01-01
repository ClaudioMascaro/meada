//! A Python, JavaScript or TypeScript call that leaves the repository names in the export each outside module it
//! may mean, and the line it begins on. A call that may stay inside, and a call of another language, names none.

use std::fs;
use std::path::Path;
use std::process::Command;

use meada::engine::Engine;
use serde_json::Value;

const TOOLS: &str = "def clean(rows):\n    return rows\n";

/// Every call of the export of a repository with these files, in the order of the source: where it begins, its
/// callee as written, and each of its outside modules with the name taken from it.
fn calls(case: &str, files: &[(&str, &str)]) -> Vec<String> {
    let repo = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("outside-module")
        .join(case);
    let _ = fs::remove_dir_all(&repo);
    for (path, text) in files {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let git = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status();
    assert!(git.unwrap().success());
    let export: Value =
        serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
    assert_eq!(export["format"], 1);
    let mut rows: Vec<_> = (export["calls"].as_array().unwrap().iter())
        .map(|call| {
            let path = call["span"]["path"].as_str().unwrap();
            let start = call["span"]["start"].as_u64().unwrap() as usize;
            let source = files.iter().find(|(p, _)| *p == path).unwrap().1;
            let callee = source[start..].split('(').next().unwrap();
            ((path, start), row(path, callee, call))
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, row)| row).collect()
}

fn row(path: &str, callee: &str, call: &Value) -> String {
    let line = call
        .get("line")
        .map_or(String::new(), |line| format!(":{line}"));
    let outside = call.get("external").map_or("none".to_string(), |external| {
        let names = external.as_array().unwrap().iter().map(|one| {
            assert_eq!(one.as_object().unwrap().len(), 2, "{one}");
            let text = |key: &str| one[key].as_str().unwrap().to_string();
            format!("{} {}", text("module"), text("name"))
        });
        format!("[{}]", names.collect::<Vec<_>>().join(", "))
    });
    format!("{path}{line} {callee} -> {outside}")
}

#[test]
fn a_python_call_names_its_outside_module_and_its_line() {
    let main = "import numpy as np
import a.b
from http.server import HTTPServer
from pkg.tools import clean


def greeting():
    return \"olá\"


def run(rows):
    clean(rows)
    a.b.go()
    HTTPServer((\"\", 0), None)
    return np.linalg.norm(
        np.array(rows),
    )
";
    let web =
        "import axios from 'axios';\nexport function load() {\n  return axios.get('/x');\n}\n";
    let files = [("main.py", main), ("pkg/tools.py", TOOLS), ("web.ts", web)];
    assert_eq!(
        calls("named", &files),
        [
            "main.py clean -> none",
            "main.py:13 a.b.go -> [a b.go]",
            "main.py:14 HTTPServer -> [http.server HTTPServer]",
            "main.py:15 np.linalg.norm -> [numpy linalg.norm]",
            "main.py:16 np.array -> [numpy array]",
            "web.ts:3 axios.get -> [axios default.get]",
        ]
    );
}

#[test]
fn a_call_names_every_module_that_may_give_its_name() {
    let twice = "try:
    import orjson as json
except ImportError:
    import json


def dump(row):
    try:
        import quick as engine
    except ImportError:
        import slow as engine
    engine.go(row)
    return json.dumps(row)
";
    let same = "try:
    import numpy
except ImportError:
    import numpy

numpy.array([1])
";
    let stars = "from early import *
from numpy import array
from late import *

array([1])
";
    let files = [("same.py", same), ("stars.py", stars), ("twice.py", twice)];
    assert_eq!(
        calls("several", &files),
        [
            "same.py:6 numpy.array -> [numpy array]",
            "stars.py:5 array -> [late array, numpy array]",
            "twice.py:12 engine.go -> [quick go, slow go]",
            "twice.py:13 json.dumps -> [json dumps, orjson dumps]",
        ]
    );
}

#[test]
fn a_call_that_may_stay_inside_names_no_module() {
    let hidden = "import numpy as np

try:
    import turbo
except ImportError:
    turbo = None

try:
    from pkg import tools as impl
except ImportError:
    import speedups as impl


def given(np):
    return np.array([1])


def run(rows):
    turbo.go(rows)
    impl.clean(rows)
    return np.array(rows)
";
    // Python looks first in the folder of the script it runs.
    let beside = "import redis
import requests
import yaml

requests.get('x')
yaml.safe_load('x')
redis.Redis()
";
    let files = [
        ("hidden.py", hidden),
        ("pkg/tools.py", TOOLS),
        ("svc/main.py", beside),
        ("svc/requests/api.py", "TIMEOUT = 1\n"),
        ("svc/yaml.py", "INDENT = 2\n"),
    ];
    assert_eq!(
        calls("inside", &files),
        [
            "hidden.py np.array -> none",
            "hidden.py turbo.go -> none",
            "hidden.py impl.clean -> none",
            "hidden.py:21 np.array -> [numpy array]",
            "svc/main.py requests.get -> none",
            "svc/main.py yaml.safe_load -> none",
            "svc/main.py:7 redis.Redis -> [redis Redis]",
        ]
    );
}

#[test]
fn a_call_of_another_package_of_the_repository_names_no_module() {
    let app = "[project]\nname = \"acme-app\"\nversion = \"1.0.0\"\ndependencies = [\"acme-core\", \"numpy\"]\n\n\
               [tool.uv.sources]\nacme-core = { workspace = true }\n";
    let main = "import acme_core\nimport numpy\n\nacme_core.go()\nnumpy.array([1])\n";
    let files = [
        (
            "pyproject.toml",
            "[tool.uv.workspace]\nmembers = [\"packages/*\"]\n",
        ),
        ("packages/app/pyproject.toml", app),
        ("packages/app/main.py", main),
        (
            "packages/core/pyproject.toml",
            "[project]\nname = \"acme-core\"\nversion = \"1.0.0\"\n",
        ),
        (
            "packages/core/src/acme_core/__init__.py",
            "def go():\n    pass\n",
        ),
    ];
    assert_eq!(
        calls("packages", &files),
        [
            "packages/app/main.py acme_core.go -> none",
            "packages/app/main.py:5 numpy.array -> [numpy array]",
        ]
    );
}
