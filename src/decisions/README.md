# Continuidade das escolhas salvas

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Visão geral

Testemunhas que mantêm uma escolha salva presa à mesma chamada quando o código em volta muda, e os provedores que uma chamada pode escolher.

## Interface

`Witnesses` lê cada fonte uma vez e guarda um resumo ordenado por grupo do índice; `legacy` conta como os ordinais antigos contavam. `eligible` e `associations` dão os provedores que um consumidor pode escolher e a evidência de cada um. `digest` resume campos junto com o tamanho de cada um. `[continuity.rs:Witnesses]` `[continuity.rs:eligible]` `[continuity.rs:associations]` `[continuity.rs:digest]`

## Invariantes

Um provedor só é elegível se o seu contrato aceita escolha de local. `tracked_caller` compara a fonte rastreada em memória. `[continuity.rs:eligible]` `[continuity.rs:tracked_caller]`

## Efeitos colaterais

Lê arquivos do repositório pelo cache recebido; não cria checkout nem índice e não escreve nada. `[continuity.rs:tracked_caller]`

## Verificação

Na raiz do repositório, execute `cargo test -p meada --test it -- decisions::`.
