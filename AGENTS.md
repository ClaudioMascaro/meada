# Meada

LLM-free code graph for agents and people: indexes repositories with tree-sitter, links them
through the contracts they share, answers over MCP. Rust, Apache-2.0.

## Invariants

No LLM or network in indexing; local-first, with a model only in the opt-in `meada decide`
command; writes only inside its own index; a compact MCP server with no write tools; one index
per repository; determinism.

## Scope and evidence

- For a question, critique, retrospective or proposed rewrite, inspect the relevant state
  and return findings or draft text. Leave files and external systems unchanged unless
  the request includes implementation. A status question during ongoing work leaves the
  original task in force.
- For implementation, check the branch, status, worktrees and intended base before editing.
  Preserve unrelated changes. State the expected behavior and a counterexample. For a
  defect, reproduce it and verify the correction against the same case.
- Separate what the index observed from what the program does. A missing edge cannot
  prove absence. Check the target and confidence of each association as well as totals.
  When comparing coverage, include missing expected results and unexpected results.
- Keep private repositories, paths, credentials and local measurements out of public
  artifacts. Use synthetic or public reproducers. Respect the requested publication
  scope. Opening a PR leaves the merge to the maintainer unless explicitly authorized.
- At handoff, identify the tested revision, evidence, remaining uncertainty and any
  unrun checks. Distinguish a tested branch, a merged change and a released binary.
  For changes to agent instructions use [behavior cases](docs/agents/behavior-cases.md).

## Language

- Code, identifiers, comments, commit messages, specs, maintainer-written issues and the titles
  of maintainer-written PRs are in English. One exception: the body of a squash commit, below.
- The body of a maintainer-written PR is in Brazilian Portuguese, in plain sentences a reader
  follows in one pass: the `pr` skill holds how. The squash merge takes that body as the commit's
  body, so on `main` an English title sits over a pt-BR body.
- Prose for people (README, CONTRIBUTING, community docs) is written in Brazilian Portuguese
  first; `*.en.md` and `*.es.md` are its translations, in that order of priority. A change to a
  pt-BR doc updates both translations in the same PR, or opens an issue labelled `translation`
  for each one left behind.
- Contributors may write issues, PRs and reviews in pt-BR, Spanish or English; reply in the
  language they used.
- Prose separates clauses with commas, colons or parentheses rather than em dashes.

## Workflow

- A spec is a design document handed to the session that implements it. It is never a GitHub
  issue: specs in issues are off.
- Conventional Commits.
- Local gate before every push: `scripts/check --unpushed`. Between commits,
  `scripts/check --scope <name>` (repeatable) runs fmt, clippy and the tests whose path holds
  the name; `scripts/gate` runs the push gate detached in its own worktree. Docs, agent
  instructions and harness configuration get static checks and harness self-checks; product
  paths run fmt, clippy and tests. For a product integration handoff, also run
  `scripts/clippy-features`. `.githooks/` runs part of the gate on commit and push: enable it
  once per clone with `git config core.hooksPath .githooks`.
- GitHub Actions owns the full integration, UI and deployment checks. CI for the exact PR head
  must be green before marking the PR ready for review or merging into main.
- Product E2E runs only in GitHub Actions, for a relevant large implementation marked with the
  `e2e` label on a non-draft PR; `/prove-meada` holds how. `CAPTURED` is never `PROVED`. A docs,
  instructions or harness-only change reports E2E `N/A`. Mutation audits are manual
  `workflow_dispatch` runs.
- A vendored skill (`.agents/skills/`) that says to build, start or drive the product, or to
  prove a change before saying done, follows the rules above on where and when.

## Red and green on GitHub

A branch push runs `diff.yml`: `scripts/check --scope auto` on a runner, over the branch's whole
change against `main`. Where the machine cannot run the scoped tests, that run stands in for
them: only `scripts/check --static` runs before the push, and the run is the red and the green
of TDD. It is valid for three flows: a new unit test of `meada` or test in `tests/it` (push it
failing, then push the change), a bug fix with its regression test pushed first, and a mutation
of the code a test guards, pushed to a throwaway branch after a green run. Read the test's name
in the log: a red before the `cargo test` line is not the test's red, a green without its name
means no filter selected it, and a green with its name on a push meant to be red means it does
not test the change. The run does not answer for `meada-core`, `ui`, a cloud feature or a test
elsewhere: the pull request's CI finds those and stays the gate. A push made while a run waits
replaces the waiting one.

## Where to read

- `docs/agents/growth.md`: where the code goes as it grows. Read it before adding to a file or a
  module. When one of its signs fires, the change moves that code one stage on, or its PR names
  the move as a follow-up issue. Its last part ("What every stage keeps") holds the review
  rules: read them before writing or reviewing resolution, a contract kind or a language pack.
- Each source directory's `README.md` is its contract (Interface, Invariants, Side effects):
  read the one of the directory you change, and update it when the change alters what it states.
- A limit lives in the code, as a `ponytail:` comment with its reason, never in a catalogue.
- `.mcp.json` also serves `context7`, for what a third-party library's API looks like. Its
  queries leave the machine: public library names and generic questions only.

## Code graph

Meada indexes this repository too: `.mcp.json` serves it as the `meada` MCP server (`search`,
`context`, `trace`). The trigger: a question shaped "who calls X", "what does X call or hold" or
"what does a change to X reach" goes to `context` or `trace` on X before a grep or the read of
a file to answer it; `search` first gives X's full name when only part is known (a method is
`Type.method`). Then read the files it names.

Read `docs/agents/code-graph.md` on a new machine, after a change to a language pack or a
contract kind, and in a worktree or subagent session: it says which tree and binary answer,
what the index does not cover, how to read its levels and how to serve the tree under change.
A wrong answer on Meada's own code is a bug: open an issue with the query, the answer and the
expected one.
