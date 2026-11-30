# Maintainer examples

One executable supports export review.

## Interface

`golden_diff` compares exports by section and identity. `[golden_diff.rs:diff_docs]`

## Invariants

Comparison with `A...B` requires the common ancestor to be available in the clone. `[golden_diff.rs:resolve]`

## Side effects

The comparison reads Git revisions. `[golden_diff.rs:git]`

## Verification

From the repository root, run `cargo test --examples`.
