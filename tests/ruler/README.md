# Os dados da régua

A régua ([`scripts/ruler`](../../scripts/README.md)) compara os exports de um binário `meada` com o que sistemas em execução fizeram. Este diretório guarda o que ela compara.

## O que há aqui

| Caminho | O que é |
| --- | --- |
| `p1/<caso>/repos/<nome>/` | os repositórios de um caso pequeno, como o Meada os indexa |
| `p1/<caso>/case.toml` | como rodar o caso |
| `p1/<caso>/key.json` | o gabarito do caso |
| `p2/<sistema>/key.json` | o gabarito de um sistema público, com o pin dele |
| `calls/<sistema>/key.json.gz` | aonde cada chamada de um sistema público chega, segundo um compilador |
| `answers/<sistema>/answers.json` | consultas fixas de `context` e `trace` e o que uma versão lançada respondeu |
| `baseline.json` | quando existe, o relatório com que cada commit é comparado |

O relatório tem cinco peças: `p1` são os casos, `p2` são os sistemas públicos e `p4` são os repositórios públicos que a prova já fixa em `corpus.tsv`, mais o `boutique` de `infra.tsv`. A régua indexa os de `p4` e não os executa, então eles não têm gabarito nem arquivo aqui. A quarta, `calls`, responde a outra pergunta: o grafo liga cada chamada à declaração certa? A quinta, `answers`, confere o que o agente vê: o export fica igual quando a resposta deixa de imprimir uma linha.

## Caso, gabarito e pin

**Um caso** é um ou mais repositórios, cada um um serviço, e o `case.toml` que diz como rodá-los:

- `run` é o comando de um cliente. Cada nome em `bases` é uma variável de ambiente que recebe o endereço de um servidor da régua, que anota cada chamada.
- `serve` é o comando de um servidor, que recebe a porta em `PORT`. A régua manda as requisições de `probe`, e é rota a que não responde 404 nem 405.

Um caso cujo manifesto nomeia uma dependência precisa do lockfile ao lado, ou não é gravado.

**Um gabarito** (`key.json`) é o que o sistema fez ao rodar: as rotas que serviu e as chamadas que recebeu. O de um caso vem da execução dele. O de um sistema público vem dos traces de uma execução e das listas de rotas que os serviços dão.

**O pin** de um sistema público são os campos `url` e `commit` do gabarito dele. O campo `recorded` diz em que commit o gabarito foi gravado.

A régua recusa um gabarito que falta, que não é JSON, que não tem um campo ou que traz outra coisa onde vai uma lista, o de um caso cujos arquivos em `repos/` mudaram (o `hash` não confere) e o de um sistema em que `commit` e `recorded` diferem. O relatório nomeia o recusado, conta os outros e sai com 1.

## O gabarito de `calls`

Este gabarito não vem de uma execução, e sim de um compilador que lê o código do sistema no pin:

| Sistema | Quem julga | O que ele julga |
| --- | --- | --- |
| `spannercg`, `nest` | o verificador do TypeScript | toda chamada que ele resolve |
| `axum` | o `rust-analyzer` | toda chamada que ele resolve, também dentro dos argumentos de uma macro |
| `meada` | o `rustc` | as chamadas de 14 métodos com nomes comuns, como `lines` e `count` |

Para o Meada, cada um dos 14 métodos recebe `#[deprecated]` em uma cópia, e o aviso do compilador aponta cada uso, também dentro dos argumentos de uma macro.

Uma chamada é identificada pelo arquivo e pelo byte onde termina, depois do parêntese que a fecha. Uma declaração, pelo arquivo, pelo byte onde o nome começa e pelo nome. O gabarito não guarda texto do código. Uma chamada sem declaração na lista sai do repositório, então qualquer link dela está errado. Uma que o compilador não resolveu fica fora e conta como `not judged`. No `axum` fica fora também a que o `rust-analyzer` só acompanha até o método de um trait externo que o repositório implementa, como `self.router.clone()` sob `where Router<S>: Clone`.

`limits` diz o que a 1.7.0 acertava e errava: nenhum link certo pode se perder e nenhum errado pode aparecer. Um limite não cumprido aparece como `missed` e o relatório sai com 1. Um gabarito que falta também reprova, e um sistema que não pôde ser buscado também.

Para gravar de novo, mude o pin em `scripts/ruler-calls/record.py` e rode `scripts/ruler record calls <sistema> --bin <meada>`, com o binário lançado que servirá de referência. Os de `spannercg`, `nest` e `axum` seguem as exceções de [dogfood.md](../../docs/agents/dogfood.md). Nenhum job o grava.

## As consultas de `answers`

O `meada` e o `spannercg` têm também uma lista de consultas, feitas por MCP ao checkout no mesmo pin:

| Lista | O que é | O que se confere |
| --- | --- | --- |
| `cut` | símbolos muito chamados cuja resposta de `context` é cortada | quantos chamadores `exact` aparecem |
| `trace` | inícios cuja resposta de `trace` é cortada, para cima e para baixo | se todas as linhas diretas aparecem quando cabem |
| `unresolved` | símbolos sem chamador, com chamadas não resolvidas do mesmo nome | se a resposta avisa em uma linha `leads:` |
| `names` | nomes de métodos sem o tipo | se `context` acha algo |
| `whole` | respostas que cabem inteiras | se alguma linha se perdeu |

O que cada consulta deve mostrar foi lido da resposta inteira da 1.7.0. As linhas de `whole` ficam só como resumo SHA-256, porque podem ser código de terceiros. Os fixtures do Meada ficam de fora (`leave_out`). Os limites funcionam como os de `calls`: quem melhora uma contagem sobe o limite no mesmo pull request. Uma linha que uma versão posterior só alongou, com quem recebe uma função (`(value) to start`) ou com o que uma chamada pode executar (`; candidates: alive`), não conta como perdida. Quando uma versão liga uma chamada a outro símbolo de propósito, as respostas que ela muda são lidas de novo nessa versão, no pull request que as muda, e cada mudança tem ali a sua causa: os membros de interfaces em TypeScript, que viraram símbolos na 1.8.0, mudaram 58 respostas e 19 traces.

Para gravar de novo, rode `scripts/ruler record answers <sistema> --bin <meada>`. Leva alguns minutos e cerca de 2 GB de memória.

## O relatório

O job `ruler` do CI roda em todo commit que muda o produto. Ele escreve o texto no resumo do job e guarda o `report.json` no artefato `ruler-report`. O job falha quando um gabarito é recusado, quando M11 passa de zero, quando um limite de `calls` ou `answers` não é cumprido ou quando o próprio script falha. Uma peça cujos pins não puderam ser buscados aparece como `not run: could not fetch`.

Cada linha é uma contagem (`measure`, `piece`, `entry`, `kind`, `language`, `count`) com os dois números, `n` de `of`. Uma contagem sem um todo tem `of` nulo. Os segundos e a memória ficam à parte, em `cost`, e são o que muda entre duas execuções do mesmo commit. O que o relatório nomeia um a um fica em `listed` e em `identities`.

## As contagens e suas perguntas

| Medida | Pergunta | Contagens | Peças |
| --- | --- | --- | --- |
| M1 | Das rotas que um sistema serve, quantas o Meada tem? Das rotas do Meada, quantas são servidas? | `routes found in <serviço>`; `providers served in <serviço>`, onde as rotas vêm da lista do serviço ou das requisições de `probe`; `providers not of the system in <serviço>`; em `p2`, `providers outside every service` e `consumers outside every service`, que contam todos os tipos | p1, p2 |
| M2 | Das chamadas que um sistema faz, quantas o Meada achou e quantas nomeou? | `calls found`, `calls named` | p1 |
| M3 | Dos links entre serviços, quantos o Meada tem, e quantos dos dele são verdadeiros? | `links found`, `links at the key's service` | p2 |
| M7 | M3 de novo, separado pelo que nomeia o destino do link | `links with a named target` (um host ou serviço nomeado), `links by path alone` (só o caminho casou), `other links`, cada uma também `at the key's service`. Sem link, não há linha | p2 |
| M8 | O que ainda não está ligado, e por quê? | `real doubt` (há mais de um candidato, ou um item aberto), `still not linked` (todo o resto); cada um desses nomes conta também numa segunda linha: `<causa> / <contagem> / <unmatched>`, com as partes que houver, `orphan` (um consumer com nome e sem link) ou o tipo do item aberto; `not linked, of a test`; `key calls not linked: <causa>` | p1, p2, p4 (as chamadas do gabarito só em p1 e p2) |
| M9 | Depois de uma mudança em um handler, quantos dos chamadores dele estão no conjunto afetado? | `callers found` e `callers found at <tier>`, `services of the answers that call`, `changes answered everything`, `edit not seen`, `no span to edit`, `no lockfile to edit` | p2 |
| M10 | O conjunto afetado pelo MCP é igual ao de `meada trace --affected`? | `not comparable`: o `trace` pelo MCP não dá os tiers | nenhuma |
| M11 | O Meada tirou algo que um sistema serve? A meta é zero | `taken out and served: <contradição>` | p1, p2 |
| M12 | Com que frequência cada par de origem e variante acerta? | `providers right under <origem>/<variante>`, `consumers right under …` (p1), `links right under …` (p2) | p1, p2 |
| M15 | Quantas chamadas e rotas gRPC ficam sem leitura? | `gRPC calls read` e `gRPC routes read`: o Meada não tem um tipo gRPC, então hoje nada disso é lido | p2 |
| M16 | Quantas rotas estão em um serviço cujo framework nenhuma tabela nomeia? | em `p2`, `routes in a service no table reads` e `routes in a service with no file read`; em `p4`, `repositories no table reads` e `repositories with no file read` | p2, p4 |
| M18 | Quanto custa? | `export bytes of <repositório>`, `index bytes`, `affected tokens of <rota ou lockfile>` (bytes da resposta divididos por quatro); em `cost`, os segundos e a memória | p1, p2, p4 |
| M19 | Dos links de chamada do grafo, quantos chegam à declaração certa? Das chamadas a um símbolo, quantas estão ligadas? | `<nível> right`, `<nível> unexpected`, `<nível> not judged`; `<nível> unexpected, reaches what is no symbol` (o compilador nomeia uma declaração que o grafo não tem, como o membro de uma interface); `calls to a symbol linked`, `among the candidates` e `missing` | calls |
| M20 | O que o agente pergunta mostra o que devia? | `exact callers shown in cut answers`, `direct rows shown by trace <direção>`, `trace <direção> shows every direct row that fits`, `no caller, unresolved calls of the name and no leads line`, `member names that find nothing`, `rows of a whole answer lost`; em `cost`, os segundos medianos por ferramenta | answers |

As contagens de rotas, chamadas e links de M1, M2, M3, M7 e M12 são de HTTP.

Para M9, a régua insere uma linha de comentário no handler de cada rota que o gabarito mostra chamada, e uma linha em um lockfile, e pergunta o conjunto afetado. Os chamadores de uma rota são os serviços que a chamam, os que chamam alguma rota desses, e assim por diante. Uma rota sem provider conta com nenhum chamador achado. O `of` de `edit not seen` e de `no span to edit` conta todas as rotas perguntadas, também as sem provider, que não são editadas.

## O baseline

`baseline.json` é uma cópia do `report.json` do artefato, que uma pessoa baixa e grava no repositório. **Nenhum comando e nenhum job escreve o baseline.** Quando o arquivo existe, o relatório põe cada contagem ao lado do valor dele, conta à parte o que é novo em M8 e M12 e lista em `no longer reported` os nomes de M8 que sumiram. Um item é o mesmo entre commits pelo arquivo e pelo início da chamada ou do símbolo no código, e, onde não há trecho de código, pelo site e pelo contrato.

## Gravar um gabarito de novo

1. Mude o caso ou o pin. Um arquivo mudado em `repos/` torna o gabarito do caso velho. Uma mudança só no `case.toml` não torna: apague o `key.json` do caso. Para um sistema, mude `commit` e deixe `recorded` como está. No demo do OpenTelemetry, mude também `DEMO_VERSION` em `.github/workflows/ruler-record.yml`, que é a tag do commit.
2. Ponha a label `ruler-record` no pull request. O workflow `Ruler record` grava só o que está velho, e grava de novo a cada push enquanto a label estiver lá.
3. Baixe o artefato `ruler-keys-<PR>-<SHA>`. Ele traz cada gabarito gravado no caminho que ele tem a partir da raiz do repositório. Copie, leia o diff e faça o commit: o job não faz push. O artefato `ruler-captures-<PR>-<SHA>` guarda as capturas dos sistemas.

Até o commit, o relatório recusa o gabarito velho e o job `ruler` fica vermelho.
