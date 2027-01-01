# Stability

This document says what you can build on in the 1.x series and when a change to Meada needs a major version. It applies from 1.0: the 0.x series carries no stability promise, and any item here may change between 0.x releases.

Meada follows [semantic versioning](https://semver.org/). In 1.x, a change that breaks a frozen item ships only in a major version (2.0). An additive change ships in a minor version (1.x).

This document describes the default build (`cargo install meada`). The [cloud modules](cloud.md) exist only in builds with their feature and only add to the surface; none of them changes what is listed here.

## What is frozen

### MCP tools

These tools, always with these names. None of them writes. A minor version may add others, which do not write either.

| Tool | Parameter | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| `search` | `query` | string, required | | Name to look for, case-insensitive. |
| `search` | `kind` | string, optional | all | Restricts to one kind (list below). |
| `search` | `budget` | unsigned 32-bit integer, optional | 2,000 | Token budget of the answer. |
| `context` | `symbol` | string, required | | Symbol name, `<path>::<name>` or full identity; a resource (`resource::<kind>::<id>`), a channel (`channel::<broker>::<name>`), or a route (`http::GET::/orders`). |
| `context` | `budget` | unsigned 32-bit integer, optional | 2,000 | Token budget of the answer. |
| `trace` | `from` | string, optional | | Start: a symbol, a route (`GET /users/{}` or its contract), a call site or a process (`process::<entry point identity>`, `down` only). |
| `trace` | `changes` | string, optional | | `uncommitted`: start from the symbols the working-tree diff touches. It is the only accepted value today. |
| `trace` | `direction` | string, optional | `down` | `down` (what it reaches) or `up` (what reaches it). |
| `trace` | `budget` | unsigned 32-bit integer, optional | 2,000 | Token budget of the answer. |

- `trace` takes exactly one of `from` and `changes`.
- The default budget of 2,000 tokens is part of the surface. A token is an estimate: one token per four bytes of UTF-8 output.
- The `search` kinds: `symbol`, `contract`, `route`, `resource`, `channel`, `document`, `package`, `ci`, `drift`, `community`, `process`, `duplicate`, `ambiguous` and `unresolved`.

### Output grammar

The output of the tools is line-oriented text, and its grammar is specified in the [output grammar reference document](https://github.com/ClaudioMascaro/meada/blob/main/docs/reference/output-grammar.md) (in English, like the MCP surface). Frozen are:

- every line kind of each tool and the meaning of each of its fields;
- the link notation `→[level: reason]`, with the levels `exact`, `declared`, `inferred`, `decided` and `ambiguous`;
- contract identifiers, each starting with its contract kind: `http::`, `channel::`, `package::`, `resource::`, `ci::`;
- the footer of `trace` (`chain: <weakest level> · <n> hops · <n> repos · <n> tokens`);
- the note that ends an answer cut by the budget, with the exception of 1.8.0 described below;
- the token estimate.

A reader of the output skips the line kinds and fields it does not know: that is how a minor version adds something without breaking anyone.

### Command line

Commands and flags of the default build:

| Command | Flags |
| --- | --- |
| `meada index` | `--workspace <manifest>` |
| `meada status` | `--workspace <manifest>` |
| `meada export` | `--workspace <manifest>`, `--repo <identity>` |
| `meada mcp` | `--listen <address>`, `--workspace <manifest>` |
| `meada decide` | `--item <id>`, `--dry-run`, `--list`, `--prune`, `--decider`, `--show-request`, `--min-p <p>` |

`meada help`, `--help` and `--version` (`-h`, `-V`) are also covered.

- `--workspace`, `--repo` and `--listen` belong to [server mode](server.md). On `meada export`, `--workspace` and `--repo` go together; on `meada mcp`, `--listen` and `--workspace` go together, and `--listen` serves MCP over streamable HTTP, one endpoint per repository identity.
- `meada decide`: `--prune` does not combine with `--item`, `--dry-run` or `--list`; `--show-request` and `--min-p` apply only with `--decider`; `--min-p` ranges from 0 to 1 and defaults to 0.5.
- The decider's environment variables: `MEADA_DECIDER_PROTOCOL` (`decisions` or `chat`, default `decisions`); `MEADA_DECIDER_URL` (default `https://openrouter.ai` with `decisions`, required with `chat`); `MEADA_DECIDER_KEY` (required with `decisions`, optional with `chat`); `MEADA_DECIDER_MODEL` (default `typesafe/jev-1.14` with `decisions`, required with `chat`). See [Decisions](decisions.md).

### `meada.toml`

Every table and key. An unknown key is an error naming the file, the line and the key.

| Table | Key | Type | Note |
| --- | --- | --- | --- |
| `[[peer]]` | `repo` | string, required | The peer repository's identity. |
| `[[peer]]` | `path` | string, optional | A hint of where the clone is, relative to the root. |
| `[[peer]]` | `base_url_env` | list of strings, optional | Variables this repository reads the peer's base URL from. |
| `[serve]` | `hosts` | list of strings, optional | Hosts the repository answers on. |
| `[serve]` | `prefix` | string, optional | What the gateway adds in front of paths. |
| `[serve]` | `strip` | string, optional | What the gateway removes from the start of paths. |
| `[serve]` | `documents` | list of strings, optional | OpenAPI or AsyncAPI documents besides those found by file name, relative to the root. |
| `[[resource]]` | `kind` | string, required | Lowercase identifier (letters, digits and hyphens, starting with a letter). |
| `[[resource]]` | `id` | string, required | Not empty. |
| `[[resource]]` | `role` | string, required | `read`, `write` or `read-write`. |
| `[[resource]]` | `via` | list of strings, optional | Symbols (`<path>::<qualified name>`), IaC addresses or `<file>#<key path>`, with `[key=value]` selectors. |

See the [configuration](configuration.md).

### `meada.decisions.toml`

One table, `[[decision]]`, with these keys. An unknown key is an error.

| Key | Type | Note |
| --- | --- | --- |
| `kind` | string, required | `ambiguous-link` or `dynamic-url`. |
| `call` | string, required | The item's call site, as `meada export` names it. |
| `target` | string, required | `<provider repository identity>::<contract identifier>`. |
| `by` | string, required | `human` or the model id. |
| `p` | number, from 0 to 1 | Required when `by` is a model; forbidden when it is `human`. |

Each `call` appears in at most one decision; repeating it is an error.

### `meada.workspace.toml`

The workspace manifest of [server mode](server.md), read by the default build:

| Table | Key | Type | Note |
| --- | --- | --- | --- |
| (root) | `index_dir` | string, required | Where the indexes live, `<index_dir>/<identity>/index.db`. |
| `[workspace]` | `source` | string, optional | `file` (default) or `store`; `store` needs a build with the `generation-pointer` feature, and the default build refuses it with an error. |
| `[[repository]]` | `repo` | string, required | The repository's identity. |
| `[[repository]]` | `path` | string, required | Where the mirror is. |
| `[[repository]]` | `owner` | string, optional | The group (from the identity provider or a local account) that answers for the repository; entry metadata. |
| `[[repository]]` | `added_by` | string, optional | The GitHub login that added the entry; metadata. |
| `[[repository]]` | `added_by_time` | string, optional | When the console wrote `added_by`, `YYYY-MM-DDTHH:MM:SSZ` (UTC); metadata. |
| `[repository.serve]` | `hosts`, `prefix`, `strip`, `documents` | | As `[serve]` in `meada.toml`. |
| `[[repository.resource]]` | `kind`, `id`, `role`, `via` | | As `[[resource]]` in `meada.toml`. |
| `[[repository.peer]]` | `repo`, `base_url_env` | | As `[[peer]]`, without `path`. |

The sections of the cloud modules (`[valkey]`, `[snapshot]`, `[oidc]` and the rest) exist only in builds with their feature.

### The `meada export` format

A repository's export is indented JSON ending in a newline, with every list sorted: the same files give identical bytes. An empty top-level list is left out of the document, except `files`, `symbols`, `calls`, `providers`, `consumers` and `links`, which always appear; nested lists (`members`, `steps`, `contracts`, `fields`) are always written. The `format` field names the export format (1 today). It rises only for a change a reader of the previous format would misread; an added optional field does not raise it, so a reader of the export ignores the fields it does not know.

| Field | Content |
| --- | --- |
| `format` | The export format, 1 today. |
| `repository` | The repository's identity. |
| `commit` | The indexed commit; left out outside git, before the first commit and when nothing trustworthy is known. |
| `dirty` | Whether the checkout differed from `commit`; left out with it. |
| `files` | `path`, `hash`. |
| `symbols` | `id`, `span` (`path`, `start`, `end`), `hash`. |
| `calls` | `id`, `caller`, `target`, `level`, `candidates`, `span`, `narrowed`, `decorates`, `external` (`module`, `name`), `line`. Python, JavaScript and TypeScript calls have `external` (in the last two, the `name` `default` is the module as a whole), with one entry per module from outside the repository that the call may mean (several when more than one import may give the name), and a call without it is not shown to stay inside; an entry is no proof that the call leaves the repository, since in Python a module of that name in another folder of it is not looked for, and a name that another package of the repository lacks may still appear. `line` is the line on which the call begins in the file as it was indexed, like `span`, and comes only beside `external`. |
| `providers` | `contract`, `site`, `gateway`, `shape`, `marks`, `level`, `unread`. |
| `excluded` | The HTTP routes taken out of `providers` for being in a test file: each entry holds the provider as it was when taken out, plus `contradiction` and `pattern`. No later pass reaches the entry (an API document, a gateway form, the mark `handler`/`absent`), and a document that lists the same route still gives a provider of that contract. |
| `consumers` | `contract`, `site`, `via`, `shape`, `marks`, `level`, `unread`, `test` (`true` in a test file, left out otherwise); on a consumer of a CI contract, also `ref`, `with` and `secrets`, each left out when empty, and `absent` (`true`, left out otherwise) when no repository of the workspace provides the contract at its indexed commit; on a consumer at a CI job, also `permissions`, the declared block that governs the job (its own, else its pipeline's: a word or a map of levels), left out when none is declared or read. |
| `bindings` | `contract`, `exchange`, `pattern`, `site`. |
| `documents` | `path`, `format` (`openapi` or `asyncapi`), `version`, `contracts`. |
| `publishes` | `exchange`, `key`, `site`. |
| `packages` | `name`, `version`, `repository`, `directory`, `ecosystem`. |
| `dependencies` | `manifest`, `field`, `name`, `alias`, `range`. |
| `imports` | `site`, `specifier`, `name`, `level`, `how`, `target`. |
| `communities` | `name`, `members`. |
| `handed` | `recipient`, `slot`, `function`, `path`, `start`: a function given by name to a symbol. `slot` is the position of the argument, the key of an object written there (`0.done`) or the key of a table. |
| `invoked` | `recipient`, `slot`, `call`, `path`: a call that runs what the symbol received. |
| `implementations` | `member`, `implementation`: a method of a trait, an interface or a base class, and one that implements it. A method with a body that has another implementation is also its own. |
| `links` | `consumer`, `provider`, `contract`, `level`, `reason`, `marks`, `by`, `p`, `drift` (`missing`, `unchecked`). |
| `processes` | `entry_point`, `kind` (`route`, `export`, `channel` or `program`), `label`, `steps`. |
| `open_items` | Open items in the repository: `call`, `kind` (`ambiguous-link` or `dynamic-url`), `candidates` (all targets, sorted and unique), and `limit` when present. |
| `stale_decisions` | Decisions that do not apply: `call`, `target`, `cause` and `expected_kind` for `wrong-kind`. |
| `uses` | `contract`, `site`, `at`, `level` (`exact` or `inferred`). |
| `policy_grants` | `contract`, `site`, `at`. |

The fields of `shape` (`source`, `fields`, `open`, `scalars`, `declared`, `optional`, `guessed`) and of each step in `steps` (`depth`, `repository`, `level`, `via`, `node`, `reason`, `mark`, `candidates`, `contract`) are part of the format, and so are these values:

- `level`: `exact`, `declared`, `inferred`, `decided` and `ambiguous`;
- `shape.source`: an object with one key, `document`, `zod`, `literals` or `reads`, whose value is the file path;
- `drift.missing`: each path with its level; `drift.unchecked`: each path with the open path that covers it;
- `imports[].how`: `exports`, `types`, `module`, `main`, `path`, `outDir`, `moduleName`, `topLevel`, `crateName`, `modulePath`, `package` and `namespace`;
- `steps[].via`: `entry`, `call` and `link`;
- `steps[].mark`: `cycle`, `seen`, `ambiguous`, `unresolved`, `no-provider`, `produces`, `consumes` and `depth-limit`;
- `unread.cause`: `returned-value`, `parameter`, `client-base` and `other-part` on an HTTP call; `name-not-read` on a channel or a resource; `pattern-not-supported` on an image; `composite-action`, `reusable-checkout`, `no-checkout` and `checkout-elsewhere` on a CI step; `open-install` on a script that installs a package;
- `unread.count`: `no-path-read`, `none`, `one`, `several` and `not-counted`;
- `unread.unmatched`: `no-routes`, `no-method`, `no-path` and `fits-excluded`;
- `excluded[].contradiction`: `go-test-file` (the name ends in `_test.go`) and `test-file-name` (the other seven names);
- `excluded[].pattern`: `_test.go`, `.test.`, `.spec.`, `test_*.py`, `*_test.py`, `tests/`, `__tests__/` and `src/test/`; a file two names match takes the first in this order;
- The values of `stale_decisions[].cause` are `call-gone`, `item-not-open`, `wrong-kind`, `unknown-repository`, `target-gone`, `no-candidates`, `not-candidate`.

A provider or a consumer with no `level` carries `unread` in its place, which says why the name was not read, and `format` stays 1. `unread` has `cause`, where the reading stopped, and `count`: on an HTTP call, how many providers could answer (`no-path-read` when nothing of the path was read); otherwise, `not-counted`. `detail` is the name the cause carries (the callee of `returned-value`, the parameter of `parameter`). Only an HTTP call has the other three: `path`, what was read of the path, with `{}` for each part that was not, left out only when `whole` is `false` and nothing was read (it is `/` when a whole path has nothing after the base); `whole`, `true` when only a base can be missing in front of it (when it is `false`, an unread part at the start or the end can lack its `{}`); and `unmatched`, when `count` is `none`, the reason (`fits-excluded`: the call fits only a route of `excluded`). With `test_routes = true`, the repository takes no route out.

The new `meada_core::export::Cause` variants require a major version of the public crate:
they came with `meada-core` 2.0.0 (Meada 1.6.0). Rust
clients with exhaustive matches need arms for the new variants. JSON readers that ignore unknown
fields accept `open_items` in format 1. Readers that validate the previous set of causes need to
accept the new values.

#### Marks

Each provider, consumer and link carries `marks`, the list of how it was read, always written. A mark has four strings:

| Field | Content |
| --- | --- |
| `origin` | The statement the fact came from. |
| `variant` | How the reading came out. |
| `detail` | What exactly: the framework of a route; the callee of a call, or the form of a declarative client (`feign`, `retrofit`, `refit`); a configuration key. |
| `at` | Where a person opens to check it: the call that registers a route, or the call that subscribes a channel consumer, as the export writes a call; else the item's site, `path:line` or `path#key.path`. |

The marks of an item are sorted by `origin`, `variant`, `at` and `detail`, and an equal mark is written once. A provider or a consumer with a name (its contract is present and its kind does not hold it unresolved) also carries `level`, the level its marks give; the field is left out otherwise. `format` stays 1.

Each pair of origin and variant speaks to one fact. The level of a list of marks is the strongest mark of each fact, then the weakest of those.

| Fact | On | What it says |
| --- | --- | --- |
| `statement` | A provider, a consumer | The statement that makes the item exist was read. |
| `handler` | An HTTP provider | The code that serves the route. |
| `value` | A provider, a consumer, a link | The value the name or the base came through. |
| `target` | A link | Which provider the consumer reaches. |
| `form` | A link | How the two names meet. |
| `hop` | A package link | The import that reaches a symbol of the package. |
| `choice` | An image link | Which of several names a builder's pattern stands for. |

Pairs on a provider:

| Origin | Variant | Fact | Level | What was read |
| --- | --- | --- | --- | --- |
| `route` | `table` | `statement` | `exact` | A route registration in code, recognised by a table of names; `detail` is the framework. |
| `openapi-operation` | `literal` | `statement` | `exact` | An operation of an OpenAPI document. |
| `iac-route` | `literal` | `statement` | `exact` | A route of a deployment file. |
| `iac-route` | `overridable` | `value` | `inferred` | Its method or its path comes through a value that can be overridden. |
| `handler` | `absent` | `handler` | `inferred` | The provider's site is no handler (HTTP only). |
| `channel-call` | `table` | `statement` | `exact` | A produce or a publish call. |
| `asyncapi-channel` | `literal` | `statement` | `exact` | A channel of an AsyncAPI document. |
| `sdk-call` | `table` | `statement` | `exact` | A cloud SDK call, for a channel or a resource. |
| `resource-declaration` | `literal` | `statement` | `declared` | A resource declared in `meada.toml`. |
| `app-config` | `literal` | `value` | `exact` | A name read whole from the application's configuration, with one value. |
| `app-config` | `partial` | `value` | `inferred` | The configuration was read in part. |
| `app-config` | `several` | `value` | `inferred` | Read with several values, or as the values of a record. |
| `workload-env` | `agreed` | `value` | `declared` | The name comes from a workload's environment, and every environment of the chart gives the same literal. |
| `workload-env` | `value` | `value` | `inferred` | The name comes from a workload's environment in any other way. |
| `workload-env` | `decided-image` | `value` | `decided` | The value reaches the container through an image link a saved decision chose. |
| `ci-build` | `literal` | `statement` | `exact` | A build step that names its image. |
| `ci-build` | `template-pattern` | `statement` | `declared` | A wildcard written in a template's literal text. |
| `ci-build` | `pattern` | `statement` | `inferred` | Any other wildcard in the image's name. |
| `push-command` | `literal` | `statement` | `exact` | A push command of a script. |
| `push-command` | `pattern` | `statement` | `inferred` | The pushed name has a wildcard. |
| `compose-build` | `literal` | `statement` | `exact` | A Compose service with a build and an image. |
| `compose-build` | `overridable` | `statement` | `inferred` | Its image has a default that can be overridden. |
| `compose-build` | `pattern` | `statement` | `inferred` | Its image has a wildcard, from a variable with no default. |
| `manifest-package` | `literal` | `statement` | `exact` | A package a manifest declares. |
| `alert-rule` | `literal` | `statement` | `exact` | An alert rule. |
| `ci-callable` | `literal` | `statement` | `exact` | An action or a reusable workflow. |

Pairs on a consumer. `sdk-call`, `resource-declaration`, `asyncapi-channel`, `app-config` and `workload-env` are also written on a consumer, with the rows above:

| Origin | Variant | Fact | Level | What was read |
| --- | --- | --- | --- | --- |
| `call` | `table` | `statement` | `exact` | A client call, recognised by a table of names; `detail` is the callee, or the form of a declarative client. |
| `channel-receive` | `table` | `statement` | `exact` | A consume or a subscribe statement. |
| `helm-value` | `declared` | `statement` | `declared` | An image value a `helm_image` entry names. |
| `helm-value` | `undeclared` | `statement` | `inferred` | An image value recognised with no such entry. |
| `helm-value` | `pattern` | `statement` | `inferred` | The value's image name has a wildcard. |
| `workload-image` | `literal` | `statement` | `exact` | The image of a workload, written as a literal. |
| `workload-image` | `through-value` | `statement` | `inferred` | The image comes through a value. |
| `workload-image` | `pattern` | `statement` | `inferred` | The workload's image name has a wildcard. |
| `manifest-dependency` | `literal` | `statement` | `exact` | A dependency a manifest declares. |
| `script-command` | `table` | `statement` | `exact` | A command of a script that runs a package's program. |
| `script-install` | `literal` | `statement` | `exact` | A command of a script that installs a package by its name. |
| `import-statement` | `literal` | `statement` | `exact` | An import of a package a manifest declares. |
| `alert-route` | `literal` | `statement` | `exact` | A route of an alert configuration. |
| `ci-uses` | `literal` | `statement` | `exact` | A `uses` of a workflow. |

Pairs on a link. A link carries the mark of the form its two names met by and, where it has one, the mark of its target, its hop or its choice. A link that a saved decision chose for an open item carries the `decision` mark alone; an image link whose builder a decision chose keeps its form mark beside it. A link's `level` is the weakest of the level its marks give and the levels of its two ends; an end that is no record (a publish, the symbol a hop reaches, a repository) puts no bound. A link stays `ambiguous`, whatever its marks, when two or more candidates remain, or when the one that remains came from something Meada could not resolve: a computed Maven or SwiftPM coordinate, an import matched by a symbol's name because its package's entry was not found, a host for which a second Ingress rule or Service resolves to nothing. The level of a link changes after it is read only to fall.

| Origin | Variant | Fact | Level | What was read |
| --- | --- | --- | --- | --- |
| `host` | `literal` | `target` | `exact` | The host of the call's URL is one a repository serves. |
| `chart-pair` | `table` | `target` | `declared` | A chart pairs the call's base variable with the provider's repository. |
| `base-url` | `literal` | `target` | `declared` | A `base_url` entry of `meada.toml` names the provider's directory. |
| `peer-env` | `literal` | `target` | `inferred` | A peer's `base_url_env` names the call's variable. |
| `match` | `path-only` | `target` | `inferred` | Only the method and the path met; nothing names the provider. |
| `kube-service` | `literal` | `target` | `inferred` | Reached through a Kubernetes Service. |
| `compose-service` | `literal` | `target` | `inferred` | Reached through a Compose service. |
| `ingress` | `literal` | `target` | `inferred` | Reached through an Ingress. |
| `decision` | `person` | `target` | `decided` | A person's saved decision chose the provider. |
| `decision` | `model` | `target` | `decided` | A model's saved decision chose the provider. |
| `alertmanager-config` | `namespaced` | `target` | `inferred` | An `AlertmanagerConfig` route, which adds a namespace matcher. |
| `name` | `equal` | `form` | `exact` | The two names are equal. |
| `name` | `wildcard` | `form` | `inferred` | A channel name with a wildcard met the other. |
| `name` | `pattern` | `form` | `exact` | An image name met a pattern; its doubt stays on the end that wrote the wildcard. |
| `serve-gateway` | `literal` | `form` | `inferred` | Through a gateway prefix `serve` of `meada.toml` declares. |
| `openapi-server` | `literal` | `form` | `inferred` | Through a base path of an OpenAPI document's `servers`. |
| `ingress-path` | `literal` | `form` | `inferred` | Through the path prefix of an Ingress. |
| `amqp-binding` | `equal` | `form` | `exact` | An AMQP binding key equal to the routing key. |
| `amqp-binding` | `pattern` | `form` | `inferred` | An AMQP binding pattern met the routing key. |
| `subscription` | `literal` | `form` | `exact` | A subscription of the topic, read whole. |
| `subscription` | `filtered` | `form` | `inferred` | The subscription has a filter. |
| `subscription` | `overridable` | `form` | `inferred` | The subscription comes through a value that can be overridden. |
| `alert-matcher` | `equal` | `form` | `exact` | An equality matcher of an alert route. |
| `alert-matcher` | `other` | `form` | `inferred` | Any other matcher: a regular expression, a prefix, a suffix or a substring. |
| `dependency` | `pattern` | `form` | `inferred` | The dependency's name is a pattern. |
| `dependency` | `unsourced` | `form` | `inferred` | The dependency names a package of its own repository, with no source that says so. |
| `dependency` | `by-name` | `form` | `inferred` | A script installs the package by its name. |
| `import` | `resolved` | `hop` | `exact` | The import reaches one symbol of the package. |
| `import` | `uncertain` | `hop` | `inferred` | The import was resolved by a rule that can miss. |
| `console-script` | `by-package` | `hop` | `exact` | A program the package itself declares. |
| `console-script` | `installed` | `hop` | `exact` | The one declaring package installed earlier in the CI job. |
| `console-script` | `not-installed` | `hop` | `inferred` | One package declares the program, and nothing installed it. |
| `workload-env` | `completed` | `value` | `inferred` | A workload's environment completed the URL's host. |
| `runner-names` | `several` | `choice` | `inferred` | A builder's pattern stands for several literal runner names. |

Every pair of this list counts as a candidate.

A reader reads `origin` and `variant` as strings, so a pair it does not know does not fail the parse. It reads such a mark as `inferred`, gives it a fact of its own (one for each origin it does not know) and counts it as a candidate. So a reader never counts fewer candidates than the version that wrote the export. It can give an item a stronger level than that version does, where that version's row for the pair is weaker than `inferred`.

## What counts as breaking

After 1.0, a break in any frozen item needs a major version. Breaking means:

- removing or renaming an item (tool, parameter, command, flag, table, key, export field);
- changing the type, default or meaning of a parameter or of a value it already accepts, including the default budget of 2,000 tokens;
- changing the grammar or meaning of an existing line kind, field or key;
- turning valid configuration invalid.

### Exceptions

One break shipped in a minor version, by a decision recorded here.

- **1.8.0, the cut note of `trace`.** From a symbol, a route, a call site or `changes: uncommitted`, a cut answer ends with `… cut after 6 lines (budget 2000 tokens); raise budget for more`. Until 1.7.0 it was `… cut after 6 of 17313 lines (...)`. `trace` now stops reading at the first level that does not fit, so it does not know how many lines the whole chain has. Counting them made some queries about 0.5 s slower in a repository of 8,000 symbols. A program that looks for a cut answer should look for `… cut after`, which begins both forms. `search`, `context` and a `trace` from a process or an IaC node keep the total.

## What counts as a minor change

These changes ship in a minor version:

- adding an MCP tool, as long as the tool list stays within its 1,000-token budget;
- adding an optional parameter;
- adding an accepted value to an existing parameter, such as a new value of `changes`;
- adding a `search` kind;
- adding a line kind to the output;
- adding a field at the end of an existing line kind;
- adding an export field;
- adding a configuration key;
- adding a contract kind;
- adding a language pack.

[Server mode](server.md) is an example: `--workspace`, `--repo` and `--listen`, `meada.workspace.toml` and the `index behind the mirror: run meada index --workspace` line of `context` only add to the surface, and nothing that existed changes because of them.

## What is not frozen

- The wording of command-line messages, in any language.
- The text of the MCP tool descriptions, which stays within the 1,000-token budget of the tool list.
- The index file and the layout of `.meada/`, rebuilt when the schema changes.
- Which links Meada finds for a repository. Improving resolution is a fix, not a break: a new link, a stronger level or one false positive fewer may arrive in any release.

## The review gate

Every change to the frozen surface shows up as a diff in review, through two mechanisms:

- the **surface goldens**: the MCP tool list (names, parameter schemas and descriptions, with the check of the 1,000-token limit) and the English help of every CLI command;
- the **grammar check**: the goldens of rendered answers are checked against the reference grammar, so every line kind they contain is documented.

Whoever opens a PR that changes one of those goldens, a configuration schema or the export format says in the PR whether the change is breaking or minor, by the lists above. A breaking change lands only in the next major release.

## Upgrading decision readers

Upgrade the workspace readers on developer machines, agents, CI and services first. Check their versions before the first commit containing `site`, `document`, `witness`, `evidence` or `[[move]]`. An older reader can reject a root or named peer and silently omit a discovered consumer. For rollback, keep a compatible reader while restoring and reviewing a known decision revision. Removing just the site from an ambiguous choice can redirect it.

Export retains `open_items[].candidates` and adds `candidate_sites` when a target names several handlers. The pipeline controls query parameters and test execution.

The `candidate_documents` map identifies offered documents by target. A link selected this way carries the operation identity in `document`.
