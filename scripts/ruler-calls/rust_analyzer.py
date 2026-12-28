"""Which declaration each call of a Rust tree reaches, by `rust-analyzer`, which runs no code of the tree.

It reads a tree of others under the exception of docs/agents/dogfood.md: a toolchain installed by its version
outside the tree, a container with no network, the tree read-only, build scripts and procedural macros off.
"""

import json
import os
import subprocess
from urllib.parse import quote, unquote

import calls

TOOLCHAIN = "1.98.1"
# ponytail: pinned by its digest, and changed by hand. It has the root certificates that `cargo fetch` needs
# and no C compiler.
IMAGE = "buildpack-deps:trixie-curl@sha256:0ef1f7985094f84de459839374fcab108f9d03dd4b324b68bdc6daf7a7905f4c"
# What a tree can hold to choose a tool or a setting. One of these refuses the tree. A `rust-toolchain`
# file is not here: `rustup` alone reads it, and the container has none.
CHOOSES = (".cargo", "rust-analyzer.toml", ".rust-analyzer.toml")
OPTIONS = {
    "cargo": {"allTargets": True, "buildScripts": {"enable": False}, "features": "all"},
    "procMacro": {"enable": False}, "checkOnSave": False, "cachePriming": {"enable": False},
    "linkedProjects": ["/tree/Cargo.toml"],
}
CAPABILITIES = {
    "general": {"positionEncodings": ["utf-8"]}, "experimental": {"serverStatusNotification": True},
    "textDocument": {"semanticTokens": {"requests": {"full": True}, "tokenTypes": [], "tokenModifiers": [],
                                        "formats": ["relative"]}},
}
BATCH = 64
OUTSIDE = -1


def choices(tree):
    """The files of `tree` that would choose a tool or a setting."""
    return sorted(str(path.relative_to(tree)) for name in CHOOSES for path in tree.rglob(name))


def used(data, legend):
    """Where a function or method is named and not declared, from the packed tokens of the protocol."""
    kinds = {at for at, kind in enumerate(legend["tokenTypes"]) if kind in ("function", "method")}
    declares = 1 << legend["tokenModifiers"].index("declaration")
    line = column = 0
    for at in range(0, len(data), 5):
        down, right, _, kind, modifiers = data[at:at + 5]
        line, column = line + down, right if down else column + right
        if kind in kinds and not modifiers & declares:
            yield {"line": line, "character": column}


class Texts:
    """The files of the tree and where their lines start."""

    def __init__(self, tree):
        self.tree, self.held = tree, {}

    def of(self, path):
        if path not in self.held:
            if not (self.tree / path).resolve().is_relative_to(self.tree):
                raise RuntimeError(f"{path} leaves the tree")
            text, starts = (self.tree / path).read_bytes(), [0]
            for line in text.split(b"\n"):
                starts.append(starts[-1] + len(line) + 1)
            self.held[path] = text, starts
        return self.held[path]

    def at(self, path, position):
        return self.of(path)[1][position["line"]] + position["character"]


class Analyzer:
    """The language server that runs as `command`, ready to answer when the block starts."""

    def __init__(self, command):
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.last, self.answers, self.status = 0, {}, {"quiescent": False}

    def __enter__(self):
        began = self.wait(self.ask("initialize", {"processId": None, "rootUri": "file:///tree",
                                                  "initializationOptions": OPTIONS, "capabilities": CAPABILITIES}))
        if began["capabilities"]["positionEncoding"] != "utf-8":
            raise RuntimeError("the analyzer does not count bytes")
        self.legend = began["capabilities"]["semanticTokensProvider"]["legend"]
        self.send({"method": "initialized", "params": {}})
        while not self.status["quiescent"]:
            self.read()
        if self.status["health"] != "ok":
            raise RuntimeError(self.status)
        return self

    def __exit__(self, failed, *_):
        if not failed:
            self.wait(self.ask("shutdown", None))
            self.send({"method": "exit"})
        self.process.stdin.close()  # after a failure this alone stops it
        self.process.wait()

    def send(self, message):
        data = json.dumps({"jsonrpc": "2.0", **message}).encode()
        self.process.stdin.write(b"Content-Length: %d\r\n\r\n%s" % (len(data), data))
        self.process.stdin.flush()

    def ask(self, method, params):
        self.last += 1
        self.send({"id": self.last, "method": method, "params": params})
        return self.last

    def read(self):
        length = None
        while (line := self.process.stdout.readline()) != b"\r\n":
            if not line:
                raise RuntimeError(f"the analyzer stopped with {self.process.wait()}")
            if line.lower().startswith(b"content-length:"):
                length = int(line.split(b":")[1])
        message = json.loads(self.process.stdout.read(length))
        if "method" not in message:
            self.answers[message["id"]] = message
        elif "id" in message:  # it asks to show progress or to register a watcher, and nothing depends on it
            self.send({"id": message["id"], "result": None})
        elif message["method"] == "experimental/serverStatus":
            self.status = message["params"]

    def wait(self, id):
        while id not in self.answers:
            self.read()
        answer = self.answers.pop(id)
        if answer.get("error", {}).get("message", "").startswith("file not found"):
            return None  # no package of the workspace holds the file, so none of its calls is judged
        if "error" in answer:
            raise RuntimeError(answer["error"])
        return answer["result"]


def box(network, mounts, command, *flags):
    """`command` in the container: no credentials, nothing kept, and only `mounts` of this machine."""
    return ["docker", "run", "--rm", *flags, "--network", network, "--read-only", "--tmpfs", "/tmp",
            "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--pids-limit", "400", "--memory", "3g", "--memory-swap", "3g",
            "--user", f"{os.getuid()}:{os.getgid()}", "-e", "HOME=/tmp", "-e", "CARGO_HOME=/cargo",
            "-e", "PATH=/rust/bin:/usr/bin:/bin", *(part for mount in mounts for part in ("-v", mount)),
            "-w", "/tree", IMAGE, *command]


def installed(work):
    """The pinned toolchain, in a directory of its own: the one of this machine is not touched."""
    home = work / "rustup"
    subprocess.run(["rustup", "toolchain", "install", TOOLCHAIN, "--profile", "minimal", "-c", "rust-analyzer",
                    "-c", "rust-src", "--no-self-update"], env={**os.environ, "RUSTUP_HOME": str(home)}, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return next((home / "toolchains").iterdir())


def facts(tree, work):
    """The facts of every call the analyzer resolves in `tree`, which it only reads."""
    if chosen := choices(tree):
        raise RuntimeError(f"the tree chooses a tool or a setting: {', '.join(chosen)}")
    work.mkdir(parents=True, exist_ok=True)
    cargo = work / "cargo"
    cargo.mkdir(exist_ok=True)
    mounts = [f"{tree}:/tree:ro", f"{installed(work)}:/rust:ro"]
    subprocess.run(["docker", "pull", "-q", IMAGE], check=True, stdout=subprocess.DEVNULL)
    subprocess.run(box("bridge", [*mounts, f"{cargo}:/cargo"], ["cargo", "fetch", "--locked"]), check=True)
    texts, numbered, files, outside = Texts(tree), {}, {}, {}

    def beyond(place):
        """`OUTSIDE`, or None for a method of an outside trait that the tree implements: under a bound such
        as `where Router<S>: Clone` the analyzer stops at the trait, and the call may reach the tree."""
        at = place["range"]["start"]
        key = place["uri"], at["line"], at["character"]
        if key not in outside:
            asked = {"textDocument": {"uri": place["uri"]}, "position": at}
            made = analyzer.wait(analyzer.ask("textDocument/implementation", asked)) or []
            inside = any(item["uri"].startswith("file:///tree/") for item in made)
            outside[key] = None if inside else OUTSIDE
        return outside[key]

    def reached(place):
        """The number of the declaration at `place`, or None for the call of the macro that wrote it, which
        has no name to look up."""
        path = unquote(place["uri"].removeprefix("file://"))
        if not path.startswith("/tree/"):
            return beyond(place)
        path = path.removeprefix("/tree/")
        start, end = (texts.at(path, place["range"][side]) for side in ("start", "end"))
        name = texts.of(path)[0][start:end].decode()
        return numbered.setdefault((path, start, name), len(numbered)) if name.isidentifier() else None

    command = box("none", [*mounts, f"{cargo}:/cargo:ro"], ["rust-analyzer"], "-i", "-e", "CARGO_NET_OFFLINE=true")
    with Analyzer(command) as analyzer:
        for path in sorted(str(path.relative_to(tree)) for path in tree.rglob("*.rs") if not path.is_symlink()):
            document = {"uri": "file:///tree/" + quote(path)}
            packed = analyzer.wait(analyzer.ask("textDocument/semanticTokens/full", {"textDocument": document}))
            if packed is None:
                continue
            sites, found = {}, []
            for position in used(packed["data"], analyzer.legend):
                end = calls.call_end(texts.of(path)[0], texts.at(path, position))
                if end is not None:  # a function given as a value is used and not called
                    sites[end] = position
            asked = sorted(sites)
            for at in range(0, len(asked), BATCH):
                ids = {end: analyzer.ask("textDocument/definition", {"textDocument": document, "position": sites[end]})
                       for end in asked[at:at + BATCH]}
                for end, id in ids.items():
                    numbers = {reached(place) for place in analyzer.wait(id) or []} - {None}
                    if numbers:  # with none, the analyzer did not resolve the call, and it is not judged
                        found.append([end, sorted(numbers - {OUTSIDE})])
            files[path] = found
    return {"analyzer": {"name": "rust-analyzer", "options": OPTIONS, "packages": {"rust": TOOLCHAIN}},
            "judges": "files", "declarations": [list(item) for item in numbered], "files": files}
