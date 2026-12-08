# Decisões

Uma ligação ambígua (vários provedores servem a rota) ou uma URL dinâmica (a chamada monta a
URL em tempo de execução) fica como item aberto. A ferramenta `search` do MCP, com o tipo
`ambiguous` ou `unresolved`, lista esses itens com o número de candidatos de cada um, não os
candidatos; `meada decide --list` lista os itens com os candidatos. Quem resolve é você, no
modo humano, ou um modelo, se você pedir.

- `meada decide` mostra cada item aberto do repositório, com os candidatos numerados; você
  escolhe um número, ou `s` para pular. Ao fim grava as escolhas em `meada.decisions.toml`, na
  raiz. Não escolheu nada, não grava.
- `--item <id>` trata só aquele item (o id que `meada decide --list` ou a ferramenta `search`
  imprime), mesmo que já decidido, para refazer a decisão; `--dry-run` imprime o arquivo que
  seria gravado e não escreve; `--list` imprime os itens abertos, mais as
  decisões obsoletas, e não pergunta nada; `--prune` remove as decisões obsoletas (não combina
  com as três anteriores).
- `--decider` troca a pessoa por um modelo (veja abaixo); `--show-request` (só com `--decider`)
  imprime cada requisição que seria enviada e não envia nenhuma; `--min-p <p>` (só com
  `--decider`, de 0 a 1) é a probabilidade mínima para o modelo gravar.

A visão geral de `meada decide --list` mostra o `kind = "..."` aceito pelo TOML e até cinco
candidatos. Para uma URL dinâmica, aparecem primeiro as rotas com a menor parte do caminho sem
cobertura pelos fragmentos literais. Quando a chamada não tem fragmento literal, aparece só a
contagem. `meada decide --list --item <id>` mostra a lista completa com a mesma numeração do modo
interativo. Um item sem candidatos informa a causa, por exemplo um método sem rota ou um caminho que
precisa de `[serve] prefix` no provedor.

O array opcional `open_items` do export contém `call`, `kind`, a lista completa e ordenada de
`candidates` para usar em `target` e `limit` quando houver um limite de extração.

`meada.decisions.toml` é um arquivo versionado no git, como um lockfile: o diff dele é o que se
revisa. Cada `[[decision]]` traz a chamada (`call`), o provedor escolhido (`target`), quem
decidiu (`by`: `human` ou o id do modelo) e, para um modelo, a probabilidade (`p`). A
indexação só relê o arquivo: a decisão soma a sua marca à ligação escolhida, e o motivo mostra quem
decidiu. Quando o código muda e uma decisão deixa de caber (a chamada sumiu, o item não está
mais aberto, o provedor sumiu ou não é mais candidato), `meada status` a mostra como obsoleta,
sob o repositório, e `meada decide --prune` remove decisões com `call-gone`, `item-not-open`, `target-gone` ou `not-candidate`. O comando mantém as que esperam um par ausente ou trazem a causa `wrong-kind`,
`unknown-repository` ou `no-candidates`. As três causas indicam, respectivamente, o tipo a
usar, uma identidade que precisa seguir o formato de `meada status` e a falta de qualquer
target que sirva ao item. Uma decisão que espera um par ainda não encontrado aparece à parte. `meada status` avalia as decisões só quando todo
repositório do workspace está indexado nesta versão e o índice de cada um abre e se atualiza;
senão, uma linha no lugar delas diz que não foram avaliadas e por quê.
O alvo precisa ser um dos candidatos do item, os que o `meada decide` lista, também para uma URL
dinâmica: um alvo que o repositório serve mas que a chamada não alcança (outro método, ou um
caminho onde as partes conhecidas da URL não cabem) fica obsoleto, e o item continua aberto.

Num checkout local, `meada.decisions.toml` pode ser um link simbólico: a indexação, `meada
status`, `meada export`, o servidor MCP e os modos do `meada decide` que não gravam (`--list`,
`--dry-run`, `--show-request`) leem o arquivo através dele. Os modos que podem gravar (o
interativo, `--item`, `--decider` e `--prune`) recusam o link, mesmo quebrado, antes de perguntar
ou enviar qualquer coisa, e saem com erro sem gravar nada, tenham ou não algo a gravar: o Meada
grava este arquivo só na raiz do repositório, nunca no destino de um link.

### O que cada escolha vale

Os níveis, do mais firme ao mais fraco, são `exact`, `declared`, `decided`, `inferred`,
`suggested` e `ambiguous`.

- A escolha de uma pessoa deixa a ligação em `decided`, ou num nível mais firme (`exact` ou
  `declared`) quando o que o Meada já tinha lido dela o sustenta. Os outros candidatos da chamada
  saem de `links` e ficam no export, em `excluded_links`, e `meada status` os conta numa linha
  própria.
- A escolha de um modelo deixa a ligação em `suggested` e não tira nada: os outros candidatos
  continuam `ambiguous`, e o item continua aberto para uma pessoa. `meada decide` e `open_items`
  ainda o mostram, e `meada decide --decider` não o envia de novo, a não ser com `--item`.

Uma decisão de provisionamento é sobre `provisions`, não sobre `links`: a de uma pessoa descarta
os outros nomes sem registrá-los, e a de um modelo não descarta nada.

### Decisor por modelo

`meada decide --decider` é o único caminho de Meada até um modelo de linguagem, e só roda quando você o pede.
Quatro variáveis de ambiente o configuram (nada vem de arquivo):

| Variável | Papel | Padrão |
| --- | --- | --- |
| `MEADA_DECIDER_PROTOCOL` | `decisions` ou `chat` | `decisions` |
| `MEADA_DECIDER_URL` | URL base | `https://openrouter.ai` (`decisions`); obrigatória com `chat` |
| `MEADA_DECIDER_KEY` | chave da API, enviada só no cabeçalho `Authorization` | obrigatória com `decisions`; opcional com `chat` |
| `MEADA_DECIDER_MODEL` | modelo | `typesafe/jev-1.14` (`decisions`); obrigatória com `chat` |

- **`decisions`** (o padrão) usa a API de decisões do OpenRouter, com o Jev: uma única
  requisição leva todos os itens, e a resposta traz a probabilidade de cada candidato. A
  requisição pede retenção zero de dados (`zdr: true`, `data_collection: deny`); se o
  OpenRouter recusar essa preferência, a requisição falha e nada é gravado.
- **`chat`** fala com qualquer endpoint compatível com a API de chat da OpenAI
  (`<URL>/chat/completions`), inclusive um modelo local, por exemplo pelo Ollama:
  `MEADA_DECIDER_PROTOCOL=chat MEADA_DECIDER_URL=http://localhost:11434/v1
  MEADA_DECIDER_MODEL=<modelo> meada decide --decider`. Uma requisição por item. A
  probabilidade é a que o próprio modelo diz de si, não uma medida calibrada.

Qualquer gateway que fale um dos dois protocolos serve: basta trocar a URL. HTTPS em qualquer
lugar; HTTP só para `localhost` ou um endereço de loopback.

No modo servidor, as decisões são feitas em um pipeline, não pelo servidor: veja [Decidir em um pipeline](server.md#decidir-em-um-pipeline).

O que sai da máquina, por item: a chamada, a função que a contém (lida do disco) e a lista de
candidatos (repositório, método e caminho), mais o id do repositório que a chama. Nenhum
código do provedor, nenhum outro arquivo. `--show-request` mostra tudo isso antes, com a chave
trocada por `<hidden>`. Cada resposta é validada por item; uma inválida ou uma requisição
que falhou é relatada sem gravar aquele item, e o comando sai com erro.

O decisor grava cada resposta aceita antes de enviar a próxima requisição. Se a execução for
interrompida, repetir o comando com os mesmos arquivos envia apenas os itens que nenhuma
decisão salva respondeu.

Constantes fixas:

- `--min-p` padrão de 0,5: abaixo disso a proposta é impressa como sugestão e não é gravada.
  Muda só por um PR com dados.
- No máximo 50 candidatos por item: com mais, o item é pulado no modo decisor (o modo humano
  ainda o oferece).
- 120 segundos por requisição, da conexão ao último byte, sem tentar de novo.
- No protocolo `decisions`, as probabilidades de uma resposta devem somar 1 com tolerância de
  0,01.

## Escolher e acompanhar um handler HTTP

**Escolha inicial.** Execute `meada decide --item '<id>'` no checkout consumidor. Quando dois handlers atendem à mesma rota, leia o caminho e a evidência ao lado de cada número. Digitar `2` grava a segunda opção em `meada.decisions.toml`. `target` identifica o repositório e o contrato. `site` identifica o handler. A mesma numeração vale para os protocolos `chat` e `decisions`.

**Mudança de local.** Se o handler escolhido desapareceu, `m 2` propõe registrar a segunda opção como destino das escolhas daquele contrato neste consumidor. Confira a origem, o destino e o repositório antes de digitar `yes`. A tabela `[[move]]` preserva o autor e a probabilidade das escolhas aplicáveis. Uma divergência no destino do deploy reabre a escolha. Quando chamadas identificáveis mudam de posição, o comando apresenta os IDs antigos e novos para confirmação conjunta.

**Inspeção.** Antes do commit, execute `meada decide --list --changes uncommitted` no checkout alterado. Antes do push, use `meada decide --list --changes BASE..HEAD` com o head em uso e a árvore limpa. No checkout consumidor indicado, `meada decide --list --item '<id salvo>'` mostra a decisão. A inspeção preserva o arquivo. A revisão compara os membros do workspace nos dois lados do diff. Se o manifesto identificar um consumidor e seu arquivo de decisões estiver ilegível, a saída indica o checkout com inspeção inconclusiva.

## Escolher um contrato documentado

Quando o provedor disponível é uma operação OpenAPI, o picker mostra “contrato HTTP documentado”, o arquivo e a operação. Ao selecionar essa opção, o registro grava, por exemplo, `document = "example.com/api::openapi.yaml::POST /orders"`. O vínculo termina na operação do documento. Se surgir um handler de código, a escolha continua documental. Se a operação ou a associação com a chamada desaparecer, o item reabre para revisão. O modo humano e os dois protocolos de modelo usam as mesmas opções.
