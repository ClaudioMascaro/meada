# Meada

Meada indexes repositories, links them through the contracts they share, and answers questions
about the resulting map. This glossary names the concepts the docs, the code and the issues use.

## Language

### Code and index

**Repository**:
A git repository that Meada indexes on its own. It is the unit of ownership and of the index.
_Avoid_: project, codebase, service

**Index**:
What Meada builds for one repository: its symbols, calls and contracts, with no source text of
code. Of config and IaC files it keeps the scalars, as config values (ADR 0025).
_Avoid_: database, cache

**Values cache**:
The file beside a repository's index (`values.db`) that holds, per file a contract extraction
reads the values of, what its language pack parsed, values included, keyed by the file's bytes,
setting and pack and by Meada's build (ADR 0027). A refresh reads it instead of parsing an unchanged file again. No
query reads it, and deleting it costs only time.
_Avoid_: index (it is not one), values table

**Partial export**:
What `search`, `context` and `trace` read of the indexes: every contract row, and of the symbols
and calls only those of the answer. `meada export` reads the whole index instead; both answer
alike.
_Avoid_: slice, cache

**Export format**:
The integer `format` at the top of the canonical export, naming its shape. It rises when a reader
of the previous shape would misread the new one, not when an optional field is added. It is not
the index schema version.
_Avoid_: export version, schema version

**Indexed commit**:
The commit `HEAD` named when an index's content was read. The canonical export carries it as
`commit`, with `dirty` when the checkout differed from it; neither is written outside git or
when nothing trustworthy was recorded.
_Avoid_: provenance (an origin), revision

**Span**:
A range in a source file, stored as a location. The file's content hash (for freshness and before
showing the text) and, for a symbol's span, the hash of its exact bytes (for duplicates) are
stored beside it. Its text is read from disk when shown.
_Avoid_: snippet, line range

**Config value**:
One scalar of a YAML, JSON or IaC file, kept in the index with its file, key path, value, type
(string, number or boolean; an HCL expression or template is stored as written, under the type
`expression` or `template`) and line (ADR 0025). A value past its ceiling is stored cut, with a
mark; one a format marks secret is stored as `redacted`. `search` finds it with kind `value`; it
never enters the export.
_Avoid_: setting, config entry, property

**Data file**:
A YAML or JSON file that only the config value reader takes and that holds more than 1,000
config values, all its documents together (#817, ADR 0025). It keeps none: no `value` hit, no
declared site, no config use. `meada status` counts it apart from the unreadable files and
lockfiles and names it. A Terraform or OpenTofu file, or one a reader of a kind takes as its own
(a template, a Kubernetes object, a document), is never one.
_Avoid_: large config file, dump

**Ceiling**:
A named limit of what Meada reads or evaluates, kept with its value and its reason. What lies
past it is cut, left unresolved or left out, never guessed.
_Avoid_: limitation, known issue, cap, threshold

**Key path**:
Where a config value sits in its file, jq style: keys joined by dots, list items `[n]` from 0, a
key that is not a plain identifier written `["..."]`, and a document index first in a file of
several documents (`[2].spec.replicas`).
_Avoid_: JSON path, selector, pointer

**IaC node**:
A resource-like block of an IaC file (Terraform or OpenTofu, Kubernetes, Compose, Crossplane,
CloudFormation and SAM, Serverless), with an address (`aws_sqs_queue.orders`,
`Deployment.apps/shop/api`, `services.web`), a type, a file and a span, and the label of the
root module or overlay its evaluation starts from. `search` finds it with kind `iac`. A pipeline,
an action, a CI job and a CI step are IaC nodes of the GitHub Actions format (`jobs.build`,
`jobs.build.steps[2]`), which `search` finds with kind `ci` instead.
_Avoid_: resource (a contract), block, node (a server-mode process), manifest

**Reference**:
A static pointer from one IaC node to another, such as a Terraform attribute naming another
resource, a CloudFormation `Ref`, a Kubernetes Service selecting pods, a pipeline holding its CI
jobs or a CI job naming another in `needs`. It is stored like a call and walked by `trace`; it is
not a link.
_Avoid_: edge, dependency, link

**Evaluation unit**:
The IaC files evaluated together: a Terraform module directory (a local module once per call), a
Kustomize tree per overlay, a CloudFormation or SAM template, a Compose project, a Serverless
service file, a pipeline file or an action's manifest. A change to one of its files re-evaluates
all of it.
_Avoid_: stack, project, workspace

**Pipeline**:
A CI configuration file that defines CI jobs: in GitHub Actions, a workflow file under
`.github/workflows/`. A **reusable pipeline** is one that other pipelines can call
(`on: workflow_call`). `workflow` names only the node type of the GitHub Actions format.
_Avoid_: workflow (also a word to avoid for a process), build, CI file

**CI job**:
A job of a pipeline, addressed by its id (`jobs.build`). It runs on a CI runner.
_Avoid_: job (alone: a Cloud Run job is a workload), task

**CI step**:
One item of the step list of a CI job or of a composite action, addressed by its position
(`jobs.build.steps[2]`, `runs.steps[0]`). Its `id`, `name` and `uses` find it without being its
identity.
_Avoid_: step (alone: never a hop), task

**Action**:
A packaged CI step of GitHub Actions: a folder holding `action.yml` or `action.yaml` (composite,
JavaScript or Docker), which a CI step calls with `uses`.
_Avoid_: plugin, task, GitHub action (for a pipeline)

**CI runner**:
The machine a CI job runs on (`runs-on`).
_Avoid_: runner (alone: the consumer of an image contract), agent

**Command table**:
The curated list of command shapes Meada reads from the `run` script of a CI step, each giving one
contract side: an install of a package, a push of an image, a command that starts a program of the
workspace. A command outside the table gives no side.
_Avoid_: shell reader, script parser

**Overlay**:
A directory with a Kustomize `kustomization.yaml` that no other kustomization names as a base: the
root of its evaluation unit, which instantiates its `resources`, `bases` and `components` under it
with `namePrefix`, `nameSuffix`, `namespace` and `images` applied. Its path labels each node it
yields, as a root module's does a Terraform node. A manifest no kustomization lists belongs to the
plain unit of its directory.
_Avoid_: environment, stage, kustomization (the file)

**Pattern**:
A name with a part static evaluation could not resolve, kept with a wildcard in its place. It
links `inferred` to a literal name when its literal part has at least three letters or digits
(separators do not count) and its wildcards fall on segment boundaries; it never links to another
pattern. Not a binding's routing pattern.
_Avoid_: glob, wildcard name, template

**Overridable value**:
A value a deployer can replace without editing the repository that a name went through: a
Terraform root module's variable, by its default or by the value a `terraform.tfvars` or
`*.auto.tfvars` file gives it (a CloudFormation or SAM parameter's default, a Compose
`${VAR:-default}` and the default of a Serverless `${opt:...}` are overridable too; later a Helm
value). `context` lists those of an IaC node's name under `overridable:`; a name that went
through one links `inferred`.
_Avoid_: default (one kind of it), variable, input

**Type table**:
The data file embedded in Meada that says what each IaC type provisions or runs: its contract
kind and broker or resource kind, where its physical name lives and, for a workload, where its
image, environment and code path live. `meada.toml` extends it for private modules and in-house
custom resources. A type it does not know is still an IaC node, with no contract side.
_Avoid_: catalog (a named workspace's repositories), schema, registry

**Language pack**:
What Meada knows about one language: the file extensions it handles and the tree-sitter
queries that read what one file defines, imports, exports and calls. It holds syntax and value
evaluation only: no table of libraries and no form of one (those belong to the contract kinds).
It never touches the index. A pack is done when it passes the conformance suite over its fixture.
_Avoid_: plugin, parser, grammar

**Language adapter**:
The seam between a language pack and Meada's shared scope and import resolution, which
connects each call to the definitions it reaches and gives the call a level.
_Avoid_: driver, frontend, bridge

**Family**:
A class and its ancestors in method resolution order (C3), which is where a member of the class
is looked up. The index keeps the family of each public class whose overloads merge across it
(Java) in the `families` table, so an import from another repository picks the method among the
overloads of the whole family; an ancestor from outside the repository is opaque.
_Avoid_: hierarchy, inheritance chain

**Opaque outside**:
A value whose type comes from outside the repository: a receiver typed by a name nothing binds
(`session: URLSession`), or a local bound to a member read on such a name
(`let session = URLSession.shared`). Its calls get no repository target by name; only an
`extension` the repository writes for that type is reached (`docs/agents/growth.md`, the probe
of the same name).
_Avoid_: external type, unknown type

**Known outside members**:
The member names an outside type declares, when they are a fixed fact of its platform
(`Serializable` declares none, `Comparable` declares `compareTo`), listed by its language pack. An
ancestor of a family that is such a type is opaque only for the names it declares: a call to any
other name resolves as if the family had no outside base (ADR 0019).
_Avoid_: whitelist, transparent bases

**Injector**:
What a contract kind reads off an annotation written on a field or a parameter while it folds a
value (`resolve::Inject`): Spring's `@Value("${key}")` holds the key's value from the module's
configuration. What it gives lives only while the contracts are extracted.
_Avoid_: overlay, binder

**Community**:
A group of symbols in one repository that call each other more than they call the rest, found
deterministically from the calls at `exact` or `inferred` and named after their most common
directory (`src`, `src#2` when another community of the repository has that name too). Every
symbol in at least one such call, as caller or callee, is a member, so one whose only such call
is to itself, or comes from top-level code, is a community of its own; a symbol in no such call
belongs to none.
_Avoid_: cluster, module, component

**Server mode**:
Meada run once for an organisation: `meada mcp --listen` serves the tools over HTTP from mirrors
of the repositories that a workspace manifest lists, each index outside its checkout, refreshed
by `meada index` rather than on every query (ADR 0011). With the snapshot module, nodes do not
run `meada index`: they serve generations a job published (ADR 0012).
_Avoid_: hosted mode, cloud, daemon

**Cloud module**:
An opt-in part of server mode for a deployment on several nodes: a cargo feature, off by
default, plus one section of the bootstrap manifest (the snapshot store, the generation
pointer, the refresh lock, OIDC, the console). A build without the feature carries none of its crates, and with no section a build behaves as the default one (ADR 0012).
_Avoid_: plugin, extension, cloud mode

**Generation**:
The workspace's mirrors and indexes at one commit each, published by one job and served whole
by every node: one bundle per repository, never merged, named by a 16-hex id derived from the
commits, the schema version, the binary version and the entries' blocks (ADR 0012). A client
pins one with `/<identity>@<generation>`.
_Avoid_: snapshot, version, release

**Snapshot store**:
The S3-compatible bucket and prefix the operator configures, where `meada snapshot publish`
uploads generations and from which `meada snapshot pull` downloads them onto a node.
_Avoid_: cache, registry, artifact store

**Refresh lock**:
The lock in Valkey that `meada snapshot lock` holds while the operator's refresh (fetch, `meada
index`, `meada snapshot publish`) runs as its child, so one refresh of a workspace runs at a
time (ADR 0012).
_Avoid_: mutex, lease, job lock

**Fence**:
The number each acquisition of the refresh lock gets, one above the last. The pointer in Valkey
moves only to a higher fence and a node's never to a lower one, so a stalled job never replaces
a newer generation; without the lock every fence is `0`.
_Avoid_: epoch, version, fencing number

**GitHub App**:
A `[[github_app]]` block of the bootstrap manifest: the git host it serves, its REST `api`, its
App id and its private key. With the module, Meada answers the indexing job's git credential
requests with tokens of the App's installations (ADR 0013).
_Avoid_: connection, integration, bot

**Installation**:
A GitHub App installed on an owner (a user or an organisation), GitHub's own term. Meada lists
each App's installations from the GitHub API, keeps them in Valkey, and mints an installation
token for the one it picks for a repository of that owner.
_Avoid_: connection, account, tenant

**Node**:
One process serving the tools in server mode, with the companion that pulls its generations
when it serves them. Nodes only read; the console is not one.
_Avoid_: pod, replica, instance, server

**Heartbeat**:
What a node's pull companion leaves in Valkey after each round: its name, the generation and
fence it serves, the generations it holds, whether it is ready, its version and the time. It
expires soon after the node stops writing it, so a dead node drops out of the fleet on its own.
The console sees the fleet only through heartbeats; it never calls a node.
_Avoid_: status, ping, health check

**Console**:
The management console of server mode: a process of its own, beside the nodes and behind its own
admission, that shows people in a browser the fleet, the snapshot store, admission, the
workspace and the graph, and carries out an operator's changes through the same code as the
CLI's commands. It holds generations as a node does, but it is no node and no MCP server
(ADR 0014).
_Avoid_: dashboard, admin panel, UI

**Operator**:
Whoever runs a server mode deployment and owns its boundary, its admission, its services and
its job. In the console, the global operator is the role that may make every write, held by the
admitted people the identity provider marks with the group or claim the console names, or,
without an identity provider, by the local accounts whose role is operator (ADR 0024); a team
operator may change only its teams' entries (ADR 0015). Its authority over named workspaces is the
**platform administrator** (ADR 0020).
_Avoid_: admin, superuser

**Viewer**:
A person the console admits who is neither the global operator nor a team operator: reads every
view, within what a node would answer their token, and writes nothing.
_Avoid_: reader, guest, read-only user

**Owner**:
The group, read from the token's `groups_claim` or assigned to a local account by the global
operator, that an entry of the workspace version names as the team answering for that
repository. An entry has at most one owner; one without an owner is the global operator's. The
owner is part of the workspace version, never of a generation (ADR 0012's bundle and generation
ids never read it), and never widens what a token may read. It is entry metadata, not an access
list of a workspace and not a source grant (ADR 0015).
_Avoid_: tenant, maintainer, team lead, CODEOWNER

**Team operator**:
A person the console admits, not the global operator, one of whose groups owns an entry of the
current workspace version that their grant reads. They may edit, remove and add entries their
teams own and nothing else: no owner change, no entry without an owner, no generation operation.
A group becomes a team when the global operator assigns it its first entry.
_Avoid_: team admin, team lead, maintainer, tenant admin

**Identity provider**:
The one external token issuer of a server mode deployment, configured in `[oidc]` with its
`type` (generic, Entra ID, Okta or Keycloak) and the table of settings that type needs. It
issues the tokens nodes and the console admit, carries the claims grant (`identities_claim` and
`[oidc.groups]`) and, with the directory, pushes its users and groups to the console; once it is
configured, only the break-glass account of the local accounts still signs in (ADR 0024). Always
written in full: "provider" alone is the side of a contract (ADR 0016).
_Avoid_: provider, IdP, auth provider, login provider

**Grant provider**:
A source of an admitted subject's grant, computed from the subject's groups and GitHub login
whichever token carried them: the identity provider's claims grant (what `[oidc.groups]` maps the
groups to, with the identities `identities_claim` lists), or for a local account the groups table
`[accounts.groups]` (ADR 0024), and the GitHub grant provider (`[oidc.github]` or
`[accounts.github]`, never both), which grants what the token's GitHub login, or a local
account's verified login, holds an accepted role on, in the permissions set the job's role check
wrote at the last refresh. A grant is the union of every configured grant provider's identities,
computed when the token is admitted. Always written in full, never "provider" (ADR 0016).
_Avoid_: provider, grant source, permission source, authorizer

**Data layer**:
Postgres as a cloud module (`[postgres]`): the durable mutable state of server mode, beside the
immutable snapshot store and the volatile Valkey, holding the audit, the permissions set, the
directory and the local accounts in one schema that only `meada postgres migrate` changes. The
console, the job's role check and the CLI twins that write connect to it; nodes only read it;
`meada index` never connects (ADR 0016, ADR 0024).
_Avoid_: database, persistence layer, state store

**Permissions set**:
What the job's role check (`meada github-app roles`) writes to the data layer at every refresh,
one kept and replaced in one transaction: each GitHub repository of the workspace's coverage
(listed, not found, uncovered), every collaborator GitHub listed with its role, and the additions
left out, under the refresh lock's fence so a stalled job cannot replace a newer one (ADR 0016,
#331).
_Avoid_: permissions table, role cache, ACL

**Exclusions file**:
`<index_dir>/workspace/excluded`, which the role check writes beside the pulled version: its
version id, then the additions whose `added_by` holds no accepted role or is `unattributed`
(written before the GitHub grant provider's first permissions set, #454). Every reader of the
pulled version treats them as absent from the workspace and refuses without a file of the pulled
version (#331).
_Avoid_: blocklist, deny list, skip list

**Audit record**:
One row of the data layer's audit: who (the subject, its role and a team operator's owners), what
(the action and its arguments), when (Postgres's clock) and the outcome (`pending`, `accepted`,
`refused`, `failed`) of a console write or a CLI twin of one. It is written as `pending` before
the write touches Valkey or the store, so no write happens without it; the console's stderr line
is not one (ADR 0016, #328).
_Avoid_: audit log entry, audit event, audit line

**Directory**:
The users and groups the identity provider pushes into the data layer through the console's
SCIM 2.0 endpoint (`[directory]`). It feeds the owner picker, flags an owner that names no group,
deprovisions a user the identity provider deactivated and gives an Entra ID overage token its
groups. Meada never pulls it: inbound only (ADR 0016).
_Avoid_: user store, LDAP, address book, IdP sync

**Revocation marker**:
What deleting a provisioned user through the directory leaves: its `userName` and `externalId`,
kept apart from the deleted SCIM resource, so that `GET` and `filter` show the user absent while
the console can still refuse its live tokens. A write naming `active` true for a user matching it by
`[directory] user_attribute` clears it; deactivating a user leaves none, and nodes never read it
(ADR 0016, #334).
_Avoid_: tombstone, soft delete

**Local account**:
A username and password kept in the data layer, with the role operator or viewer and the groups
the global operator assigns, for people who sign in to the console of a deployment without an
identity provider. Its subject is `local:<username>`, never an identity provider's; it is never
deleted or renamed, and it is not an account with Meada (ADR 0024). The global operator may
suspend one: it can no longer sign in and its console writes are refused at once, while its audit
history stays and its reads last until its token expires; reactivated, it is active again.
_Avoid_: user, local user, Meada account, login (a GitHub login is the verified login)

**Default account**:
The local account `admin`, an operator, that the console creates when no account exists. Until
its initial password, generated and printed once on the console's stderr, is changed it may do
nothing else, unless the deployer chose that password (ADR 0024).
_Avoid_: admin user, root, superuser, bootstrap account

**Break-glass account**:
The default account of a deployment with an identity provider and `[accounts] break_glass`: the
one local account that may still sign in, to the console only, as the global operator, so the
console can be recovered while the identity provider is down. It gets no agent token, no account
administration and no verified login (ADR 0024).
_Avoid_: emergency account, admin user, backdoor, recovery user

**Session token**:
The short-lived token the console signs when a local account signs in, admitted by the console
alone and held by the browser for the tab's life, never as a cookie (ADR 0024).
_Avoid_: session cookie, login token, access token, session

**Agent token**:
A token the console signs for a local account's agents, admitted by one surface only (the nodes
or the proposal server), carrying its owner's role and the inputs of its grant, not the grant.
Meada stores none, so its expiry is its revocation (ADR 0024).
_Avoid_: API key (a key kept per account, which Meada does not keep, or the key `meada decide`
uses), personal access token, static bearer, service token

**Signing key**:
The key pair the deployer gives Meada for its own tokens: its private half, held by the console
alone, signs session and agent tokens, and its public half verifies them wherever they are
admitted. Rotating it ends every outstanding token (ADR 0024).
_Avoid_: JWT secret, shared secret, App private key (the GitHub App's, ADR 0013), JWKS (the
identity provider's)

**Verified login**:
The GitHub login a local account proved once with a GitHub personal access token the console
read it with and discarded, held by at most one account. The GitHub grant provider grants from it
as from an identity provider's login claim (ADR 0024).
_Avoid_: GitHub binding (a binding is RabbitMQ's), GitHub link (a link joins a consumer and a
provider), linked account, connected account

### Across repositories

**Peer**:
A repository that another repository's `meada.toml` names as one it shares contracts with.
_Avoid_: member, group, neighbour, dependency

**Workspace**:
The repositories one query can see: the repository where Meada runs, its peers through their
`meada.toml` files (transitively), and the sibling clones whose `meada.toml` names a repository
already in it. Each keeps its own index.
_Avoid_: group, monorepo, organization

**Workspace manifest**:
What lists, for server mode, the repositories of the workspace (remote identity and local path)
and the `[serve]`, `[[resource]]` and `[[peer]]` (`repo` and `base_url_env`, no `path`) of
repositories with no `meada.toml`. By default it is part of the bootstrap manifest, the
versioned `meada.workspace.toml` in an operator's ops repository; when the workspace is kept in
the snapshot store, it is the current workspace version. A repository's own `meada.toml` wins
over it whole. It is never read locally.
_Avoid_: group config, central repository, global configuration

**Bootstrap manifest**:
The file a server mode command is given with `--workspace`: the index directory, the sections of
the cloud modules and of the console, and either the repositories themselves or the choice to
take them from the current workspace version. It holds no secret, and the console never edits
it.
_Avoid_: config file, settings, deployment manifest

**Workspace version**:
One immutable list of the workspace's repositories and their blocks, kept in the snapshot store
with its author, time and message and named by a 16-hex id derived from the entries alone, so
the same list gets the same id anywhere. One version is current at a time; applying an older one
is the rollback, and each generation records the version that produced it.
_Avoid_: revision, snapshot, manifest version

**Named workspace**:
A named query context over a deployment's shared indexed repositories: a record with a
deterministic id, a name and a description, its operators and a versioned manifest of the
repositories and links it selects. It decides what an answer can see and says nothing about how a
repository is indexed or published. Accepted by ADR 0020, whose contracts are ADR 0021.
_Avoid_: tenant, project, environment, isolated workspace

**Deployment workspace**:
ADR 0014's one workspace per deployment, kept as it is when named workspaces exist: the current
workspace version at `{<key_prefix>}:workspace`, with its owners, teams and exclusions, served
by the plain route `/<identity>`. A named workspace is never part of it.
_Avoid_: default workspace, main workspace, global workspace

**Shared indexing**:
Indexing a repository and publishing its bundle and generation once, whatever number of named
workspaces read it: no name costs a second index of the same repository at the same commit, and
`meada index` reads no name (ADR 0020). The repositories one refresh fetches, indexes and
publishes are the **ingestion membership**: the deployment workspace's entries and the entries of
the named workspaces, one per identity (ADR 0021).
_Avoid_: shared index, index sharing, replication

**Platform administrator**:
The global operator of ADR 0014 and ADR 0015, named for the authority it has over named
workspaces: it delegates operators, administers any workspace and is bound by the catalog but not
by repository eligibility. A name for an existing authority, not a new role: no serialized value
changes (ADR 0020).
_Avoid_: admin, superuser, root

**Workspace operator**:
A subject that creates or is delegated one named workspace, and may save, apply, roll back,
rename and delete that workspace only. A fact about a (subject, workspace) pair, recorded in the
workspace's operator list; never a session role, and neither the team operator nor an owner
(ADR 0020).
_Avoid_: workspace owner, workspace admin, team operator

**Inherited viewer**:
Whoever views a named workspace because their own current grant reads every one of its entries.
Nobody is given the role: there is no viewer list, invitation or enrollment, and a group peer of
the creator is a viewer because its own grant reads the same repositories, for instance through
the same repository roles (ADR 0020).
_Avoid_: member, guest, invited viewer

**Catalog**:
The repositories a named workspace could select: those the installations of the GitHub App cover
that the platform administrator's allow list admits, listed by the job in the same permissions set
as the roles. It is not an entitlement: only a repository on which the caller's login holds an
accepted role is selectable (ADR 0021). Built by #341: `[catalog]`, the job's installation
listing, the `source` column of the permissions set and `GET /api/v1/catalog`.
_Avoid_: repository list, inventory, discovery index

**Context**:
A named workspace as a generation records it: its id, the version it was at, its non-excluded
entries with their blocks and the identities that version excludes, and nothing else (no name,
description or operator, which exist only in Postgres). A pinned generation reproduces it
exactly; the node answers it at `/-/workspaces/<id>/<identity>` (ADR 0021, #342).
_Avoid_: view, scope, tenant

**Member**:
A repository only named workspaces select: it is fetched, indexed and bundled once, at
`<[workspaces] mirrors>/<identity>`, and a generation lists it apart from the deployment
workspace's repositories (#342). The plain route never serves it.
_Avoid_: shared repository, extra repository

**Base**:
The `seq` of a named workspace a client read: the fact a write must still find. Every row of its
history moves it by one (apply, rollback, rename, delete, delegation); saving a version does not.
A write whose base is not the workspace's `seq` is `stale_base` and changes nothing (ADR 0021,
#343).
_Avoid_: etag, revision, version number

**Rollback**:
An apply of a version of a named workspace that was current before. Checked like any apply: only
the entries it adds or changes against the current version need eligibility (#343).
_Avoid_: undo, revert

**Eligible**:
Said of a repository for a subject: the catalog holds it, the newest permissions set is fresh and
the subject's login holds an accepted role on it, directly or through a repository group. Creation
and every addition to a named workspace need it; reading uses the grant (ADR 0020).
_Avoid_: entitled, authorized, allowed

**Sponsor**:
An operator of a named workspace whose login holds an accepted role on one of its entries. An
entry no sponsor backs is excluded before the fetch (`no_sponsor`), so the fleet's credentials
never fetch a repository for a workspace GitHub does not let its operators read (ADR 0021).
_Avoid_: adder, requester

**Effective configuration**:
What a repository declares in one context: its own `meada.toml` whole if its mirror has one, else
the context's blocks for the entry, never merged, with the source shown. Indexed-document
coverage belongs to ingestion and is the same in every context; peers, resources and serve hosts
are query-time and may differ per context (ADR 0021).
_Avoid_: merged configuration, resolved config

**Proposal**:
The manifest text, diff, diagnostics and base version the proposal server returns to an agent for
a person to review. It is derived, stateless and persists nothing; saving and applying it are the
console's deliberate acts (ADR 0022).
_Avoid_: draft, submission, pull request

**Proposal server**:
`meada workspaces mcp` (feature `proposals`): the process that answers agents over MCP with the
console's named-workspace functions, persistence off, under a token for `[proposals] audience`.
Neither a node nor the console, and its tools write nothing (ADR 0022).
_Avoid_: agent API, write MCP, submission server

**Provider**:
The side of a contract that serves or defines it, such as the code handling a route or the
manifest of a package.
_Avoid_: server, backend

**Consumer**:
The side of a contract that calls or uses it, such as a client call to a route or a dependent of
a package.
_Avoid_: client, caller

**Unresolved consumer**:
A consumer whose contract Meada could not read from the code after folding constants and
client wrapper arguments, such as a `fetch` of a URL computed at run time. It is shown in
search, context and the export, never linked.
_Avoid_: dynamic call, unknown call

**Declarative client**:
An interface whose methods are the requests, such as an OpenFeign or a Retrofit interface. A
method of one has no call of its own, so it is the consumer, sited at the method; a caller of the
method reaches it as any call, and an open item on it shows the method.
_Avoid_: client interface, proxy

**Client wrapper**:
A function whose call to an HTTP client (`fetch`, `requests`, `httpx` or `aiohttp` in
Python, RestTemplate, WebClient, `java.net.http` or OkHttp in Java) or a message client (a Kafka producer) takes its URL, method or channel name from the
function's own parameters. Each call site of the wrapper is a consumer or producer, read with its
arguments in place of the parameters, through any number of wrapper levels.
_Avoid_: API client, helper, fetcher

**Origin**:
What made a value the code reads: the call of a library's constructor or factory, or what the
source declares a name is, with the methods called on the way. A contract kind accepts a router,
client or producer only on an origin it knows. The evidence the walk accepts is a policy the
reader picks: the flow of values (constants, imports, arguments, returns), `const` bindings
alone, or the declarations the source writes.
_Avoid_: maker, provenance

**Contract**:
What one repository exposes and another depends on, such as an HTTP route, a channel, a package
or a shared resource.
_Avoid_: interface, integration

**Contract kind**:
A category of contract with its own matching rules, such as HTTP route, channel, package, resource,
image or alert.
A kind owns the library forms it reads in each language (the web frameworks and clients of HTTP,
the broker clients of channels), one module per language.
_Avoid_: contract type, protocol

**Package ecosystem**:
The registry a package is published to, which decides the manifests that declare it and the
second part of its contract: npm (`package.json`, `package::npm::<name>`), PyPI
(`pyproject.toml` and `requirements*.txt`, `package::pypi::<name>`), Cargo (`Cargo.toml`,
`package::cargo::<name>`), Go (`go.mod`, `package::go::<name>`), Maven (`pom.xml` and
Gradle's build files, `package::maven::<group>:<artifact>`), NuGet (SDK-style `.csproj`,
`package::nuget::<id>`) or SwiftPM (`Package.swift`, `package::swiftpm::<name>`). An ecosystem is one module
behind the `Ecosystem` trait, registered in a list. A dependency links only to a package of
its own ecosystem, so an npm and a PyPI package of one name never link.
_Avoid_: registry, package manager, language

**Resolved version**:
The version a dependency entry installs, read from the lockfile (a Yarn Berry `yarn.lock`),
beside the range the member's manifest declares (`resolved` in `meada export`).
_Avoid_: installed version, locked version

**Origin**:
Where a resolved version comes from: `npm`, `workspace`, `patch` and the like, the lockfile's
protocol for the entry.
_Avoid_: protocol

**Gateway prefix**:
The rewrite a gateway applies to the paths of a repository: `prefix` is added in front, `strip`
is removed from the start. It is declared in `[serve]`, and the **server path** of each root
`servers` URL of a provider document (`/gw` in `https://api.example.com/gw`) is a prefix too,
for that document's routes, with the `[serve]` strip. A route is also matched by its gateway
path (the prefix followed by its code path without the stripped part); a link made that way is
inferred and its reason names the rewrite. Within one repository a code path match wins.
_Avoid_: base path, path rewrite

**Base URL declaration**:
A `meada.toml` entry (`[[base_url]]`) that says a base URL variable reaches the routes served
under one directory of the same repository; a link through it is `declared`.
_Avoid_: alias, mapping, route table

**Chart base URL pairing**:
A link from a base URL variable to a route through a Helm chart. For each environment, the
chart value gives a host and path, the host identifies one chart, and its image identifies
the package that serves the route through the image builder.

**Builder declaration**:
A `meada.toml` entry (`[[builder]]`) that identifies a CI call and reads its inputs to find
the published image, build context and Dockerfile.

**Provider document**:
An OpenAPI or AsyncAPI file of a repository with a `[serve]` table, found by its name or listed
in `[serve] documents`. Its routes and channel sides are provider contracts of the repository,
each merged into the code side with the same contract when there is one; what it states of a
payload is the side's shape.
_Avoid_: spec file, schema file, contract file

**Documented only**:
A route or channel side that only a provider document lists, with no handler or producing call
in the code. It shows as `<document> (documented only)` in search, context and trace, and a
trace does not enter it.
_Avoid_: virtual route, phantom side

**Shape**:
What a contract carries in its payload, recorded as a set of field paths: dotted, with array
elements written `[]` (`items[].id`), and `[]` first for a payload that is itself an array
(`[].id`). What is recorded is presence, the fields known to be scalars and, for a consumer,
the fields its type marks optional; types are never compared. A part of a shape can be **open**, meaning
Meada cannot list its fields, such as an object that allows any extra property or a schema
behind an external reference; anything below an open part may be present. A shape names its
source, such as the provider document it was read from, and has one form whatever that source
is.
_Avoid_: schema, payload type, body

**Drift**:
A field path in a consumer's shape that the shape of the provider it links to does not contain:
a field the consumer reads that the provider no longer returns. Paths are compared from the
root; one that reaches an open part of the provider's shape is not checked and never drift.
Each drifting path carries its own level, `exact` when the provider's shape and the consumer's
path are both declared (a document, a schema, a type) and `inferred` when either comes from
what code does (field reads, returned literals), while the link keeps its level. `trace`,
`context`, `search` and `meada status` show it.
_Avoid_: breaking change, mismatch, schema diff

**Resource**:
A shared thing that repositories read or write, such as a database, a bucket or a content
dataset, declared in `meada.toml` or provisioned by IaC. A curated kind (`s3`, `dynamodb`, ADR
0026) shares the namespace of declared kinds, so both sides of one name join one contract.
_Avoid_: datastore

**Writer** and **reader**:
The sides of a resource: what writes it (a provider of its contract) and what reads it (a
consumer). Each is a `via` symbol of the entry, the repository as a whole, or a call of a cloud
SDK form that writes or reads it (`GetObject` reads, ADR 0026).
_Avoid_: producer, subscriber

**Channel**:
A queue, topic, bus or stream of a broker, identified by its broker kind and its name as evaluated:
`channel::kafka::orders.created`. The same name under two broker kinds is two channels; broker
clusters are not modelled, so one name of one kind is one channel across the workspace. Every
consumer of a channel links to every producer of it, in the same repository too. A Redis stream
is a channel of the broker kind `redis`.
_Avoid_: queue (for the kind), topic (for the kind), stream (for the kind)

**Producer**:
The provider side of a channel: the call that sends to it, or the call site of a client wrapper
that leads to one. Its consumer side is the handler of the messages, the function a subscription
names. Messages go from producer to handler, so `trace` goes down that way. A RabbitMQ publish
to a named exchange is a producer of no channel by itself: it produces to each queue a binding
routes it to.
_Avoid_: publisher, sender, writer

**Unresolved side**:
A producer or consumer of a channel whose name Meada could not evaluate, such as a topic read
from the environment. Its contract names only the broker kind (`channel::kafka`), it shows as
`(unresolved)` in search, context, trace and the export, and it is never linked nor an open item.
_Avoid_: hole, dynamic channel

**Client declaration**:
A `meada.toml` entry (`[[channel_client]]`) that says a call produces or consumes a broker's
channel, and which argument holds the topic.
_Avoid_: client wrapper (the code's), adapter

**Binding**:
A RabbitMQ `bindQueue(queue, exchange, pattern)`: neither side of a channel, but the rule that
sends a publish to an exchange to a queue whose pattern matches the routing key. Bindings from
any repository of the workspace apply, whatever the exchange type. The match is `exact` when the
pattern is the key and `inferred` for a wildcard.
_Avoid_: route, subscription

**Repository-level**:
A resource side that is the repository as a whole, because its entry names no `via` symbol the
repository has. It shows as `(repository-level)` and a trace does not enter it.
_Avoid_: global, whole-repo

**Provisioner**:
The side of a channel or resource contract that creates it: the IaC node that declares the
queue, bucket or table, labelled by its address and its root module or overlay. Every other side
links to each provisioner through a provisioning link, a link of its own kind; several
provisioners of one name (one per environment) are normal, never ambiguous.
_Avoid_: owner (a team's), creator, infrastructure side

**Workload**:
An IaC node that runs code, as the type table marks it: a Kubernetes pod template owner, a
Compose service, an ECS task definition, a Cloud Run service or job, a Lambda or Azure function.
It is tied to its code through the image it runs or a code path in its own repository.
_Avoid_: service, deployment, app

**Environment entry**:
A variable a workload sets, with its name and its target: a literal, an IaC node's attribute, a
ConfigMap or Secret key, or `envFrom`. An environment read in code resolves against the entries
of the workloads that run that code, and only those.
_Avoid_: env var (the read in code), setting

**Chart environment declaration**:
A `meada.toml` entry (`[[helm_env]]`) that names the values key where a Helm chart keeps its
container's environment, when the chart's templates are not in the repository.
_Avoid_: env mapping, values override

**Image contract**:
The contract `image::<registry>/<repository>` between the repository that builds an image and the
workloads that run it, the name normalized (Docker Hub short names expanded, tag and digest dropped,
lowercase). Its **builder** is the provider, the repository whose CI or build configuration
publishes the image; its **runner** is the consumer, the workload whose image field names it.
Its orphan scope is asked per registry and namespace, the first segment of the repository path
(the registry alone for a path of one segment; a name read as a pattern is in every group its text
before the `*` can start), so a runner of a public image is no orphan where the workspace builds
nothing in that namespace.
_Avoid_: container, artifact; publisher and deployer (for builder and runner)

**Alert contract**:
The contract `alert::<key>::<value>` between what raises an alert and what routes it. Its
**emitter** is the provider, a rule's label or a monitor's tag; its **matcher** is the consumer,
a routing condition that tests it (OpsGenie, PagerDuty, Alertmanager). Equality links `exact`,
a regular expression, prefix or containment `inferred`.
_Avoid_: alert route; router (HTTP vocabulary), source and sink (for emitter and matcher)

**CI contract**:
The contract `ci::<repository identity>/<path>` between a reusable pipeline or an action and what
calls it, the path being the one the call names (the pipeline's file, the action's folder). Its
provider is the node of that file; its consumer is the CI job that calls a reusable pipeline, or
the CI step that calls an action, with the Git ref and the keys of `with` and `secrets` it wrote.
A pipeline or an action from outside the workspace is external: it holds no side, so it is never
an orphan nor an open item.
_Avoid_: CI resource, workflow contract; incidence, usage (for a consumer); wrapper (for a reusable pipeline that calls another: a hop of a chain)

**Git ref**:
The branch, tag or commit a consumer of a CI contract writes after `@`. It is recorded as written
and never resolved; only a full commit id is compared, with the provider's indexed commit.
_Avoid_: ref (alone), reference (a pointer between IaC nodes), version, revision

**Declared permissions**:
The `permissions` block that governs a CI job: its own, else its pipeline's, else `not declared`.
A link of a CI contract compares what the provider's CI jobs declare with what the consumer
declares, and reports only a mismatch.
_Avoid_: effective permissions (they depend on settings outside the repository), grants

**Link**:
A connection Meada makes between a consumer and a provider through a contract. It carries a
level and a reason. A **provisioning link** is a link of its own kind, between any other side of
a contract and a provisioner of it (ADR 0026). A config value that names a contract is a **use**
side with no direction: it joins only provisioning links and orphans, never a consumer to a
provider. A use side at `inferred`, a plain name under a key that names the type, opens no orphan
scope and is never an orphan line, though it keeps its provisioning links.
_Avoid_: edge, bridge, connection

**Policy grant**:
A structured identifier in the resource list of an IAM policy statement (`Resource` or
`NotResource` of a `Statement` entry, `resources` or `not_resources` of a `statement` block of an
`aws_iam_policy_document`): who may touch a resource, not a use of it. It has no direction:
`context` shows it on the resource, and it joins no provisioning link and no orphan (ADR 0026).
_Avoid_: grant alone (a subject's grant is what the console lets it read), permission, policy
use, access

**Orphan**:
A side of a contract whose counterpart the workspace does not hold: a provisioned resource with
no use, a use with no provisioner and, for the image and alert kinds, a side with no counterpart
(ADR 0026). It is a statement of absence, not of a defect. An **orphan line** is the line of
`meada status` that names one.
_Avoid_: dangling, unused, dead (for an orphan); warning, finding (for an orphan line)

**Orphan scope**:
The group in which orphans are asked: a repository or the workspace, per contract kind and
broker, and per registry and namespace for the image kind. Orphan lines are printed only for a
scope that holds at least one side of each role; elsewhere a side carries its mark in `context`
and `search`.
_Avoid_: orphan group, orphan set

**Level**:
How well a link is established: exact, declared, inferred, decided or ambiguous. It is a name,
not a score.
_Avoid_: confidence, score, weight

**Chain**:
A sequence of links followed across repositories, such as A → B → C. It is as strong as its
weakest link. A reusable pipeline that calls another is a hop of a chain, not a client wrapper.
_Avoid_: path, flow

**Hop**:
One link in a chain.
_Avoid_: step, jump

**Entry point**:
A door into a repository: each route an HTTP handler serves (kind `route`, the handler a
function or a file), each channel a consumer handler consumes (kind `channel`), each program
start a language pack declares or a manifest names, such as a console script of a
`pyproject.toml` (kind `program`, a door even when called) and each exported
function or method that nothing in its repository calls, directly or through a package import
of the same repository, an ambiguous candidate counting as a caller and a self-call not (kind
`export`). It has an identity (the handler's identity plus, for a route or a channel, the
contract), a kind and a label (`GET /users/{}`, or the qualified name). No score or threshold
picks entry points: every one has its process.
_Avoid_: root, entrypoint, main

**Process**:
The ordered call tree one entry point sets in motion: its calls inside a repository at every
level and its links to other repositories, ending at leaves, an ambiguous call or link (one
step listing its candidates), an unresolved consumer, a cycle or a missing peer. It is addressed as `process::<entry point identity>`, named by its entry
point's label, and walked on demand from the stored calls and links, never stored.
_Avoid_: flow, workflow, execution path

### Decisions

**Open item**:
An ambiguous link or an unresolved consumer (a dynamic URL) of a repository that no decision
resolves. Its id is the call-site identity (a declarative client's method for a consumer sited
there), and its candidates are the providers the link lists
or the routes the call's method and evaluated URL fragments leave. `search` lists open items
and `meada decide` resolves them.
_Avoid_: pending item, todo

**Decision**:
A recorded resolution of an ambiguous link or a dynamic URL, kept in `meada.decisions.toml` with
who made it.
_Avoid_: override, verdict

**Decider**:
Whoever makes a decision: a person or, if the user opts in, a language model reached through
`meada decide`.
_Avoid_: judge, LLM, oracle

**Stale decision**:
A decision that does not apply because its call site is gone, its item has closed, its kind
does not match the item, the target names an unknown repository, the repository no longer
serves the target, the item has no candidates, or the target is outside the item's candidates.
For a dynamic URL, the candidates are the routes `meada decide` offers for the call (#806).
Indexing ignores stale decisions, so the link stays as the core sees it.
`meada status` and `meada export` report it with the cause. `meada status` evaluates decisions
only when every repository of the workspace is indexed at the current version and each index
opens and refreshes; otherwise it says in one line that it did not, and why (#934). A decision
whose target repository is a missing peer is neither applied nor stale: it waits.
_Avoid_: outdated decision, invalid decision

### Testing

**Golden file**:
A checked-in file holding the expected output of the query engine over a fixture, such as an
export or a rendered answer. Tests compare against it; it changes only through the explicit
bless mode (`MEADA_BLESS=1`) and is reviewed as a diff.
_Avoid_: snapshot, expected output

**Answer key**:
The expected answers a proof or a measurement is judged against, written from a source other
than Meada's own answers and rules: a person's reading, the documented behaviour of the tool
emulated, a record of an execution. A golden file is not one: it holds what Meada answered.
_Avoid_: ground truth, gold standard, labels

**Precision**:
Of what Meada states over a pinned set of repositories, the share its answer key confirms:
counted over links per contract kind and level, and over orphan lines per contract kind. It
says nothing of what Meada missed.
_Avoid_: accuracy, confidence, score, quality

**Statement**:
A link or an orphan line: what Meada asserts about a workspace, and the unit a yardstick judges.
_Avoid_: claim, finding, result

**Pair**:
A contract kind and a statement type (links, or orphan lines): what one yardstick measures and
one line of the gate list (ADR 0029).
_Avoid_: kind alone (a kind has two pairs), category

**Yardstick**:
The measurement of a pair: a pinned corpus of public code, an answer key, thresholds written
before the run and a report the maintainer approves (ADR 0029).
_Avoid_: ruler, benchmark, eval, audit

**Origin**:
Where the statements of a pair come from: a registered module (a language pack, a package
ecosystem, a kind's module for one language) or a row of a command or format table. A yardstick
counts per origin.
_Avoid_: source, reader (the code that reads; an origin is what a report counts by)

**Unmeasured**:
Said of a pair, a level or an origin with fewer judged statements than the floor in the last
approved report of its yardstick. It is neither approval nor failure.
_Avoid_: untested, unknown, pending

**Silent absence**:
A statement the answer key shows that Meada neither makes nor names by an open item or a
ceiling. An **open miss** is one that an open item or a ceiling does name.
_Avoid_: false negative, gap, miss alone; coverage (ingestion's word)

### Roadmap

**Track**:
A line of roadmap work that can run beside the others: A (differentiators), B (languages) or C
(communities and processes).
_Avoid_: stream, epic, milestone
