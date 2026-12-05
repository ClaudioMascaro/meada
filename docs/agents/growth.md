# Where the code goes as it grows

Each family of code in this repository passes through stages. This page names them, the sign
that a piece of code has outgrown its stage, and the pattern it moves to next. It gives
direction: when a sign fires, the change that adds code also moves the code one stage on, or the
PR names the move as its follow-up issue.

The examples are files on `main` when this page was written. Sizes go stale; the command for each
sign does not. The last part, [What every stage keeps](#what-every-stage-keeps), holds the
judgement rules a change follows at any stage, what `cargo fmt`, `clippy`, the tests and the hooks
cannot check: the `code-review` skill and every per-ticket reviewer apply them to a diff.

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

1. **One file per language** implementing `LanguagePack` (33 methods, 29 with a default, in
   `src/lang/mod.rs`) and listed in `PACKS`. Today: `kotlin.rs` (2,338 code lines), `csharp.rs`
   (2,102), `java.rs` (1,682).
2. **Sign**: past 2,000 code lines, or a second concern with its own state (module discovery,
   receiver typing, value reading, type uses). **Next**: a folder of concerns behind the pack
   file, which keeps the `LanguagePack` impl as the facade. Today: `ts.rs` with `ts/globals.rs`,
   `receivers.rs`, `references.rs`, `types.rs`, `uses.rs`; `go.rs` with `go/build.rs`,
   `modfile.rs`, `values.rs`; `rust.rs` with `rust/` (six concerns); `python.rs` with
   `python/pyproject.rs`; `swift.rs` with `swift/manifest.rs` and `values.rs`. `ts.rs` still holds 2,702 code lines and `rust.rs`
   1,886: the move is half done when the pack file keeps more than the facade.
3. **Sign**: the same reading written in two packs. **Next**: a shared reader outside the packs,
   used by each. Today: `src/jvm/` (the Maven and Gradle readers, the Spring configuration
   reader with its injector, the file readers of the JVM forms), `src/dotnet/`, and `names.rs`
   with `src/names/` (the name questions every kind asks of a library name: `one`, `known`,
   `typed`, `spellings`, `declared`, `is_method`, shared with C#). A question a second ecosystem
   needs moves to `names.rs`, not into `jvm/`. An ecosystem's rule stays in `package/maven.rs`
   and a library form in its kind (`http/java*`, `channel/java.rs`); either one in `jvm/` is a
   finding, and so is a JVM reader a second module copies instead of sharing.
- At every stage a language pack holds syntax and value evaluation, no library table and no library form. A
  `&[&str]` or `[&str; N]` table in a pack is of one of three classes: `syntax` (the language's grammar:
  `FUNCTIONS`, `DECLARATION_KEYWORDS`), `runtime` (the language's own library that value
  evaluation passes through: string methods, environment reads, standard macros, collection
  callbacks, default imports, build constraints, and the methods of Java's `Class` that read a
  field by name, which the pack alone can find in the bytes behind a Unicode escape) or `exception` (a library table the pack keeps
  for a decided reason, below). The forms of the libraries a kind reads (web frameworks and HTTP
  clients, message brokers) live under the kind, one module per language
  (`http/<language>.rs`, `channel/<language>.rs`); a form may live in a submodule of that module
  (`http/rust/frameworks.rs`). A table or a form of a library in a pack is a finding, and the
  kind owns it. Six exceptions are decided. The Rust pack folds `Method::GET` constants at
  parse time (`METHOD_CRATES` and `VERBS`) and keeps them, `VERBS` being the one pack constant table
  a kind reads, besides the TypeScript pack's `GLOBAL_URL`, the callee it gives a two-argument
  `new URL` of the runtime global, which the file's own declarations decide; the Go pack folds `net/http`'s `MethodGet`-style constants the same way, gated on
  the file's `net/http` import (`METHODS` in `lang/go/values.rs`); and the Rust pack keeps
  `ROUTE_ATTRIBUTES`, because which attributes it emits as calls that decorate a function
  (`Call::decorates`) is a syntax decision a kind cannot take after the fact without a hook from
  pack to kind; the TypeScript pack keeps `RESPONSES` (`Promise`, `NextResponse`) and `INFERS`
  (`infer`, `output`, `TypeOf`) in `lang/ts/types.rs`, because it unwraps a handler's declared
  return type at parse time to reach the schema a type infers (`z.infer<typeof S>`, io-ts
  `t.TypeOf<typeof S>`), which no kind can do after the fact, and those are the words that walk
  reads. The Go pack reads the `env:"X"` and `envconfig:"X"` struct tags as environment reads
  (`tagged` in `lang/go/values.rs`, #618), and the Python pack reads the fields of a
  pydantic-settings `BaseSettings` class as environment reads (`settings_consts` in
  `lang/python.rs`, #619), because the read happens where the field is selected, which no kind
  can see after the fact. A pack may recognise the one call that reads the platform's
  environment, as a form and not a table: Java's and Kotlin's `System.getenv` (`getenv` in
  `lang/java.rs` and `lang/kotlin.rs`) and C#'s `GetEnvironmentVariable` (`ENVIRONMENT_READ` in
  `lang/csharp.rs`, which leaves the kind to decide whether the `Environment` is the
  framework's). The TypeScript pack also keeps Backstage's `config.getString('a.b')` and
  `getOptionalString` as an `exception` table (`CONFIG_READS` in `lang/ts.rs`, #617): the call
  is a config read the kind (`http/ts/config.rs`) looks up in `app-config*.yaml`. C# also keeps
  the trims of `System.String` (`TRIMS`) as runtime. The tables of known outside members
  (`LanguagePack::known_outside`) are runtime, apart from Swift's entry for Vapor's
  `RouteCollection`, the one exception. The test in `lang/mod.rs`
  (`every_str_table_in_a_pack_is_listed_with_its_class`) lists every such `&[&str]` table named
  by a `const` or `static` with its class (a `known_outside` table is a literal its method
  returns), so a new one is a decision visible in review: a table anywhere else in a pack is a
  finding.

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
- Across the stages, a kind's rule lives in its own files behind `ContractKind`. The engine, the
  items, the decisions, the trace, the entry points and the extraction loop of the index writer
  ask the seam (`contract::kind_of`, `shown`, `serves`, `place` and the other free functions) and
  import no kind module; a hook added to one of them, or a kind's step added to the extraction
  loop, is a finding. A behaviour every kind needs is a trait method with a default. The only
  places a kind is named outside its files are what cannot be a question: a stored field, the
  manifest and tsconfig rows the index writer stores as the stored format, the phrase in the MCP
  `search` doc string, a variant of `entry::EntryKind`, a reader in `document`.

## Package ecosystems (`src/package.rs`)

The registry stage is here too: the `Ecosystem` trait and `ECOSYSTEMS` (`Npm`, `Pypi`, `Cargo`,
`Go`, `Maven`, `Nuget`, `Swiftpm`), one module each under `src/package/`.

1. **One module per ecosystem** behind `Ecosystem`. Today: `package/cargo.rs`, `go.rs`,
   `pypi.rs`.
2. **Sign**: an ecosystem reads a second file form (a lockfile, a workspace manifest) or passes
   2,000 code lines. **Next**: a folder for it. Today: `package/npm/`, `package/swiftpm/`.
- The shared package steps ask the trait, and the index writer asks the seam's free functions
  (`programs`, `inherit`, `is_manifest`, `read_manifest`); neither imports an ecosystem module
  nor names an ecosystem, and an arm for one added to the shared code is a finding.
  `src/package.rs` itself holds 2,050 code lines: its shared steps are
  the next candidate for the core-passes split below.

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
- At every stage, a decision that more than one surface makes (console, node, CLI, browser),
  such as access, visibility or text validation, is one function in `meada-core`. Every surface
  calls it; the browser reaches it through the WebAssembly export (`meada-core/src/wasm.rs`),
  needed only when the browser decides too. Today: `meada_core::effective::effective` (the
  console calls it and the browser reaches it through the export) and the functions in
  `meada_core::named` (the name, description and message checks, and the access helpers such as
  `visible`). A second copy, in TypeScript or another Rust module, is a review finding.

## What every stage keeps

### Marked or absent

Every provider, consumer and link Meada writes carries the marks of how it was read, and its
level is computed from them in one place, `meada_core::marks`: a reader, or the linker of a link
(`Link`), records what it saw and names no level. A provisioning link (`Provision`) is the
exception: `src/iac/provision.rs` names its level from the provisioner's form and the use's
level. A new way of reading is a new row of `Pair`, with its fact and its level, and its row on
the stability page; `exact` comes only from a row that gives it. A debug assertion in
`Engine::export` holds each exported link that is not `ambiguous` to the level its marks and its
two ends give. It skips a link when two records at one end have different levels, or when its
provider's site holds records its kind's rule (`link_candidate`) reaches none of, as a dependency
pattern's or an alert matcher's: a linker rule that reaches a provider of another name goes into
its kind's `link_candidate` too, or its links go unchecked. `tests/it/marks.rs` holds that every
pair is in an export golden.

A link, provider or consumer Meada cannot place with certainty stays out of the map (spec #24,
user story 22). A wrong `exact` link and a provider at a wrong path are the worst failures: an
agent believes them and acts on them. A missing one is an open item that a person or `meada
decide` closes. A rule that cannot tell yields nothing, or a name match at `inferred` or
`ambiguous`; a guess never becomes `exact`, a provider or a consumer. In an export golden, read
each changed level, target, provider and consumer with `cargo run --example golden_diff`.

Where Meada emulates another tool through a library (Terraform through `hcl-rs`), each value the
library represents otherwise than the tool (precision, a zero's sign, a set's order, how a null
or a collection shows as text) is converted exactly or left unresolved. For Terraform,
`tests/terraform-oracle/` computes the tool's own answer with HashiCorp's HCL and cty libraries:
add the case to `cases.tsv` (one expression) or a directory under `modules/` (a variable, a
module argument, an override file) and run `go run .` there. `recorded.jsonl` beside them holds
names the tools themselves gave in `console` (Terraform and OpenTofu, run by the black-box rounds
of #754): `want` changes only with the tool run again, and a `mark` that leaves `=` is an exact
name lost, which the PR names.

When Meada emulates a tool that has a fork reading the same files (Terraform and OpenTofu), a
rule is checked against both. Where they differ Meada follows Terraform (#740), an exception
to "certain or absent" (the fork's reader may be right) that covers what Terraform reads: a
variable with a block in a file only OpenTofu reads (`.tofu`, `.tofu.json`), declaring or
overriding, has no whole Terraform answer to follow, and is unresolved where the two rules
differ; declared in a file Terraform reads, it is Terraform's reading where OpenTofu refuses the
directory (#767). The difference is a `ponytail:` comment at the rule that follows Terraform.

### Exactly N, only X

A test that proves "exactly N" or "only X" asserts over the whole output (every line of the
stream, every row of the answer), then checks each item's shape. A count over a pre-filtered
subset proves only that subset. In #451, counting the `ui: directory: unreadable` lines missed
the pre-authentication audit line a refused write also printed; the strict test counts every
`ui: ` line against reads plus picker plus writes and checks each line's shape. No lint can tell
which filter hides the criterion, so this is a reviewer's rule.

### Probes

A change to resolution, a contract kind or a language pack is checked against every probe that
applies to it. Each applicable probe has a fixture case in the change's tests; a missing one is
a review finding.

- **Hidden names.** Every binding form that rebinds an outer name hides it in its scope: in
  Python `with ... as`, `except ... as`, `:=`, comprehension targets, lambda parameters,
  `global` and `nonlocal`, `match`/`case` captures, an import inside a function or class,
  compound targets (unpacking, `self.x` inside one), names a closure captures; in TypeScript
  parameters, `catch` bindings and destructuring; in Rust a shadowing `let` (also inside a
  block, a loop or a closure), function, nested `fn` and closure parameters, `for`, `match`,
  `if let` and `while let` patterns, and a `let mut` or a plain assignment (a reassigned name is
  no constant). A call after the rebinding resolves through the inner binding, or by name
  match, and never to the outer definition. In Rust an inline `mod {}` is a scope boundary: its
  body sees by bare name its own items and the `use`s inside it, never the enclosing file's
  items or `use`s (those take `super::`). Values and types/modules are separate namespaces: a
  `let` or a parameter leaves a path head (`a::f`) bound as before, and a `fn` leaves a `mod` of
  the same name bound as before.
- **Opaque outside.** A base class or a receiver whose class comes from outside the repository
  stays opaque: its members resolve to nothing, and reaching it before a repository class in the
  method order leaves the member unknown. The one exception is a base the pack lists among its
  known outside members (`LanguagePack::known_outside`: `Serializable`, `Comparable`,
  `IDisposable`, `Hashable`), opaque only for the names it declares: for any other name its
  family resolves as one without bases. A change to the rule has a fixture case with a listed base, a listed name and an unlisted base.
- **Unread mounts.** A router, blueprint or URLconf whose mount Meada does not read (an import
  that does not resolve, an `include()` or `include_router` whose argument cannot be read)
  yields no provider for that mount: its routes are neither guessed at the root nor under a
  guessed prefix.
- **Name-matched hops.** A call resolved only by a name match (`inferred` or `ambiguous`) never
  feeds a contract, since it may be on any object or reach another function: wrapper expansion
  and the value flow that finds routers and clients (through constants, arguments and return
  values) climb `exact` hops alone. The one exception is a C# extension method called on a
  receiver (`x.M()`), which the resolver keeps a name match only because it does not look the
  extensions up: the value flow takes it when the static class declaring it is in scope of the
  call by its name, as the compiler binds it (`Resolver::extension_callers`).
- **Unreadable parts.** A path or prefix with a part that cannot be read (an unfolded template or
  f-string hole, a parameter, an environment read) yields no provider, never a `{}` segment. A
  parameter written in the literal (`:id`, `{id}`, `<int:id>`) stays one.
- **Composed operators.** A change that types a value through a new chain operator (`?`, `.await`,
  `!!`, `?.`, an unwrap) adds a test that combines it, in both orders, with every operator the
  same pack already reads. A combination the change does not type stays a name match (`inferred`
  or `ambiguous`), never `exact`: #435 typed `?` and `.await` apart, and `f()?.await.port()` with
  `fn f() -> Result<Cfg>` linked `exact` to `Cfg.port`. This is review guidance, not a mechanical
  check.
- **Same-route negatives.** A check that decides its answer by following routes (a name through
  locals, a module argument, a declared type, an override) tests the negative case on each
  route it follows: #720 kept a list exact only in a local, and a typed variable and an override
  turned a set into a list unseen.
- **Guards by absence.** A check that allows an answer because something is absent (no call of
  a name, no file that spells it, no other definition) lists every route by which the thing is
  there unseen, with a negative case on each: a file that keeps no facts (past its budget, not
  parsed), the language's other spellings of the name (an escape, a character the compiler
  drops, a method reference, a string), another API with the same effect, a file of another
  language. A route the check does not see is a `ponytail:` limit in the code, never silence. #775 read
  reflection off the names of calls: three verifier rounds found a method reference, a Unicode
  escape, a dropped character and a file past its budget, each a wrong name.
- **Budget of new work.** Work a change adds to a walk (a second read, a check at each site, a
  fold at each cycle) says which budget it spends, and has a test where that budget runs out:
  every answer the walk gave before is still given. #886's cycle check spent the file's shared
  `EVAL_BUDGET`, and a file of heavy cycles lost 821 of the 4,500 sides it had.

### Equivalence tests

A test that holds two paths to the same answer (a partial read against reading every row, a
fast path against a slow one) or checks an oracle is itself checked by one mutation in the path
under test that turns it red. The PR names that mutation and the test it turned red. A switch
that changes only part of the path leaves the rest comparing the code with itself: in #396 the
`with_every_row` switch changed only `Engine::partial`, so the `search` kinds `symbol`,
`community` and `duplicate`, the contract-site spans, the `context` community line and the trace
starts could not fail. No tool checks this; a PR without the mutation is a review finding.

A case for a conversion boundary (a declared type, a module argument, an override) uses a value
the conversion changes (unsorted, with a duplicate) and a name that depends on the value; a rule
the oracle models by hand names its source, the file and function of the emulated tool, where
the model lives. In #720 and #740 one-element defaults hid a set's sort and duplicates, and an
override rule modelled from the same reading as the code agreed with it.

A new test that compares Meada with an oracle is mutated on its expected side too (add an exact
line the oracle does not give, drop one) and seen to fail, not only the code under test: in #720
the verdict skipped the exact lines beside a pattern line, and no mutation of the fix could show it.

Code that skips, caches or narrows work (a kept group, a fast path, a cache hit) also carries
one test that goes red when the path is forced off (it keeps nothing, caches nothing), because
equivalence tests pass with the optimization disabled: the answer is right, only slow. In #391
a refresh that kept no group passed every test until `a_refresh_does_not_parse_a_kept_group_again`
went red with `kept_groups` forced empty. The PR names that mutation and the test it turned red,
and a PR without them is a review finding, not a mechanical check.

### Check tests

A test that checks a rule over files, data or output (a docs check, a lint, a validator) ships
with one case that makes it fail: a fixture that breaks the rule or a mutation of the input. The
PR names that case and the test it turned red. A check that scans a set must also fail when the
set is empty. #581 shipped a check with no negative fixture test of the failure path, and the
review proved it by hand-mutating a map file; #595 got its `> 0` guard only after
review. No tool checks this; a PR without the failing case is a review finding.

### Hostile input

A reader of a file the repository holds (a provider document, a config, a source file) treats
its bytes as **hostile**: a crafted file ends as a `meada status` line or an open part, and
indexing carries on.

- Recursion over nested input stops at a depth limit; deeper parts are open, or the file is
  unreadable at that line.
- Evaluation visits each node once: a value read through a chain (`a().b().c()`, a `+` fold, a
  wrapper's arguments) costs the chain's length, never a factor per link, so a chain up to the
  depth limit stays cheap. A unit test feeds such a chain and bounds its time, as the
  `*_in_linear_time` tests do. Its input is sized so the linear path runs in under a twentieth
  of the bound in a local debug build (CI runners are several times slower and run the suites in
  parallel), and is also large enough that a quadratic variant of the code under test exceeds
  the bound. The implementer reports the measured time, and the PR says which mutation was
  tried and how long it took. A new language pack adds its row
  to `chained` in `tests/it/hostile.rs`, which feeds every pack a chain of locals on call
  results.
- Expansion (aliases, `$ref`s, variable substitution) is charged to a budget per file, and
  substitution runs once over the original text.
- An estimate that gates evaluation (`iac::cost`) is an upper bound of what evaluating makes.
  Each charge says in a comment why it covers the real output. A change to one is reviewed by
  hunting the cheapest input it would let past its bound: an expanded argument (`f(x...)`), a
  value shown longer than its counted bytes (a number), an element that costs nothing (a
  template of no text), a literal costed once. A unit test feeds such an input and expects the
  refusal, and a change that tightens a charge also tests that an input the old charge accepted,
  and Meada evaluated right, is still accepted (#716, #764).
- A path read from a file or a config stays inside the repository root: relative, without `..`,
  and through no symlink.
- Each limit is a named constant with a `ponytail:` marker that gives its reason
  (`tests/it/docs.rs` checks that a `const` named `MAX_*`, `*_MAX`, `*_LIMIT` or `*_CAP` carries
  the marker, and that no two share a name), and a unit test feeds it an input past the limit.
- A manifest or configuration reader reads a file of `lang::MAX_BYTES` built to explode (many
  keys, deep nesting, wide fan-out) in bounded time and bounded memory, and returns a bounded
  size; a value is copied after it is charged, never before. A new reader, or a reader that
  gains a table or key, adds or extends its row in `probes` in `src/package/hostile.rs` (which
  also bounds the heap each row holds, `HEAP`), so the probe exercises the new keys at
  `lang::MAX_BYTES`, including a scan of every entry for each entry.

### Service deadlines

Every call to an external service (Postgres, Valkey, the store, GitHub, an identity provider) on
a request path, in a poll or in a job runs under a client-side deadline. Background and
retryable work is not exempt: a call that never returns holds the job, and the lock it took,
forever.

- Postgres bounds its call by `postgres::Config::bound(n)`, with `n` the statements it runs
  (a transaction's begin and commit count).
- Outbound HTTP goes through `modules::agent(timeout)` with the module's configured timeout.
- Other async calls (Valkey, the store, status probes) go through `modules::within(bound, ask,
  timeout)`, where `bound` is the duration and `timeout` builds the timeout message.
- A new service brings its bound with it. A call outside a deadline is a review finding.
- A new failure answer from a service inside a loop over candidates (installations, credentials,
  peers) says whether it ends the loop, passes to the next candidate or fails the run, and a test
  asks the second candidate.
- A header with more than one form (`Retry-After`: delay-seconds or HTTP-date) is parsed in every
  form or read by presence.

### Waits inside one process

Work that waits for other work of its own process (a refresh in flight on another thread) waits
with no timer: on a `Condvar`, a channel or a join, or, where the wait goes through a timed
mechanism (SQLite's busy handler), for as long as that work is in flight. A timeout bounds only
a wait on another process or a service, whose progress this process cannot see.

In #704 the calls of one `meada mcp` server waited for its own refresh on SQLite's 10 s busy
timeout: a refresh longer than the timer failed every call behind it. One fix moved the
refreshes to a `Condvar` (`FLIGHTS` in `src/index.rs`) but left the statements of a call's open
and queries on the timer, and the same reply came back until they got a busy handler that waits
while a refresh is in flight (`wait`). A wait that breaks this is a review finding. One is left
from #704 to move off the timer: a run's own commit still waits 10 s for the reads other calls
have in flight, and one read longer than that fails the run, and the calls sharing it, with
`database is locked`.

### Claims the diff adds

Every item a spec and its ticket ask for is implemented, or reported as blocked. Check each claim
a diff adds at its source, never against the ticket's wording:

- A citation (a file, a constant, a test, "X derives from Y") is opened and confirmed at the
  cited place.
- A rule is checked by asking which action clears it: read the code or the test that produces
  or guards the artefact (for a `docs/agents` file, the test in `tests/it/docs.rs` that reads
  it; for `docs/reference/`, `tests/it/grammar.rs`). "Re-bless" with no producer found, or a
  sentence placed where that test expects other text, is a finding.
- A cause or a cost (a doc, a code comment or a PR body saying why a run failed, or how much a
  change costs) is traced to the run or the test that isolates it: the verifier's report, a
  measurement with its commit, build, case and numbers. One that nothing isolates is worded as
  a reading of the code. A draft of #704's PR body, and a doc beside it, gave as fact the
  cause of a failed run whose report named two candidate paths and confirmed neither.
- A resolution the diff adds (a call or a link that newly resolves, a level that rises) names
  the proof input that shows it: the flow of `prove-meada`, or the corpus entry, and the file.
  A form with none says so in the PR body's Evidence, beside the tests that stand for it: the
  E2E judge holds a new flow with no input unproven. The judges of PRs 863 and 872 found forms
  whose one input, this repository's own fixtures, another fixture's names refused (#894 asks
  for a neutral one).
- A documented class (a `ponytail:` comment, a doc comment, a test name) is worded as narrowly
  as its tests: it lists the syntactic positions they cover, or they cover every position its
  wording names. #718 wrote "`*`, `+` or `?` with no operand" for three tested positions; after a
  group name or a group of flags Alertmanager refused the file and Meada kept its links `exact`.
- A reference the diff moves or reflows still sits next to the thing it names.
- A change to a skill or a harness script searches the skill's own texts for the behaviour it
  changes; a ticket premise they contradict is a finding.

### Docs move with the code

A change users can see (a language, a framework, a contract kind, a command or MCP behavior)
updates, in the same PR, the documentation capabilities page (`docs/site/pt/capabilities.md`,
with its `en` and `es` equivalents as `AGENTS.md` requires), the relevant guide or reference,
and `CHANGELOG.md` under its unreleased version. A change to what a pack or reader links
updates `docs/site/*/capabilities.md` and `docs/user-guide{,.en,.es}.md` together.

A change to what the code relies on updates, in the same change, the contract `README.md` of
each directory it touches (Interface, Invariants, Side effects), with its `README.en.md` and
`README.es.md`. A new directory gets its contract, and its parent's README links it.

- A value the index now stores (a table, a column, a field of a stored summary) changes the
  stored format. A diff that adds a form to a stored field and leaves `tests/golden/schema.txt`
  unchanged is a finding: a change to what is stored re-blesses it. The golden is built
  from the samples under `tests/fixtures/schema/` (`src/index.rs`), so the fix is a sample there
  that carries the new form, added or extended in the diff, and a re-blessed golden that shows it.
