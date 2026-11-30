# Revisão de decisões no motor

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Visão geral

Métodos do `Engine` que leem as escolhas salvas em `meada.decisions.toml` contra o índice atual, para `meada decide`.

## Interface

`saved` e `saved_for_inspection` acham a escolha salva de uma chamada, também por um identificador antigo. `review_changes` lista as escolhas que uma mudança alcança. `validate_picks` confere escolhas novas antes de salvar. `relocations`, `move_from` e `move_text` acham escolhas cujo local mudou e montam o texto da mudança de handler. `[decision_review.rs:saved_for_inspection]` `[decision_review.rs:review_changes]` `[decision_review.rs:validate_picks]` `[decision_review.rs:relocations]` `[decision_review.rs:move_text]`

## Invariantes

`move_text` recusa a mudança quando a escolha salva ou o candidato mudaram desde a confirmação. `[decision_review.rs:move_text]`

## Efeitos colaterais

Os métodos atualizam o índice antes de ler. `review_changes` lê o Git e escreve a resposta na saída recebida. `move_text` lê `meada.decisions.toml` e devolve o texto novo, sem gravar. `[decision_review.rs:review_changes]` `[decision_review.rs:move_text]`

## Verificação

Na raiz do repositório, execute `cargo test -p meada --test it -- decide:: decisions::`.
