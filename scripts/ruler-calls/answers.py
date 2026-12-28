"""The piece `answers` of the ruler: pinned `context` and `trace` queries over MCP, and what each must show.

`calls` reads the export, which stays the same when a renderer drops a row. This piece reads what an agent
gets. What a query must show was recorded from the whole answer of a released binary, given room for all of
it, so a row is looked for by the words that release printed.
"""

import hashlib
import json
import re
import shutil
import statistics
import subprocess
import time
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor

import calls

FILE = "answers.json"
# The systems a run must find queries for, as SYSTEMS of calls.py.
SYSTEMS = ("meada", "spannercg")
FIELDS = ("system", "url", "commit", "recorded", "leave_out", "limits", "cut", "trace", "unresolved", "names", "whole")
ROOM = 1_000_000_000  # a budget no answer reaches: a `trace` of 256 levels passes a megabyte in indents alone
BUDGET = 2_000
WORKERS = 4
MARKS = re.compile(r"( \((see above|cycle|depth limit)\))+$")
# What a version after 1.7.0 writes at the end of a row it already had.
MORE = re.compile(r"(?<=\(value\)) to \S+$|; candidates: \S.*$")
TESTS = re.compile(r"(^|/)(__tests__|tests?|e2e|fixtures|golden)/|\.(test|spec)\.")


def problems(key):
    if not isinstance(key, dict):
        return [f"{FILE} is not an object"]
    found = [f"lacks {name}" for name in FIELDS if name not in key]
    if found:
        return found
    if key["commit"] != key["recorded"]:
        found.append("commit and recorded differ")
    return found + [f"holds no {name}" for name in ("limits", "cut", "trace", "unresolved", "names", "whole")
                    if not key[name]]


class Server:
    """`meada mcp` over stdio in `repo`."""

    def __init__(self, bin, repo):
        self.process = subprocess.Popen([bin, "mcp"], cwd=repo, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL, text=True)
        self.number = 0
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                "clientInfo": {"name": "ruler", "version": "1"}})
        self.send({"method": "notifications/initialized"})

    def send(self, message):
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        self.process.stdin.flush()

    def ask(self, method, params):
        self.number += 1
        self.send({"id": self.number, "method": method, "params": params})
        for line in self.process.stdout:
            message = json.loads(line)
            if message.get("id") == self.number:
                if "error" in message or message["result"].get("isError"):
                    raise RuntimeError(f"{method} {json.dumps(params)}: {line.strip()[:500]}")
                return message["result"]
        raise RuntimeError(f"the server ended before it answered {json.dumps(params)}")

    def close(self):
        self.process.stdin.close()
        self.process.wait(30)


def asked(bin, repo, queries):
    """The text and the seconds of each `(tool, arguments)`, in order. The first server brings the index up to
    date before the others open it."""
    def run(share):
        server = Server(bin, repo)
        try:
            out = []
            for at, (tool, arguments) in share:
                start = time.monotonic()
                result = server.ask("tools/call", {"name": tool, "arguments": arguments})
                out.append((at, "".join(part["text"] for part in result["content"]), time.monotonic() - start))
            return out
        finally:
            server.close()

    numbered = list(enumerate(queries))
    held = run(numbered[:1])
    with ThreadPoolExecutor(WORKERS) as pool:
        for part in pool.map(run, [numbered[1 + at::WORKERS] for at in range(WORKERS)]):
            held += part
    return [(text, seconds) for _, text, seconds in sorted(held)]


def section(text, name):
    """The rows under `<name>:` in an answer of `context`, up to the next line that opens a section."""
    lines = text.splitlines()
    if f"{name}:" not in lines:
        return []
    rows = []
    for line in lines[lines.index(f"{name}:") + 1:]:
        if re.fullmatch(r"[a-z ]+:( .*)?", line) or line.startswith("("):
            break
        rows.append(line)
    return rows


def level(row):
    """The level a row of `callers:` prints. A row with no mark is `exact`."""
    found = re.search(r" \[(\w+)(?:: [^\[]*)?\]$", row)
    return found[1] if found and found[1] in calls.LEVELS else "exact"


def direct(text):
    """The rows of `trace` one step from the start, without the marks that depend on what came before."""
    return [MARKS.sub("", line[2:]) for line in text.splitlines() if re.match(r"  \S", line)]


def digest(line):
    """A line of an answer can be source text, so the file holds its digest alone."""
    return hashlib.sha256(line.encode()).hexdigest()[:12]


def kept(expected, text):
    """The digests of the lines of `text`. A row a later version writes more after, who receives a function
    or what a call may run, is still the row that was recorded."""
    expected = set(expected)
    for line in text.splitlines():
        plain = MORE.sub("", line)
        yield digest(plain if digest(line) not in expected else line)


def is_cut(text):
    return bool(re.search(r"^… cut after \d+ of \d+ lines", text, re.M))


def whole_of(text):
    """`text`, which must not be cut: what a query must show is read from it."""
    if is_cut(text):
        raise RuntimeError(f"an answer asked with room for all of it was cut: {text.splitlines()[0]}")
    return text


def shown(expected, rows):
    """How many of `expected` are in `rows`, each row counted once."""
    return sum((Counter(expected) & Counter(rows)).values())


def queries_of(key):
    return {
        "cut": [("context", {"symbol": item["symbol"]}) for item in key["cut"]],
        "trace": [("trace", {"from": item["symbol"], "direction": item["direction"]}) for item in key["trace"]],
        "unresolved": [("context", {"symbol": symbol}) for symbol in key["unresolved"]],
        "names": [("context", {"symbol": name}) for name in key["names"]],
        "whole": [("context", {"symbol": item["symbol"], "budget": ROOM}) for item in key["whole"]],
    }


def judge(key, texts):
    """`{count: (n, of)}` from the texts of `queries_of`, by the name of each list."""
    counts = {}

    def count(name, items):
        items = list(items)
        counts[name] = (sum(n for n, _ in items), sum(of for _, of in items))

    count("exact callers shown in cut answers", ((shown(item["exact"], section(text, "callers")), len(item["exact"]))
                                                 for item, text in zip(key["cut"], texts["cut"], strict=True)))
    for direction in ("up", "down"):
        held = [(item, direct(text)) for item, text in zip(key["trace"], texts["trace"], strict=True)
                if item["direction"] == direction]
        count(f"direct rows shown by trace {direction}", ((shown(item["direct"], rows), len(item["direct"]))
                                                          for item, rows in held))
        count(f"trace {direction} shows every direct row that fits", (
            (shown(item["direct"], rows) == len(item["direct"]), 1) for item, rows in held if item["fits"]))
    count("no caller, unresolved calls of the name and no leads line", (
        ("callers: none" in text.splitlines() and not re.search(r"^leads: ", text, re.M), 1)
        for text in texts["unresolved"]))
    count("member names that find nothing", ((text.startswith("no symbol matches"), 1) for text in texts["names"]))
    count("rows of a whole answer lost", (
        (len(item["lines"]) - shown(item["lines"], kept(item["lines"], text)), len(item["lines"]))
        for item, text in zip(key["whole"], texts["whole"], strict=True)))
    return counts


LEAST = ("exact callers shown in cut answers", "trace up shows every direct row that fits",
         "trace down shows every direct row that fits")
MOST = ("no caller, unresolved calls of the name and no leads line", "member names that find nothing",
        "rows of a whole answer lost")


def limits_of(counts):
    return {name: {bound: counts[name][0]} for bound, names in (("min", LEAST), ("max", MOST)) for name in names}


def run(bin, repo, key):
    """The texts of each list, and the median seconds of each tool."""
    for path in key["leave_out"]:
        shutil.rmtree(repo / path, ignore_errors=True)
    lists = queries_of(key)
    held = iter(asked(bin, repo, [query for queries in lists.values() for query in queries]))
    texts, seconds = {}, defaultdict(list)
    for name, queries in lists.items():
        texts[name] = []
        for tool, _ in queries:
            text, spent = next(held)
            texts[name].append(text)
            seconds[tool].append(spent)
    return texts, {tool: round(statistics.median(spent), 3) for tool, spent in sorted(seconds.items())}


def last_name(id):
    """The name a call or a symbol ends with: `a.b(x)#2` ends with `b`."""
    text = re.sub(r"\(.*", "", re.sub(r"#\d+$", "", id), flags=re.S).strip()
    return re.split(r"::|\.|->|\?\.", text)[-1].strip("!?")


def drawn(items, salt, count):
    """`count` of `items` in an order that depends on nothing but their names."""
    return sorted(items, key=lambda item: hashlib.sha256((salt + item).encode()).hexdigest())[:count]


def chosen(export, bin, repo):
    """The lists of a key, from the export of a released binary and its own whole answers."""
    prefix = export["repository"] + "::"
    path = {symbol["id"]: symbol["span"]["path"] for symbol in export["symbols"]}
    callers, callees, unresolved = defaultdict(set), defaultdict(set), Counter()
    linked = Counter()
    for call in export["calls"]:
        if call.get("kind"):
            continue
        targets = [call["target"]] if call.get("target") else call.get("candidates") or []
        for target in targets:
            linked[target] += 1
            callers[target].add(call["caller"])
            callees[call["caller"]].add(target)
        if not targets and not TESTS.search(call["span"]["path"]):
            unresolved[last_name(call["id"])] += 1
    production = [id.removeprefix(prefix) for id in path if not TESTS.search(path[id])]

    def of(short):
        return prefix + short

    many = drawn([id.removeprefix(prefix) for id in path
                  if linked[id] >= 20 and "@" not in id and "test" not in path[id]], "c", 40)
    texts = asked(bin, repo, [("context", {"symbol": id, **more}) for id in many for more in ({}, {"budget": ROOM})])
    cut = []
    for at, id in enumerate(many):
        small = section(texts[2 * at][0], "callers")
        whole = section(whole_of(texts[2 * at + 1][0]), "callers")
        if len(small) < len(whole):
            cut.append({"symbol": id, "exact": [row for row in whole if level(row) == "exact"]})

    # An answer that fits shows every row in any order, so only the ones this binary cuts can tell two apart.
    starts = []
    for direction, near in (("up", callers), ("down", callees)):
        pool = drawn([id for id in production if 2 <= len(near[of(id)]) <= 40], direction, 140)
        held = asked(bin, repo, [("trace", {"from": id, "direction": direction}) for id in pool])
        starts += [(id, direction) for id, (text, _) in zip(pool, held, strict=True) if is_cut(text)][:60]
    trace = []
    for (id, direction), (text, _) in zip(starts, asked(bin, repo, [
            ("trace", {"from": id, "direction": direction, "budget": ROOM}) for id, direction in starts]), strict=True):
        rows = direct(whole_of(text))
        # Whether they fit is judged with room for the marks, the cut note and the footer.
        size = sum(len(row.encode()) + 3 for row in [text.splitlines()[0], *rows]) + 400
        trace.append({"symbol": id, "direction": direction, "direct": rows, "fits": size <= 4 * BUDGET})

    silent = [id for id in production if not linked[of(id)] and unresolved[last_name(id)]]
    names = {calls.name_of(id) for id in production if "." in id.rsplit("::", 1)[-1].split("(", 1)[0]}
    names = {name for name in names if name.isidentifier()}
    names = drawn(sorted(names), "n", 200)
    pool = drawn(production, "w", 300)
    whole = [{"symbol": id, "lines": [digest(line) for line in text.splitlines()]}
             for id, (text, _) in zip(pool, asked(bin, repo, [("context", {"symbol": id}) for id in pool]), strict=True)
             if not is_cut(text) and "callers:" in re.sub(r": none", ":", text)]
    return {"cut": cut, "trace": trace, "unresolved": drawn(silent, "s", 60), "names": names, "whole": whole[:200]}
