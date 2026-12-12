# meada-core · Rust

Types and operations for manifests, identities, permissions and exports.

## Interface

The `lockfiles[].direct` field associates direct npm registry versions with each compatible `package.json`. [`export.rs:DirectPin`](export.rs)

The optional export of local declarations preserves the manifest field and separates declaration from resolution. [`export.rs:PackageEvidence`](export.rs)

For JS and TS, `meada export --package-evidence` lists each file that imports or loads a literal dependency name from the nearest indexed `package.json` in `package_evidence.imports`. It skips qualified declarations and omits the field when empty. The list can include types and tests. It proves neither resolution, execution nor absence. [`export.rs:PackageImport`](export.rs)

Validates TOML entries, compares versions, authorizes changes and parses index exports. The `wasm-bindgen` feature exposes these operations to the browser. `[manifest.rs:validate]` `[workspace.rs:diff]` `[authorize.rs:authorize_entries]` `[export.rs:Export]` `[lib.rs:wasm]`

The manifest also models an HTTP base selected by environment variable (`[[base_url]]`), the container environment path in Helm values (`[[helm_env]]`) and the channel client call that supplies the topic (`[[channel_client]]`). `[manifest.rs:BaseUrl]` `[manifest.rs:HelmEnv]` `[manifest.rs:ChannelClient]`

A mark (`Reading`) records one way a provider or a consumer was read: the origin, the variant, the detail and where to check it. The closed list of origin and variant pairs, with each pair's fact and level, and the function that gives an item's level from its marks live in `marks.rs`. `[export.rs:Reading]` `[marks.rs:Pair]` `[marks.rs:level]` `[marks.rs:link_level]`

## Invariants

The browser uses import validation, which accepts other manifest sections when validating entries. The `owner` field accepts up to 256 characters. Authorization takes the role, grant and entries as inputs. `[wasm.rs:validate]` `[manifest.rs:validate_import]` `[manifest.rs:OWNER_MAX]` `[authorize.rs:authorize_entries]`

One function gives an item's level from its marks: the strongest mark of each fact, then the weakest of those. Each pair is a row of `Pair`, so a pair with no row does not compile. A pair the list does not know reads `inferred`, in a fact of its own. `[marks.rs:level]` `[marks.rs:Pair]`

## Side effects

WASM initialization selects the message language. The caller supplies manifest and export text. `[wasm.rs:init]`

## Verification

From the repository root, run `cargo test -p meada-core --features wasm-bindgen`.
