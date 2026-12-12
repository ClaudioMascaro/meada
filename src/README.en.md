# Engine, CLI and MCP server

The CLI and both MCP transports share the query engine. Language and contract adapters feed the index.

## Interface

The optional export of local declarations preserves the manifest field and separates declaration from resolution. [`engine.rs:Engine.export_with_package_evidence`](engine.rs)

The engine provides search, context, trace and export. The server exposes the three queries over stdio or HTTP. `[engine.rs:Engine]` `[mcp.rs:serve]` `[mcp.rs:listen]`

## Invariants

In server mode the engine opens existing indexes for reading. In local mode it refreshes peers before the primary repository. `[engine.rs:open_manifest]` `[engine.rs:refresh]`

Each reader records the marks of how it read a provider or a consumer, always through a pair of the closed list. The index keeps the marks in the `marks` column of `contracts`, joins the marks of equal rows and writes the level of each named side from them. `[contract.rs:Found]` `[index.rs:side_level]`

A linker assigns a link (`Link`) no level, and a side has no cap. Each link records the mark of the form it matched by and, where there is one, the mark of its target, hop or choice; a link a decision chose records the decision. Its level comes from those marks and the levels of its two ends. Once built, a link changes only by `add`, which can only lower its level, and by `contest`, which sets it to `ambiguous`. In debug builds the export checks the level of every link that is not `ambiguous` against its marks and its ends, and skips a link when two records at one end have different levels, or when its provider's site holds records its kind's rule reaches none of (a dependency pattern, an alert matcher). `[engine.rs:ends]` `[contract.rs:Link]`

## Side effects

Indexing writes SQLite. The HTTP listener opens a socket and the stdio transport uses the process streams. `[index.rs:refresh]` `[mcp.rs:listen]` `[mcp.rs:serve]`

In local mode, `meada decide` can write `meada.decisions.toml` after checking the destination. `[decide.rs:open]` `[decisions.rs:save]`

## Components

- [accounts](./accounts/README.en.md)
- [alert](./alert/README.en.md)
- [channel](./channel/README.en.md)
- [config_values](./config_values/README.en.md)
- [contract](./contract/README.en.md)
- [decider](./decider/README.en.md)
- [decisions](./decisions/README.en.md)
- [directory](./directory/README.en.md)
- [document](./document/README.en.md)
- [dotnet](./dotnet/README.en.md)
- [engine](./engine/README.en.md)
- [github_app](./github_app/README.en.md)
- [grant](./grant/README.en.md)
- [http](./http/README.en.md)
- [iac](./iac/README.en.md)
- [image](./image/README.en.md)
- [index](./index/README.en.md)
- [jvm](./jvm/README.en.md)
- [kube](./kube/README.en.md)
- [lang](./lang/README.en.md)
- [names](./names/README.en.md)
- [oidc](./oidc/README.en.md)
- [package](./package/README.en.md)
- [resolve](./resolve/README.en.md)
- [resource](./resource/README.en.md)
- [snapshot](./snapshot/README.en.md)
- [trace](./trace/README.en.md)
- [ui](./ui/README.en.md)
- [workspaces](./workspaces/README.en.md)

## Verification

From the repository root, run `cargo test -p meada`.
