"""The piece `calls` of the ruler: each call of an export against the declaration a compiler gives it.

A key holds, for each call the compiler resolved, where the call ends and where what it reaches is
declared. A call ends at its closing parenthesis, and no two calls end at the same byte, so the end
alone names it, whatever the receiver written before it.
"""

import gzip
import json
from collections import Counter, defaultdict

# The systems a run must find a key for. One with no key is refused, never skipped.
SYSTEMS = ("axum", "meada", "nest", "spannercg")
KEY = "key.json.gz"
FIELDS = ("system", "url", "commit", "recorded", "analyzer", "limits", "judges", "declarations", "files")
LEVELS = ("exact", "declared", "inferred", "decided", "ambiguous")


def read_key(path):
    """The key as parsed. Raises ValueError for a file that is not gzip or not JSON."""
    try:
        return json.loads(gzip.decompress(path.read_bytes()))
    except (OSError, EOFError) as error:
        raise ValueError(str(error)) from error


def write_key(path, key):
    """The same key gives the same bytes: no time and no file name in the header."""
    path.parent.mkdir(parents=True, exist_ok=True)
    data = json.dumps(key, sort_keys=True, separators=(",", ":")).encode()
    path.write_bytes(gzip.compress(data, mtime=0))


def problems(key):
    """Why a key is refused, an empty list when it is not."""
    if not isinstance(key, dict):
        return [f"{KEY} is not an object"]
    found = [f"lacks {name}" for name in FIELDS if name not in key]
    if found:
        return found
    if key["commit"] != key["recorded"]:
        found.append("commit and recorded differ")
    if key["judges"] not in ("files", "declarations"):
        found.append("judges is neither files nor declarations")
    if not any(key["files"].values()):
        found.append("holds no call")
    if not key["limits"]:
        found.append("holds no limit")
    count = len(key["declarations"])
    if any(not 0 <= at < count for calls in key["files"].values() for _, reached in calls for at in reached):
        found.append("a call names a declaration that is not listed")
    return found


def name_of(id):
    """The name a symbol is declared by: `src/a.ts::Cart.save(string)` is declared as `save`."""
    return id.rsplit("::", 1)[-1].split("(", 1)[0].rsplit(".", 1)[-1]


class Symbols:
    """The symbols of an export, found by where their name is written."""

    def __init__(self, export):
        self.named = defaultdict(list)
        self.spans = {}
        for symbol in export["symbols"]:
            span = symbol["span"]
            self.spans[symbol["id"]] = (span["start"], span["end"])
            self.named[span["path"], name_of(symbol["id"])].append((span["start"], span["end"], symbol["id"]))

    def at(self, declaration):
        """The symbols declared there: the innermost span of that name that holds the position.
        Several share it when the graph gives one declaration more than one symbol."""
        path, start, name = declaration
        held = [item for item in self.named.get((path, name), []) if item[0] <= start < item[1]]
        least = min((end - begin for begin, end, _ in held), default=None)
        return {id for begin, end, id in held if end - begin == least}


def judge(key, export):
    """`{count: (n, of)}` for one system. Every call of the graph that has a level is in one of
    `right`, `unexpected` and `not judged` of that level. Every call of the key that reaches a
    symbol of the graph is `linked`, `among the candidates` or `missing`."""
    symbols = Symbols(export)
    declared = [symbols.at(item) for item in key["declarations"]]
    reached = {(path, end): at for path, calls in key["files"].items() for end, at in calls}
    judged = set().union(*declared) if key["judges"] == "declarations" else None
    verdicts, answers = Counter(), defaultdict(set)
    for call in export["calls"]:
        if call.get("kind") or not call.get("level"):
            continue
        site, level = (call["span"]["path"], call["span"]["end"]), call["level"]
        targets = {call["target"]} if call.get("target") else set(call.get("candidates") or [])
        linked = "linked" if call.get("target") else "among the candidates"
        at = reached.get(site)
        if at is None and judged is not None and key["files"].get(site[0]) is not None and targets & judged:
            at = []  # the compiler names every call of these declarations, and this is none of them
        if at is None:
            verdicts[level, "not judged"] += 1
            continue
        true = set().union(*(declared[item] for item in at)) if at else set()
        hit = targets & true
        verdicts[level, "right" if hit else "unexpected"] += 1
        if not hit and at and not true:
            verdicts[level, "unexpected, reaches what is no symbol"] += 1
        if hit:
            answers[site].add(linked)
    counts = {}
    for level in LEVELS:
        of = verdicts[level, "right"] + verdicts[level, "unexpected"]
        if of or verdicts[level, "not judged"]:
            for verdict in ("right", "unexpected", "unexpected, reaches what is no symbol"):
                counts[f"{level} {verdict}"] = (verdicts[level, verdict], of)
            counts[f"{level} not judged"] = (verdicts[level, "not judged"], None)
    asked = [site for site, at in reached.items() if any(declared[item] for item in at)]
    found = Counter("linked" if "linked" in answers[site] else "among the candidates" if answers[site] else "missing"
                    for site in asked)
    for name in ("linked", "among the candidates", "missing"):
        counts[f"calls to a symbol {name}"] = (found[name], len(asked))
    return counts


def missed(limits, counts):
    """One line for each limit the counts do not meet. A limit on a count that is not there is missed."""
    lines = []
    for name, limit in sorted(limits.items()):
        n = counts.get(name, (None, None))[0]
        if n is None:
            lines.append(f"{name}: not counted")
        elif n < limit.get("min", n):
            lines.append(f"{name}: {n}, at least {limit['min']} asked")
        elif n > limit.get("max", n):
            lines.append(f"{name}: {n}, at most {limit['max']} asked")
    return lines


def limits_of(counts):
    """The limits a recording writes, from the counts of the release it is recorded beside: no true link
    may be lost and no wrong one added. A link that gets a stronger level misses none of them."""
    least, most = ("exact right", "calls to a symbol linked"), ("exact unexpected", "inferred unexpected",
                                                               "calls to a symbol missing")
    return {name: {bound: counts.get(name, (0, None))[0]} for bound, names in (("min", least), ("max", most))
            for name in names}


def call_end(text, start):
    """The byte after the closing parenthesis of the call whose name is written at `start` in the
    Rust source `text`, or None when the name is not called there (a path given as a value)."""
    at = start
    while at < len(text) and (chr(text[at]).isalnum() or text[at] in b"_"):
        at += 1
    at = blank(text, at)
    if text[at:at + 3] == b"::<":
        depth, at = 1, at + 3
        while depth and at < len(text):
            depth += (text[at] == 60) - (text[at] == 62 and text[at - 1] != 45)  # `->` closes nothing
            at += 1
        at = blank(text, at)
    if text[at:at + 1] != b"(":
        return None
    depth = 0
    while at < len(text):
        skipped = literal(text, at)
        if skipped != at:
            at = skipped
            continue
        depth += (text[at] in b"([{") - (text[at] in b")]}")
        at += 1
        if not depth:
            return at
    return None


def blank(text, at):
    """After the spaces and comments at `at`."""
    while True:
        while at < len(text) and text[at] in b" \t\r\n":
            at += 1
        after = comment(text, at)
        if after == at:
            return at
        at = after


def comment(text, at):
    if text[at:at + 2] == b"//":
        end = text.find(b"\n", at)
        return len(text) if end < 0 else end
    if text[at:at + 2] == b"/*":
        depth, at = 1, at + 2
        while depth and at < len(text):
            pair = text[at:at + 2]
            depth += (pair == b"/*") - (pair == b"*/")
            at += 2 if pair in (b"/*", b"*/") else 1
    return at


def literal(text, at):
    """After the comment, string or character that starts at `at`, or `at` when none does."""
    after = comment(text, at)
    if after != at:
        return after
    before = text[at - 1:at]
    if text[at] == 34:
        at += 1
        while at < len(text) and text[at] != 34:
            at += 2 if text[at] == 92 else 1
        return at + 1
    if text[at] == 114 and not (before.isalnum() or before == b"_") or text[at] == 114 and before == b"b":  # r" r#"
        hashes = at + 1
        while text[hashes:hashes + 1] == b"#":
            hashes += 1
        if text[hashes:hashes + 1] == b'"':
            close = b'"' + b"#" * (hashes - at - 1)
            end = text.find(close, hashes + 1)
            return len(text) if end < 0 else end + len(close)
        return at
    if text[at] == 39:  # a character, or a lifetime, which has no closing quote
        if text[at + 1:at + 2] == b"\\":
            end = text.find(b"'", at + 3)
            return len(text) if end < 0 else end + 1
        end = text.find(b"'", at + 1, at + 6)
        if end > at + 1 and len(text[at + 1:end].decode(errors="replace")) == 1:
            return end + 1
    return at
