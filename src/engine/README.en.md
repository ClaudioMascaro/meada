# Decision review in the engine

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Overview

`Engine` methods that read the choices saved in `meada.decisions.toml` against the current index, for `meada decide`.

## Interface

`saved` and `saved_for_inspection` find a call's saved choice, also by an older identity. `review_changes` lists the choices a change reaches. `validate_picks` checks new choices before they are saved. `relocations`, `move_from` and `move_text` find choices whose site moved and build the text of a handler move. `[decision_review.rs:saved_for_inspection]` `[decision_review.rs:review_changes]` `[decision_review.rs:validate_picks]` `[decision_review.rs:relocations]` `[decision_review.rs:move_text]`

## Invariants

`move_text` refuses the move when the saved choice or the candidate changed since confirmation. `[decision_review.rs:move_text]`

## Side effects

The methods refresh the index before reading. `review_changes` reads Git and writes its answer to the output it is given. `move_text` reads `meada.decisions.toml` and returns the new text without writing it. `[decision_review.rs:review_changes]` `[decision_review.rs:move_text]`

## Verification

From the repository root, run `cargo test -p meada --test it -- decide:: decisions::`.
