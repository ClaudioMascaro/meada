# Decision review in the engine

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Overview

`Engine` methods that read the choices saved in `meada.decisions.toml` against the current index, for `meada decide`.

## Interface

`saved` and `saved_for_inspection` find a call's saved choice, also by an older identity. `review_changes` lists the choices a change reaches. `validate_picks` checks new choices before they are saved. `relocations`, `move_from` and `move_text` find choices whose site moved and build the text of a handler move. `[decision_review.rs:saved_for_inspection]` `[decision_review.rs:review_changes]` `[decision_review.rs:validate_picks]` `[decision_review.rs:relocations]` `[decision_review.rs:move_text]`

`relations` writes the lines `context` prints for the calls and uses of a symbol inside its repository. The callers come strongest level first, so a cut answer keeps the surest ones. `[relations.rs:relations]`

`widened` reads as a member a name that found nothing as written, for `context`, `trace` and `search`. `[lookup.rs:widened]`

`leads` writes the line that counts the calls that may reach a symbol without being linked to it, and lists them when it has no linked caller. `[leads.rs:leads]`

`unread` finds where the name of a symbol is called in code that no graph holds. A file that changed since indexing counts as not searched. `[unread.rs:unread]`

`dynamic` says to whom a function is handed by name, and what a call of a parameter or of a key may run. `[dynamic.rs:dynamic]`

`through` lists, on what implements a method, the calls of the method it implements. `[implementations.rs:through]`

## Invariants

`move_text` refuses the move when the saved choice or the candidate changed since confirmation. `[decision_review.rs:move_text]`

## Side effects

The methods that compare with the current index refresh it before reading; `saved` only reads the loaded choices. `review_changes` reads Git, creates a temporary checkout of the base revision at `.meada/review-<pid>-<n>` with an index of its own, removed when it ends, and writes its answer to the output it is given. `move_text` reads `meada.decisions.toml` and returns the new text without writing it. `[decision_review.rs:review_changes]` `[../repo.rs:review_checkout]` `[decision_review.rs:move_text]`

## Verification

From the repository root, run `cargo test -p meada --test it -- decide:: decisions::`.
