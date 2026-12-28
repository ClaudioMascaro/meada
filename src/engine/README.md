# Revisão de decisões no motor

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Visão geral

Métodos do `Engine` que leem as escolhas salvas em `meada.decisions.toml` contra o índice atual, para `meada decide`.

## Interface

`saved` e `saved_for_inspection` acham a escolha salva de uma chamada, também por um identificador antigo. `review_changes` lista as escolhas que uma mudança alcança. `validate_picks` confere escolhas novas antes de salvar. `relocations`, `move_from` e `move_text` acham escolhas cujo local mudou e montam o texto da mudança de handler. `[decision_review.rs:saved_for_inspection]` `[decision_review.rs:review_changes]` `[decision_review.rs:validate_picks]` `[decision_review.rs:relocations]` `[decision_review.rs:move_text]`

`relations` escreve as linhas que `context` mostra para as chamadas e os usos de um símbolo dentro do repositório dele. As chamadas vêm do nível mais forte para o mais fraco, para que uma resposta cortada guarde as mais certas. `[relations.rs:relations]`

`widened` lê como membro um nome que não achou nada como está escrito, para `context`, `trace` e `search`. `[lookup.rs:widened]`

`leads` escreve a linha que conta as chamadas que podem chegar a um símbolo sem estar ligadas a ele, e as lista quando ele não tem chamador ligado. `[leads.rs:leads]`

`unread` acha onde o nome de um símbolo é chamado em código que nenhum grafo guarda. Um arquivo que mudou desde a indexação conta como não pesquisado. `[unread.rs:unread]`

`dynamic` diz a quem uma função é entregue pelo nome e o que uma chamada de um parâmetro ou de uma chave pode executar. `[dynamic.rs:dynamic]`

`through` lista, em quem implementa um método, as chamadas do método implementado. `[implementations.rs:through]`

## Invariantes

`move_text` recusa a mudança quando a escolha salva ou o candidato mudaram desde a confirmação. `[decision_review.rs:move_text]`

## Efeitos colaterais

Os métodos que comparam com o índice atual o atualizam antes de ler; `saved` só lê as escolhas carregadas. `review_changes` lê o Git, cria um checkout temporário da revisão base em `.meada/review-<pid>-<n>` com um índice próprio, apagado ao terminar, e escreve a resposta na saída recebida. `move_text` lê `meada.decisions.toml` e devolve o texto novo, sem gravar. `[decision_review.rs:review_changes]` `[../repo.rs:review_checkout]` `[decision_review.rs:move_text]`

## Verificação

Na raiz do repositório, execute `cargo test -p meada --test it -- decide:: decisions::`.
