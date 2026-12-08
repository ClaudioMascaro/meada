# The ruler's data

The ruler ([`scripts/ruler`](../../scripts/README.en.md)) compares the exports of a `meada` binary with what running systems did. This directory holds what it compares.

## What is here

| Path | What it is |
| --- | --- |
| `p1/<case>/repos/<name>/` | the repositories of a small case, as Meada indexes them |
| `p1/<case>/case.toml` | how the case is run |
| `p1/<case>/key.json` | the case's answer key |
| `p2/<system>/key.json` | the key of a public system, with its pin |
| `baseline.json` | when it exists, the report each commit is compared with |

The report has three pieces: `p1` is the cases, `p2` is the public systems and `p4` is the public repositories the proof already pins in `corpus.tsv`, plus `boutique` of `infra.tsv`. The ruler indexes those of `p4` and does not run them, so they have no key and no file here.

## Case, key and pin

**A case** is one or more repositories, each a service, and the `case.toml` that says how to run them:

- `run` is the command of a client. Each name in `bases` is an environment variable that gets the address of a server of the ruler, which writes down each call.
- `serve` is the command of a server, which is told its port by `PORT`. The ruler sends the requests of `probe`, and a route is one that is answered with neither 404 nor 405.

A case whose manifest names a dependency needs the lockfile beside it, or it is not recorded.

**A key** (`key.json`) is what the system did when it ran: the routes it served and the calls it received. A case's comes from its run. A public system's comes from the traces of a run and from the lists of routes its services give.

**The pin** of a public system is the fields `url` and `commit` of its key. The field `recorded` says at which commit the key was recorded.

The ruler refuses a key that is missing, is not JSON, lacks a field or holds something else where a list goes, a case's key when the files under `repos/` changed (the `hash` does not match) and a system's key when `commit` and `recorded` differ. The report names the refused one, counts the others and exits 1.

## The report

The job `ruler` of CI runs on every commit that changes the product. It writes the text to the job summary and keeps `report.json` in the artifact `ruler-report`. The job fails when a key is refused, when M11 is above zero or when the script itself fails. A piece whose pins could not be fetched is printed as `not run: could not fetch`.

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

The counts of routes, calls and links of M1, M2, M3, M7 and M12 are of HTTP.

For M9, the ruler inserts one comment line in the handler of each route the key shows as called, and one line in a lockfile, and asks for the affected set. The callers of a route are the services that call it, those that call any route of one of these, and so on. A route with no provider counts with none of its callers found. The `of` of `edit not seen` and of `no span to edit` counts every route asked about, also those with no provider, which are not edited.

## The baseline

`baseline.json` is a copy of the artifact's `report.json`, which a person downloads and commits. **No command and no job writes the baseline.** When the file exists, the report puts each count beside its value there, counts apart what is new in M8 and M12 and lists under `no longer reported` the names of M8 that are gone. An item is the same across commits by the file and the start of its call or symbol in the code, and, where it has no span, by its site and its contract.

## Recording a key again

1. Change the case or the pin. A changed file under `repos/` makes the case's key stale. A change to `case.toml` alone does not: delete the case's `key.json`. For a system, change `commit` and leave `recorded` as it is. For the OpenTelemetry demo, also change `DEMO_VERSION` in `.github/workflows/ruler-record.yml`, which is the tag of the commit.
2. Put the label `ruler-record` on the pull request. The workflow `Ruler record` records only what is stale, and records again on each push while the label is there.
3. Download the artifact `ruler-keys-<PR>-<SHA>`. It holds each key written at the path it has from the repository root. Copy it, read the diff and commit it: the job does not push. The artifact `ruler-captures-<PR>-<SHA>` keeps the captures of the systems.

Until that commit, the report refuses the stale key and the job `ruler` is red.
