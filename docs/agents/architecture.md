# Architecture map

Read this routing index before exploring or changing code, then follow the area and topic
for the change. Read the relevant detail pages, not every leaf of an area. This index stays
within 8 KiB; its relocated details stay within 24 KiB (`tests/it/docs.rs`). The code wins over
the map. Terms are `GLOSSARY.md`'s; decisions are in `docs/adr/`.

A new module, seam or invariant gets a route here and detail in `map/`. A new module needs both: its name on a line below, and its own line in that area file (`every_module_has_a_line_in_the_map_naming_its_area_file`, `tests/it/docs.rs`). A limit goes to the
relevant part of [ceilings.md](ceilings.md). The [core contract](../../meada-core/src/README.en.md) and the
[binary contract](../../src/README.en.md) link implementation boundaries.

## Flow

Workspace opening, refresh, partial exports and deterministic output:
[flow overview](map/overview/flow.md), then [query and server flow](map/flow.md).

## Crates

The binary and deterministic `meada-core`, WASM exports, versioning and grammar ownership:
[crate contract](../../meada-core/README.en.md), then [core detail](map/core.md).

- `meada-core/src/manifest.rs`, `meada-core/src/ids.rs`, `meada-core/src/workspace.rs`, `meada-core/src/authorize.rs`, `meada-core/src/msg.rs`, `meada-core/src/http.rs`, `meada-core/src/export.rs`, `meada-core/src/shape.rs`, `drift.rs`, `meada-core/src/render.rs`, `search.rs`, `context.rs`, `trace.rs`, `meada-core/src/lib.rs`, `meada-core/src/wasm.rs`: shared deterministic types, validation and renderers. [core](map/core.md).
- `meada-core/src/named.rs`, `effective.rs`: named workspaces, catalog and proposals. [workspaces](map/workspaces.md).

## Modules (`src/`)

Each line names modules and the area that owns their detail. Split area indexes route to the
relevant topic. The [binary contract](../../src/README.en.md) links the package interfaces.

A new module joins the line below that names its area, and its own line goes in that area file (or its topic leaf), beside the lines that start with its first path, never at the end of a file.

- `engine.rs`, `items.rs`, `trace.rs`, `partial.rs`, `drift_view.rs`, `render.rs`, `mcp.rs`, `main.rs`, `msg.rs`, `lib.rs`: queries, rendering, MCP and CLI. [queries](map/queries.md).
- `workspace.rs`, `config.rs`, `repo.rs`, `index.rs`, `lang/`, `resolve.rs`, `resolve/`, `community.rs`, `entry.rs`: workspace discovery, storage, packs and resolution. [indexing](map/indexing.md).
- `contract.rs`, `contract/`, `http.rs`, `http/`, `http/documents.rs`, `resource.rs`, `resource/`, `resource/via.rs`, `image.rs`, `image/config.rs`, `image/code.rs`, `image/patterns.rs`, `image/environment.rs`, `alert.rs`, `alert/` (labels, incident routing and explicit receiver forwarding), `channel.rs`, `channel/`, `ci.rs`, `package.rs`, `package/`: contract kinds, library forms and SDK extraction. [contracts](map/contracts.md).
- `names.rs`, `names/`: external names and shared language readers. [languages](map/languages.md).
- `contract/gcp/`, `contract/sdk/`: GCP SDK policy and shared constructor evidence. [GCP SDK use sides](map/contracts/gcp-sdk-668.md).
- `contract/azure/`, `contract/receiver.rs`: Azure SDK policy and private receiver identity. [Azure SDK use sides](map/contracts/azure-sdk-670.md).
- `jvm/`: external names and shared language readers. [languages](map/languages.md), [seams](map/seams.md).
- `dotnet/`, `xml.rs`: shared build readers and extension rules. [seams](map/seams.md).
- `document/`, `config_values.rs`, `config_values/hcl.rs`, `config_values/sites.rs`, `iac.rs`, `iac/`, `kube.rs`, `literals.rs`, `zod.rs`, `declared.rs`: provider documents, config values, IaC and shapes. [documents](map/documents.md).
- `decisions.rs`, `decisions/`, `engine/decision_review.rs`, `decide.rs`, `decider/`: decision replay and opt-in decider. [decisions](map/decisions.md).
- `modules.rs`, `valkey.rs`, `postgres.rs`, `audit.rs`, `directory.rs`, `directory/`, `oidc.rs`, `oidc/`, `grant.rs`, `grant/`, `accounts.rs`, `accounts/`, `github_app.rs`, `github_app/`: cloud configuration, services, identity and grants. [cloud](map/cloud.md).
- `snapshot.rs`, `snapshot/`: snapshot store and generations. [snapshot](map/snapshot.md).
- `ui.rs`, `ui/`: management console API and frontend. [console](map/console.md).
- `workspaces.rs`, `workspaces/`, `catalog.rs`, `proposals.rs`: named workspaces, catalog and proposals. [workspaces](map/workspaces.md).

## Console frontend (`ui/`)

[Build and bundle rules](../../ui/README.en.md), [console detail](map/console.md).

## Named workspaces (spec S5)

[Decisions and delivery](map/overview/named-workspaces-spec-s5.md), [workspaces](map/workspaces.md).

## Identities and formats

[Repository, symbol, call, contract and export identities](map/overview/identities-and-formats.md).

## Seams and what extends them

HTTP routing through evaluated Services, Compose and Ingress:
[prepared routing and presentation](map/contracts/http-infrastructure-665.md).

[Extension steps](map/overview/seams-and-what-extends-them.md) for kinds, packs, ecosystems,
documents, shapes, entry points, levels, config, MCP and CLI; [library and shared-reader
seams](map/seams.md). Read the relevant extension before changing it.

## Invariants the code relies on

[Storage, determinism, schemas, links, network and resolution invariants](map/overview/invariants-the-code-relies-on.md).

## Deployment (`deploy/`)

[Validation commands](../../deploy/README.en.md), [deployment detail](map/deployment.md).

## Tests (`tests/`)

[Harness, goldens and fixtures](map/overview/tests-tests.md), [test subjects](map/tests.md).

- A change under `docs/site/`, to `mkdocs.yml` or under `scripts/docs/` runs the site checks before it is done
  ([steps](../engineering/documentation-build.md)): `python3 -m venv .venv-docs`, then in it
  `python -m pip install --require-hashes -r scripts/docs/requirements.txt`,
  `npm ci --prefix scripts/docs --no-audit --no-fund`, `bounded mkdocs build --strict` and
  `bounded python scripts/docs/check.py`. The `Documentation` workflow (`.github/workflows/pages.yml`) runs the same on every PR.

## Split area files

[Navigation and byte budgets](map/overview/split-area-files.md). Prepare meaningful `## `
boundaries and use `scripts/split-agents <file>`; retain every entry.

## Known ceilings

Read the [limits by area](ceilings.md) when a limit is touched. Each `ponytail:` limit lists
its value and reason there. `tests/it/docs.rs` checks that every marked limit is named.
