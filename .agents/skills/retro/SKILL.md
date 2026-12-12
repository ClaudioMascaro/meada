---
name: retro
description: "Review a coding session and propose improvements supported by observed failures."
disable-model-invocation: true
---

## Establish the scope

Use the session the user identified, otherwise the current one. Read the relevant
request, corrections, diff, command results and CI for the tested revision. Keep
private inputs local. If evidence is missing, state which conclusion remains open.

For a retrospective alone, return the analysis and stop. If the user also requested
changes, implement only those within the authorized scope after the analysis.

## Assess the evidence

1. Compare the requested outcome with the delivered behavior. Separate observed
   failures, plausible explanations and missing evidence. Include examples where
   the existing checks prevented a mistake.
2. For each material problem, identify a reproducible case and its expected result.
   Check whether the existing tests cover it and whether the failing path ran them.
   A passing aggregate can hide swapped targets or an omitted input.
3. Choose the smallest effective correction. Fix incorrect behavior in its owner.
   Use an automated check for a mechanical invariant, a documented decision rule
   for a judgment call, or a navigation hint for a hard-to-find dependency.
   Check existing hooks, CI and directory contracts before proposing another layer.
4. Rank recommendations by impact. For each one give the evidence, proposed change,
   a counterexample and an observable acceptance condition. Say which items have
   been verified and which are proposals.

## When implementation is requested

Follow the repository's AGENTS.md, including the local and CI gates. For changes to
agent behavior use [the evaluation cases](../../../docs/agents/behavior-cases.md).
Verify that a client discovers the intended instructions separately from testing
the decisions it makes. Report untested cases and avoid claims of improvement based
only on document length, a successful parse or a green unrelated job.
