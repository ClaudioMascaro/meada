//! Calls made through a trait, an interface or a base class: `through an interface:` on the method that
//! implements it, and the pairs in the export.

use std::fs;
use std::path::Path;

use meada::engine::{Direction, Engine, Start, with_every_row};

use crate::common::{assert_golden, commit_all, git};

const CARGO: (&str, &str) = (
    "Cargo.toml",
    "[package]\nname = \"shop\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
);
const SHAPE: &str = "pub trait Shape {\n    fn area(&self) -> u8;\n    fn name(&self) -> u8 {\n        0\n    }\n}\n\n\
    pub struct Circle;\n\nimpl Shape for Circle {\n    fn area(&self) -> u8 {\n        1\n    }\n    fn name(&self) -> u8 {\n        2\n    }\n}\n";
const USE: &str = "use crate::shape::{Circle, Shape};\n\npub fn sum(shape: &dyn Shape) -> u8 {\n    shape.area() + shape.name()\n}\n\n\
    pub fn own(circle: Circle) -> u8 {\n    circle.area()\n}\n";

fn repo(case: &str, files: &[(&str, &str)]) -> Engine {
    let repo = Path::new(env!("CARGO_TARGET_TMPDIR")).join(case);
    let _ = fs::remove_dir_all(&repo);
    for (path, text) in files {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    git(&repo, &["-c", "init.defaultBranch=main", "init", "-q"]);
    let origin = "https://example.com/acme/shop.git";
    git(&repo, &["remote", "add", "origin", origin]);
    Engine::open(&repo).unwrap()
}

/// The lines under `through an interface:`, each after the repository.
fn through(engine: &Engine, symbol: &str) -> Vec<String> {
    let answer = engine.context(symbol, Some(20_000)).unwrap();
    (answer
        .lines()
        .skip_while(|l| *l != "through an interface:")
        .skip(1))
    .map_while(|l| l.strip_prefix("example.com/acme/shop "))
    .map(str::to_string)
    .collect()
}

/// The pairs of the export, without the repository and the path.
fn pairs(engine: &Engine) -> Vec<(String, String)> {
    let export = engine.export().unwrap();
    let export: serde_json::Value = serde_json::from_str(&export).unwrap();
    let last = |id: &serde_json::Value| {
        id.as_str()
            .unwrap()
            .rsplit("::")
            .next()
            .unwrap()
            .to_string()
    };
    (export["implementations"].as_array().into_iter().flatten())
        .map(|p| (last(&p["member"]), last(&p["implementation"])))
        .collect()
}

fn pair(member: &str, implementation: &str) -> (String, String) {
    (member.to_string(), implementation.to_string())
}

#[test]
fn a_call_of_a_trait_is_shown_on_its_only_implementation() {
    let lib = ("src/lib.rs", "pub mod shape;\npub mod uses;\n");
    let files = [CARGO, lib, ("src/shape.rs", SHAPE), ("src/uses.rs", USE)];
    let engine = repo("implementations_one", &files);
    let answer = engine.context("Circle.Shape.area", None).unwrap();
    assert_golden("implementations.context-area.txt", &answer);
    assert_eq!(
        through(&engine, "Circle.Shape.area"),
        ["src/uses.rs:4 sum [inferred: through Shape.area, the only indexed implementation]"]
    );
    // `Shape.name` has a body, so the call may run it too.
    assert_eq!(
        through(&engine, "Circle.Shape.name"),
        ["src/uses.rs:4 sum [ambiguous: through Shape.name, 2 implementations]"]
    );
    assert!(through(&engine, "shape.rs::Shape.area").is_empty());
    let found = [
        pair("Shape.area", "Circle.Shape.area"),
        pair("Shape.name", "Circle.Shape.name"),
        pair("Shape.name", "Shape.name"),
    ];
    assert_eq!(pairs(&engine), found);
}

#[test]
fn an_implementation_in_another_file_or_for_an_outside_type_is_counted() {
    let lib = (
        "src/lib.rs",
        "pub mod shape;\npub mod uses;\npub mod more;\n",
    );
    let more = "use crate::shape::Shape;\n\npub struct Square;\n\nimpl Shape for Square {\n    fn area(&self) -> u8 {\n        4\n    }\n}\n\n\
                impl Shape for Vec<u8> {\n    fn area(&self) -> u8 {\n        5\n    }\n}\n\n\
                impl Shape for (u8, u8) {\n    fn area(&self) -> u8 {\n        7\n    }\n}\n\n\
                pub trait Other {\n    fn area(&self) -> u8;\n}\nimpl Other for Square {\n    fn area(&self) -> u8 {\n        6\n    }\n}\n\n\
                impl std::fmt::Display for Square {\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {\n        f.write_str(\"\")\n    }\n}\n";
    let files = [
        CARGO,
        lib,
        ("src/shape.rs", SHAPE),
        ("src/uses.rs", USE),
        ("src/more.rs", more),
    ];
    let engine = repo("implementations_many", &files);
    let row = "src/uses.rs:4 sum [ambiguous: through Shape.area, 4 implementations]";
    for symbol in [
        "Circle.Shape.area",
        "Square.Shape.area",
        "Vec.Shape.area",
        "(tuple_type).Shape.area",
    ] {
        assert_eq!(through(&engine, symbol), [row], "{symbol}");
    }
    assert!(through(&engine, "Square.Other.area").is_empty());
    assert!(pairs(&engine).contains(&pair("Other.area", "Square.Other.area")));
    assert!(pairs(&engine).iter().all(|(_, i)| !i.contains("Display")));
}

#[test]
fn java_and_kotlin_pair_by_name_and_parameter_types_and_never_a_private_or_static_method() {
    let java = "package shop;\n\npublic interface Store {\n    void save(String key);\n    void load(String key);\n}\n";
    let base = "package shop;\n\npublic class Base {\n    public Base() {}\n    static void make() {}\n    private void hide() {}\n    void open() {}\n}\n";
    let disk = "package shop;\n\npublic class Disk extends Base implements Store {\n    public Disk() {}\n    static void make() {}\n    private void hide() {}\n    void open() {}\n    \
                public void save(String key) {}\n    public void load(int key) {}\n}\n";
    let uses = "package shop;\n\npublic class Uses {\n    void run(Store store) {\n        store.save(\"a\");\n    }\n}\n";
    let kotlin = "package shop\n\ninterface Shape {\n    fun area(by: Int): Int\n}\n\nclass Circle : Shape {\n    override fun area(by: Int): Int = by\n    fun area(by: String): Int = 0\n}\n";
    let files = [
        ("src/main/java/shop/Store.java", java),
        ("src/main/java/shop/Base.java", base),
        ("src/main/java/shop/Disk.java", disk),
        ("src/main/java/shop/Uses.java", uses),
        ("src/main/kotlin/shop/Shape.kt", kotlin),
    ];
    let engine = repo("implementations_java", &files);
    let found = pairs(&engine);
    let of = |member: &str| -> Vec<&str> {
        let of = found.iter().filter(|(m, _)| m.starts_with(member));
        of.map(|(_, i)| i.as_str()).collect()
    };
    assert_eq!(of("shop.Store."), ["shop.Disk.save(String)"], "{found:?}");
    assert_eq!(
        of("shop.Base."),
        ["shop.Base.open()", "shop.Disk.open()"],
        "{found:?}"
    );
    assert_eq!(of("shop.Shape."), ["shop.Circle.area(Int)"], "{found:?}");
    assert_eq!(found.len(), 4, "{found:?}");
    assert_eq!(
        through(&engine, "shop.Disk.save(String)"),
        [
            "src/main/java/shop/Uses.java:5 shop.Uses.run(Store) [inferred: through shop.Store.save(String), the only indexed implementation]"
        ]
    );
}

/// `super.touch()` runs the method of the base class, whatever the class of the object.
#[test]
fn a_call_of_the_base_class_itself_reaches_no_implementation() {
    let java = "package shop;\n\npublic class Store {\n    public void touch() {}\n}\n\nclass Disk extends Store {\n    public void touch() {\n        super.touch();\n    }\n}\n\n\
                class Uses {\n    void run(Store base) {\n        base.touch();\n    }\n}\n";
    let engine = repo(
        "implementations_super",
        &[("src/main/java/shop/Store.java", java)],
    );
    assert_eq!(
        through(&engine, "shop.Disk.touch()"),
        [
            "src/main/java/shop/Store.java:15 shop.Uses.run(Store) [ambiguous: through shop.Store.touch(), 2 implementations]"
        ]
    );
    let kotlin = "package shop\n\nopen class Store {\n    open fun touch() {}\n}\n\nclass Disk : Store() {\n    override fun touch() {\n        super.touch()\n    }\n}\n";
    let engine = repo(
        "implementations_super_kotlin",
        &[("src/main/kotlin/shop/Store.kt", kotlin)],
    );
    assert!(through(&engine, "shop.Disk.touch()").is_empty());
    let csharp = "namespace Shop;\n\npublic class Store\n{\n    public virtual void Touch() { }\n}\n\npublic class Disk : Store\n{\n    public override void Touch() { base.Touch(); }\n}\n";
    let files = [
        (
            "Shop.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>\n",
        ),
        ("Store.cs", csharp),
    ];
    let engine = repo("implementations_super_csharp", &files);
    assert!(through(&engine, "Shop.Disk.Touch()").is_empty());
}

#[test]
fn csharp_pairs_a_class_method_only_with_override_and_an_interface_one_unless_it_is_given_another()
{
    let shapes = "namespace Shop;\n\npublic interface IShape\n{\n    int Area();\n    int Name();\n}\n\n\
        public class Base\n{\n    public virtual int Size() { return 0; }\n    public virtual int Kind() { return 0; }\n    public int Area() { return 0; }\n}\n\n\
        public class Circle : IShape\n{\n    public int Area() => 1;\n    int IShape.Name() { return 1; }\n    public int Name() { return 2; }\n}\n\n\
        public class Square : Base, IShape\n{\n    public override int Size() { return 3; }\n    public new int Kind() { return 3; }\n    public new int Area() { return 3; }\n    public int Name() { return 3; }\n}\n";
    let files = [
        (
            "Shop.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>\n",
        ),
        ("Shapes.cs", shapes),
    ];
    let engine = repo("implementations_csharp", &files);
    let found = [
        pair("Shop.Base.Size()", "Shop.Base.Size()"),
        pair("Shop.Base.Size()", "Shop.Square.Size()"),
        pair("Shop.IShape.Area()", "Shop.Circle.Area()"),
        pair("Shop.IShape.Name()", "Shop.Square.Name()"),
    ];
    assert_eq!(pairs(&engine), found);
}

#[test]
fn an_edit_in_a_third_file_changes_the_count_as_a_new_index_does() {
    let lib = (
        "src/lib.rs",
        "pub mod shape;\npub mod uses;\npub mod more;\n",
    );
    let more = "use crate::shape::Shape;\n\npub struct Square;\n\nimpl Shape for Square {\n    fn area(&self) -> u8 {\n        4\n    }\n}\n";
    let files = |more| {
        [
            CARGO,
            lib,
            ("src/shape.rs", SHAPE),
            ("src/uses.rs", USE),
            ("src/more.rs", more),
        ]
    };
    let engine = repo("implementations_edit", &files("pub struct Square;\n"));
    assert_eq!(pairs(&engine).len(), 3);
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("implementations_edit");
    for (step, text) in [more, "pub struct Square;\n", more].into_iter().enumerate() {
        fs::write(root.join("src/more.rs"), text).unwrap();
        let refreshed = Engine::open(&root).unwrap();
        let new = repo(&format!("implementations_edit_{step}"), &files(text));
        assert_eq!(
            refreshed.export().unwrap(),
            new.export().unwrap(),
            "step {step}"
        );
        assert_eq!(
            through(&refreshed, "Circle.Shape.area"),
            through(&new, "Circle.Shape.area")
        );
    }
    assert_eq!(pairs(&engine).len(), 4);
}

/// The rows of a trace, without the repository, and the same ones when every row of the index is read.
fn traced(engine: &Engine, start: Start, direction: Direction) -> Vec<String> {
    let ask = || engine.trace(start, direction, Some(20_000)).unwrap();
    let answer = ask();
    assert_eq!(answer, with_every_row(ask));
    (answer.lines().filter(|l| !l.starts_with("chain: ")))
        .map(|l| l.replace("example.com/acme/shop ", ""))
        .collect()
}

#[test]
fn a_trace_goes_through_a_trait_both_ways() {
    let lib = ("src/lib.rs", "pub mod shape;\npub mod uses;\n");
    let files = [CARGO, lib, ("src/shape.rs", SHAPE), ("src/uses.rs", USE)];
    let engine = repo("implementations_trace", &files);
    let up = Start::From("Circle.Shape.area");
    let answer = engine.trace(up, Direction::Up, None).unwrap();
    assert_golden("implementations.trace-up.txt", &answer);
    // The direct caller comes first, and the call through the trait says by which method.
    assert_eq!(
        traced(&engine, up, Direction::Up),
        [
            "src/shape.rs:11 Circle.Shape.area",
            "  src/uses.rs:8 own",
            "  src/uses.rs:4 sum [inferred: the only indexed implementation] (via Shape.area)",
        ]
    );
    let down = Start::From("src/uses.rs::sum");
    let answer = engine.trace(down, Direction::Down, None).unwrap();
    assert_golden("implementations.trace-down.txt", &answer);
    assert_eq!(
        traced(&engine, down, Direction::Down),
        [
            "src/uses.rs:3 sum",
            "  src/shape.rs:2 Shape.area",
            "    src/shape.rs:11 Circle.Shape.area [inferred: the only indexed implementation] (implements Shape.area)",
            "  src/shape.rs:3 Shape.name",
            "    src/shape.rs:14 Circle.Shape.name [ambiguous: 2 implementations] (implements Shape.name)",
        ]
    );
}

#[test]
fn a_trace_ends_on_interfaces_that_call_each_other_and_skips_a_call_of_the_base() {
    let java = "class Base {\n  void touch() {}\n}\nclass Leaf extends Base {\n  void touch() {\n    super.touch();\n  }\n}\n\
        class Use {\n  void run(Base base) {\n    base.touch();\n  }\n}\n\
        interface Ping {\n  void ping(Pong to);\n}\ninterface Pong {\n  void pong(Ping to);\n}\n\
        class One implements Ping {\n  public void ping(Pong to) {\n    to.pong(this);\n  }\n}\n\
        class Two implements Pong {\n  public void pong(Ping to) {\n    to.ping(this);\n  }\n}\n";
    let engine = repo("implementations_trace_java", &[("src/Base.java", java)]);
    let up = |symbol| traced(&engine, Start::From(symbol), Direction::Up);
    assert_eq!(
        up("Leaf.touch"),
        [
            "src/Base.java:5 Leaf.touch()",
            "  src/Base.java:11 Use.run(Base) [ambiguous: 2 implementations] (via Base.touch())",
        ]
    );
    assert_eq!(
        up("One.ping"),
        [
            "src/Base.java:21 One.ping(Pong)",
            "  src/Base.java:27 Two.pong(Ping) [inferred: the only indexed implementation] (via Ping.ping(Pong))",
            "    src/Base.java:22 One.ping(Pong) [inferred: the only indexed implementation] (via Pong.pong(Ping)) (cycle)",
        ]
    );
    let down = traced(&engine, Start::From("One.ping"), Direction::Down);
    assert_eq!(down.len(), 5, "{down:?}");
    assert!(
        down[4].ends_with("(implements Ping.ping(Pong)) (cycle)"),
        "{down:?}"
    );
}

#[test]
fn what_changed_is_followed_by_its_own_calls_alone() {
    let lib = ("src/lib.rs", "pub mod shape;\npub mod uses;\n");
    let files = [CARGO, lib, ("src/shape.rs", SHAPE), ("src/uses.rs", USE)];
    drop(repo("implementations_changed", &files));
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("implementations_changed");
    commit_all(&root, "before");
    fs::write(
        root.join("src/shape.rs"),
        SHAPE.replace("        1\n", "        9\n"),
    )
    .unwrap();
    let engine = Engine::open(&root).unwrap();
    let changed = traced(&engine, Start::Uncommitted, Direction::Up);
    assert!(changed.iter().any(|l| l.ends_with(" own")), "{changed:?}");
    assert!(!changed.iter().any(|l| l.contains("(via ")), "{changed:?}");
}
