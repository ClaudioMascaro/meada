# Resources used by code or declared in configuration

Resource contracts from AWS SDK calls and locations declared in indexed configuration.

## Interface

The operation table gives the service, naming key and direction. boto3 and JS/TS readers identify the client and arguments. The declaration reader resolves configuration selectors to indexed sites. `[aws.rs:OPERATIONS]` `[aws.rs:extract]` `[python.rs:sides]` `[ts.rs:sides]` `[via.rs:read]`

Looking up a site shows the resources it provides or consumes, the matching readers or writers, and the evidence for each link. `[via.rs:context]`

## Invariants

A linker assigns no level, and a side has no cap: the level of each side and each link comes from its marks, computed in `meada_core::marks`. `[../../meada-core/src/marks.rs:level](../../meada-core/src/marks.rs)`

In JS/TS the client and command must come from the same expected SDK package for the operation. In Python the client factory must match the service. `[ts.rs:sides]` `[python.rs:sides]`

When linking a reader to a writer, the link takes the weakest level of its form mark and its two sides, each side by its marks. A name obtained from the workload environment reaches the side as the `workload-env` mark, which puts the link at `inferred`. `[../resource.rs:link]` `[../contract.rs:environment_link]`

A side an SDK reader builds from a call records `sdk-call`, whatever resource kind the call takes. A resource declared in `meada.toml` records `resource-declaration`. A side named through a workload's environment gets `workload-env`/`value`, whatever the chart's environments say. `[../resource.rs:declare]` `[../contract/sdk.rs:marked]`

## Side Effects

Declaration resolution queries SQLite and appends matching sites to the in-memory export. SDK analysis uses previously extracted facts. `[via.rs:read]` `[aws.rs:extract]`

## Verification

From the repository root, run `cargo test -p meada --test it resources::`.
