//! A JavaScript or TypeScript call that leaves the repository names in the export the outside module it may mean,
//! taken by `require` or by `import`, and the line it begins on. `default` is the module as a whole. A call on a
//! name that something else may hold, and a call that may stay inside, names none.

use std::cmp::Reverse;
use std::fs;
use std::path::Path;
use std::process::Command;

use meada::engine::Engine;
use serde_json::Value;

/// The export of a repository with these files.
fn export(case: &str, files: &[(&str, &str)]) -> Value {
    let repo = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("outside-module-js")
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
    export
}

/// Every call of the export, in the order of the source and the outer one first: its file, its line when it has
/// one, the first line of its text, and each of its outside modules with the name taken from it. A row with a
/// `kind` is a use that calls nothing: it names no module and is left out.
fn calls(export: &Value, files: &[(&str, &str)]) -> Vec<String> {
    let all = export["calls"].as_array().unwrap();
    let (uses, calls): (Vec<_>, Vec<_>) = all.iter().partition(|c| c.get("kind").is_some());
    for one in uses {
        let bare = one.get("external").is_none() && one.get("line").is_none();
        assert!(bare, "{one}");
    }
    let mut rows: Vec<_> = (calls.into_iter())
        .map(|call| {
            let path = call["span"]["path"].as_str().unwrap();
            let at = |key: &str| call["span"][key].as_u64().unwrap() as usize;
            let (start, end) = (at("start"), at("end"));
            let source = files.iter().find(|(p, _)| *p == path).unwrap().1;
            let text = source[start..end].lines().next().unwrap();
            ((path, start, Reverse(end)), row(path, text, call))
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, row)| row).collect()
}

fn row(path: &str, text: &str, call: &Value) -> String {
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
    format!("{path}{line} {text} -> {outside}")
}

#[test]
fn a_call_through_require_names_its_module_and_its_line() {
    let main = "const axios = require('axios');
const express = require('express');
const { z, pick: take } = require('zod');
const log = require('pino')();
const { EventEmitter } = require('node:events');
const Emitter = require('node:events').EventEmitter;
const old = require('axios').default;

const app = express();
app.get('/');
log.error('x');
axios();
axios.create();
old.post('/x');
take({});
new EventEmitter();
new Emitter();
express.Router().use(app);

function check() {
  return z
    .literal('a')
    .brand();
}
";
    let direct = "require('pino').final();\nrequire('node:fs/promises').readFile('x');\n";
    let typed = "const axios = require('axios');
async function load() {
  axios.get<string>('/a');
  return await axios.get<string>('/b');
}
";
    let files = [
        ("direct.cjs", direct),
        ("main.js", main),
        ("typed.ts", typed),
    ];
    assert_eq!(
        calls(&export("require", &files), &files),
        [
            "direct.cjs:1 require('pino').final() -> [pino final]",
            "direct.cjs require('pino') -> none",
            "direct.cjs:2 require('node:fs/promises').readFile('x') -> [node:fs/promises readFile]",
            "direct.cjs require('node:fs/promises') -> none",
            "main.js require('axios') -> none",
            "main.js require('express') -> none",
            "main.js require('zod') -> none",
            "main.js:4 require('pino')() -> [pino default]",
            "main.js require('pino') -> none",
            "main.js require('node:events') -> none",
            "main.js require('node:events') -> none",
            "main.js require('axios') -> none",
            "main.js:9 express() -> [express default]",
            "main.js app.get('/') -> none",
            "main.js log.error('x') -> none",
            "main.js:12 axios() -> [axios default]",
            "main.js:13 axios.create() -> [axios create]",
            "main.js:14 old.post('/x') -> [axios default.post]",
            "main.js:15 take({}) -> [zod pick]",
            "main.js:16 new EventEmitter() -> [node:events EventEmitter]",
            "main.js:17 new Emitter() -> [node:events EventEmitter]",
            "main.js express.Router().use(app) -> none",
            "main.js:18 express.Router() -> [express Router]",
            "main.js z -> none",
            "main.js:21 z -> [zod z.literal]",
            "typed.ts require('axios') -> none",
            "typed.ts:3 axios.get<string>('/a') -> [axios get]",
            "typed.ts:4 axios.get<string>('/b') -> [axios get]",
        ]
    );
}

#[test]
fn a_call_through_an_import_names_its_module_and_its_line() {
    let main = "import harbor, { pick as p } from 'harbor';
import * as ns from '@acme/harbor/deep';
import { join } from 'node:path';

harbor();
harbor.go();
p();
ns.go();
ns();
join('a');

export function given(harbor, { p }) {
  harbor.go();
  p();
}
";
    let view = "import { draw } from 'harbor';\nexport const View = () => <p>{draw()}</p>;\n";
    let files = [
        ("main.mjs", main),
        ("main.ts", main),
        ("view.jsx", view),
        ("view.tsx", view),
    ];
    let rows = |path: &str| {
        [
            ":5 harbor() -> [harbor default]",
            ":6 harbor.go() -> [harbor default.go]",
            ":7 p() -> [harbor pick]",
            ":8 ns.go() -> [@acme/harbor/deep go]",
            ":9 ns() -> [@acme/harbor/deep default]",
            ":10 join('a') -> [node:path join]",
            " harbor.go() -> none",
            " p() -> none",
        ]
        .map(|row| format!("{path}{row}"))
    };
    let mut expected = [rows("main.mjs"), rows("main.ts")].concat();
    expected.extend(["view.jsx", "view.tsx"].map(|p| format!("{p}:2 draw() -> [harbor draw]")));
    assert_eq!(calls(&export("import", &files), &files), expected);
}

#[test]
fn a_name_that_something_else_may_hold_names_no_module() {
    let hidden = "const axios = require('axios');

function given(axios) {
  axios.a();
}
function inner(ok) {
  if (ok) {
    const axios = ok;
    axios.b();
  }
  try {
    axios.c();
  } catch (axios) {
    axios.d();
  }
  return [ok].map((axios) => axios.e());
}
function late(ok) {
  if (ok) {
    const zod = require('zod');
    zod.f();
  }
  zod.g();
}
axios.h();
";
    let many = "var twice = require('one');
var twice = require('two');
let again = require('one');
again = null;
const { left = null, right, deep: { down }, ...rest } = require('one');
const path = './one';
const some = require(path);

twice.a();
again.b();
left.c();
right.d();
down.e();
rest.f();
some.g();
";
    // `require` is a name as any other once the file declares it.
    let made = "import { createRequire } from 'node:module';
const require = createRequire('/');
const one = require('one');
one.a();
";
    // What `import(..)` gives is a promise.
    let lazy = "const one = await import('one');
one.a();
(await import('one')).b();
import('one').then(one);
require('one').c();
";
    let files = [
        ("hidden.js", hidden),
        ("lazy.mjs", lazy),
        ("made.mjs", made),
        ("many.js", many),
    ];
    assert_eq!(
        calls(&export("hidden", &files), &files),
        [
            "hidden.js require('axios') -> none",
            "hidden.js axios.a() -> none",
            "hidden.js axios.b() -> none",
            "hidden.js:12 axios.c() -> [axios c]",
            "hidden.js axios.d() -> none",
            "hidden.js [ok].map((axios) => axios.e()) -> none",
            "hidden.js axios.e() -> none",
            "hidden.js require('zod') -> none",
            "hidden.js:21 zod.f() -> [zod f]",
            "hidden.js zod.g() -> none",
            "hidden.js:25 axios.h() -> [axios h]",
            "lazy.mjs import('one') -> none",
            "lazy.mjs one.a() -> none",
            "lazy.mjs (await import('one')).b() -> none",
            "lazy.mjs import('one') -> none",
            "lazy.mjs import('one').then(one) -> none",
            "lazy.mjs import('one') -> none",
            "lazy.mjs:5 require('one').c() -> [one c]",
            "lazy.mjs require('one') -> none",
            "made.mjs:2 createRequire('/') -> [node:module createRequire]",
            "made.mjs require('one') -> none",
            "made.mjs one.a() -> none",
            "many.js require('one') -> none",
            "many.js require('two') -> none",
            "many.js require('one') -> none",
            "many.js require('one') -> none",
            "many.js require(path) -> none",
            "many.js twice.a() -> none",
            "many.js again.b() -> none",
            "many.js left.c() -> none",
            "many.js:12 right.d() -> [one right.d]",
            "many.js down.e() -> none",
            "many.js rest.f() -> none",
            "many.js some.g() -> none",
        ]
    );
}

#[test]
fn a_call_that_may_stay_inside_names_no_module() {
    let main = "const near = require('./near');
const root = require('/opt/near');
const core = require('@acme/core');
const part = require('@acme/core/part');
const alias = require('lib/near');
const other = require('@acme/other');

near.a();
root.b();
core.c();
part.d();
alias.e();
other.f();
";
    let typed = "import * as near from './near';
import * as core from '@acme/core';
import * as alias from 'lib/near';
import * as made from 'virtual:made';
import * as other from '@acme/other';

near.a();
core.b();
alias.c();
made.d();
other.e();
";
    let paths = r#"{"compilerOptions": {"allowJs": true, "paths": {"lib/*": ["./*"]}}}"#;
    let files = [
        ("package.json", r#"{"workspaces": ["packages/*"]}"#),
        ("packages/app/main.js", main),
        ("packages/app/near.js", "exports.size = 1;\n"),
        (
            "packages/app/package.json",
            r#"{"name": "@acme/app", "dependencies": {"@acme/core": "*", "@acme/other": "^1"}}"#,
        ),
        ("packages/app/tsconfig.json", paths),
        ("packages/app/typed.ts", typed),
        ("packages/core/index.js", "exports.size = 1;\n"),
        ("packages/core/package.json", r#"{"name": "@acme/core"}"#),
    ];
    let export = export("inside", &files);
    assert_eq!(
        calls(&export, &files),
        [
            "packages/app/main.js require('./near') -> none",
            "packages/app/main.js require('/opt/near') -> none",
            "packages/app/main.js require('@acme/core') -> none",
            "packages/app/main.js require('@acme/core/part') -> none",
            "packages/app/main.js require('lib/near') -> none",
            "packages/app/main.js require('@acme/other') -> none",
            "packages/app/main.js near.a() -> none",
            "packages/app/main.js root.b() -> none",
            "packages/app/main.js core.c() -> none",
            "packages/app/main.js part.d() -> none",
            "packages/app/main.js alias.e() -> none",
            "packages/app/main.js:13 other.f() -> [@acme/other f]",
            "packages/app/typed.ts near.a() -> none",
            "packages/app/typed.ts core.b() -> none",
            "packages/app/typed.ts alias.c() -> none",
            "packages/app/typed.ts made.d() -> none",
            "packages/app/typed.ts:11 other.e() -> [@acme/other e]",
        ]
    );
    // A `require` links no call.
    for call in export["calls"].as_array().unwrap() {
        let used = call.get("kind").is_some();
        assert!(used || call["target"].is_null(), "{call}");
    }
}
