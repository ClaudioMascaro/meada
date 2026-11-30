# Meada

LLM-free code graph for agents and people: indexes repositories with tree-sitter, links them
through the contracts they share, answers over MCP. Rust, Apache-2.0.

## Invariants

- The product: no LLM or network in indexing; local-first, with a model only in the opt-in
  `meada decide` command; writes only inside its own index; a compact MCP server with no write
  tools; one index per repository; determinism.
- Clean room: Meada covers ground that GitNexus (PolyForm Noncommercial) also covers. Build from
  Meada's own specs and code. GitNexus source, its npm `dist/` and its tuned constants stay out
  of this repo and out of your reading.

## Language

- Code, identifiers, comments, commit messages, specs and maintainer-written issues and
  PRs are in English.
- Prose for people (README, CONTRIBUTING, community docs) is written in Brazilian Portuguese
  first; `*.en.md` and `*.es.md` are its translations, in that order of priority. A change to a
  pt-BR doc updates both translations in the same PR, or opens an issue labelled `translation`
  for each one left behind.
- Contributors may write issues, PRs and reviews in pt-BR, Spanish or English; reply in the
  language they used.
- Prose separates clauses with commas, colons or parentheses rather than em dashes.

## Workflow

- Work runs on Superpowers: brainstorming → spec → claims check (a fresh-context agent verifies
  the spec's claims against the code) → plan → execution inline by a fresh session
  (`superpowers:executing-plans`, never `superpowers:subagent-driven-development`) → deviation
  check (a fresh-context agent compares the delivery with the spec and the plan).
- A spec is a design document handed to the session that implements it. It is never a GitHub
  issue: specs in issues are off.
- Conventional Commits.
- Local gate before every push: `scripts/check --unpushed`. Between commits,
  `scripts/check --scope <name>` (repeatable) runs fmt, clippy and the tests whose path holds
  the name; `scripts/gate` runs the push gate detached in its own worktree. Docs, agent
  instructions and harness configuration get static checks only; product paths run fmt, clippy
  and tests. `.githooks/` runs part of it on commit and push: enable it once per clone with
  `git config core.hooksPath .githooks`.
- GitHub Actions owns the full integration, UI and deployment checks. CI for the exact PR head
  must be green before marking the PR ready for review or merging into main.
- Product E2E runs only in GitHub Actions, for a relevant large implementation marked with the
  `e2e` label on a non-draft PR; `/prove-meada` holds how. `CAPTURED` is never `PROVED`. A docs,
  instructions or harness-only change reports E2E `N/A`. Mutation audits are manual
  `workflow_dispatch` runs.

## Where to read

- `docs/agents/growth.md`: where the code goes as it grows. Read it before adding to a file or a
  module. When one of its signs fires, the change moves that code one stage on, or its PR names
  the move as a follow-up issue. Its last part ("What every stage keeps") holds the review
  rules: read them before writing or reviewing resolution, a contract kind or a language pack.
- Each source directory's `README.md` is its contract (Interface, Invariants, Side effects):
  read the one of the directory you change, and update it when the change alters what it states.
- A limit lives in the code, as a `ponytail:` comment with its reason, never in a catalogue.
- `.mcp.json` also serves `context7`, for what a third-party library's API looks like. Its
  queries leave the machine: public library names and generic questions only, never GitNexus.

## Code graph

Meada indexes this repository too: `.mcp.json` serves it as the `meada` MCP server (`search`,
`context`, `trace`). The trigger: a question shaped "who calls X", "what does X call or hold" or
"what does a change to X reach" goes to `context` or `trace` on X before a grep or the read of
a file to answer it; `search` first gives X's full name when only part is known (a method is
`Type.method`). Then read the files it names.

`docs/agents/code-graph.md` says which tree and binary answer, what the index does not cover,
how to read its levels and how to serve the tree under change. A wrong answer on Meada's own
code is a bug: open an issue with the query, the answer and the expected one.
