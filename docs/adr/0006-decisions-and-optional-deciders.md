# 6. Decisions and optional deciders

- Status: accepted
- Date: 2026-10-14

## Context

A deterministic core cannot resolve every link. Two cases stay open:

- **Ambiguous link:** a call matches two or more providers.
- **Dynamic URL:** a call whose URL value the core cannot follow.

Something has to resolve them, once, and the answer must not change from run to run (ADR 0002,
invariant 6). A person can resolve them. A language model can too, and some users will want
that. Neither may enter indexing (invariant 1).

## Decision

- The core marks these links `ambiguous` (ADR 0005). It never guesses.
- `meada.decisions.toml`, at the repository root, records each resolution. It is versioned and
  reviewed in PRs like a lockfile.
- Only `meada decide` writes the file. Nothing else does, and the MCP server never does
  (invariant 4).
- Each decision records `by`, which is `human` or a model id, and `p`, the probability the
  decider stated. A decision refers to its call site and candidate by the stable identities of
  ADR 0004.
- Indexing replays the file and gives the link the `decided` level. A model's output is an
  input artifact, never a step of the pipeline, so invariants 1 and 6 hold.
- The decidable kinds through v1 are ambiguous links and dynamic URLs. Community names and
  shape drift triage are not decision kinds in v1.
- Decisions apply as soon as they are written. There is no offline evaluation gate. Safety comes
  from three things: the deterministic core stays primary, the command is opt-in, and git
  history plus PR review cover the file. How decisions with a low `p` are treated is left to the
  track A spec (ADR 0003).
- A decision applies only while its target is one of its item's candidates, the ones `meada
  decide` offers: the providers of an ambiguous link, or the routes a dynamic URL can reach by
  its method and the parts of the URL Meada reads. A target outside them is a stale decision and
  the item stays open, whoever wrote the file.

(Amended 2026-11-16. The first version did not say how replay checks a target, and replay
applied a dynamic URL's decision to any contract a repository serves, so a `GET` call decided to
a `POST` route became a `decided` link (#806).)

(Amended 2026-11-20, #804. The CLI orders dynamic URL candidates by the length of path the
literal fragments leave uncovered, using the original order for ties. The overview shows
the first five, or only the count when no fragment is known. `--list --item` and the prompt
number the full list in the same order as the overview. MCP keeps its existing candidate
order and reports the full count.)

### Decider endpoint

A decider speaks one of two protocols. Its URL, key and model come from the environment.

- **Decisions**: OpenRouter's decisions API, where each open item is a typed `choice` question
  and the answer carries a choice, a confidence and a probability per candidate. This is the
  documented default, with Jev, Typesafe's model for typed judgments, which is cheap per token,
  reached with zero-data-retention routing. The API is labelled alpha upstream, so its adapter
  is isolated and validates request and response shapes strictly.
- **Chat**: any OpenAI-compatible chat completions endpoint, answering a JSON schema with the
  chosen candidate and a self-reported probability. A local model, for example through Ollama,
  works here for zero-cost, fully local use. Economic access is a project principle.
- Any gateway that speaks either protocol works, including regional ones that bill in local
  currency. The documentation lists them once they are public.

(Amended 2026-10-14. The first version said any OpenAI-compatible endpoint with Jev as the
default, but Jev answers through the decisions API, not chat completions.)

## Considered options

- **Jev through OpenRouter only.** Vendor lock-in, and no local option.
- **OpenAI-compatible chat only.** Jev does not speak it, so the typed judgment with
  probabilities that motivated the default would be lost.
- **The vendor's direct API only.** It offers no zero-data-retention outside enterprise
  contracts.

## Consequences

- A decision made by a model is as reviewable as one made by a person: it is a diff in a file.
  The review is where a wrong decision gets caught.
- The excerpt `meada decide` sends is the minimal code needed for the judgment (invariant 2).
  What counts as minimal belongs to the track A spec.

### Handler identity and consumer-scoped moves

An HTTP pick keeps the repository and contract in `target` and records the qualified handler in `site`. Replay requires continuity of the call and its routing evidence. A legacy target with several eligible handlers leaves one choice open. The human picker and both model protocols bind each numbered offer to its site.

The same tracked file accepts `[[move]]` tables with `target`, `from` and `to`. A confirmed move applies within that consumer repository when the old site has disappeared, each hop has a unique successor, the destination is eligible for that call and the independent evidence agrees. A fork or cycle requires inspection. A normal pick affects only its call. The original author and probability follow a supported move.

Upgrade all readers before recording extended data. The strict earlier reader can reject a required member or skip a discovered consumer. Use a reviewed compatible file revision for rollback.

The [local-history rule](0030-local-history-for-legacy-decisions.md) describes how a tracked legacy choice can be checked for reuse of its caller ordinal.

### Documented HTTP operations

When the available provider is an OpenAPI operation, a person or model may select its documented contract. The choice writes the qualified operation in `document`. The `site` field is reserved for handler choices. Replay checks the caller, the operation in its own document and the applicable server binding. The decided edge terminates at the operation, including after discovery of a source handler. Losing the operation or its binding reopens the call. Handler moves apply only to handler choices.
