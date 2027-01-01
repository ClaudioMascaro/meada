# Estabilidade

Este documento diz o que você pode usar como base na série 1.x e quando uma mudança no Meada exige uma versão maior. Ele vale a partir da 1.0: a série 0.x não carrega promessa de estabilidade, e qualquer item daqui pode mudar entre versões 0.x.

O Meada segue o [versionamento semântico](https://semver.org/lang/pt-BR/). Na série 1.x, uma mudança que quebre um item congelado só entra em uma versão maior (2.0). Uma mudança aditiva entra em uma versão menor (1.x).

Este documento descreve o build padrão (`cargo install meada`). Os [módulos de nuvem](cloud.md) só existem em builds com a feature correspondente e só acrescentam à superfície; nenhum deles muda o que está listado aqui.

## O que está congelado

### Ferramentas MCP

Estas ferramentas, sempre com estes nomes. Nenhuma escreve. Uma versão menor pode acrescentar outras, que também não escrevem.

| Ferramenta | Parâmetro | Tipo | Padrão | Significado |
| --- | --- | --- | --- | --- |
| `search` | `query` | texto, obrigatório | | Nome a procurar, sem distinguir maiúsculas. |
| `search` | `kind` | texto, opcional | todos | Restringe a um tipo (lista abaixo). |
| `search` | `budget` | inteiro sem sinal de 32 bits, opcional | 2.000 | Orçamento de tokens da resposta. |
| `context` | `symbol` | texto, obrigatório | | Nome do símbolo, `<caminho>::<nome>` ou identidade completa; um recurso (`resource::<tipo>::<id>`), um canal (`channel::<broker>::<nome>`) ou uma rota (`http::GET::/orders`). |
| `context` | `budget` | inteiro sem sinal de 32 bits, opcional | 2.000 | Orçamento de tokens da resposta. |
| `trace` | `from` | texto, opcional | | Início: um símbolo, uma rota (`GET /users/{}` ou seu contrato), um call site ou um processo (`process::<identidade do ponto de entrada>`, só `down`). |
| `trace` | `changes` | texto, opcional | | `uncommitted`: parte dos símbolos que o diff da árvore de trabalho toca. Hoje é o único valor aceito. |
| `trace` | `direction` | texto, opcional | `down` | `down` (o que ele alcança) ou `up` (o que o alcança). |
| `trace` | `budget` | inteiro sem sinal de 32 bits, opcional | 2.000 | Orçamento de tokens da resposta. |

- `trace` pede exatamente um entre `from` e `changes`.
- O orçamento padrão de 2.000 tokens é parte da superfície. Um token é uma estimativa: um token por quatro bytes de saída em UTF-8.
- Os tipos de `search`: `symbol`, `contract`, `route`, `resource`, `channel`, `document`, `package`, `ci`, `drift`, `community`, `process`, `duplicate`, `ambiguous` e `unresolved`.

### Gramática da saída

A saída das ferramentas é texto em linhas, e sua gramática é especificada no [documento de referência da gramática de saída](https://github.com/ClaudioMascaro/meada/blob/main/docs/reference/output-grammar.md) (em inglês, como a superfície MCP). Estão congelados:

- cada tipo de linha de cada ferramenta e o significado de cada um dos seus campos;
- a notação de link `→[nível: motivo]`, com os níveis `exact`, `declared`, `inferred`, `decided` e `ambiguous`;
- os identificadores de contrato, cada um começando pelo seu tipo de contrato: `http::`, `channel::`, `package::`, `resource::`, `ci::`;
- o rodapé de `trace` (`chain: <nível mais fraco> · <n> hops · <n> repos · <n> tokens`);
- a nota que encerra uma resposta cortada pelo orçamento, com a exceção da 1.8.0 descrita abaixo;
- a estimativa de tokens.

Quem lê a saída deve pular os tipos de linha e os campos que não conhece: é assim que uma versão menor acrescenta algo sem quebrar ninguém.

### Linha de comando

Comandos e flags do build padrão:

| Comando | Flags |
| --- | --- |
| `meada index` | `--workspace <manifesto>` |
| `meada status` | `--workspace <manifesto>` |
| `meada export` | `--workspace <manifesto>`, `--repo <identidade>` |
| `meada mcp` | `--listen <endereço>`, `--workspace <manifesto>` |
| `meada decide` | `--item <id>`, `--dry-run`, `--list`, `--prune`, `--decider`, `--show-request`, `--min-p <p>` |

Valem também `meada help`, `--help` e `--version` (`-h`, `-V`).

- `--workspace`, `--repo` e `--listen` são do [modo servidor](server.md). Em `meada export`, `--workspace` e `--repo` vão juntos; em `meada mcp`, `--listen` e `--workspace` vão juntos, e `--listen` serve MCP por HTTP streamable, um endpoint por identidade de repositório.
- `meada decide`: `--prune` não se combina com `--item`, `--dry-run` nem `--list`; `--show-request` e `--min-p` só valem com `--decider`; `--min-p` vai de 0 a 1 e seu padrão é 0,5.
- As variáveis de ambiente do decisor: `MEADA_DECIDER_PROTOCOL` (`decisions` ou `chat`, padrão `decisions`); `MEADA_DECIDER_URL` (padrão `https://openrouter.ai` com `decisions`, obrigatória com `chat`); `MEADA_DECIDER_KEY` (obrigatória com `decisions`, opcional com `chat`); `MEADA_DECIDER_MODEL` (padrão `typesafe/jev-1.14` com `decisions`, obrigatório com `chat`). Veja [Decisões](decisions.md).

### `meada.toml`

Todas as tabelas e chaves. Uma chave desconhecida é erro, com o arquivo, a linha e a chave.

| Tabela | Chave | Tipo | Observação |
| --- | --- | --- | --- |
| `[[peer]]` | `repo` | texto, obrigatório | Identidade do repositório par. |
| `[[peer]]` | `path` | texto, opcional | Dica de onde o clone está, relativa à raiz. |
| `[[peer]]` | `base_url_env` | lista de textos, opcional | Variáveis de onde este repositório lê a URL base do par. |
| `[serve]` | `hosts` | lista de textos, opcional | Hosts em que o repositório responde. |
| `[serve]` | `prefix` | texto, opcional | O que o gateway acrescenta antes dos caminhos. |
| `[serve]` | `strip` | texto, opcional | O que o gateway tira do início dos caminhos. |
| `[serve]` | `documents` | lista de textos, opcional | Documentos OpenAPI ou AsyncAPI além dos achados pelo nome, relativos à raiz. |
| `[[resource]]` | `kind` | texto, obrigatório | Identificador em minúsculas (letras, dígitos e hifens, começando por letra). |
| `[[resource]]` | `id` | texto, obrigatório | Não vazio. |
| `[[resource]]` | `role` | texto, obrigatório | `read`, `write` ou `read-write`. |
| `[[resource]]` | `via` | lista de textos, opcional | Símbolos (`<caminho>::<nome qualificado>`), endereços IaC ou `<arquivo>#<chave>`, com seletores `[chave=valor]`. |

Veja a [configuração](configuration.md).

### `meada.decisions.toml`

Uma tabela, `[[decision]]`, com estas chaves. Uma chave desconhecida é erro.

| Chave | Tipo | Observação |
| --- | --- | --- |
| `kind` | texto, obrigatório | `ambiguous-link` ou `dynamic-url`. |
| `call` | texto, obrigatório | O call site do item, como `meada export` o nomeia. |
| `target` | texto, obrigatório | `<identidade do repositório provedor>::<identificador do contrato>`. |
| `by` | texto, obrigatório | `human` ou o id do modelo. |
| `p` | número, de 0 a 1 | Obrigatório quando `by` é um modelo; proibido quando é `human`. |

Cada `call` aparece em no máximo uma decisão; repeti-lo é erro.

### `meada.workspace.toml`

O manifesto de workspace do [modo servidor](server.md), lido pelo build padrão:

| Tabela | Chave | Tipo | Observação |
| --- | --- | --- | --- |
| (raiz) | `index_dir` | texto, obrigatório | Onde ficam os índices, `<index_dir>/<identidade>/index.db`. |
| `[workspace]` | `source` | texto, opcional | `file` (padrão) ou `store`; `store` exige um build com a feature `generation-pointer`, e o build padrão o recusa com um erro. |
| `[[repository]]` | `repo` | texto, obrigatório | Identidade do repositório. |
| `[[repository]]` | `path` | texto, obrigatório | Onde está o mirror. |
| `[[repository]]` | `owner` | texto, opcional | Grupo (do OIDC ou de uma conta local) responsável; metadado da entrada. |
| `[[repository]]` | `added_by` | texto, opcional | Login do GitHub que acrescentou a entrada; metadado. |
| `[[repository]]` | `added_by_time` | texto, opcional | Quando o console gravou o `added_by`, `YYYY-MM-DDTHH:MM:SSZ` (UTC); metadado. |
| `[repository.serve]` | `hosts`, `prefix`, `strip`, `documents` | | Como em `[serve]` de `meada.toml`. |
| `[[repository.resource]]` | `kind`, `id`, `role`, `via` | | Como em `[[resource]]` de `meada.toml`. |
| `[[repository.peer]]` | `repo`, `base_url_env` | | Como em `[[peer]]`, sem `path`. |

As seções dos módulos de nuvem (`[valkey]`, `[snapshot]`, `[oidc]` e as demais) só existem em builds com a feature correspondente.

### Formato do `meada export`

O export de um repositório é JSON indentado e terminado por uma quebra de linha, com toda lista ordenada: os mesmos arquivos dão bytes idênticos. Uma lista vazia do nível superior some do documento, exceto `files`, `symbols`, `calls`, `providers`, `consumers` e `links`, que sempre aparecem; as listas aninhadas (`members`, `steps`, `contracts`, `fields`) sempre são escritas. O campo `format` nomeia o formato do export (1 hoje). Ele só sobe numa mudança que quem lê o formato anterior leria errado; um campo opcional acrescentado não o sobe, então quem lê o export deve ignorar os campos que não conhece.

| Campo | Conteúdo |
| --- | --- |
| `format` | O formato do export, hoje 1. |
| `repository` | Identidade do repositório. |
| `commit` | O commit indexado; some fora do git, antes do primeiro commit e quando nada confiável se sabe. |
| `dirty` | Se o checkout diferia de `commit`; some com ele. |
| `files` | `path`, `hash`. |
| `symbols` | `id`, `span` (`path`, `start`, `end`), `hash`. |
| `calls` | `id`, `caller`, `target`, `level`, `candidates`, `span`, `narrowed`, `decorates`, `external` (`module`, `name`), `line`. Chamadas Python, JavaScript e TypeScript têm `external` (nas duas últimas, o `name` `default` é o módulo como um todo), com uma entrada por módulo de fora do repositório que a chamada pode querer dizer (várias quando mais de um import pode dar o nome), e uma chamada sem ele não está demonstrada como interna; a entrada não prova que a chamada sai do repositório, pois em Python um módulo de mesmo nome em outra pasta dele não é procurado, nem se descarta o nome que outro pacote do repositório não tem. `line` é a linha em que a chamada começa no arquivo como foi indexado, como `span`, e só vem junto de `external`. |
| `providers` | `contract`, `site`, `gateway`, `shape`, `marks`, `level`, `unread`. |
| `excluded` | As rotas HTTP retiradas de `providers` por estarem num arquivo de teste: cada entrada traz o provedor como estava quando saiu, mais `contradiction` e `pattern`. Nenhum passo posterior alcança a entrada (um documento de API, uma forma de gateway, a marca `handler`/`absent`), e um documento que lista a mesma rota ainda dá um provedor desse contrato. |
| `consumers` | `contract`, `site`, `via`, `shape`, `marks`, `level`, `unread`, `test` (`true` num arquivo de teste, omitido nos demais casos); no consumidor de um contrato de CI, também `ref`, `with` e `secrets`, cada um omitido quando vazio, e `absent` (`true`, omitido nos demais casos) quando nenhum repositório do workspace provê o contrato no commit indexado; no consumidor em um job de CI, também `permissions`, o bloco declarado que rege o job (o dele, senão o do pipeline: uma palavra ou um mapa de níveis), omitido quando nenhum é declarado ou lido. |
| `bindings` | `contract`, `exchange`, `pattern`, `site`. |
| `documents` | `path`, `format` (`openapi` ou `asyncapi`), `version`, `contracts`. |
| `publishes` | `exchange`, `key`, `site`. |
| `packages` | `name`, `version`, `repository`, `directory`, `ecosystem`. |
| `dependencies` | `manifest`, `field`, `name`, `alias`, `range`. |
| `imports` | `site`, `specifier`, `name`, `level`, `how`, `target`. |
| `communities` | `name`, `members`. |
| `handed` | `recipient`, `slot`, `function`, `path`, `start`: uma função entregue pelo nome a um símbolo. `slot` é a posição do argumento, a chave de um objeto escrito ali (`0.done`) ou a chave de uma tabela. |
| `invoked` | `recipient`, `slot`, `call`, `path`: uma chamada que executa o que o símbolo recebeu. |
| `implementations` | `member`, `implementation`: um método de um trait, de uma interface ou de uma classe base, e um que o implementa. Um método com corpo que tem outra implementação também é a sua própria. |
| `links` | `consumer`, `provider`, `contract`, `level`, `reason`, `marks`, `by`, `p`, `drift` (`missing`, `unchecked`). |
| `processes` | `entry_point`, `kind` (`route`, `export`, `channel` ou `program`), `label`, `steps`. |
| `open_items` | Os itens abertos do repositório: `call`, `kind` (`ambiguous-link` ou `dynamic-url`), `candidates` (targets completos, únicos e ordenados), e `limit` quando presente. |
| `stale_decisions` | As decisões que não se aplicam: `call`, `target`, `cause` e `expected_kind` para `wrong-kind`. |
| `uses` | `contract`, `site`, `at`, `level` (`exact` ou `inferred`). |
| `policy_grants` | `contract`, `site`, `at`. |

Os campos de `shape` (`source`, `fields`, `open`, `scalars`, `declared`, `optional`, `guessed`) e de cada passo de `steps` (`depth`, `repository`, `level`, `via`, `node`, `reason`, `mark`, `candidates`, `contract`) fazem parte do formato, e os valores abaixo também:

- `level`: `exact`, `declared`, `inferred`, `decided` e `ambiguous`;
- `shape.source`: um objeto com uma chave, `document`, `zod`, `literals` ou `reads`, cujo valor é o caminho do arquivo;
- `drift.missing`: cada caminho com seu nível; `drift.unchecked`: cada caminho com o caminho aberto que o cobre;
- `imports[].how`: `exports`, `types`, `module`, `main`, `path`, `outDir`, `moduleName`, `topLevel`, `crateName`, `modulePath`, `package` e `namespace`;
- `steps[].via`: `entry`, `call` e `link`;
- `steps[].mark`: `cycle`, `seen`, `ambiguous`, `unresolved`, `no-provider`, `produces`, `consumes` e `depth-limit`;
- `unread.cause`: `returned-value`, `parameter`, `client-base` e `other-part` numa chamada HTTP; `name-not-read` num canal ou recurso; `pattern-not-supported` numa imagem; `composite-action`, `reusable-checkout`, `no-checkout` e `checkout-elsewhere` num passo de CI; `open-install` num script que instala um pacote;
- `unread.count`: `no-path-read`, `none`, `one`, `several` e `not-counted`;
- `unread.unmatched`: `no-routes`, `no-method`, `no-path` e `fits-excluded`;
- `excluded[].contradiction`: `go-test-file` (o nome termina em `_test.go`) e `test-file-name` (os outros sete nomes);
- `excluded[].pattern`: `_test.go`, `.test.`, `.spec.`, `test_*.py`, `*_test.py`, `tests/`, `__tests__/` e `src/test/`; um arquivo que corresponde a dois nomes leva o primeiro desta ordem;
- Os valores de `stale_decisions[].cause` são `call-gone`, `item-not-open`, `wrong-kind`, `unknown-repository`, `target-gone`, `no-candidates`, `not-candidate`.

Um provedor ou consumidor sem `level` traz no lugar dele `unread`, que diz por que o nome não foi lido, e `format` continua 1. `unread` tem `cause`, onde a leitura parou, e `count`: numa chamada HTTP, quantos provedores poderiam responder (`no-path-read` quando nada do caminho foi lido); nos demais casos, `not-counted`. `detail` é o nome que a causa carrega (a função de `returned-value`, o parâmetro de `parameter`). Só uma chamada HTTP tem os outros três: `path`, o que se leu do caminho, com `{}` por parte não lida, omitido só quando `whole` é `false` e nada foi lido (é `/` quando um caminho inteiro não tem nada depois da base); `whole`, `true` quando só pode faltar uma base antes dele (quando é `false`, uma parte não lida no começo ou no fim pode ficar sem o seu `{}`); e `unmatched`, quando `count` é `none`, o motivo (`fits-excluded`: a chamada corresponde só a uma rota de `excluded`). Com `test_routes = true`, o repositório não retira rota nenhuma.

As novas variantes de `meada_core::export::Cause` exigem uma versão principal da crate pública:
vieram com o `meada-core` 2.0.0 (Meada 1.6.0).
Clientes Rust que fazem `match` exaustivo precisam tratar as novas variantes. Leitores JSON
tolerantes a campos desconhecidos aceitam `open_items` no formato 1. Um leitor que valida o conjunto
antigo de causas precisa aceitar as novas.

#### Marcas

Cada provedor, consumidor e vínculo traz `marks`, a lista de como foi lido, sempre escrita. Uma marca tem quatro textos:

| Campo | Conteúdo |
| --- | --- |
| `origin` | A instrução de onde veio o fato. |
| `variant` | Como a leitura saiu. |
| `detail` | O que exatamente: o framework de uma rota; a função chamada, ou a forma de um cliente declarativo (`feign`, `retrofit`, `refit`); uma chave de configuração. |
| `at` | Onde uma pessoa abre para conferir: a chamada que registra uma rota, ou a chamada de assinatura de um consumidor de canal, como o export escreve uma chamada; senão o local do item, `path:line` ou `path#key.path`. |

As marcas de um item são ordenadas por `origin`, `variant`, `at` e `detail`, e uma marca igual é escrita uma vez. Um provedor ou consumidor com nome (o contrato está presente e o seu tipo não o considera não resolvido) traz também `level`, o nível que as suas marcas dão; nos demais casos o campo some. `format` continua 1.

Cada par de origem e variante fala de um fato. O nível de uma lista de marcas é a marca mais forte de cada fato, depois a mais fraca entre elas.

| Fato | Em | O que diz |
| --- | --- | --- |
| `statement` | Um provedor, um consumidor | A instrução que faz o item existir foi lida. |
| `handler` | Um provedor HTTP | O código que serve a rota. |
| `value` | Um provedor, um consumidor, um vínculo | O valor pelo qual veio o nome ou a base. |
| `target` | Um vínculo | Qual provedor o consumidor alcança. |
| `form` | Um vínculo | Como os dois nomes se encontram. |
| `hop` | Um vínculo de pacote | O import que alcança um símbolo do pacote. |
| `choice` | Um vínculo de imagem | Qual de vários nomes o padrão de um builder representa. |

Pares num provedor:

| Origem | Variante | Fato | Nível | O que foi lido |
| --- | --- | --- | --- | --- |
| `route` | `table` | `statement` | `exact` | Um registro de rota no código, reconhecido por uma tabela de nomes; `detail` é o framework. |
| `openapi-operation` | `literal` | `statement` | `exact` | Uma operação de um documento OpenAPI. |
| `iac-route` | `literal` | `statement` | `exact` | Uma rota de um arquivo de implantação. |
| `iac-route` | `overridable` | `value` | `inferred` | O método ou o caminho vem de um valor que pode ser substituído. |
| `handler` | `absent` | `handler` | `inferred` | O local do provedor não é um handler (só HTTP). |
| `channel-call` | `table` | `statement` | `exact` | Uma chamada de produção ou de publicação. |
| `asyncapi-channel` | `literal` | `statement` | `exact` | Um canal de um documento AsyncAPI. |
| `sdk-call` | `table` | `statement` | `exact` | Uma chamada de SDK de nuvem, para um canal ou um recurso. |
| `resource-declaration` | `literal` | `statement` | `declared` | Um recurso declarado no `meada.toml`. |
| `app-config` | `literal` | `value` | `exact` | Um nome lido inteiro da configuração da aplicação, com um valor. |
| `app-config` | `partial` | `value` | `inferred` | A configuração foi lida em parte. |
| `app-config` | `several` | `value` | `inferred` | Lido com vários valores, ou como os valores de um registro. |
| `workload-env` | `agreed` | `value` | `declared` | O nome vem do ambiente de uma carga, e todo ambiente do chart dá o mesmo literal. |
| `workload-env` | `value` | `value` | `inferred` | O nome vem do ambiente de uma carga de qualquer outro modo. |
| `workload-env` | `decided-image` | `value` | `decided` | O valor chega ao contêiner por um vínculo de imagem que uma decisão salva escolheu. |
| `ci-build` | `literal` | `statement` | `exact` | Um passo de build que nomeia sua imagem. |
| `ci-build` | `template-pattern` | `statement` | `declared` | Um curinga escrito no texto literal de um template. |
| `ci-build` | `pattern` | `statement` | `inferred` | Qualquer outro curinga no nome da imagem. |
| `push-command` | `literal` | `statement` | `exact` | Um comando de push de um script. |
| `push-command` | `pattern` | `statement` | `inferred` | O nome enviado tem um curinga. |
| `compose-build` | `literal` | `statement` | `exact` | Um serviço do Compose com build e imagem. |
| `compose-build` | `overridable` | `statement` | `inferred` | A imagem tem um padrão que pode ser substituído. |
| `compose-build` | `pattern` | `statement` | `inferred` | A imagem tem um curinga, de uma variável sem padrão. |
| `manifest-package` | `literal` | `statement` | `exact` | Um pacote que um manifesto declara. |
| `alert-rule` | `literal` | `statement` | `exact` | Uma regra de alerta. |
| `ci-callable` | `literal` | `statement` | `exact` | Uma action ou um workflow reutilizável. |

Pares num consumidor. `sdk-call`, `resource-declaration`, `asyncapi-channel`, `app-config` e `workload-env` também são escritos num consumidor, com as linhas acima:

| Origem | Variante | Fato | Nível | O que foi lido |
| --- | --- | --- | --- | --- |
| `call` | `table` | `statement` | `exact` | Uma chamada de cliente, reconhecida por uma tabela de nomes; `detail` é a função chamada, ou a forma de um cliente declarativo. |
| `channel-receive` | `table` | `statement` | `exact` | Uma instrução de consumo ou de assinatura. |
| `helm-value` | `declared` | `statement` | `declared` | Um valor de imagem que uma entrada `helm_image` nomeia. |
| `helm-value` | `undeclared` | `statement` | `inferred` | Um valor de imagem reconhecido sem essa entrada. |
| `helm-value` | `pattern` | `statement` | `inferred` | O nome de imagem do valor tem um curinga. |
| `workload-image` | `literal` | `statement` | `exact` | A imagem de uma carga, escrita como literal. |
| `workload-image` | `through-value` | `statement` | `inferred` | A imagem vem de um valor. |
| `workload-image` | `pattern` | `statement` | `inferred` | O nome de imagem da carga tem um curinga. |
| `manifest-dependency` | `literal` | `statement` | `exact` | Uma dependência que um manifesto declara. |
| `script-command` | `table` | `statement` | `exact` | Um comando de script que roda o programa de um pacote. |
| `script-install` | `literal` | `statement` | `exact` | Um comando de script que instala um pacote pelo nome. |
| `import-statement` | `literal` | `statement` | `exact` | Um import de um pacote que um manifesto declara. |
| `alert-route` | `literal` | `statement` | `exact` | Uma rota de uma configuração de alertas. |
| `ci-uses` | `literal` | `statement` | `exact` | Um `uses` de um workflow. |

Pares num vínculo. Um vínculo traz a marca da forma pela qual os dois nomes casaram e, quando houver, a marca do seu alvo, do seu salto ou da sua escolha. Um vínculo que uma decisão salva escolheu para um item aberto traz só a marca `decision`; um vínculo de imagem cujo builder uma decisão escolheu guarda a marca da forma ao lado dela. O `level` de um vínculo é o mais fraco entre o nível que as suas marcas dão e os níveis das suas duas pontas; uma ponta que não é um registro (uma publicação, o símbolo que um salto alcança, um repositório) não impõe limite. Um vínculo fica `ambiguous`, sejam quais forem as suas marcas, quando restam dois ou mais candidatos, ou quando o único que resta veio de algo que o Meada não conseguiu resolver: uma coordenada Maven ou SwiftPM calculada, um import casado pelo nome de um símbolo porque a entrada do pacote não foi achada, um host para o qual uma segunda regra de Ingress ou um segundo Service não resolve para nada. Depois de lido, o nível de um vínculo só muda para baixo.

| Origem | Variante | Fato | Nível | O que foi lido |
| --- | --- | --- | --- | --- |
| `host` | `literal` | `target` | `exact` | O host da URL da chamada é um que um repositório serve. |
| `chart-pair` | `table` | `target` | `declared` | Um chart liga a variável de base da chamada ao repositório do provedor. |
| `base-url` | `literal` | `target` | `declared` | Uma entrada `base_url` do `meada.toml` nomeia o diretório do provedor. |
| `peer-env` | `literal` | `target` | `inferred` | O `base_url_env` de um par nomeia a variável da chamada. |
| `match` | `path-only` | `target` | `inferred` | Só o método e o caminho casaram; nada nomeia o provedor. |
| `kube-service` | `literal` | `target` | `inferred` | Alcançado por um Service do Kubernetes. |
| `compose-service` | `literal` | `target` | `inferred` | Alcançado por um serviço do Compose. |
| `ingress` | `literal` | `target` | `inferred` | Alcançado por um Ingress. |
| `decision` | `person` | `target` | `decided` | Uma decisão salva de uma pessoa escolheu o provedor. |
| `decision` | `model` | `target` | `decided` | Uma decisão salva de um modelo escolheu o provedor. |
| `alertmanager-config` | `namespaced` | `target` | `inferred` | Uma rota de `AlertmanagerConfig`, que acrescenta um matcher de namespace. |
| `name` | `equal` | `form` | `exact` | Os dois nomes são iguais. |
| `name` | `wildcard` | `form` | `inferred` | Um nome de canal com curinga casou com o outro. |
| `name` | `pattern` | `form` | `exact` | Um nome de imagem casou com um padrão; a dúvida fica na ponta que escreveu o curinga. |
| `serve-gateway` | `literal` | `form` | `inferred` | Por um prefixo de gateway que o `serve` do `meada.toml` declara. |
| `openapi-server` | `literal` | `form` | `inferred` | Por um caminho base dos `servers` de um documento OpenAPI. |
| `ingress-path` | `literal` | `form` | `inferred` | Pelo prefixo de caminho de um Ingress. |
| `amqp-binding` | `equal` | `form` | `exact` | Uma chave de binding AMQP igual à chave de roteamento. |
| `amqp-binding` | `pattern` | `form` | `inferred` | Um padrão de binding AMQP casou com a chave de roteamento. |
| `subscription` | `literal` | `form` | `exact` | Uma assinatura do tópico, lida inteira. |
| `subscription` | `filtered` | `form` | `inferred` | A assinatura tem um filtro. |
| `subscription` | `overridable` | `form` | `inferred` | A assinatura vem por um valor que pode ser sobrescrito. |
| `alert-matcher` | `equal` | `form` | `exact` | Um matcher de igualdade de uma rota de alerta. |
| `alert-matcher` | `other` | `form` | `inferred` | Qualquer outro matcher: uma expressão regular, um prefixo, um sufixo ou um trecho. |
| `dependency` | `pattern` | `form` | `inferred` | O nome da dependência é um padrão. |
| `dependency` | `unsourced` | `form` | `inferred` | A dependência nomeia um pacote do próprio repositório, sem uma fonte que o diga. |
| `dependency` | `by-name` | `form` | `inferred` | Um script instala o pacote pelo nome. |
| `import` | `resolved` | `hop` | `exact` | O import alcança um símbolo do pacote. |
| `import` | `uncertain` | `hop` | `inferred` | O import foi resolvido por uma regra que pode errar. |
| `console-script` | `by-package` | `hop` | `exact` | Um programa que o próprio pacote declara. |
| `console-script` | `installed` | `hop` | `exact` | O único pacote que o declara e foi instalado antes no job de CI. |
| `console-script` | `not-installed` | `hop` | `inferred` | Um pacote declara o programa, e nada o instalou. |
| `workload-env` | `completed` | `value` | `inferred` | O ambiente de uma carga completou o host da URL. |
| `runner-names` | `several` | `choice` | `inferred` | O padrão de um builder vale por vários nomes literais de executores. |

Todo par desta lista conta como candidato.

Um leitor lê `origin` e `variant` como texto, então um par que ele não conhece não quebra a leitura. Ele lê essa marca como `inferred`, dá a ela um fato próprio (um para cada origem que não conhece) e a conta como candidato. Assim um leitor nunca conta menos candidatos que a versão que escreveu o export. Ele pode dar a um item um nível mais forte que o dessa versão, quando a linha do par nessa versão é mais fraca que `inferred`.

## O que é uma quebra

Depois da 1.0, uma quebra em qualquer item congelado exige uma versão maior. Quebrar é:

- remover ou renomear um item (ferramenta, parâmetro, comando, flag, tabela, chave, campo do export);
- mudar o tipo, o padrão ou o significado de um parâmetro ou de um valor que ele já aceita, inclusive o orçamento padrão de 2.000 tokens;
- mudar a gramática ou o significado de um tipo de linha, de um campo ou de uma chave que já existe;
- tornar inválida uma configuração que era válida.

### Exceções

Uma quebra entrou em uma versão menor, por uma decisão registrada aqui.

- **1.8.0, a nota de corte do `trace`.** A partir de um símbolo, uma rota, uma chamada ou `changes: uncommitted`, uma resposta cortada termina com `… cut after 6 lines (budget 2000 tokens); raise budget for more`. Até a 1.7.0 era `… cut after 6 of 17313 lines (...)`. Agora o `trace` para de ler no primeiro nível que não cabe, e por isso não sabe quantas linhas a cadeia inteira tem. Contá-las deixava algumas consultas cerca de 0,5 s mais lentas em um repositório de 8.000 símbolos. Um programa que procura uma resposta cortada deve procurar `… cut after`, que é o começo das duas formas. O `search`, o `context` e um `trace` a partir de um processo ou de um nó de IaC mantêm o total.

## O que é uma mudança menor

Estas mudanças entram em uma versão menor:

- acrescentar uma ferramenta MCP, desde que a lista de ferramentas continue dentro do orçamento de 1.000 tokens;
- acrescentar um parâmetro opcional;
- acrescentar um valor aceito a um parâmetro que já existe, como um novo valor de `changes`;
- acrescentar um tipo de `search`;
- acrescentar um tipo de linha à saída;
- acrescentar um campo no fim de um tipo de linha que já existe;
- acrescentar um campo ao export;
- acrescentar uma chave de configuração;
- acrescentar um tipo de contrato;
- acrescentar um language pack.

O [modo servidor](server.md) é um exemplo: `--workspace`, `--repo` e `--listen`, o `meada.workspace.toml` e a linha `index behind the mirror: run meada index --workspace` do `context` só acrescentam à superfície, e nada que já existia muda por causa deles.

## O que não está congelado

- A redação das mensagens da linha de comando, em qualquer idioma.
- O texto das descrições das ferramentas MCP, que continua dentro do orçamento de 1.000 tokens da lista de ferramentas.
- O arquivo de índice e a organização de `.meada/`, reconstruídos quando o esquema muda.
- Quais links o Meada encontra para um repositório. Melhorar a resolução é uma correção, não uma quebra: um link novo, um nível mais forte ou um falso positivo a menos podem chegar em qualquer versão.

## O portão de revisão

Toda mudança na superfície congelada aparece como diff em revisão, por dois mecanismos:

- os **goldens da superfície**: a lista de ferramentas MCP (nomes, esquemas dos parâmetros e descrições, com a verificação do limite de 1.000 tokens) e a ajuda em inglês de cada comando da CLI;
- a **verificação de gramática**: os goldens das respostas renderizadas são conferidos contra a gramática de referência, de modo que todo tipo de linha que aparece neles esteja documentado.

Quem abre um PR que altera um desses goldens, ou o esquema de uma configuração ou o formato do export, diz no PR se a mudança é uma quebra ou uma mudança menor, pelas listas acima. Uma quebra só entra no próximo release maior.

## Atualização dos leitores de decisões

Atualize primeiro os leitores do workspace nas máquinas de desenvolvimento, agentes, CI e serviços. Confira suas versões antes do primeiro commit com `site`, `document`, `witness`, `evidence` ou `[[move]]`. Um leitor antigo pode rejeitar a raiz ou um par declarado e omitir silenciosamente um consumidor descoberto. Para reverter, mantenha um leitor compatível enquanto restaura e revisa uma revisão conhecida do arquivo. Remover só o site de uma escolha ambígua pode redirecioná-la.

O export mantém `open_items[].candidates` e acrescenta `candidate_sites` quando uma opção corresponde a vários handlers. A pipeline controla os parâmetros de consulta e a execução dos testes.

O mapa `candidate_documents` identifica os documentos oferecidos por destino. Um vínculo escolhido dessa forma contém `document` com a identidade da operação.
