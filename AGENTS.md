# Meada

LLM-free code graph for agents and people: indexes repositories with tree-sitter, links them
through the contracts they share, answers over MCP. Rust, Apache-2.0.

## Superpowers workflow

- Work runs on Superpowers: brainstorming → spec (design doc) → claims check → plan
  (`superpowers:writing-plans`).
- Claims check: once the spec is written, a fresh-context agent verifies each of its claims
  against the code, and the spec is fixed before the plan.
- Execution: a fresh session, not the one that wrote the spec and not subagents, runs the plan
  inline in batches (`superpowers:executing-plans`) with the spec and the plan as its brief. No
  `superpowers:subagent-driven-development`.
- Deviation check: after the final delivery, a fresh-context agent compares it with the spec and
  the plan. Each deviation that shows a missing rule becomes a line in `AGENTS.md` in the same PR.
- Coordinate persisted-format changes with a real writer. For each reader and workspace
  placement, check a query from the opening checkout and inspect the record in its owner.
- For overlapping build declarations, reverse their order and check the source paths of each image.
- For choices backed by a repository-level provider, move its CI call and check the saved choice on reopen.
- mattpocock skills are off (implement, implement-spec, tdd, handoff, to-spec, to-tickets, triage,
  wayfinder and the rest). Allowed: `/grill-me`, `/pr`, `/retro` (with `writing-for-agents`).
- Issues, specs, ADRs and `CONTEXT.md`/`GLOSSARY.md` written with the mattpocock skills are
  questionable: check them against the code before relying on them. ADRs most of all: they don't
  relate to each other, have no hierarchy, and stop reflecting intent as the code moves on.

## Language

- Code, identifiers, comments, commit messages, ADRs, specs and maintainer-written issues and
  PRs are in English.
- Prose for people (README, CONTRIBUTING, community docs) is written in Brazilian Portuguese
  first; `*.en.md` and `*.es.md` are its translations, in that order of priority. A change to a
  pt-BR doc updates both translations in the same PR, or opens an issue labelled `translation`
  for each one left behind.
- Contributors may write issues, PRs and reviews in pt-BR, Spanish or English; reply in the
  language they used.

## Clean room

Meada covers ground that GitNexus (PolyForm Noncommercial) also covers. Build from Meada's own
ADRs and specs. GitNexus source, its npm `dist/` and its tuned
constants stay out of this repo and out of your reading.

## Invariants

The product invariants (no LLM or network in indexing; local-first, with a model only in the
opt-in `meada decide` command; writes only inside its own index; a compact MCP server with no
write tools; one index per repository; determinism) live in
`docs/adr/0002-product-invariants.md`. A change that breaks one starts with a new ADR.

## Workflow

- Conventional Commits.
- Local gate before every push: `scripts/check --unpushed` checks every commit not yet on the
  branch's upstream, or on `origin/main` without one (`scripts/check` alone: the staged diff or,
  on a clean tree, the last commit). Docs, agent instructions and harness configuration get
  pertinent static checks and harness self-checks, without rebuilding the product, running its
  full suite or producing a `.prove-it` receipt. Unknown or product paths conservatively run
  the full applicable gate: fmt, clippy and tests, plus the relevant cloud feature checks (ADR
  0012). Before each commit in between, `scripts/check --scope <name>` (repeatable) runs fmt,
  clippy and only the unit and `tests/it` tests whose path holds a name, such as a module
  (`iac`, `alert`), plus the stored-format golden and the docs tests. Heavy commands run
  through `bounded` when it is on PATH, else one at a time under a lock. `scripts/gate` runs
  the push gate detached in its own worktree (`scripts/gate --wait` gives its result): reach
  for it where a command's time limit would cut the gate, as in a cloud session.
- When extraction changes a caller ID, save a choice with the reference reader and reopen it on the
  same source with the candidate. Verify the selected handler, original author and survival of pruning.
- When handler eligibility changes, reopen and prune a legacy choice whose sole provider is an OpenAPI route.
- Verify a documentary choice against its own operation and server after a same-route handler appears in another service.
- Exercise a documented host with its full public path, its unprefixed path and a direct handler on a different host.
- When a saved operation loses its host, check the remaining picker option after inserting an earlier call.
- Exercise a saved documentary choice across a deployment-only redirect, including a provider that later gains a handler.
- When multiple deployment sources implement the same provider rule, test each with distinct
  route aliases for the same handler and with different handlers for the same expression.
- Whoever changes a file maintains it. A change made for an issue leaves the unit and `tests/it`
  tests of each file it touches under `src/` running every line of that file, the lines it did
  not write included: 100%, or the nearest to it, and each branch and edge case with a test that
  fails without it. The PR names the lines still left out and why. Where `cargo-llvm-cov` is
  installed, `cargo llvm-cov test --show-missing-lines` with the scope's tests lists them; it is
  not part of the gate.
- Keep implementing while a gate, a check or a verifier runs: draft the next ticket in a
  worktree outside the tree, and bring it in once the current one is committed.
- Product E2E runs only in GitHub Actions, for a relevant large implementation marked with the
  `e2e` label on a non-draft PR. Locally, `/prove-meada` prepares the scope and answer keys or
  reads CI evidence; it does not build or start the product. Docs-only follow-up commits also
  skip E2E. Existing artifacts retain their original SHA; pending evidence stays pending.
- For E2E, the PR Evidence section identifies the workflow run, tested SHA and artifact or
  receipt. Capture is not judgment: `CAPTURED` is never `PROVED`, and a relevant surface is not
  done on a `BROKEN` verdict. Without the required CI evidence, report what remains pending.
  For docs, instructions or harness-only validation, report E2E `N/A` in the ordinary validation
  summary, without creating a `.prove-it` receipt.
- Mutation audits are explicit manual GitHub Actions `workflow_dispatch` runs, never an
  automatic task-completion step or a consequence of editing a skill.
- For product integration handoff, also run `scripts/clippy-features` locally; it reads the CI
  feature matrix (ADR 0012). Documentation and harness-only follow-ups do not repeat it.
- GitHub Actions owns the full integration, UI and deployment checks. CI for the exact PR
  head must be green before marking the PR ready for review or merging into main. A branch
  push runs `diff.yml` first (`scripts/check --scope auto` on a runner): a fast answer, never
  the gate. A newer push waits for the run in progress (a red run is a test's evidence), and a
  green product run keeps its debug binary as the artifact `meada-debug-<sha>`.
- `.githooks/` runs part of the gate locally: `cargo fmt --check` and no em dash in staged
  Markdown on commit; on push, a check against the maintainer's private-term list. Enable it
  once per clone with `git config core.hooksPath .githooks`.
- Prose separates clauses with commas, colons or parentheses rather than em dashes.
- Decisions are recorded as ADRs in `docs/adr/`.
- Domain terms are defined in `GLOSSARY.md`. Use them in code, docs and issues.
- Each source directory's `README.md` is its contract (Interface, Invariants, Side effects, the
  EGM bootstrap pattern): read the one of the directory you change, and update it when the
  change alters what it states.
- Where the code goes as it grows is `docs/agents/growth.md`: read it before adding to a file or
  a module. When one of its signs fires, the change moves that code one stage on, or its PR names
  the move as a follow-up issue.
- `docs/agents/` holds only that guide and how to use Meada on Meada. Limits are not catalogued
  there: a limit lives in the code, as a `ponytail:` comment with its reason.
- Coding standards in `CODING_STANDARDS.md`: read them before writing or reviewing resolution, a
  contract kind or a language pack.

## Code graph

Meada indexes this repository too: `.mcp.json` serves it as the `meada` MCP server (`search`,
`context`, `trace`). The trigger: a question shaped "who calls X", "what does X call or hold" or
"what does a change to X reach" goes to `context` or `trace` on X before a grep or the read of
a file to answer it; `search` first gives X's full name when only part is known (a method is
`Type.method`). Then read the files it names.

- The index follows the working tree on every query, but the server runs the installed binary:
  read `docs/agents/code-graph.md` on a new machine, after a change to a language pack or a
  contract kind, and in a worktree or subagent session (which tree it answers about). It also
  says how to build and serve the tree under change, to check a change's answers against itself.
- Read its answers as Meada's own levels say: `exact` is certain, `inferred` and `ambiguous` are
  name matches, and a missing caller is unproven, since calls inside macros (`assert!`,
  `format!`, `vec!`) are not indexed.
- The index follows the default features (ADR 0012 keeps the cloud modules behind features) and
  covers each crate's module tree from `src/lib.rs` and `src/main.rs`. For a module `src/lib.rs`
  declares behind a cargo feature (today `accounts`, `audit`, `catalog`, `directory`,
  `github_app`, `grant`, `oidc`, `postgres`, `proposals`, `snapshot`, `ui`, `valkey` and
  `workspaces`), and for anything under `tests/`, `examples/` or `benches/`, go straight to grep:
  an empty answer there is expected, not a stale index.
- Results under `tests/fixtures/` are test data.
- A wrong answer on Meada's own code is a bug: open an issue with the query, the answer and the
  expected one.

## Library docs

`.mcp.json` also serves the `context7` MCP (locally there may be a claude.ai connector of the same
name too): `resolve-library-id`, then `query-docs`, give what a third-party library's API looks
like. It is an aid to the agent, never part of Meada: no build, test, fixture or ceiling depends
on it (ADR 0002).

- Reach for it for an SDK surface Meada reads but nothing here runs (the AWS, GCP and Azure SDKs
  in Java, .NET, Python and JS), or before writing against a crate method remembered from another
  version. For a crate, prefer its docs.rs source (`/websites/rs_<crate>`): a repository's pinned
  ID can answer with its changelog instead of its API.
- An answer is the latest release unless the ID pins a version, and pinned versions lag
  (Terraform's stop at 1.14). Check it against the locked source (`~/.cargo/registry/src` for a
  crate) before it shapes code, and cite that source, not context7.
- Never for a rule a tool here settles: Terraform and OpenTofu run locally and
  `tests/terraform-oracle/` records their answers. A test's expected value never comes from it.
- At most three calls per question; on a miss, read the primary source.
- Queries leave the machine: public library names and generic questions only, never paths,
  repository or issue names, code from this repository, people's names or private terms. Never
  query GitNexus ("Clean room").

## Agent skills

Review a builder delivery, a PR stack or all open PRs with
[review-meada-stack](.agents/skills/review-meada-stack/SKILL.md).

### Issue tracker

Issues and specs live in GitHub Issues on `ClaudioMascaro/meada`. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default triage labels (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.

### Vendored skills

The kept mattpocock skills (grill-me, grilling, pr, retro, writing-for-agents) and the prove-it
trio of `ray-amjad/skills` live in `.agents/skills/`
(linked from `.claude/skills/`), pinned by `.agents/skills-lock.json`: a skill whose `tree` differs
from its `upstreamTree` carries a local adjustment. An edit to a skill updates its `tree` in the
lock, and `scripts/check` names the value. The plugins that ship the same skills stay disabled in
`.claude/settings.json`, so a session lists each skill once.

They are vendor text, written for any repository: where one says to build, start or drive the
product, or to prove a change before saying done, the Workflow rules above decide where and when
that happens. The prove-it trio stays at its upstream text and is invoked by the user only
(`skillOverrides` in `.claude/settings.json`); `/prove-meada` holds this repository's layout for
proof skills.
