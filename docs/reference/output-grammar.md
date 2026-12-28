# Output grammar

This document specifies every line an agent can receive from the three MCP tools, `search`,
`context` and `trace`: the line kinds of each tool, the link notation, the levels, the contract
identifiers, the `search` kinds, the chain footer, the note of a budget cut and the token
estimate. It is in English, like the MCP surface. The
[stability document](../site/en/stability.md) says which of it is frozen in 1.x.

The tables of this document are also the grammar check's input: `tests/it/grammar.rs` reads
them, matches every line of every rendered-answer golden in `tests/golden/` against the line
kinds of its tool, and fails on a line no kind matches, naming the golden and the line. A
line kind documented here that no golden shows fails it too, unless the check names the test
that pins it instead. A change to a line kind changes this document in the same change.

## Reading an answer

- An answer is UTF-8 text made of lines, each ending in a newline. A line of `search` or `trace`
  is never empty; a line of a symbol's span text in `context` may be.
- **Skip what you do not know.** A minor version may add line kinds, fields at the end of a line
  kind, `search` kinds, and forms of a field (a contract kind is a new form of `<contract>`). A
  reader skips a line that matches no line kind it knows, and ignores a field or a form it does
  not know, instead of failing.
- A call the tool refuses (an unknown `kind`, `trace` with both `from` and `changes` or with
  neither, an index that cannot be read) returns an MCP error result, not an answer: its text is
  a message for the reader and follows no line kind of this document.
- Every answer is deterministic: the same files give the same bytes.

### Token estimate and budget

- The token estimate is one token per four bytes of the UTF-8 output, newlines included,
  rounded up: an answer of 401 bytes is 101 tokens. It is deterministic and needs no tokenizer.
- Every call takes a `budget` in tokens, 2,000 by default. An answer within its budget is
  complete. An answer that would exceed it keeps the lines that fit and ends with the **cut
  note** (a `trace` answer keeps its footer after it), within the budget. A budget too small for
  the cut note itself (or for the note and the footer) gives them all the same, so such an answer
  is larger than its budget.

## Notation

A line kind is a pattern written as code. Text stands for itself, spaces included (a pattern or a
form that starts with a space starts with that space); `<field>` stands for a field, and
`<field?>` for the field or nothing. A pattern matches a whole line.

Each field is defined in a table with the columns Field, Form and Meaning, near the section that
introduces it. A field with several rows takes the form of any one of them; a form is itself a
pattern. The forms at the bottom are the terminals:

| Terminal | Matches |
| --- | --- |
| `<word>` | One or more characters, none of them a space. |
| `<number>` | One or more ASCII digits. |
| `<text>` | One or more characters, spaces included. |
| `<indent>` | Two spaces, repeated zero or more times. |

A name, a label or a reason is `<text>`: it may hold spaces (a route handler is named
`GET /api/users`, a Kotlin parameter list may read `(vararg String)`). The fixed words that
follow it on its line are what ends it, so a reader reads such a line from both ends. Meada
prints paths and identities as they are, unquoted; the grammar takes them as `<word>`, so a
file whose path holds a space reads as more fields than it has.

### Fields every tool uses

| Field | Form | Meaning |
| --- | --- | --- |
| `<repository>` | `<word>` | A repository identity, such as `example.com/acme/web`. |
| `<path>` | `<word>` | A file path relative to its repository's root, with `/` separators. |
| `<line>` | `<number>` | A 1-based line of a file. |
| `<place>` | `<path>:<line>` | Where something is: the line of a file. |
| `<place>` | `<path>` | A file Meada cannot read as it answers (removed since indexing, as in a mirror server mode has not indexed again), so the line is unknown. |
| `<name>` | `<text>` | A symbol's name as indexed: qualified with dots (`Cart.total`), with its parameter types in languages with overloads (`Orders.find(String)`), a route handler with its route (`GET /api/users`). |
| `<caller>` | `<name>` | The symbol a call sits in. |
| `<caller>` | `(top level)` | A call outside any symbol, at the top level of its file. |
| `<callee>` | `<text>` | What a call names, as written (`fetch`, `requests.get`). |
| `<identity>` | `<repository>::<path>::<name>` | A symbol's identity. |
| `<identity>` | `<repository>::<path>` | A file's identity: a route file, or the top level of a file. |
| `<identity>` | `<repository>::<path>#<key-path>` | A declared config key's canonical identity, with resolved list indexes. |
| `<identity>` | `<repository>::<path>::<address>` | An IaC node's source identity. |
| `<n>` | `<number>` | A count. |
| `<query>` | `<text>` | What the call was given, echoed. |
| `<orphan-note>` | ` (no provisioner in the workspace)` | The visible scope has uses but no provisioner of this contract kind and broker or resource kind, a kind an IaC type of the type table provisions. |
| `<orphan-note>` | ` (no use in the workspace)` | The visible scope has provisioners but no use of this group. |
| `<orphan-note>` | ` (no builder in the workspace)` | The visible scope has no builder of an image in this registry and namespace. |
| `<orphan-note>` | ` (no runner in the workspace)` | The visible scope has no runner of an image in this registry and namespace. |
| `<orphan-note>` | ` (no matcher in the workspace)` | The visible alert scope has emitters but no matcher. |
| `<orphan-note>` | ` (no emitter in the workspace)` | The visible alert scope has matchers but no emitter. |
| `<orphan-note>` | ` (absent at the indexed commit)` | No repository of the workspace provides the CI contract this consumer names: at the indexed commit of the repository its path holds no reusable pipeline and no action. The file may exist at the Git ref, so the mark never says broken. |
| `<orphan-note>` | ` (absent at the indexed commit: the file is no reusable pipeline there)` | The same, where the pipeline file is there and holds no `on.workflow_call`. |

## Levels

Every link and every call that is not certain carries a level. The levels, strongest first:

| Field | Form | Meaning |
| --- | --- | --- |
| `<level>` | `exact` | Both sides match as written. |
| `<level>` | `declared` | The link comes from `meada.toml`, such as a shared resource. |
| `<level>` | `inferred` | The sides match after Meada resolved a base URL or a prefix; a call matched by its name alone. |
| `<level>` | `decided` | The link comes from `meada.decisions.toml`, a person's or a model's choice. |
| `<level>` | `ambiguous` | Several candidates fit: they are listed, never silently picked. |

A chain is as strong as its weakest link: the footer of `trace` names the greatest level of the
lines it shows, in this order.

## Links and marks

A **link** joins a consumer to a provider through a contract. The **link notation** is the
level and the reason in brackets after an arrow, written before the line the link reaches (in
`trace`) or before the provider it reaches (in `context`):

| Field | Form | Meaning |
| --- | --- | --- |
| `<arrow>` | `→[<level>: <reason>]` | A link at `<level>`, for `<reason>`. |
| `<reason>` | `<text>` | Why the link holds, for a person to read. |
| `<mark>` | ` [<level>: <reason>]` | After a call or a side that is not exact: its level and why. |

The reason of a link takes forms such as `host api.example.com is served by <repository>`,
`base URL from API_URL, a base_url_env of peer <repository>`, `host unresolved; the only
repository serving it is <repository>`, `2 providers fit; host unresolved; served by
<repository>`, `decided by human`, `decided by <model> (p=0.9)`, the contract itself (a declared
resource, a channel), `<channel> wildcard <pattern>`, `<queue> binding <exchange> <pattern>`,
and for a package `<contract> <range> (local <version>)`, followed by `, range unchecked` or
`, range mismatch` when the range does not plainly accept the version, and `; import <how>` for
an import hop. A link to a provider that serves every method ends with `; any method`. A link
of a CI contract reads `@<ref> (indexed <short commit>)`: the Git ref the call wrote and the
commit the provider's index was read at, followed by `, ref mismatch` when the ref is a full
commit id (40 or 64 hexadecimal digits) other than that commit, or `@<ref> (indexed commit
unknown)` when the provider's repository records none. A call inside its repository (a local
call, `$/`, a CI step's `./<folder>`) writes no ref and reads `own repository`. When a CI job of
the called pipeline declares a permission above what the calling CI job's `permissions` block
holds, the reason ends with `, permissions mismatch: ` and each such permission as
`<name> <level> against <level>` (`every other permission` for the rest of a block), joined by
`, `, after `, ref mismatch` when both hold.

The reason of a call's mark is how many definitions have its name: `one method named render`,
`2 functions or classes named render`, `one of several methods named run` (a match narrowed to
one, or in Rust a method of `impl From<u8> for Body`, where the argument chooses among the impls of
the trait).

## Contract identifiers

A contract identifier starts with its contract kind and `::`:

| Field | Form | Meaning |
| --- | --- | --- |
| `<contract>` | `http::<method>::<route>` | An HTTP route: `http::GET::/api/users/{}`. |
| `<contract>` | `http::ANY::<route>` | A route a provider serves on every method: it fits a consumer of any method. |
| `<contract>` | `channel::<broker>::<channel>` | A queue, topic or subject of a broker: `channel::kafka::orders.created`. |
| `<contract>` | `package::<ecosystem>::<package>` | A package: `package::npm::@example/kit`. |
| `<contract>` | `image::<word>` | A normalized image name or an unresolved image pattern. |
| `<contract>` | `alert::<text>::<text>` | A label key and value (or matcher pattern) on an alert rule or Alertmanager route. |
| `<contract>` | `ci::<repository>/<path>` | A reusable pipeline of GitHub Actions, by its repository and its file: `ci::github.com/acme/workflows/.github/workflows/publish.yml`. The Git ref a call names is no part of it. |
| `<contract>` | `resource::<resource-kind>::<resource-id>` | A resource declared in `meada.toml` or used through an SDK: `resource::postgres::orders`, `resource::s3::orders-bucket`. |
| `<method>` | `<word>` | An HTTP method in upper case, such as `GET` or `POST`. |
| `<route>` | `<word>` | A route path; each parameter is `{}`. |
| `<broker>` | `<word>` | The broker kind: `kafka`, `amqp`, `nats`, `sqs`, `servicebus` and the others the language packs read. |
| `<channel>` | `<word>` | The channel's name; a pattern keeps its wildcards (`orders.>`). |
| `<ecosystem>` | `<word>` | `npm`, `pypi`, `go`, `cargo`, `maven`, `nuget` or `swiftpm`. |
| `<package>` | `<word>` | The package's name in its ecosystem: `@example/kit`, `example:models`, a Go module path. |
| `<resource-kind>` | `<word>` | The declared or SDK resource kind. |
| `<resource-id>` | `<text>` | The declared resource id or SDK physical name. |
| `<shown-contract>` | `<contract>` | A contract as answers show it. |
| `<shown-contract>` | `image::<word> (unresolved)` | An image pattern with insufficient literal or segment evidence. |
| `<shown-contract>` | `channel::<broker> (unresolved)` | A channel side whose name Meada cannot read. |
| `<shown-contract>` | `resource::<resource-kind> (unresolved)` | An SDK resource side whose physical name Meada cannot read. |
| `<shown-contract>` | `(unresolved) <callee>` | In `search`: a consumer whose contract Meada cannot read (an open item), with the call it sits at. |

## `search`

`search` takes a `query`, matched case-insensitively (exact matches first, then prefixes, then
substrings), and an optional `kind`:

| `kind` | Lists |
| --- | --- |
| `symbol` | Symbols whose name matches. |
| `contract` | Providers, consumers, config uses and provisioners whose contract identifier matches. |
| `route` | Providers and consumers of `http::` contracts. |
| `resource` | Writers, readers, config uses and provisioners of `resource::` contracts. |
| `channel` | Producers, consumers, config uses and provisioners of `channel::` contracts. |
| `image` | Builders and workload runners of `image::` contracts. |
| `alert` | Alert rule emitters and Alertmanager route matchers of `alert::` contracts. |
| `document` | OpenAPI and AsyncAPI documents, by path or title. |
| `package` | Packages, by name. |
| `ci` | Pipelines, actions, CI jobs and CI steps of GitHub Actions, by address, type, id, `name` or `uses`. |
| `drift` | Fields a consumer reads that its provider lacks, by route or field path. |
| `community` | Communities, by name. |
| `process` | Processes, by their entry point's label. |
| `duplicate` | Groups of symbols with the same span text, by name or path. |
| `value` | Config values of YAML, JSON and Terraform files, by value or key path. |
| `iac` | IaC nodes (Terraform resources, data blocks and module calls, Kubernetes objects), by address, type or physical name. |
| `ambiguous` | Open items: calls with several candidate providers. |
| `unresolved` | Open items: calls whose target Meada cannot read. |

With no `kind`, `search` lists symbols and contracts, and config values only when neither
matches; it never lists standalone IaC nodes. Provisioner sides are contracts and appear here too. The answer is one line per match, or a `no matches` line:

| Kind | Line | Meaning |
| --- | --- | --- |
| symbol | `<repository> <place> <name>` | A symbol, at its definition. |
| contract | `<repository> <site> <shown-contract><orphan-note?>` | A provider or consumer of a contract, at its site. |
| provisioned contract | `<repository> <place> <address> (root <iac-root>) provisioner <shown-contract><orphan-note?>` | A provisioner side of a contract. |
| document | `<repository> <path> (<summary>)<title?>` | A provider document. |
| package | `<repository> <directory> <package><at-version?><in-ecosystem?> (consumers: <n>)` | A package and the number of dependency entries that link to its manifest. |
| drift | `<repository> <place> <caller> <contract> missing <field-path> (<level>)` | One field path a consumer reads that the provider's shape lacks, with the level of that report. |
| community | `<repository> <community> (members: <n>)` | A community and its size. |
| process | `<repository> <label> process::<entry-identity> (<entry-kind>)` | A process: `process::<entry-identity>` is what `trace` starts from. |
| value | `<repository> <place> <key-path> = <shown-value>` | A config value, at its file and line. |
| iac node | `<repository> <place> <address> (<iac-type><iac-name?>, root <iac-root>)<orphan-note?>` | An IaC node, at its block's first line, with its type, its physical name and its root module. |
| ci node | `<repository> <place> <address> (<ci-type><ci-id?><ci-name?><ci-uses?>)` | A pipeline, an action, a CI job or a CI step, at its block's first line, with its type and what else names it. |
| copies | `<n> copies` | A group of duplicates; one symbol line per copy follows. |
| open item | `` <repository> <place> (<item-kind>) candidates: <n>;<item-limit?> run `meada decide --item <call-site>` `` | An open item and the command that closes it. |
| open item cause | `` <repository> <place> (<item-kind>) candidates: 0; <reason> (`<identity>`) `` | An open item its kind leaves no candidate for: why the consumer is unresolved, then its identity, which `context` takes. A CI step whose `./<folder>` is read in a workspace Meada does not know is one. |
| no matches | `` no matches for `<query?>` `` | Nothing matched. |

| Field | Form | Meaning |
| --- | --- | --- |
| `<site>` | `<place>` | Where the side is in code. |
| `<site>` | `<path>` | A route file serving with no function of its own, or a manifest. |
| `<site>` | `(repository-level)` | A side declared with no `via`: the whole repository. |
| `<site>` | `<path> (documented only)` | A side only a provider document lists. |
| `<site>` | `<path> <manifest-field>` | A dependency entry of a manifest, such as `package.json dependencies`. |
| `<site>` | `use <config-place> [<level>]` | A directionless config use, with its key locator and evidence level. |
| `<site>` | `policy grant <config-place>` | A policy grant: the resource named in the resource list of an IAM policy statement, with no direction and no link; its line carries no orphan note. |
| `<site>` | `<config-place>` | A declared resource side at an indexed config key. |
| `<config-place>` | `<path>#<key-path> (line <line>)` | A config key's repository-relative locator and 1-based line. |
| `<manifest-field>` | `<word>` | The manifest's field holding the entry. |
| `<summary>` | `openapi <version>, routes: <n>` | An OpenAPI document and how many routes it lists. |
| `<summary>` | `asyncapi <version>, channels: <n>` | An AsyncAPI document and how many channels it lists. |
| `<version>` | `<word>` | A version, as written. |
| `<title>` | ` <text>` | The document's `info.title`. |
| `<directory>` | `<word>` | The manifest's directory, `.` at the root. |
| `<at-version>` | `@<version>` | The manifest's version. |
| `<in-ecosystem>` | ` (<ecosystem>)` | A package of another ecosystem than npm's. |
| `<field-path>` | `<word>` | A path into a shape: `items[].name`; `(root)` is the shape itself. |
| `<community>` | `<word>` | A community's name: its most common directory, `src#2` when another community of the repository has that name too. |
| `<label>` | `<text>` | An entry point's label: its route, channel or symbol name. |
| `<entry-identity>` | `<identity>` | An entry point's identity: its symbol's (an export, a program). |
| `<entry-identity>` | `<identity>::<contract>` | A route or channel handler's identity and the contract it handles. |
| `<entry-kind>` | `route` | A route handler. |
| `<entry-kind>` | `export` | An exported function or method nothing in its repository calls. |
| `<entry-kind>` | `channel` | A channel handler. |
| `<entry-kind>` | `program` | A program start a language pack declares or a manifest names. |
| `<item-kind>` | `ambiguous` | An ambiguous link: several providers fit. |
| `<item-kind>` | `unresolved` | An unresolved consumer, such as a dynamic URL. |
| `<item-limit>` | ` limit: <text>;` | Why Meada could not read the start of a dynamic URL, whose path it appends to an unknown base: `base from the return value of <callee>`, `base from the parameter <name>`, `base of a client Meada did not read` or `base Meada could not read` (#801). |
| `<key-path>` | `<text>` | Where the value sits in its file, jq style: `spec.containers[0].image`, `metadata.labels["app.kubernetes.io/name"]`, `[2].spec.replicas` in a file of several documents. |
| `<shown-value>` | `<text> (cut)` | A string past 1 KiB, quoted as JSON and cut. |
| `<address>` | `<word>` | An IaC node's address: `aws_sqs_queue.orders`, `data.aws_iam_policy_document.p`, `module.orders.aws_sqs_queue.this`, `aws_sqs_queue.dlq[0]`, and for a Kubernetes object `<Kind>[.<group>]/<namespace>/<name>`: `Deployment.apps/shop/api`, `Service/shop/api`, `ClusterRole.rbac.authorization.k8s.io/reader`. In a pipeline or an action the address is the key path of the block: `.` for the file, `jobs.build`, `jobs["publish-prd"]`, `jobs.build.steps[2]`, `runs.steps[0]`. |
| `<iac-type>` | `<word>` | The resource or data type of an IaC node, `module` for a module call, or the kind of a Kubernetes object. |
| `<iac-name>` | `, name <text>` | The node's physical name, its `name` argument as static evaluation resolves it or a Kubernetes object's `metadata.name` once its overlay's prefix and suffix are applied, quoted as JSON. |
| `<iac-name>` | `, pattern <text>` | The node's physical name when a part of it is unresolved (a data source, `terraform.workspace`, a resource's attribute), each such part a `*`, quoted as JSON. |
| `<iac-root>` | `<word>` | The root module or overlay its evaluation starts from: its directory, `.` for the repository's root. |
| `<ci-type>` | `workflow` | A pipeline: its address is `.`. |
| `<ci-type>` | `action` | An action: its address is `.`. |
| `<ci-type>` | `job` | A CI job, at `jobs.<id>`. |
| `<ci-type>` | `step` | A CI step, at `<parent>.steps[<n>]`. |
| `<ci-id>` | `, id <text>` | A CI job's id or a CI step's `id`, quoted as JSON. |
| `<ci-name>` | `, name <text>` | The node's `name`, quoted as JSON. |
| `<ci-uses>` | `, uses <text>` | What a CI job or a CI step calls, as written, quoted as JSON. |
| `<git-ref>` | `<word>` | The Git ref of a call, as written after `@`: a branch, a tag or a commit id. Meada never resolves it. |
| `<ci-ref>` | ` @<git-ref>` | The Git ref the call wrote. A call inside its repository writes none. |
| `<ci-passed>` | ` with: <ci-keys>` | The keys of the call's `with`, never their values. |
| `<ci-passed>` | ` secrets: <ci-keys>` | The keys of the call's `secrets`, or the word `inherit`. |
| `<ci-passed>` | ` with: <ci-keys>; secrets: <ci-keys>` | Both. |
| `<ci-passed>` | ` permissions: <ci-block>` | For a CI job, the `permissions` block that governs it. It closes the parts, after `; ` when `with` or `secrets` come before it. |
| `<ci-block>` | `<text>` | A `permissions` block as declared, never as granted: `read-all`, `write-all`, `{}`, or its permissions as `<name>: <level>`, sorted and joined by `, `. `not declared` when neither the CI job nor its pipeline declares one that Meada reads. |
| `<ci-keys>` | `<text>` | Keys as written, sorted, joined by `, `. |
| `<shown-value>` | `<text>` | A string quoted as JSON (`"team-b"`), a number or a boolean as written, an HCL `expression` or `template` as written, a line break as `\n` (`var.env`, `"${var.env}-orders"`), or `redacted` for a value a format marks secret. |

## `context`

`context` takes a `symbol`: a name, `<path>::<name>`, an identity, or a contract identifier as
`search` prints it. A config use also accepts `<file>#<key path>` or
`<repository>::<file>#<key path>`: its first line locates the key and names its contract and
level, followed by `provisioners:` when it has provisioning links. Its answer takes the
following forms.

**A symbol.** Its head line, its community line, its processes line, its span text, then its
sections:

1. the head: the symbol and the lines its span covers;
2. `community:`;
3. `processes:`;
4. the span text, verbatim: the lines from the range's first to its last, so a reader counts
   them from the head. A span cut by the budget keeps its first lines and ends with the cut note
   (`cut after <k> of <m> lines`, `<m>` the range's length); a span left out entirely is read
   from the file at that range. When the span text is unavailable the head shows `<place>` with
   no range, no span follows, and the line before `callers:` says why;
5. `callers by level:`, when the symbol has a caller, then `leads:`, when a call may reach the
   symbol and is not linked to it, when unread code has its name or when it has no caller, both before
   that line when there is one;
6. `callers:`, `through an interface:` when a call reaches a method that this one implements, `callees:`,
   then, only when not empty, `annotations:`, `used by:`, `uses:`,
   `consumers:` and `contracts:`, each followed by its lines. `callers` and `callees` print `none` when empty.

The callers come by level, strongest first, then by path and position.

After all of them, when `callers:` is `none`, `possible callers:` lists the calls of the symbol's repository
written with its whole last name that are not linked to it: a call with no target and no candidate, and a call that
a name match alone links to another symbol. For a method in TypeScript, also a call linked to an interface's member of that name
that the method is not known to implement. A call that a package import links is none. It is a place to check, not a caller. Up to 50 sites
have a line each, by path and position. With more, each file has one line: the symbol's own file
first, then the files that already link to a symbol of it, then the rest. `leads:` counts the sites,
also when the lines are grouped or cut. A symbol with a caller has the count alone, and no section.

`unread code:` comes last and lists where the symbol's name is called in code that no graph holds: the
arguments of a Rust macro and the body of a `macro_rules!`, an item a false `cfg` leaves out, a path an
attribute gives a key, a call whose own name is lost (`(cart.save)()`), and a file that no crate reaches,
such as an integration test. In a language whose pack does not record such code, every one but Rust, TypeScript and
JavaScript, a symbol with no caller is searched in the text of the files of its language, and a row says `text`,
as it can be a comment. A bare name that the file or the function around it declares is not listed. The rows and the line per file above 50 follow
`possible callers:`. When the symbol has a caller, only the places that can mean no other symbol are
listed: the ones that write its type (`Cart::save`), or the name of a function that no other symbol has. The rest are
counted in `leads:`. A place is written as in the source, and it is not a caller. A symbol with no name of its own, such as the
handler written inside a route, is not searched, and `leads:` says nothing of unread code.

The budget cuts `unread code:` first, then `possible callers:`, each from the end, then the span text, then the other sections
from the end, then `callers by level:` and `leads:`; the
head, the community and the processes lines go last, only under a budget too small for them.

**How a name is read.** A name is first read as written: an identity, the end of one after a `::`,
an infrastructure address or a contract. Only when no repository of the workspace has it, a name
with no parameter list, call site or contract prefix is read as a member. It may come after
`<path>::` or `<repository>::<path>::`, which must be the symbol's own. The first of these readings
that fits a symbol wins: `<type>::<member>` as `<type>.<member>`; the same through a trait,
`<type>.<trait>.<member>`; and, with no type written, the last part of every name. The parameter lists of
the symbols are left out of the comparison. A written path or type that does not fit finds nothing. `trace`
reads its `from` the same way, and `search` its query, when nothing else matches it.

**Several symbols.** When the name fits several symbols, a `fits` line and one symbol line per
symbol, its name as `<path>::<name>` (or its identity when another repository has the same).

**A contract.** Its identifier, then one line per side across the workspace, providers first,
each followed by the shape the side carries. An HTTP route shows consumers that read fields of
the response, followed by their drift. When the route has other linked consumers, a line counts
their distinct sites and names the `trace` query that lists them.

**A declared resource key.** Its repository and canonical key locator, then `provides` and
`consumes` lines for its directed sides. Each side lists linked `reader:` or `writer:`
identities with the link's level and reason. A key may also retain its directionless config
use and provisioning lines. A selector query locates its resolved list indexes.

**An IaC node.** Its head (the node and the lines of its block), its `type:`, `name:` and
`root:` lines (then `role:` for a Crossplane object, #655, and `image:` and `build:` for a Compose service), then `overridable:` (the values a deployer can override that its name went
through), `references:` (the nodes it references), `referenced by:` (those that reference it),
`images:` (a Kubernetes workload's images once its overlay's `images` applied; absent for any
other node) and `values:` (the config values of its block), each followed by its lines or
printing `none`. An address several nodes have (one per root module that instantiates it) gives
a `fits` line and one line per node, with what to pass for it. Declared resource sides at the
node add the same `provides`, `consumes`, `reader:` and `writer:` lines as a declared key.
Workload context also lists environment names, their targets and available checked-in values.
Secret targets are marked `redacted`; absent, secret or unresolved values print `unresolved`.
A CI step that builds an image adds a `builds` line and, under it, a `runner:` line for each
workload that runs the image.
A decided physical-name pattern adds `resolved names:` with
`<contract> [decided: <reason>]` for each selected name.

**Nothing.** A `no symbol` or `no contract` line.

In a symbol's answer, the section a line is under says its kind, since a name may hold any
words:

| Section | Line kinds |
| --- | --- |
| (before `callers:`) | callers by level, leads, unavailable, behind |
| `callers:` | caller |
| `through an interface:` | call through an interface |
| `callees:` | callee, overload set, unresolved call |
| `annotations:` | callee, overload set, unresolved call |
| `used by:` | used by |
| `uses:` | use |
| `consumers:` | package consumer |
| `provisioners:` | provisioner |
| `possible callers:` | possible caller, possible callers of a file |
| `unread code:` | unread place, unread places of a file |
| `contracts:` | provides, shape fields, shape open, produces, publishes, consumes, consumes linked, consumes unresolved, environment |

| Kind | Line | Meaning |
| --- | --- | --- |
| head | `<repository> <path>:<line>-<last> <name>` | The symbol and the lines `<line>` to `<last>` its span text covers. |
| symbol | `<repository> <place> <name>` | A symbol at its definition: the head when the span text is unavailable, or one of several symbols a name fits. |
| community | `community: <community>` | The symbol's community, `none` when it belongs to none. |
| no processes | `processes: none` | The symbol belongs to no process. |
| processes | `processes: <n> (<counts>; <n> <repositories>)<entries?>` | The processes the symbol belongs to, by entry kind and repository, then as many entries as fit. |
| callers by level | `callers by level: <level-counts>` | How many lines of `callers:` each level has, also when the budget cuts them. |
| leads | `leads: <leads>` | What may call the symbol beside its callers, in the files the index knows. |
| call through an interface | `<repository> <place> <caller> [<level>: through <name>, <implementations>]` | A call linked to `<name>`, a method of a trait, an interface or a base class that the symbol implements. The call reaches `<name>` for certain and the symbol perhaps, so the level is `inferred` with one implementation and `ambiguous` with several, or the call's own when that is weaker. A call that is in `callers:` is not repeated. |
| possible caller | `<repository> <place> <caller> (possible: <callee><links-to?>)` | A call written with the symbol's name, at the call. |
| possible callers of a file | `<repository> <path>: <n> <sites> (<text>)` | The sites of one file, then the most common ways its calls are written, three at most, each with its count. |
| unread place | `<repository> <place> <caller> (<unread>: <callee>)` | The symbol's name before an argument list, or given to a key of an attribute, in code that no graph holds. |
| unread places of a file | `<repository> <path>: <n> <places> (<text>)` | The places of one file, then their most common kinds and forms, three at most, each with its count. |
| unavailable | `(span text unavailable: <path> changed since indexing)` | The file changed after indexing. |
| behind | `index behind the mirror: run meada index --workspace` | Server mode: the mirror moved ahead of its index. |
| section | `<section>:` | The lines that follow belong to the section. |
| empty section | `<empty-section>: none` | The section has no line. |
| caller | `<repository> <place> <caller><mark?>` | A call that reaches the symbol. |
| callee | `<repository> <place> <name><mark?><on?><runs?>` | A symbol the symbol calls, at its definition; one line per candidate of an ambiguous call. |
| overload set | `<repository> <place> <name> (one of <n> overloads)<mark?><on?><runs?>` | The overloads of one method a call may reach, at the first one's definition. |
| unresolved call | `<repository> <place> (unresolved) <callee><on?><runs?>` | A call whose target Meada cannot read, at the call. |
| used by | `<repository> <place> <caller> (<use-kind>)<to?>` | A use that is no call reaching the symbol (TS/JS, and in Rust a function given as a value), at the use, with the symbol holding it. A function handed to two symbols has a row for each. |
| use | `<repository> <place> <name> (<use-kind>)` | A symbol the symbol uses without calling it (TS/JS, and in Rust a function given as a value), at its definition. |
| package consumer | `<repository> <place> <caller><tags?>` | A call in any repository that reaches the symbol through a package import. |
| provides | `<repository> <place> provides <contract><orphan-note?>` | The symbol provides the contract. |
| shape fields | `<indent><repository> <shape-source> <carried> fields:<fields?>` | The field paths the shape carries. |
| shape open | `<indent><repository> <shape-source> <carried> open: <paths>` | The parts of the shape that are open: any field may be under them. |
| produces | `<repository> <place> produces <shown-contract><mark?><orphan-note?>` | A call of the symbol produces to the channel or writes the resource; after a publish, a queue its bindings route it to. |
| publishes | `<repository> <place> publishes <exchange> <key>` | A call of the symbol publishes to an exchange with a routing key. |
| consumes | `<repository> <place> consumes <shown-contract><orphan-note?>` | The symbol, or a call of it, consumes the contract. |
| consumes linked | `<repository> <place> consumes <contract><orphan-note?> <arrow> <identity>` | A call of the symbol consumes the contract through a `decided` link, or an `inferred` HTTP link selected by a declared peer's `base_url_env` mapping. The arrow gives its level, reason and provider `<identity>`. |
| consumes unresolved | `<repository> <place> consumes (unresolved) <callee>` | A call of the symbol consumes a contract Meada cannot read. |
| environment | `<repository> <place> unresolved environment <text>` | An SDK argument reads an environment variable without a matching workload value; Meada retains its name and never reads the process environment. |
| fits | ``` `<query>` fits <n> symbols; pass one of: ``` | The name fits several symbols, listed after it. |
| no symbol | `` no symbol matches `<query>` `` | No symbol has the name. |
| config use | `<repository> use <config-place> [<level>] <contract><orphan-note?>` | A directionless config use named by its key locator. |
| config policy grant | `<repository> policy grant <config-place> <contract>` | A policy grant named by its key locator. |
| config key | `<repository> <config-place>` | A declared resource key's canonical location. |
| located provides | `provides <contract>` | The selected key or IaC node writes the declared resource, or the selected pipeline or action is the provider of the CI contract. |
| located consumes | `consumes <contract>` | The selected key or IaC node reads the declared resource. |
| linked reader | `  reader: <identity><mark>` | A reader linked to the selected resource writer. |
| linked writer | `  writer: <identity><mark>` | A writer linked to the selected resource reader. |
| ci consumer | `  consumer: <repository> <place> <address> [<level>: <reason>]<ci-passed?>` | Under a pipeline's or an action's `provides`: a CI job or a CI step that calls it, with the link's level and reason and the keys the call passes. |
| ci permissions | `  permissions: <ci-block>` | Under a reusable pipeline's `provides`: what its CI jobs declare together, the highest level of each permission, which each consumer's block is held against. |
| ci consumes | `consumes <contract><ci-ref?><ci-passed?><orphan-note?>` | The selected CI job calls the reusable pipeline of the contract, or the selected CI step its action, at the Git ref and with the keys it wrote. With the absent mark no `ci provider` line follows: no repository of the workspace provides the contract. |
| ci unresolved | `consumes (unresolved) <text>: <reason>` | The selected CI step names `./<folder>`, read in a workspace Meada does not know: its `uses` as written, then why. It is an open item with no candidate. |
| ci provider | `  provider: <repository> <place> <address> [<level>: <reason>]` | Under a CI job's or a CI step's `consumes`: the pipeline or the action that provides the contract, with the link's level and reason. |
| contract head | `<shown-contract>` | The contract the sides below belong to. |
| side | `  <repository> <role> <side><mark?><orphan-note?>` | A side of the contract; a side linked through another name carries its mark. |
| drift | `    drift: missing <missing>` | Under a consumer: the field paths it reads that the provider lacks, each with its level. |
| not checked | `    not checked: <unchecked>` | Under a consumer: the field paths it reads under an open part of the shape. |
| linked consumers omitted | `  <n> linked <consumer-noun> omitted. See trace with direction "up".` | On an HTTP route with linked consumer sites omitted from the answer. |
| no contract | `` no <contract-kind> matches `<query>` `` | No side of the contract is in the workspace. |
| provisioner | `<repository> <place> <address> (root <iac-root>)<mark?>` | A provisioner with its level and reason. |
| iac type | `type: <iac-type>` | The IaC node's type. |
| iac name | `name: <physical-name>` | The IaC node's physical name; for a pipeline, an action, a CI job or a CI step, its `name`. |
| iac root | `root: <iac-root>` | The IaC node's root module; for a pipeline or an action and the nodes under it, the file's path. |
| iac role | `role: <text>` | What a Kubernetes object is to Crossplane: `crossplane composite resource definition`, `crossplane composition`, `crossplane claim`, `crossplane composite resource`, `crossplane managed resource` or `crossplane composed resource`. |
| iac image | `image: <text><iac-mark?>` | A Compose service's image quoted as JSON, or a workload's image contract with its optional missing-builder note. |
| image builder | `  builder: <builder> [<level>: <reason>]` | A workload's image builder, with its evaluated evidence. |
| ci builds | `builds <contract>` | The selected CI step builds the image of the contract. |
| image runner | `  runner: <identity><runner-root?> [<level>: <reason>]` | Under `builds`: a workload that runs the image, with the link's level and reason. |
| workload code | `code: <repository> <path> [<level>]` | A same-repository path the workload runs directly, at the level of its execution. |
| workload environment | `env <container> <environment-name> -> <environment-target>: <environment-value?>` | One environment entry of the workload, with its checked-in source and available value. |
| alert emitter | `emitter: <contract><orphan-note?>` | A rule's known label. |
| alert matcher | `matcher: <contract><orphan-note?>` | A route's effective label condition. |
| alert receiver | `receiver: <text>` | A route's explicit or inherited receiver. |
| iac build | `build: <text><iac-mark?>` | A workload's local code input or Compose build context, inside the repository and quoted as JSON. |
| iac handler | `handler: <text><iac-mark?>` | A Lambda, SAM or Serverless function's handler, quoted as JSON. |
| iac event | `event: <text><iac-mark?>` | One event of a Serverless function, in file order: its type and what identifies it, quoted as JSON (`"http GET /orders"`, `"sqs Queue.Arn"`). |
| iac section | `<iac-section>:<none?>` | The lines that follow belong to the section, or ` none` when it has none. |
| iac reference | `<repository> <place> <address><via?>` | A node the node references, or that references it, at its block. |
| iac overridable | `<repository> <place> <variable> (<overridable-from>)` | A root module's variable the node's name went through, where its value comes from. |
| iac image | `<container>: <image-ref>` | A container of a Kubernetes workload and the image it runs. |
| iac value | `<repository> <place> <key-path> = <shown-value>` | A config value of the node's block. |
| fits iac | ``` `<query>` fits <n> IaC nodes; pass one of: ``` | The address fits several IaC nodes, listed after it. |
| fit iac | `<repository> <place> <iac-pass>` | One of the IaC nodes the address fits, and what to pass for it. |

| Field | Form | Meaning |
| --- | --- | --- |
| `<last>` | `<number>` | The last line of the span. |
| `<consumer-noun>` | `consumer` | One omitted consumer. |
| `<consumer-noun>` | `consumers` | More than one omitted consumer. |
| `<runner-root>` | ` (root <iac-root>)` | The root module or overlay the runner's evaluation starts from. |
| `<physical-name>` | `<text>` | The node's `name` argument as static evaluation resolves it, quoted as JSON, or `none`. |
| `<container>` | `<word>` | The name of a Kubernetes container or Compose service. |
| `<environment-name>` | `<word>` | The environment entry's name, or a prefix followed by `*` for an unresolved `envFrom`. |
| `<environment-target>` | `<text>` | A literal, Compose literal/default or unresolved source, or a ConfigMap/Secret address and key, optionally imported by `envFrom`; Secret targets carry `redacted`. |
| `<environment-value>` | `<text>` | The available checked-in value or typed resource contract, or `unresolved`; an empty literal leaves this field empty. |
| `<image-ref>` | `<text>` | An image as the overlay leaves it: `ghcr.io/acme/api:1.4.0`. |
| `<physical-name>` | `<text> (pattern)` | The same name with an unresolved part, each such part a `*`. |
| `<iac-section>` | `overridable` | The values a deployer can override that its name went through. |
| `<iac-section>` | `references` | The nodes the node references. |
| `<iac-section>` | `referenced by` | The nodes that reference it. |
| `<iac-section>` | `images` | The images of a Kubernetes workload's containers. |
| `<iac-section>` | `values` | The config values of its block. |
| `<iac-section>` | `resolved names` | The physical-name choices a person or model decided for this provisioner. |
| `<none>` | ` none` | The section has no line. |
| `<variable>` | `var.<word>` | A root module's variable. |
| `<overridable-from>` | `default` | Its value is its default, at the variable's block (a CloudFormation `Parameters.<name>`, at its `Default`; a Serverless `opt:name, 'default'`, at the line that writes it). |
| `<overridable-from>` | `tfvars` | Its value comes from a var file (`terraform.tfvars`, `*.auto.tfvars`), at the value's line. |
| `<via>` | ` via <text>` | What the reference went through: a variable, local or module output (`var.queue_arn`, `local.topic`, `module.orders.queue_arn`), or for a Kubernetes object how it names the other (`selector app=api`, `env DATABASE_URL`, `envFrom`, `volume settings`, `serviceAccountName`, `backend shop.example.com/api`, `defaultBackend`), or for a Crossplane object how it names the other (`composite <Kind>.<group>`, `kind <Kind>.<group>`, `compositionRef`, `defaultCompositionRef`, `enforcedCompositionRef`, `compositeTypeRef <Kind>.<group>`, `resources`, `pipeline <step>`), or for a CloudFormation or SAM resource the intrinsic that names the other (`Ref`, `Fn::GetAtt.Arn`, `Fn::Sub`, `DependsOn`), which a Serverless function's references use too. |
| `<iac-mark>` | ` (overridable)` | A default (`${VAR:-default}`) gave the text. |
| `<iac-mark>` | ` (unresolved)` | A variable with no default is still in the text, as `${VAR}`. |
| `<iac-pass>` | `<address> (root <iac-root>)` | The node in its root module. |
| `<iac-pass>` | `<repository>::<path>::<address> (root <iac-root>)` | The same, when another repository has it too. |
| `<counts>` | `<text>` | `<n> <entry-kind>` for each entry kind with processes, joined by `, `. |
| `<leads>` | `<n> through an interface` | The calls of `through an interface:`. The other forms follow it after `; `. |
| `<implementations>` | `the only indexed implementation` | The index has no other, and `<name>` has no body of its own. |
| `<implementations>` | `<n> implementations` | How many the index has, `<name>` itself included when it has a body. |
| `<leads>` | `<n> possible` | The sites of `possible callers:`, or the ones it would list if the symbol had no caller. |
| `<leads>` | `<n> package consumer` | No caller and no possible one, and one call under `consumers:`. |
| `<leads>` | `<n> package consumers` | The same, with several. |
| `<leads>` | `<n> use as a value` | None of these either, and one use as a value under `used by:`. |
| `<leads>` | `<n> uses as a value` | The same, with several. |
| `<leads>` | `none in the graph` | No caller, no possible one, no package consumer and no use as a value. It does not prove that nothing calls the symbol. |
| `<leads>` | `<n> in unread code` | The places of `unread code:`, and the ones it leaves out when the symbol has a caller. |
| `<leads>` | `<text>; <n> in unread code` | One of the first six, then the same. |
| `<leads>` | `<text>; none in unread code` | Unread code was searched and does not have the name. |
| `<leads>` | `<text>; <n> file not searched` | One of these, and one file that changed since it was indexed or cannot be read. |
| `<leads>` | `<text>; <n> files not searched` | The same, with several. |
| `<unread>` | `macro` | The arguments of a macro, or the body of a macro definition. |
| `<unread>` | `cfg` | An item or a file that a condition of the build leaves out. |
| `<unread>` | `attribute` | A path given to a key of an attribute. |
| `<unread>` | `callee` | A call whose own name the graph does not hold. |
| `<unread>` | `outside the graph` | A call in a file that no program of the repository reaches. |
| `<unread>` | `text` | A match in the text of a file. |
| `<places>` | `place` | One place. |
| `<places>` | `places` | Several places. |
| `<links-to>` | `, links to <name>` | The symbol the call is linked to by its name alone. |
| `<sites>` | `site` | One site. |
| `<sites>` | `sites` | Several sites. |
| `<sites>` | `<text>, <n> links elsewhere` | One of them is linked to another symbol by its name alone. |
| `<sites>` | `<text>, <n> link elsewhere` | Several of them are. |
| `<section>` | `through an interface` | The calls of a method that the symbol implements. |
| `<section>` | `possible callers` | The calls written with the symbol's name that are not linked to it, when it has no caller. |
| `<section>` | `unread code` | The places in unread code that may call the symbol. |
| `<level-counts>` | `<text>` | `<n> <level>` for each level with a caller, strongest first, joined by `, `. |
| `<repositories>` | `repository` | One repository holds the entry points. |
| `<repositories>` | `repositories` | Several repositories do. |
| `<entries>` | `: <text>` | The processes, `<label> (<repository>)` each (its `process::<entry-identity>` when another process of that repository has the same label), joined by `, `, ending in `+<n> more` when not all fit. |
| `<section>` | `callers` | The calls that reach the symbol. |
| `<section>` | `callees` | What the symbol's calls reach. |
| `<section>` | `annotations` | The symbol's calls that decorate a definition (attributes, decorators, annotations). |
| `<section>` | `used by` | The uses that are no calls reaching the symbol. |
| `<to>` | ` to <text>` | The symbol that receives it as an argument: its name, after its path when another symbol has the same. `context` on it finds the call that runs it. |
| `<runs>` | `; candidates: <text>` | The functions handed over in the parameter or the key that the call runs, joined by `, `. It may run any of them. Under the default budget 20 at most, then `+<n> more`; a larger budget lists more. |
| `<section>` | `uses` | What the symbol's uses that are no calls reach. |
| `<section>` | `consumers` | The calls that reach the symbol through a package import. |
| `<section>` | `provisioners` | The IaC nodes creating the symbol's resources. |
| `<section>` | `contracts` | The contracts the symbol provides and consumes. |
| `<empty-section>` | `callers` | No call reaches the symbol. |
| `<empty-section>` | `callees` | The symbol calls nothing. |
| `<on>` | ` on <name>` | The definition an annotation decorates. |
| `<use-kind>` | `jsx` | Rendered as a JSX element. |
| `<use-kind>` | `type` | Written as a type, or as `typeof` of a value in one. |
| `<use-kind>` | `value` | Read as a value: an argument, an element, a property value, a returned value. |
| `<use-kind>` | `member` | Read as the head of a member chain or of a dotted callee. |
| `<use-kind>` | `extends` | Extended or implemented by a class or an interface. |
| `<use-kind>` | `reexport` | Re-exported from another module. |
| `<use-kind>` | `dynamic` | Taken off a dynamic `import()` of a literal specifier. |
| `<tags>` | ` [<level>]` | The link is not exact. |
| `<tags>` | ` [<range-flag>]` | The dependency's range does not plainly accept the provider's version. |
| `<tags>` | ` [<level>, <range-flag>]` | Both. |
| `<range-flag>` | `range unchecked` | Meada cannot tell whether the range accepts the version. |
| `<range-flag>` | `range mismatch` | The range does not accept the version. |
| `<shape-source>` | `<path> (document)` | The shape comes from a provider document. |
| `<shape-source>` | `<path> (zod)` | From a zod schema. |
| `<shape-source>` | `<path> (literals)` | From the object literals the code returns. |
| `<shape-source>` | `<path> (reads)` | From the fields the code reads. |
| `<carried>` | `response` | What a route returns. |
| `<carried>` | `payload` | What a channel carries. |
| `<fields>` | ` <paths>` | The field paths, none when the shape has no field. |
| `<paths>` | `<text>` | Field paths joined by `, `. |
| `<exchange>` | `<word>` | An exchange. |
| `<key>` | `<word>` | A routing key. |
| `<role>` | `use` | Names the resource in config, with no direction; links only to provisioners. |
| `<role>` | `policy grant` | Names the resource in the resource list of an IAM policy statement, with no direction; links to nothing, is no orphan and carries no orphan note. |
| `<role>` | `builder` | The repository whose configuration publishes an image, or in a pipeline the CI step that builds it. |
| `<role>` | `runner` | A workload that runs an image. |
| `<role>` | `emitter` | An alert rule that attaches a known label. |
| `<role>` | `matcher` | An Alertmanager route that tests a label. |
| `<role>` | `provisioner` | Creates the resource. |
| `<role>` | `writer` | Writes the resource. |
| `<role>` | `reader` | Reads the resource. |
| `<builder>` | `<repository>` | The repository whose configuration publishes the image. |
| `<builder>` | `<identity>` | In a pipeline, the CI step that builds the image. |
| `<role>` | `producer` | Produces to the channel: the symbol around the producing call. |
| `<role>` | `producer <broker> send <channel>` | A documented producer on a subscription's source channel, shown in the target channel's context. |
| `<role>` | `consumer` | Consumes the channel (its handler), or calls the route. |
| `<role>` | `provider` | Serves the route: its handler. |
| `<role>` | `package` | The manifest that declares the package. |
| `<role>` | `dependent` | A dependency entry on the package, or a call that reaches it through an import. |
| `<role>` | `binding <exchange> <binding-pattern>` | A binding that routes the exchange's messages to the queue. |
| `<binding-pattern>` | `<word>` | The binding's routing pattern. |
| `<side>` | `<config-place> [<level>]` | A directionless config use at its key, with its evidence level. |
| `<side>` | `<config-place>` | A declared resource side at its canonical key. |
| `<side>` | `<place> <address> (root <iac-root>)` | A provisioner and its root. |
| `<side>` | `<place> <caller>` | A side in code or IaC: the line and the symbol or source address. |
| `<side>` | `<path>` | A manifest. |
| `<side>` | `<path>#<key-path>` | A monitoring rule or route at its configuration key. |
| `<side>` | `<path> (top level)` | A route file serving with no function of its own. |
| `<side>` | `(repository-level)` | A side declared with no `via`. |
| `<side>` | `<path> (documented only)` | A side only a provider document lists. |
| `<side>` | `<path> <manifest-field>` | A dependency entry of a manifest. |
| `<missing>` | `<text>` | `<field-path> (<level>)` each, joined by `, `. |
| `<unchecked>` | `<text>` | `<field-path> under <field-path>` each, the open part second, joined by `, `. |
| `<contract-kind>` | `http` | An HTTP route. |
| `<contract-kind>` | `channel` | A channel. |
| `<contract-kind>` | `resource` | A resource. |
| `<contract-kind>` | `package` | A package. |
| `<contract-kind>` | `image` | An image. |
| `<contract-kind>` | `alert` | An alert label or route matcher. |

## `trace`

Resource and channel data flows from provider to consumer downstream and back upstream.
A declared key or IaC node participates in the same directed links; a declared read-write
key can continue through its next link. An automatic directionless config use keeps its
terminal behavior unless the same key also has a declared side.
A receiving call keeps its identity in links and process steps; its label gives the actual
call location and owning function. Downstream traversal continues through that owner's body,
including when the receiving call is the start and has no linked writer. Module-level reads
retain their file/line and `(top level)` label. Reverse process membership includes the owner
of a reached receiving operation.


`trace` takes a start (`from`, or `changes: uncommitted`) and a `direction`, `down` (what the
start reaches) or `up` (what reaches it). Its answer is a **chain** or a message.

A chain is one line per node the walk reaches, each indented two spaces per level of depth
below its start, which is at no indentation; a route several providers serve, or
`changes: uncommitted`, may give several starts. A line reached through a link begins with the
link notation. A node already shown above is written again, with `(see above)`, and not
followed; a node that is one of its own ancestors ends with `(cycle)`. When the budget cuts the
chain, the cut note follows the lines that fit. The **footer** closes the chain.

From a symbol, a route, a call site or `changes: uncommitted`, a cut chain keeps whole levels, nearest to
the start first: as many as fit. Meada reads the chain level by level and stops at the first that does not
fit, so its cut note does not say how many lines the whole chain has. So a node with no mark may have more behind it than the lines show,
and one met again nearer to the start is followed there alone. When not even the first level fits,
the lines under each start come from the strongest level to the weakest and are cut. From a
process or an IaC node, a cut chain keeps its first lines, and its cut note counts them all.

From a symbol, a route or a call site, the walk crosses the methods of traits, interfaces and base classes.
Going up from a method that implements one, the calls of that one come after its own callers, marked
`(via <name>)`. Going down from the method of the interface, what implements it comes last, marked
`(implements <name>)`. The level of such a line is the weaker of the call's and of the pair's. From
`changes: uncommitted` the walk does not cross them, and no process does.

The footer reads:

`chain: <chain-level> · <n> hops · <n> repos · <n> tokens`

`<chain-level>` is the greatest level among the lines shown (`none` when none has one); the
numbers are, in order, the lines shown that a link reached (the hops), the repositories the
lines shown are in, and the token estimate of the whole answer, footer included. Last come
the peers a `meada.toml` names that the workspace cannot find, one line each.

A trace from `process::<entry-identity>` (`down` only) begins with a `process` line and walks
the process: an ambiguous call is one line listing its candidates, and a call that is not exact
carries its level with no reason.

| Kind | Line | Meaning |
| --- | --- | --- |
| runs code | `<indent>runs code <repository> <path> [<level>: <reason>]` | A workload reaches the repository's code entry points. |
| run by workload | `<indent>runs code [<level>: <reason>] <repository> <place> <address> (root <iac-root>)` | Code reaches a workload that runs it. |
| provision | `<indent>provisions <contract> [<level>: <reason>] <text>` | A provisioning hop, with its root when it reaches IaC. |
| process | `process <label>` | The process whose steps follow. |
| node | `<indent><node><call-mark?><runs?><use-mark?><repeat?><drift?>` | A node the walk reaches through a call, or a start; going up, also through a use that is no call. |
| link | `<indent><arrow> <node><repeat?><drift?>` | A node the walk reaches through a link. |
| through an interface | `<indent><repository> <place> <name> [<level>: <implementations>] (<pair> <name>)<repeat?>` | A node the walk reaches through a method of a trait, an interface or a base class: one of its callers going up, what implements it going down. |
| cut chain | `… cut after <n> lines (budget <n> tokens); raise budget for more` | The budget cut the chain at a level: the lines it kept. |
| overloads | `<indent><repository> <place> <name> (<n> overloads)<call-mark?><runs?>` | The overloads of one method a call may reach; the walk does not follow them. |
| unresolved | `<indent><repository> <place> (unresolved) <callee><runs?>` | A call whose target Meada cannot read. Going down from a symbol it is written only with what it may run: it ends its branch and is no hop. |
| no provider | `<indent><repository> <place> consumes <contract>, no provider` | A call that consumes a contract no repository of the workspace provides. |
| channel side | `<indent><repository> <place> <verb> <shown-contract>` | A call or handler that produces to or consumes a channel and links to no other side. |
| candidates | `<indent><repository> <place> <callee><step-level?>: <candidates>` | A process step: an ambiguous call and its candidates. |
| footer | `chain: <chain-level> · <n> hops · <n> repos · <n> tokens` | The chain footer. |
| missing peer | `missing peer: <repository>, named by <repository>` | A peer the second repository's `meada.toml` names that the workspace cannot find. |
| no overlap | `no symbol overlaps the uncommitted changes` | `changes: uncommitted` found no symbol to start from. |
| process up | `a process is what its entry point sets in motion: trace it down` | A process traces `down` only. |
| no process | `` no process `<query>`: pass `process::<entry point identity>` `` | No entry point has that identity. |
| not a start | ``` `<query>` is a <sided-kind>, and a trace starts from a symbol, a route or a call site: run `context` on it for its <sides>, then trace from one ``` | A contract listed by its sides is no start. A CI contract a pipeline of the workspace provides is one: the trace starts at that pipeline's file node. |
| fits symbols | ``` `<query>` fits <n> symbols; pass one of: ``` | The name fits several symbols, listed after it. |
| fit symbol | `<node> <identity>` | One of the symbols the name fits, and its identity. |
| fits call sites | ``` `<query>` fits <n> call sites; pass one of: ``` | The name fits several call sites, listed after it. |
| fit call site | `<repository> <place> <call-site>` | One of the call sites the name fits. |
| no start | `` no symbol, route or call site matches `<query>` `` | Nothing to start from. |
| iac reference | `<indent><repository> <place> <address><via?><repeat?>` | From an IaC node: a node it references (`down`) or that references it (`up`), at its block, within its root module. A CI call leaves the root module and the repository as a `link` line: `up` from a pipeline to the CI jobs that call it, `down` from a CI job to the pipeline it calls, and the walk goes on through that node's references. |
| fits iac | ``` `<query>` fits <n> IaC nodes; pass one of: ``` | The address fits several IaC nodes, listed after it. |
| fit iac | `<repository> <place> <iac-pass>` | One of the IaC nodes the address fits, and what to pass for it. |

| Field | Form | Meaning |
| --- | --- | --- |
| `<node>` | `<repository> use <config-place> [<level>]` | A config key; down ends here, up follows only provisioning links. |
| `<node>` | `<repository> <config-place>` | A declared resource key at its canonical location; directed links can continue through it. |
| `<node>` | `<repository> <place> <name>` | A symbol at its definition, or a call site and the name it calls. |
| `<node>` | `<repository> <path> (top level)` | A file: the top level of a file making calls, or a route file serving with no function of its own. |
| `<node>` | `<repository> (repository-level)` | A side declared with no `via`; the branch ends there. |
| `<node>` | `<repository> <path> <name> (documented only)` | A side only a provider document lists, such as `GET /x` or `kafka send orders.created`; the branch ends there. |
| `<call-mark>` | `<mark>` | The call that reaches the node is not exact. |
| `<use-mark>` | ` (<use-kind>)` | Going up, the node reaches the one above through a use of this kind, not a call (TS/JS, and in Rust a function given as a value); a row its file makes goes to the symbol holding it. |
| `<call-mark>` | `<step-level>` | In a process: the call's level, with no reason. |
| `<step-level>` | ` [<level>]` | The level of a call that is not exact. |
| `<repeat>` | ` (cycle)` | The node is one of its own ancestors. |
| `<repeat>` | ` (see above)` | The node is shown above, with what follows it. |
| `<repeat>` | ` (depth limit)` | A node, or a process step, the walk reached at its depth limit, 256 levels below its start (below the IaC node, for the code an IaC trace goes on into): what follows it is not shown. A note at that depth (no provider, an overload set) carries no mark: nothing follows it. |
| `<pair>` | `via` | Going up: the method of the interface that the call reaches. |
| `<pair>` | `implements` | Going down: the method of the interface that the node implements. |
| `<drift>` | ` drift: missing <paths>` | The link's consumer reads fields its provider lacks. |
| `<verb>` | `produces` | Produces to the channel. |
| `<verb>` | `consumes` | Consumes the channel. |
| `<candidates>` | `<text>` | The candidates' identities, an overload set as `<name> (<n> overloads)`, joined by `, `. |
| `<chain-level>` | `<level>` | The weakest level of the lines shown. |
| `<chain-level>` | `none` | No line shown has a level. |
| `<sided-kind>` | `resource` | A resource. |
| `<sided-kind>` | `channel` | A channel. |
| `<sided-kind>` | `package` | A package. |
| `<sided-kind>` | `image` | An image. |
| `<sided-kind>` | `ci` | A CI contract no pipeline or action of the workspace provides. |
| `<sides>` | `writers and readers` | A resource's sides. |
| `<sides>` | `producers and consumers` | A channel's sides. |
| `<sides>` | `packages and dependents` | A package's sides. |
| `<sides>` | `builders and runners` | An image's sides. |
| `<sides>` | `emitters and matchers` | An alert contract's sides. |
| `<sides>` | `providers and consumers` | A CI contract's sides. |
| `<call-site>` | `<identity>::<callee>#<n>` | A call site's identity: its caller's (a symbol, or a file for a call at its top level), what it calls, and its ordinal among the caller's calls of that name. |

## Every tool

| Kind | Line | Meaning |
| --- | --- | --- |
| cut | `… cut after <n> of <n> lines (budget <n> tokens); raise budget for more` | The budget cut the answer (or a symbol's span text): it kept the first number of lines of the second, under the budget named. |
