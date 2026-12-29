//! TypeScript interfaces: their members and the functions of built objects are symbols, a call links to the
//! member by the type written on its receiver, and `context` joins the member to what implements it.

use std::fs;
use std::path::{Path, PathBuf};

use meada::engine::Engine;

use crate::common::{assert_golden, git};

const SHAPE: &str = "export interface Named {\n  name(): string;\n}\n\nexport interface Shape extends Named {\n  \
    area(by: number): number;\n  area(by: string): number;\n  readonly draw: (at: number) => void;\n  color: string;\n}\n";
const CIRCLE: &str = "import type { Shape } from './shape';\n\nexport class Circle implements Shape {\n  color = 'red';\n  \
    area() {\n    return 1;\n  }\n  draw() {}\n  name() {\n    return 'circle';\n  }\n}\n";
const USE: &str = "import type { Shape } from './shape';\n\nexport function total(shape: Shape, other?: Shape | undefined) {\n  \
    shape.draw(1);\n  shape.name();\n  return shape.area(1) + other!.area(2);\n}\n";

fn repo(case: &str, files: &[(&str, &str)]) -> PathBuf {
    let repo = Path::new(env!("CARGO_TARGET_TMPDIR")).join(case);
    let _ = fs::remove_dir_all(&repo);
    write(&repo, &[("package.json", "{\"name\": \"shop\"}\n")]);
    write(&repo, files);
    git(&repo, &["-c", "init.defaultBranch=main", "init", "-q"]);
    let origin = "https://example.com/acme/shop.git";
    git(&repo, &["remote", "add", "origin", origin]);
    repo
}

fn write(repo: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn shop(case: &str, files: &[(&str, &str)]) -> Engine {
    Engine::open(&repo(case, files)).unwrap()
}

/// The rows of `section` for `symbol`, each after the repository.
fn rows(engine: &Engine, symbol: &str, section: &str) -> Vec<String> {
    let answer = engine.context(symbol, Some(20_000)).unwrap();
    assert!(answer.contains("community:"), "{answer}");
    (answer.lines().skip_while(|l| *l != section).skip(1))
        .map_while(|l| l.strip_prefix("example.com/acme/shop "))
        .map(str::to_string)
        .collect()
}

fn export(engine: &Engine) -> serde_json::Value {
    serde_json::from_str(&engine.export().unwrap()).unwrap()
}

fn last(id: &serde_json::Value) -> String {
    id.as_str()
        .unwrap_or("")
        .rsplit("::")
        .next()
        .unwrap()
        .to_string()
}

fn symbols(engine: &Engine) -> Vec<String> {
    let export = export(engine);
    export["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| last(&s["id"]))
        .collect()
}

fn pairs(engine: &Engine) -> Vec<(String, String)> {
    (export(engine)["implementations"]
        .as_array()
        .into_iter()
        .flatten())
    .map(|p| (last(&p["member"]), last(&p["implementation"])))
    .collect()
}

fn pair(member: &str, implementation: &str) -> (String, String) {
    (member.to_string(), implementation.to_string())
}

#[test]
fn a_call_reaches_the_member_and_its_implementation_says_through_what() {
    let files = [
        ("src/shape.ts", SHAPE),
        ("src/circle.ts", CIRCLE),
        ("src/use.ts", USE),
    ];
    let engine = shop("interfaces_class", &files);
    let answer = engine.context("Shape.area", None).unwrap();
    assert_golden("interfaces.context-member.txt", &answer);
    assert_eq!(
        rows(&engine, "Shape.area", "callers:"),
        ["src/use.ts:6 total", "src/use.ts:6 total"]
    );
    assert_eq!(
        rows(&engine, "Shape.draw", "callers:"),
        ["src/use.ts:4 total"]
    );
    // The member of the interface that `Shape` extends.
    assert_eq!(
        rows(&engine, "Named.name", "callers:"),
        ["src/use.ts:5 total"]
    );
    let row = "src/use.ts:6 total [inferred: through Shape.area, the only indexed implementation]";
    assert_eq!(
        rows(&engine, "Circle.area", "through an interface:"),
        [row, row]
    );
    let found = [
        pair("Named.name", "Circle.name"),
        pair("Shape.area", "Circle.area"),
        pair("Shape.draw", "Circle.draw"),
    ];
    assert_eq!(pairs(&engine), found);
    // Overloads are one symbol, and a member that is no function is none.
    let found = symbols(&engine);
    assert_eq!(
        found.iter().filter(|s| *s == "Shape.area").count(),
        1,
        "{found:?}"
    );
    assert!(!found.iter().any(|s| s == "Shape.color"), "{found:?}");
}

#[test]
fn a_constant_and_a_built_object_implement_what_is_written_on_them() {
    let more = "import type { Shape, Named } from './shape';\n\nexport const flat: Named = { name: () => 'flat' };\n\n\
        export function build(size: number): Shape {\n  const near: Named = {\n    name() {\n      return help();\n    },\n  };\n  \
        function draw() {}\n  return {\n    color: near.name(),\n    area: () => help(),\n    draw,\n    name: () => 'built',\n  };\n}\n\n\
        function help() {\n  return size();\n}\nfunction size() {\n  return 1;\n}\n\n\
        export function loose() {\n  return { area: () => help() };\n}\n";
    let files = [
        ("src/shape.ts", SHAPE),
        ("src/build.ts", more),
        ("src/use.ts", USE),
    ];
    let engine = shop("interfaces_built", &files);
    let found = symbols(&engine);
    for name in [
        "flat.name",
        "build.name",
        "build.area",
        "build.draw",
        "Shape.area",
    ] {
        assert_eq!(
            found.iter().filter(|s| *s == name).count(),
            1,
            "{name}: {found:?}"
        );
    }
    assert!(!found.iter().any(|s| s.starts_with("loose.")), "{found:?}");
    // `build.name` is the first of the two, and the other object's function stays with `build`.
    let found = [
        pair("Named.name", "build.name"),
        pair("Named.name", "flat.name"),
        pair("Shape.area", "build.area"),
    ];
    assert_eq!(pairs(&engine), found);
    // What the function calls is its own, and no longer the builder's.
    assert_eq!(
        rows(&engine, "help", "callers:"),
        [
            "src/build.ts:8 build.name",
            "src/build.ts:14 build.area",
            "src/build.ts:28 loose"
        ]
    );
    let row = "src/use.ts:6 total [inferred: through Shape.area, the only indexed implementation]";
    assert_eq!(
        rows(&engine, "build.area", "through an interface:"),
        [row, row]
    );
}

#[test]
fn a_type_that_binds_to_no_one_interface_leaves_the_call_as_it_was() {
    let more = "import type { Outside } from 'outside';\nimport type { Shape } from './shape';\n\n\
        interface One {\n  area(): number;\n}\ninterface Two {\n  area(): number;\n}\ninterface Both extends One, Two {}\n\n\
        export function no(a: Outside, b: Shape | One, c: any, d: Both, e: Shape[]) {\n  \
        a.area();\n  b.area();\n  c.area();\n  d.area();\n  e.area();\n}\n";
    let files = [
        ("src/shape.ts", SHAPE),
        ("src/circle.ts", CIRCLE),
        ("src/no.ts", more),
    ];
    let engine = shop("interfaces_none", &files);
    for member in ["Shape.area", "One.area", "Two.area"] {
        assert!(rows(&engine, member, "callers:").is_empty(), "{member}");
    }
    let calls = export(&engine);
    let exact: Vec<_> = (calls["calls"].as_array().unwrap().iter())
        .filter(|c| {
            c["span"]["path"] == "src/no.ts" && c["level"] == "exact" && c.get("kind").is_none()
        })
        .collect();
    assert!(exact.is_empty(), "{exact:#?}");
}

#[test]
fn a_class_that_fits_without_saying_so_lists_the_call_as_possible_with_the_member() {
    let quiet =
        "export class Quiet {\n  area() {\n    return 1;\n  }\n}\n\nexport function area() {}\n";
    let files = [
        ("src/shape.ts", SHAPE),
        ("src/quiet.ts", quiet),
        ("src/use.ts", USE),
    ];
    let engine = shop("interfaces_quiet", &files);
    assert!(rows(&engine, "Quiet.area", "through an interface:").is_empty());
    assert_eq!(
        rows(&engine, "Quiet.area", "possible callers:"),
        [
            "src/use.ts:6 total (possible: shape.area, links to Shape.area)",
            "src/use.ts:6 total (possible: (non_null_expression).area, links to Shape.area)",
        ]
    );
    // A function is no method, and neither is the member itself.
    assert!(rows(&engine, "src/quiet.ts::area", "possible callers:").is_empty());
    assert!(rows(&engine, "Shape.area", "possible callers:").is_empty());
}

#[test]
fn a_member_whose_name_is_taken_has_a_name_of_its_own() {
    let both = "export interface Store {\n  save(): void;\n}\nexport const Store = {\n  save() {},\n};\n\
        export function run(store: Store) {\n  store.save();\n  Store.save();\n}\n";
    let engine = shop("interfaces_taken", &[("src/store.ts", both)]);
    let found = symbols(&engine);
    assert_eq!(
        found.iter().filter(|s| *s == "Store.save").count(),
        1,
        "{found:?}"
    );
    assert!(found.iter().any(|s| s == "Store#2.save"), "{found:?}");
    assert_eq!(
        rows(&engine, "Store#2.save", "callers:"),
        ["src/store.ts:8 run"]
    );
    assert_eq!(
        rows(&engine, "Store.save", "callers:"),
        ["src/store.ts:9 run"]
    );
}

#[test]
fn an_inherited_method_implements_and_a_static_one_does_not() {
    let more = "import type { Named, Shape } from './shape';\n\nclass Base {\n  name() {\n    return 'base';\n  }\n}\n\n\
        export class Square extends Base implements Named {}\n\nexport class Loud extends Square {\n  name() {\n    return 'loud';\n  }\n}\n\n\
        export abstract class Flat implements Shape {\n  static area() {}\n  abstract draw(): void;\n}\n";
    let files = [("src/shape.ts", SHAPE), ("src/square.ts", more)];
    let engine = shop("interfaces_inherited", &files);
    let found = [
        pair("Named.name", "Base.name"),
        pair("Named.name", "Loud.name"),
    ];
    assert_eq!(pairs(&engine), found);
}

#[test]
fn every_edit_gives_what_a_new_index_does() {
    let base = [
        ("src/shape.ts", SHAPE),
        ("src/circle.ts", CIRCLE),
        ("src/use.ts", USE),
    ];
    let root = repo("interfaces_edit", &base);
    let mut now: Vec<(&str, String)> = base.iter().map(|(p, t)| (*p, t.to_string())).collect();
    let steps: [(usize, &str, &str); 8] = [
        (0, "area(by: string)", "size(by: string)"),
        (0, "  area(by: number): number;\n", ""),
        (
            0,
            "export interface Shape extends Named {\n",
            "export interface Shape extends Named {\n  area(by: number): number;\n",
        ),
        (1, " implements Shape", ""),
        (
            1,
            "export class Circle",
            "export class Circle implements Shape",
        ),
        (2, "shape: Shape, ", "shape: any, "),
        (2, "shape: any, ", "shape: Shape, "),
        (0, "extends Named ", ""),
    ];
    Engine::open(&root).unwrap();
    for (step, (file, old, new)) in steps.into_iter().enumerate() {
        assert!(now[file].1.contains(old), "step {step}");
        now[file].1 = now[file].1.replace(old, new);
        write(&root, &[(now[file].0, &now[file].1)]);
        let files: Vec<(&str, &str)> = now.iter().map(|(p, t)| (*p, t.as_str())).collect();
        let fresh = shop(&format!("interfaces_edit_{step}"), &files);
        let refreshed = Engine::open(&root).unwrap();
        assert_eq!(
            refreshed.export().unwrap(),
            fresh.export().unwrap(),
            "step {step}"
        );
        for symbol in ["Circle.area", "Circle.name"] {
            let (a, b) = (refreshed.context(symbol, None), fresh.context(symbol, None));
            assert_eq!(a.unwrap(), b.unwrap(), "step {step}: {symbol}");
        }
    }
}

#[test]
fn a_type_written_on_a_variable_a_getter_a_field_or_a_property_names_the_interface() {
    let more = "import type { Named, Shape } from './shape';\n\ninterface Room {\n  readonly shape: Shape;\n}\n\n\
        abstract class Base {\n  constructor(protected readonly held: Shape) {}\n}\n\n\
        class Desk extends Base {\n  private own?: Named;\n  get first(): Named {\n    return this.own!;\n  }\n  \
        run(room: Room, list: ReadonlyArray<Shape>) {\n    this.held.area(1);\n    this.first.name();\n    this.own?.name();\n    \
        room.shape.draw(1);\n    list.name();\n  }\n}\n\n\
        let app: Shape;\nexport function boot() {\n  app = made();\n  app.area(2);\n}\n\
        export function hidden(app: any) {\n  app.area(3);\n}\n";
    let engine = shop(
        "interfaces_written",
        &[("src/shape.ts", SHAPE), ("src/desk.ts", more)],
    );
    assert_eq!(
        rows(&engine, "Shape.area", "callers:"),
        ["src/desk.ts:17 Desk.run", "src/desk.ts:28 boot"]
    );
    assert_eq!(
        rows(&engine, "Named.name", "callers:"),
        ["src/desk.ts:18 Desk.run", "src/desk.ts:19 Desk.run"]
    );
    assert_eq!(
        rows(&engine, "Shape.draw", "callers:"),
        ["src/desk.ts:20 Desk.run"]
    );
}

/// The target of each bare call of `src/use.ts` and its level, by its caller.
fn bare_targets(engine: &Engine) -> Vec<String> {
    let export: serde_json::Value = serde_json::from_str(&engine.export().unwrap()).unwrap();
    let last = |id: &serde_json::Value| {
        let id = id.as_str().unwrap_or("-");
        id.split_once("::src/")
            .map_or(id, |(_, rest)| rest)
            .to_string()
    };
    (export["calls"].as_array().unwrap().iter())
        .filter(|c| c.get("kind").is_none() && c["span"]["path"] == "src/use.ts")
        .map(|c| {
            let level = c["level"].as_str().unwrap_or("unresolved");
            format!("{} -> {} {level}", last(&c["caller"]), last(&c["target"]))
        })
        .collect()
}

#[test]
fn a_call_in_a_property_never_reaches_the_property_by_its_name() {
    let red = "export function login(user: string) {\n  return user;\n}\nexport function data() {\n  return 1;\n}\n";
    let uses = "import { login, data } from './red';\n\n\
        interface Props {\n  login(user: string): string;\n  data(): number;\n}\n\n\
        export const built = (dispatch: any): Props => ({\n  login: (user) => login(user),\n  data() {\n    return data();\n  },\n});\n\n\
        export const table = { login: (user: string) => login(user), data() { return data(); } };\n\n\
        export const typed: Props = { login: (user) => login(user), data() { return data(); } };\n\n\
        export function local(): Props {\n  const api: Props = { login: (user) => login(user), data: () => data() };\n  return api;\n}\n";
    let files = [("src/red.ts", red), ("src/use.ts", uses)];
    let engine = shop("interfaces_property_names", &files);
    let owners = ["built", "local", "table", "typed"];
    let expected: Vec<String> = (owners.iter())
        .flat_map(|o| ["data", "login"].map(|m| format!("use.ts::{o}.{m} -> red.ts::{m} exact")))
        .collect();
    assert_eq!(bare_targets(&engine), expected);
}

#[test]
fn a_function_or_a_variable_of_the_name_is_what_a_property_calls() {
    let uses = "interface Props {\n  login(): number;\n}\n\n\
        export function before(): Props {\n  function login() {\n    return 1;\n  }\n  return { login: () => login() };\n}\n\n\
        export function after(): Props {\n  return { login: () => login() };\n  function login() {\n    return 1;\n  }\n}\n\n\
        export function given(login: () => number): Props {\n  return { login: () => login() };\n}\n\n\
        export function kept(): Props {\n  const login = () => 2;\n  return { login: () => login() };\n}\n\n\
        function login() {\n  return 3;\n}\n";
    let engine = shop("interfaces_property_bindings", &[("src/use.ts", uses)]);
    // A call of a parameter goes by its name, as in any function.
    let expected = [
        "use.ts::after -> use.ts::after.login exact",
        "use.ts::before -> use.ts::before.login exact",
        "use.ts::given.login -> use.ts::login inferred",
        "use.ts::kept -> use.ts::kept.login exact",
    ];
    assert_eq!(bare_targets(&engine), expected);
}
