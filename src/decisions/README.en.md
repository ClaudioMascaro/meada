# Continuity of saved choices

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Overview

Witnesses that keep a saved choice bound to the same call when the code around it changes, and the providers a call can choose.

## Interface

`Witnesses` reads each source once and keeps one ordered digest per group of the index; `legacy` counts the way older ordinals counted. `eligible` and `associations` give the providers a consumer can choose and the evidence for each. `digest` hashes fields together with the length of each. `[continuity.rs:Witnesses]` `[continuity.rs:eligible]` `[continuity.rs:associations]` `[continuity.rs:digest]`

## Invariants

A provider is eligible only when its contract allows a choice of site. `tracked_caller` compares the tracked source in memory. `[continuity.rs:eligible]` `[continuity.rs:tracked_caller]`

## Side effects

Reads repository files through the cache it is given; creates no checkout or index and writes nothing. `[continuity.rs:tracked_caller]`

## Verification

From the repository root, run `cargo test -p meada --test it -- decisions::`.
