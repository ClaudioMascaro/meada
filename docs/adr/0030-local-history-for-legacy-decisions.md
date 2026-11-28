# 30. Local history for legacy HTTP decisions

- Status: proposed
- Date: 2026-11-28

## Context

A legacy consumer records its call ordinal, provider repository and HTTP contract. Inserting a call before that ordinal can give the same ID to a different expression. An unchanged decision file alone cannot distinguish them. A later edit to the chosen provider can also leave the call ID intact.

## Decision

For a tracked legacy HTTP decision, allow the consumer's local Git history to supply evidence about the original caller. Follow the current choice through consecutive first-parent revisions of the decision file. A changed target or author begins a new choice. When the caller file has changed since that revision, compare the indexed caller with the tracked source. A collision reopens the call and preserves the saved choice and its author.

This adds one input to invariant 6 of [ADR 0002](0002-product-invariants.md). Two copies with the same working files can differ on a legacy choice when only one contains historical evidence of a collision. An untracked choice or a checkout without enough local history follows the legacy single-handler rule. Inspection of a changed caller reports inconclusive historical evidence. A bounded first-parent walk limits the cost of checking a long-lived decision file. An extended choice carries its own witness and provider evidence.

History reads use local objects. A partial clone keeps its missing objects. A reader leaves the mirror and decision file untouched. The exercise for this rule covers a repick, a harmless insertion, a reused ordinal and a read-only mirror.
