# Where the code goes as it grows

Each family of code in this repository passes through stages. This page names them, the sign
that a piece of code has outgrown its stage, and the pattern it moves to next. It gives
direction: when a sign fires, the change that adds code also moves the code one stage on, or the
PR names the move as its follow-up issue.

The examples are files on `main` when this page was written. Sizes go stale; the command for each
sign does not.

## Measuring a sign

- **Code lines** of a file are the lines above its `mod tests`:
  `awk '/^mod tests/{exit} {n++} END{print n}' <file>`. Test lines are the rest.
- **An `impl` block's length**: the line of `impl X` to the line of the next top-level item.
- **Callers and reach**: `context` and `trace` on the `meada` server ([code-graph.md](code-graph.md)).
  A `const` or `static` (`contract::KINDS`, `lang::PACKS`) is not a symbol there: grep it.
- **Concerns**: the groups of fields and functions that change together. Two groups that never
  touch each other's state are two concerns.

The default line sign for any file is 2,000 code lines. A family below may set its own.

## Moving a stage

- One move per PR, behaviour unchanged: the goldens under `tests/golden/` stay as they are, and
  the existing tests pass untouched except for their `use` lines.
- The parent file keeps the public names (a facade); callers do not change in the move.
- A new folder gets its contract `README.md` (Interface, Invariants, Side effects) in pt-BR with
  `README.en.md` and `README.es.md`, like `src/lang/README.md`, and its parent's README links it.
- Move first, then improve: renaming or reshaping in the same commit as a move hides both.

## Language packs (`src/lang/`)

1. **One file per language** implementing `LanguagePack` (33 methods, 30 with a default, in
   `src/lang/mod.rs`) and listed in `PACKS`. Today: `kotlin.rs` (2,338 code lines), `csharp.rs`
   (2,102), `java.rs` (1,682).
2. **Sign**: past 2,000 code lines, or a second concern with its own state (module discovery,
   receiver typing, value reading, type uses). **Next**: a folder of concerns behind the pack
   file, which keeps the `LanguagePack` impl as the facade. Today: `ts.rs` with `ts/globals.rs`,
   `receivers.rs`, `references.rs`, `types.rs`, `uses.rs`; `go.rs` with `go/build.rs`,
   `modfile.rs`, `values.rs`; `rust.rs` with `rust/` (six concerns); `python.rs` and `swift.rs`
   with their manifest and value readers. `ts.rs` still holds 2,702 code lines and `rust.rs`
   1,886: the move is half done when the pack file keeps more than the facade.
3. **Sign**: the same reading written in two packs. **Next**: a shared reader outside the packs,
   used by each. Today: `src/jvm/` (the Gradle and Maven layout Java and Kotlin share),
   `src/dotnet/`, `src/names/`.

## Language-specific state in shared code

The resolver (`src/resolve.rs`) is shared by every pack, yet `Resolver` holds 78 fields, 9 of
them `ts_` state and about a dozen per-language switches (`members_in_scope`,
`drops_external_uses`, `extension_methods`, `qualified_types` ...).

1. **A switch on the shared type** is where a language difference starts.
2. **Sign**: a second switch for the same language, or a field read only when one language is
   on. **Next**: the pack supplies the behaviour (Strategy): a `LanguagePack` method, or a
   per-language rules value the pack returns, read by the shared code. Today: `src/resolve/ts.rs`
   took part of the TypeScript logic out of `resolve.rs`, while its state stayed on `Resolver`.
3. **Sign**: the state of one language grows past a handful of fields. **Next**: that state
   becomes its own type, owned by the pack's module and held by the resolver as one field.

## Contract kinds (`src/contract.rs`)

The registry stage is already here: the `ContractKind` trait and `KINDS`
(`Http`, `Resource`, `Channel`, `Packages`, `Image`, `Alert`, `Ci`).

1. **One file per kind** implementing `ContractKind`. Today: `src/ci.rs`.
2. **Sign**: the kind reads more than one language or source. **Next**: the kind file is the
   facade and each language or source is a submodule. Today: `src/channel.rs` with
   `channel/java.rs`; `src/alert.rs` with `alert/config.rs`, `pcl.rs`, `regexp.rs`.
3. **Sign**: a language submodule reads two forms (routes and clients, code and config) or
   passes 2,000 code lines. **Next**: a folder per language. Today: every language of `src/http/`
   (`http/ts/` with `clients.rs`, `config.rs`, `backstage.rs`; `http/java/` with `clients.rs`,
   `declarative.rs`; `http/swift/` with `client.rs`, `hummingbird.rs`, `vapor.rs`).
- Across the stages, a behaviour every kind needs is a trait method with a default in
  `ContractKind`, never a match on a kind's prefix outside its own module.

## Readers of a source (`src/iac/`, `src/image/`, `src/kube/`, `src/document/`)

1. **One file per format** under its family, called from the family file. Today:
   `iac/cloudformation.rs`, `iac/serverless.rs` (1,074 code lines), `image/dockerfile.rs`.
2. **Sign**: a format reads several sub-forms or passes 2,000 code lines. **Next**: a folder per
   format. Today: `iac/workload/ecs.rs`, `iac/actions/`, `iac/mapping/`.
3. **Sign**: the family file itself holds a format's logic beside the dispatch. `src/iac.rs` has
   3,436 code lines and its own Terraform evaluation. **Next**: the family file keeps the
   dispatch and the shared types; that format moves to its own folder like the others.

## Core passes: engine, index, resolver, trace

1. **One type with one `impl`**. Today: `src/engine.rs` (`Engine`, 2,353 code lines),
   `src/index.rs` (3,590), `src/resolve.rs` (7,492 code lines, `impl Resolver` from line 523 to
   4,209).
2. **Sign**: an `impl` block past 1,000 lines, or methods that group into phases that call
   inward only. **Next**: split the `impl` by phase across child modules (Rust allows `impl X` in
   any child module of the type's file). Today: `engine/decision_review.rs` (`impl Engine`),
   `resolve/ts.rs` (`impl Resolver`), `trace/affected.rs` (`impl Graph`).
3. **Sign**: a phase reads and writes a set of fields no other phase touches. **Next**: that phase
   becomes its own type (Extract Class) and the passes run in sequence over shared input
   (Pipeline). The type keeps the order of the passes, the passes keep their state.

## Messages (`src/msg.rs`, `meada-core/src/msg.rs`)

`src/msg.rs` is one `Msg` enum of 537 variants and one `text()` match of about 4,600 lines, each
arm carrying English, pt-BR and Spanish; 67 files under `src/` use it.

1. **One enum and one match**, fine while a reader can hold it.
2. **Sign**: past 150 variants, or variants that belong to one area (CLI help, `decide`,
   workspaces, console, cloud features). **Next**: one message enum per area in `src/msg/<area>.rs`,
   each with its own `text()`, sharing the `pick` of the language. Variants behind a cargo feature
   move with their feature.
3. **Sign**: a fourth language, or translators who do not write Rust. **Next**: a message catalog:
   the enum keeps typed keys and arguments, the text per language lives in data files read at
   build time.

## The CLI (`src/main.rs`)

`main()` is 582 lines (from line 669): it localizes every subcommand's help with
`mut_subcommand` and dispatches each command inline.

1. **A clap derive and a match in `main`**.
2. **Sign**: `main` past 150 lines, or a command's body past 30. **Next**: one function per
   command (Command pattern), `main` only parses, localizes and dispatches. Today: `workspace`,
   `workspaces`, `github_app`, `pull` are already functions.
3. **Sign**: the command functions pass 1,000 lines together. **Next**: `src/cli/` with a module
   per command, and the localized help built from one table instead of one `mut_subcommand` per
   command.

## Tests

1. **Inline `mod tests`** at the end of the file.
2. **Sign**: the test lines of a file pass its code lines, or 1,500. **Next**: test files under
   the module: `mod tests { mod oracle; mod retype; ... }` with the files in `<module>/tests/`.
   Today: `src/iac/tests/` (`oracle.rs`, `retype.rs`, `shapes.rs`, `tofu.rs`). Waiting:
   `src/resolve.rs` (4,864 test lines inline), `src/index.rs` (1,581), `src/iac.rs` (2,376 still
   inline beside its test folder).
3. **Integration tests** in `tests/it/<subject>.rs`. **Sign**: a subject file past 3,000 lines.
   **Next**: `tests/it/<subject>/` with a file per group. Waiting: `tests/it/conformance.rs`
   (13,783 lines, 141 tests).

## Crates and features

1. **A module of the binary**.
2. **Sign**: the module is needed by the console through WASM, or must stay deterministic and
   free of I/O for a second consumer. **Next**: it moves to `meada-core`. Today:
   `meada-core/src/export.rs`, `render.rs`, `search.rs`, `trace.rs`.
3. **Sign**: a module serves only the cloud deployment. **Next**: behind its cargo feature in
   `src/lib.rs` (`accounts`, `snapshot`, `valkey` ...), checked by `scripts/clippy-features`.
