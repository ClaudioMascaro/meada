# Terraform evaluation tests

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Overview

Four child modules of the unit tests of `iac`: each gives the evaluator a set of Terraform or
OpenTofu files in memory and checks the resource names it resolves.

## Interface

`oracle.rs` compares Meada's exact names with answers recorded under `tests/terraform-oracle`,
per module case and per line of `recorded.jsonl`. `judge` and `agrees` decide each case by its
marker.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs) [oracle.rs:judge](./oracle.rs)
[oracle.rs:agrees](./oracle.rs)

`retype.rs` pins how a variable's value is converted to its declared type, or to the type an
override gives it, before it becomes a key or a name. `answer` builds the reading resource and
`exact_names` returns the exact names, or `unresolved`.
[retype.rs:answer](./retype.rs) [retype.rs:exact_names](./retype.rs)

`shapes.rs` pins that a list or tuple of objects, maps or lists gives the same keys from every
source of a value.
[shapes.rs:a_declared_list_of_collections_gives_its_keys_from_every_source](./shapes.rs)

`tofu.rs` pins how `.tofu` and `.tofu.json` files combine with `.tf` files: a name is exact where
the two readings agree and `unresolved` where they differ.
[tofu.rs:answer](./tofu.rs) [tofu.rs:Row](./tofu.rs)

The four files use `names`, from the parent test module, which evaluates the list of files and
prints each node.
[iac.rs:names](../../iac.rs)

## Invariants

The expected value of an oracle case comes from the case's `want` file or from `recorded.jsonl`,
never from Meada. An unknown marker fails the test.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:an_unknown_marker_fails](./oracle.rs)

The oracle tests guard their own data: the list of module cases may not be empty, and
`recorded.jsonl` must hold more than 1900 lines.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs)

In the other three files the expected value is a hand-written string in a table of rows, and the
assertion carries the row's label. The comparison of shapes requires at least one exact name, so
that two unresolved answers do not pass as equal.
[tofu.rs:TERRAFORM](./tofu.rs)
[shapes.rs:a_type_without_a_top_level_set_names_what_an_untyped_variable_names](./shapes.rs)

## Side effects

`oracle.rs` reads from disk the tree `tests/terraform-oracle/modules` and the file
`tests/terraform-oracle/recorded.jsonl`, from `CARGO_MANIFEST_DIR`. It writes no file, starts no
process and uses no network.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs)

`retype.rs`, `shapes.rs` and `tofu.rs` touch no file: the input is a list in memory.
[iac.rs:files](../../iac.rs)

## Verification

```sh
bounded cargo test --locked -p meada --lib -- iac::tests::oracle:: iac::tests::retype:: iac::tests::shapes:: iac::tests::tofu::
```
