# Testes de avaliação do Terraform

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Visão geral

Quatro módulos filhos dos testes unitários de `iac`: cada um entrega ao avaliador um conjunto de
arquivos Terraform ou OpenTofu em memória e confere os nomes de recurso que ele resolve.

## Interface

`oracle.rs` compara os nomes exatos do Meada com respostas gravadas em `tests/terraform-oracle`,
por caso de módulo e por linha de `recorded.jsonl`. `judge` e `agrees` decidem cada caso pelo
marcador.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs) [oracle.rs:judge](./oracle.rs)
[oracle.rs:agrees](./oracle.rs)

`retype.rs` fixa como o valor de uma variável é convertido para o tipo declarado, ou redefinido
por um override, antes de virar chave ou nome. `answer` monta o recurso leitor e `exact_names`
devolve os nomes exatos, ou `unresolved`.
[retype.rs:answer](./retype.rs) [retype.rs:exact_names](./retype.rs)

`shapes.rs` fixa que uma lista ou tupla de objetos, mapas ou listas dá as mesmas chaves vindas de
qualquer fonte de valor.
[shapes.rs:a_declared_list_of_collections_gives_its_keys_from_every_source](./shapes.rs)

`tofu.rs` fixa como arquivos `.tofu` e `.tofu.json` se combinam com os `.tf`: o nome é exato onde
as duas leituras concordam e `unresolved` onde diferem.
[tofu.rs:answer](./tofu.rs) [tofu.rs:Row](./tofu.rs)

Os quatro arquivos usam `names`, do módulo de testes pai, que avalia a lista de arquivos e
imprime cada nó.
[iac.rs:names](../../iac.rs)

## Invariantes

O valor esperado de um caso do oráculo vem do arquivo `want` do caso ou de `recorded.jsonl`,
nunca do Meada. Um marcador desconhecido faz o teste falhar.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:an_unknown_marker_fails](./oracle.rs)

Os testes do oráculo guardam os próprios dados: a lista de casos de módulo não pode estar vazia,
e `recorded.jsonl` precisa ter mais de 1900 linhas.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs)

Nos outros três arquivos o valor esperado é uma string escrita à mão numa tabela de linhas, e a
asserção leva o rótulo da linha. A comparação de formas exige ao menos um nome exato, para que
duas respostas não resolvidas não passem como iguais.
[tofu.rs:TERRAFORM](./tofu.rs)
[shapes.rs:a_type_without_a_top_level_set_names_what_an_untyped_variable_names](./shapes.rs)

## Efeitos colaterais

`oracle.rs` lê do disco a árvore `tests/terraform-oracle/modules` e o arquivo
`tests/terraform-oracle/recorded.jsonl`, a partir de `CARGO_MANIFEST_DIR`. Não escreve arquivo,
não inicia processo e não usa rede.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs)

`retype.rs`, `shapes.rs` e `tofu.rs` não tocam em arquivos: a entrada é uma lista em memória.
[iac.rs:files](../../iac.rs)

## Verificação

```sh
bounded cargo test --locked -p meada --lib -- iac::tests::oracle:: iac::tests::retype:: iac::tests::shapes:: iac::tests::tofu::
```
