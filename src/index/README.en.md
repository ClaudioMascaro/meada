# Index value cache

Value cache that avoids reanalyzing unchanged files during index refresh.

## Interface

The optional export of local declarations preserves the manifest field and separates declaration from resolution. [`evidence.rs:read`](evidence.rs) The `fingerprinted` state means only the digest is available, as for `Cargo.lock` and `go.sum`. The `lockfiles[].direct` field associates direct npm registry versions with each compatible `package.json`. On a local checkout, Yarn Berry pins require an explicit workspace npm descriptor and a matching lockfile digest. Read-only indexes omit these pins. [`evidence.rs:berry_pins`](evidence.rs)

On a local checkout, Meada checks the digest of a v1 `bun.lock` before reading pins for named workspaces. The name and range must match the manifest. A nested entry for the same package blocks the association. The default export and the stored index stay unchanged. [`evidence.rs:checked_bytes`](evidence.rs)

The index opens its cache on demand, looks up facts by path and key, queues new facts, and retains the needed entries after extraction. `[values.rs:beside]` `[values.rs:get]` `[values.rs:put]` `[values.rs:keep]`

`possible_calls` reads the calls written with the name of a symbol and not linked to it. `[leads.rs:possible_calls]`

`unread` reads the places the language packs saw and did not read, in the column `skipped` of `files`, and the calls of the files outside the graph. `[unread.rs:unread]`

`received` reads, once for each recipient and slot, the functions a call may run. The tables `handed` and `invoked` keep the two sides, and not the pairs. `[dynamic.rs:received]`

`members` says what a method implements and how many implementations the whole index has. The table `implementations` keeps the pairs, and not the calls. `[implementations.rs:members]`

The export reads from the index the outside modules of each call and the line it begins on, and `settle` only clears them from the calls that the links keep in the repository (a target, candidates or an import of one of its packages). `context` and `trace` do not read them. [`external.rs:read`](external.rs) [`external.rs:settle`](external.rs)

## Invariants

For JS and TS, `meada export --package-evidence` lists each file that imports or loads a literal dependency name from the nearest indexed `package.json` in `package_evidence.imports`. It skips qualified declarations and omits the field when empty. The list can include types and tests. It proves neither resolution, execution nor absence. [`evidence.rs:source_imports`](evidence.rs)

The key includes file bytes, language settings, pack and Meada build. A missing or unreadable cache yields a miss so the file can be parsed again. `[values.rs:key]` `[values.rs:get]`

An entry larger than 8 MiB of uncompressed JSON cannot be reused. The index reparses the file when those values are needed. `[values.rs:ENTRY_BYTES]` `[values.rs:facts_of]`

## Side Effects

Writes and prunes compressed entries in `values.db` beside the SQLite index. An in-memory index does not create that file. `[values.rs:FILE]` `[values.rs:beside]` `[values.rs:keep]`

## Verification

From the repository root, run `cargo test -p meada --test it freshness::a_refresh_over_the_values_cache`.
