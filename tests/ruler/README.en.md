# The ruler's data

The ruler ([`scripts/ruler`](../../scripts/README.en.md)) compares the exports of a `meada` binary with what running systems did. This directory holds what it compares.

## What is here

| Path | What it is |
| --- | --- |
| `p1/<case>/repos/<name>/` | the repositories of a small case, as Meada indexes them |
| `p1/<case>/case.toml` | how the case is run |
| `p1/<case>/key.json` | the case's answer key |
| `p2/<system>/key.json` | the key of a public system, with its pin |
| `calls/<system>/key.json.gz` | what each call of a public system reaches, by a compiler |
| `answers/<system>/answers.json` | pinned `context` and `trace` queries and what a released version answered |
| `baseline.json` | when it exists, the report each commit is compared with |

The report has five pieces: `p1` is the cases, `p2` is the public systems and `p4` is the public repositories the proof already pins in `corpus.tsv`, plus `boutique` of `infra.tsv`. The ruler indexes those of `p4` and does not run them, so they have no key and no file here. The fourth, `calls`, answers another question: does the graph link each call to the right declaration? The fifth, `answers`, checks what the agent sees: the export stays the same when an answer stops printing a row.

## Case, key and pin

**A case** is one or more repositories, each a service, and the `case.toml` that says how to run them:

- `run` is the command of a client. Each name in `bases` is an environment variable that gets the address of a server of the ruler, which writes down each call.
- `serve` is the command of a server, which is told its port by `PORT`. The ruler sends the requests of `probe`, and a route is one that is answered with neither 404 nor 405.

A case whose manifest names a dependency needs the lockfile beside it, or it is not recorded.

**A key** (`key.json`) is what the system did when it ran: the routes it served and the calls it received. A case's comes from its run. A public system's comes from the traces of a run and from the lists of routes its services give.

**The pin** of a public system is the fields `url` and `commit` of its key. The field `recorded` says at which commit the key was recorded.

The ruler refuses a key that is missing, is not JSON, lacks a field or holds something else where a list goes, a case's key when the files under `repos/` changed (the `hash` does not match) and a system's key when `commit` and `recorded` differ. The report names the refused one, counts the others and exits 1.

## The key of `calls`

This key does not come from a run. It comes from a compiler that reads the system's code at the pin:

| System | Judge | What it judges |
| --- | --- | --- |
| `spannercg`, `nest` | the TypeScript checker | every call it resolves |
| `axum` | `rust-analyzer` | every call it resolves, also inside the arguments of a macro |
| `meada` | `rustc` | the calls of 14 methods with common names, such as `lines` and `count` |

For Meada, each of the 14 methods gets `#[deprecated]` in a copy, and the compiler's warning points at each use, also inside the arguments of a macro.

A call is named by its file and the byte where it ends, after its closing parenthesis. A declaration is named by its file, the byte where its name starts and the name. The key holds no source text. A call with no declaration in its list leaves the repository, so any link of it is wrong. One the compiler did not resolve is left out and counts as `not judged`. In `axum` one is left out too when `rust-analyzer` follows it only to the method of an outside trait that the repository implements, such as `self.router.clone()` under `where Router<S>: Clone`.

`limits` says what 1.7.0 got right and wrong: no true link may be lost and no wrong one added. A limit that is not met is printed as `missed` and the report exits 1. So does a key that is missing, and a system that could not be fetched.

To record it again, change the pin in `scripts/ruler-calls/record.py` and run `scripts/ruler record calls <system> --bin <meada>`, with the released binary to compare with. Those of `spannercg`, `nest` and `axum` follow the exceptions of [dogfood.md](../../docs/agents/dogfood.md). No job records it.

## The queries of `answers`

`meada` and `spannercg` also have a list of queries, asked over MCP of the checkout at the same pin:

| List | What it is | What is checked |
| --- | --- | --- |
| `cut` | much called symbols whose `context` answer is cut | how many `exact` callers are shown |
| `trace` | starts whose `trace` answer is cut, up and down | whether every direct row is shown when they fit |
| `unresolved` | symbols with no caller, and unresolved calls of the same name | whether the answer says so in a `leads:` line |
| `names` | method names without their type | whether `context` finds something |
| `whole` | answers that fit whole | whether a row was lost |

What each query must show was read from the whole answer of 1.7.0. The lines of `whole` are kept only as SHA-256 digests, because they can be code of others. Meada's fixtures are left out (`leave_out`). The limits work like those of `calls`: who improves a count raises its limit in the same pull request. A row that a later version only made longer, with who receives a function (`(value) to start`) or what a call may run (`; candidates: alive`), is not lost. When a version links a call to another symbol on purpose, the answers it changes are read again from that version, in the pull request that changes them, and each change has a cause there: the members of TypeScript interfaces, which became symbols in 1.8.0, changed 58 answers and 19 traces.

To record them again, run `scripts/ruler record answers <system> --bin <meada>`. It takes a few minutes and about 2 GB of memory.

## The report

The job `ruler` of CI runs on every commit that changes the product. It writes the text to the job summary and keeps `report.json` in the artifact `ruler-report`. The job fails when a key is refused, when M11 is above zero, when a limit of `calls` or `answers` is missed or when the script itself fails. A piece whose pins could not be fetched is printed as `not run: could not fetch`.

Each row is one count (`measure`, `piece`, `entry`, `kind`, `language`, `count`) with its two numbers, `n` of `of`. A count with no whole behind it has a null `of`. Seconds and memory sit apart, under `cost`, and are what changes between two runs of one commit. What the report names one by one is under `listed` and `identities`.

## The counts and their questions

| Measure | Question | Counts | Pieces |
| --- | --- | --- | --- |
| M1 | Of the routes a system serves, how many does Meada have? Of Meada's routes, how many are served? | `routes found in <service>`; `providers served in <service>`, where the routes come from the service's own list or from the `probe` requests; `providers not of the system in <service>`; on `p2`, `providers outside every service` and `consumers outside every service`, which count every kind | p1, p2 |
| M2 | Of the calls a system makes, how many did Meada find, and how many did it name? | `calls found`, `calls named` | p1 |
| M3 | Of the links between services, how many does Meada have, and how many of Meada's are true? | `links found`, `links at the key's service` | p2 |
| M7 | M3 again, apart by what names the target of a link | `links with a named target` (a host or a service is named), `links by path alone` (only the path matched), `other links`, each also `at the key's service`. With no link there is no row | p2 |
| M8 | What is still not linked, and why? | `real doubt` (more than one candidate, or an open item), `still not linked` (everything else); each of those names is also counted in a second row: `<cause> / <count> / <unmatched>`, with the parts it has, `orphan` (a consumer with a name and no link) or the kind of the open item; `not linked, of a test`; `key calls not linked: <cause>` | p1, p2, p4 (the calls of a key on p1 and p2 alone) |
| M9 | After a change to a handler, how many of its callers are in the affected set? | `callers found` and `callers found at <tier>`, `services of the answers that call`, `changes answered everything`, `edit not seen`, `no span to edit`, `no lockfile to edit` | p2 |
| M10 | Does the affected set over MCP equal the one of `meada trace --affected`? | `not comparable`: `trace` over MCP gives no tiers | none |
| M11 | Did Meada take out something a system serves? The target is zero | `taken out and served: <contradiction>` | p1, p2 |
| M12 | How often is each pair of origin and variant right? | `providers right under <origin>/<variant>`, `consumers right under …` (p1), `links right under …` (p2) | p1, p2 |
| M15 | How many gRPC calls and routes are unread? | `gRPC calls read` and `gRPC routes read`: Meada has no gRPC kind, so today none is read | p2 |
| M16 | How many routes sit in a service whose framework no table names? | on `p2`, `routes in a service no table reads` and `routes in a service with no file read`; on `p4`, `repositories no table reads` and `repositories with no file read` | p2, p4 |
| M18 | What does it cost? | `export bytes of <repository>`, `index bytes`, `affected tokens of <route or lockfile>` (the bytes of the answer divided by four); under `cost`, the seconds and the memory | p1, p2, p4 |
| M19 | Of the graph's call links, how many reach the right declaration? Of the calls to a symbol, how many are linked? | `<level> right`, `<level> unexpected`, `<level> not judged`; `<level> unexpected, reaches what is no symbol` (the compiler names a declaration the graph lacks, such as the member of an interface); `calls to a symbol linked`, `among the candidates` and `missing` | calls |
| M20 | Does what the agent asks show what it should? | `exact callers shown in cut answers`, `direct rows shown by trace <direction>`, `trace <direction> shows every direct row that fits`, `no caller, unresolved calls of the name and no leads line`, `member names that find nothing`, `rows of a whole answer lost`; under `cost`, the median seconds of each tool | answers |

The counts of routes, calls and links of M1, M2, M3, M7 and M12 are of HTTP.

For M9, the ruler inserts one comment line in the handler of each route the key shows as called, and one line in a lockfile, and asks for the affected set. The callers of a route are the services that call it, those that call any route of one of these, and so on. A route with no provider counts with none of its callers found. The `of` of `edit not seen` and of `no span to edit` counts every route asked about, also those with no provider, which are not edited.

## The baseline

`baseline.json` is a copy of the artifact's `report.json`, which a person downloads and commits. **No command and no job writes the baseline.** When the file exists, the report puts each count beside its value there, counts apart what is new in M8 and M12 and lists under `no longer reported` the names of M8 that are gone. An item is the same across commits by the file and the start of its call or symbol in the code, and, where it has no span, by its site and its contract.

## Recording a key again

1. Change the case or the pin. A changed file under `repos/` makes the case's key stale. A change to `case.toml` alone does not: delete the case's `key.json`. For a system, change `commit` and leave `recorded` as it is. For the OpenTelemetry demo, also change `DEMO_VERSION` in `.github/workflows/ruler-record.yml`, which is the tag of the commit.
2. Put the label `ruler-record` on the pull request. The workflow `Ruler record` records only what is stale, and records again on each push while the label is there.
3. Download the artifact `ruler-keys-<PR>-<SHA>`. It holds each key written at the path it has from the repository root. Copy it, read the diff and commit it: the job does not push. The artifact `ruler-captures-<PR>-<SHA>` keeps the captures of the systems.

Until that commit, the report refuses the stale key and the job `ruler` is red.
