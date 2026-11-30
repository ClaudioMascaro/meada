# Exemplos de manutenção

Um executável auxilia a revisão de exportações.

## Interface

`golden_diff` compara exportações por seção e identidade. `[golden_diff.rs:diff_docs]`

## Invariantes

A comparação `A...B` exige um ancestral comum disponível no clone. `[golden_diff.rs:resolve]`

## Efeitos colaterais

O comparador lê revisões do Git. `[golden_diff.rs:git]`

## Verificação

Na raiz do repositório, execute `cargo test --examples`.
