"""Records the facts of a `calls` key: which declaration a compiler gives each call of a pinned tree.

The TypeScript checker and `rust-analyzer` read a tree of others under the exceptions of
docs/agents/dogfood.md: a pinned install outside the tree, in a container with no network and no
credentials, the tree read-only. `rustc` judges Meada alone, which is this project's own code.
"""

import json
import os
import re
import shutil
import subprocess
from pathlib import Path

import calls
import rust_analyzer

HERE = Path(__file__).resolve().parent
# ponytail: the image is pinned by its digest and pulled before the tree is mounted. Change both pins, this
# one and package-lock.json, by hand.
NODE = "node:22-trixie-slim@sha256:45721e27b64d8e502e2f73c1662ecc4ec1e21da6c750402cbff7b508b4e42298"
PINS = {
    "axum": ("https://github.com/tokio-rs/axum", "ff653461168d8fd292bce78d9488d1e30cf9cfa0"),
    "meada": ("https://github.com/ClaudioMascaro/meada", "2c490f74ef2f853417fee40e7036abddd51279f4"),
    "nest": ("https://github.com/nestjs/nest", "6ce26bc66641c27d1a17d04d91b269e7feb2502a"),
    "spannercg": ("https://github.com/cloudspannerecosystem/spannercg", "b4f30132ff1c80596efc96154861bfd3c344b17d"),
}
# Directories the queries of `answers` are asked without: Meada's fixtures are code of no program.
LEAVE_OUT = {"meada": ["tests/fixtures"]}
# Methods many calls link to by name alone: the file, the type and the method.
METHODS = (
    ("src/alert/pcl.rs", "Parser", "or"), ("src/alert/regexp.rs", "Folds", "fold"),
    ("src/contract.rs", "Declared", "is_empty"), ("src/decisions.rs", "Evaluation", "lines"),
    ("src/document/mod.rs", "Summary", "count"), ("src/http/rust.rs", "Web", "kind"),
    ("src/lang/mod.rs", "MemberWrite", "bytes"), ("src/lang/mod.rs", "Use", "as_str"),
    ("src/lang/mod.rs", "Call", "keyword"), ("src/lang/rust/values.rs", "Reader", "sum"),
    ("src/package/pep440.rs", "Version", "starts_with"), ("src/resolve.rs", "Code", "files"),
    ("src/resolve.rs", "Code", "chain"), ("src/trace.rs", "Graph", "find"),
)
# Options one system adds to those of typescript.cjs. The tree's own tsconfig.json is not loaded, so where its
# packages find each other is written here.
TYPESCRIPT = {"nest": {"experimentalDecorators": True, "paths": {"@nestjs/*": ["/tree/packages/*"]}}}
MARK = b'#[deprecated(note = "ruler")] '


def typescript(tree, work, options):
    """The facts of every call the checker resolves in `tree`, which it only reads."""
    pin = work / "pin"
    pin.mkdir(parents=True)
    for name in ("package.json", "package-lock.json"):
        shutil.copy(HERE / name, pin / name)
    subprocess.run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"], cwd=pin, check=True,
                   stdout=subprocess.DEVNULL)
    subprocess.run(["docker", "pull", "-q", NODE], check=True, stdout=subprocess.DEVNULL)
    ran = subprocess.run([
        "docker", "run", "--rm", "--network", "none", "--read-only", "--cap-drop", "ALL",
        "--security-opt", "no-new-privileges", "--pids-limit", "200", "--memory", "2g",
        "--user", f"{os.getuid()}:{os.getgid()}",
        "-v", f"{pin / 'node_modules'}:/pin/node_modules:ro", "-v", f"{HERE / 'typescript.cjs'}:/typescript.cjs:ro",
        "-v", f"{tree}:/tree:ro", NODE, "node", "/typescript.cjs", "/pin/node_modules", "/tree",
        json.dumps(options),
    ], check=True, stdout=subprocess.PIPE)
    facts = json.loads(ran.stdout)
    pins = json.loads((pin / "package.json").read_text())["dependencies"]
    if facts["version"] != pins["typescript"]:
        raise RuntimeError(f"the checker is {facts['version']}, the pin is {pins['typescript']}")
    return {"analyzer": {"name": "typescript", "options": facts["options"], "packages": pins}, "judges": "files",
            "declarations": facts["declarations"], "files": facts["files"]}


def declared_at(text, type_, method):
    """Where `method` is declared in an inherent `impl` of `type_`: the start of the item and of its name."""
    found = []
    for block in re.finditer(rb"^( *)impl\b(?:<[^{]*?>)? *" + type_.encode() + rb"\b[^{]*\{", text, re.M):
        end = text.find(b"\n" + block[1] + b"}", block.end())
        for item in re.finditer(rb"^ *((?:pub(?:\([a-z ]+\))? )?fn )" + method.encode() + rb"\b",
                                text[block.end():end], re.M):
            if b" for " not in block[0]:
                found.append((block.end() + item.start(1), block.end() + item.end(1)))
    if len(found) != 1:
        raise RuntimeError(f"{type_}.{method} is declared {len(found)} times")
    return found[0]


def marked(text, starts):
    """`text` with the mark before each of `starts`, all on their own line, so no line moves."""
    for start in sorted(starts, reverse=True):
        text = text[:start] + MARK + text[start:]
    return text


def before_marks(at, starts):
    """The position in the file as it was of position `at` in the marked file."""
    for start in sorted(starts):
        if at >= start + len(MARK):
            at -= len(MARK)
    return at


def rustc(tree, work):
    """Every call of METHODS in Meada's own code. Each method gets `#[deprecated]`, and the compiler warns
    where one is used: in every target and feature, and in the arguments of a macro."""
    # ponytail: the compiler does not warn where a marked method calls itself, so a true recursive link
    # would read as unexpected. The pin has none.
    originals, starts, declarations = {}, {}, []
    for path, type_, method in METHODS:
        text = originals.setdefault(path, (tree / path).read_bytes())
        item, name = declared_at(text, type_, method)
        starts.setdefault(path, []).append(item)
        declarations.append([path, name, method])
    for path, at in starts.items():
        (tree / path).write_bytes(marked(originals[path], at))
    target = Path(os.environ.get("CARGO_TARGET_DIR") or work / "target")
    command = ["cargo", "check", "--locked", "--all-targets", "--all-features", "--message-format", "json"]
    ran = subprocess.run(command, cwd=tree, check=True, stdout=subprocess.PIPE,
                         env={**os.environ, "CARGO_TARGET_DIR": str(target)})
    files, sites = set(), set()
    for line in ran.stdout.splitlines():
        message = json.loads(line)
        if message.get("reason") == "compiler-artifact" and str(tree) in message["manifest_path"]:
            for made in message["filenames"]:
                listed = Path(re.sub(r"lib([^/]+)\.rmeta$", r"\1.d", made))
                if listed.suffix == ".d" and listed.is_file():
                    files |= {part for part in re.split(r"(?<!\\)\s+", listed.read_text()) if part.endswith(".rs")}
        found = message.get("message") if message.get("reason") == "compiler-message" else None
        if found and (found.get("code") or {}).get("code") == "deprecated" and found["message"].endswith(": ruler"):
            type_, method = re.search(r"`(?:.*::)?(\w+)(?:::<.*>|<.*>)?::(\w+)`", found["message"]).groups()
            number = next(at for at, item in enumerate(METHODS) if item[1:] == (type_, method))
            sites |= {(span["file_name"], span["byte_start"], number) for span in found["spans"] if span["is_primary"]}
    held = {path: [] for path in sorted(files) if (tree / path).is_file() and not path.startswith("/")}
    for path, start, number in sorted(sites):
        text = originals.get(path) or (tree / path).read_bytes()
        end = calls.call_end(text, before_marks(start, starts.get(path, [])))
        if end is not None:  # a method given as a value is used and not called
            held.setdefault(path, []).append([end, [number]])
    version = subprocess.run(["rustc", "--version"], cwd=tree, check=True, capture_output=True, text=True).stdout.strip()
    return {"analyzer": {"name": "rustc", "options": command[1:-2], "packages": {"rustc": version}},
            "judges": "declarations", "declarations": declarations,
            "files": {path: sorted(items) for path, items in held.items()}}


def record(system, work, fetch):
    """The key of `system` with no limits, from a fresh checkout of its pin under `work`."""
    url, commit = PINS[system]
    tree = work / "tree"
    fetch(system, tree, {system: ([], url, commit)})
    tree = tree.resolve()
    if system == "axum":
        facts = rust_analyzer.facts(tree, work)
    elif system == "meada":
        facts = rustc(tree, work)
    else:
        facts = typescript(tree, work, TYPESCRIPT.get(system, {}))
    return {"system": system, "url": url, "commit": commit, "recorded": commit, "limits": {}, **facts}
