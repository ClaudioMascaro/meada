# Maintenance tools

Local branch checks, deployment profile validation, tools used by the tests and the ruler, which counts Meada's answers against running systems.

## Interface

`scripts/check` selects checks for the change scope. The regular expression oracle takes a JSON array and tests each pattern with the Go engine. `[check:main]` `[regexp-oracle.go:main]`

`scripts/ruler`, the ruler, compares the exports of a `meada` binary with answer keys recorded from running systems and prints one report. It needs PyYAML. The data it reads and what each count answers are in [tests/ruler](../tests/ruler/README.en.md). `[ruler:main]`

```text
scripts/ruler report --bin <meada> [--out <dir>] [--only p1,p2,p4,calls,answers]   print the report
scripts/ruler record p1 [<case>...]                                   run the cases, write their keys
scripts/ruler record p2 --system <name> --capture <dir>               turn a capture of a run into a system's key
scripts/ruler record calls <system> --bin <meada>                     ask a compiler what each call reaches
scripts/ruler record answers <system> --bin <meada>                   pin queries and what a release answers
scripts/ruler --selftest                                              check the rules on small inputs
```

`report` exits 1 when it refuses a key, when Meada took out as test code a route a system serves, when a limit of the pieces `calls` and `answers` is missed and when one of their systems could not be fetched. `[ruler:exit_code]` It also stops, with 1 and one line that names the value, at a cause of an unread name or a tier of `trace --affected` that the ruler does not know. `[ruler:kind_of]` `[ruler:tiers_of]`

## Invariants

The oracle returns two results per pattern in input order. A successful compilation produces an empty string. `[regexp-oracle.go:main]`

## Side effects

The checker starts build and test processes. The oracle writes to stdout or the file passed as its second argument. `[check:bounded]` `[regexp-oracle.go:main]`

- `ruler report` fetches the pinned public repositories with git and keeps them in the proof's cache (`~/.cache/prove-meada`, or `PROVE_MEADA_CACHE`). It runs the binary it is given (`index`, `export`, `status`, `trace --affected`) over copies in a temporary directory. In the public systems, it edits one file of the copy, asks and undoes the edit. It writes `report.json` and `report.txt` into `--out`, or into a new temporary directory. `[ruler:run_report]` `[ruler:ask]`
- `ruler record p1` executes the code of each case, with the commands of its `case.toml`, opens servers on `127.0.0.1` and writes the case's `key.json`. `[ruler:record_case]`
- `ruler record p2` reads the capture and the Java source of the checkout it names, executes nothing and writes the system's `key.json`. `[ruler:record_p2]`
- `ruler record calls` fetches the pinned system and writes its `key.json.gz`. For Meada it runs `cargo check` on a copy. For SpannerCG and Nest it installs the TypeScript checker with `npm ci --ignore-scripts` outside the clone and runs it in Docker, with no network and the clone read-only. For Axum it installs `rust-analyzer` in a directory of its own, downloads the packages with `cargo fetch --locked` and runs it in Docker the same way, with no code of the clone executed. `[ruler:record_calls]` `[ruler-calls/record.py:typescript]` `[ruler-calls/rust_analyzer.py:facts]` `[ruler-calls/record.py:rustc]`
- `ruler record answers` fetches the pinned system, runs `index`, `export` and `mcp` of the binary it is given over the copy and writes `answers.json`. `[ruler:record_answers]` `[ruler-calls/answers.py:chosen]`

## Components

- [Site build](./docs/README.en.md)

## Verification

From the repository root, run `scripts/check --selftest` and `scripts/ruler --selftest`. The second one uses no `meada`, Go or Node, and no network but sockets on `127.0.0.1`. It may start Python child processes and run `git` in a temporary directory, and two of its cases also read files of the repository. `[ruler:run_selftest]`
