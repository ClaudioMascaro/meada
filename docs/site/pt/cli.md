# Uso

Na raiz do repositório:

- `meada index` monta o índice, em `.meada/`, do repositório e dos pares;
- `meada status` mostra quantos repositórios o workspace contém, cada um, o estado do seu índice
  e os pares que não foram encontrados; sob cada repositório, os recursos sem ligação e os `via` que não
  correspondem a nenhum símbolo, e cada arquivo-fonte que um language pack descartou por passar de um
  limite (`abrangente demais`, para o orçamento de nomes qualificados, ou um projeto que dá usings demais
  aos seus arquivos). Ele não cria índice: só avalia as decisões e as linhas sob cada repositório
  quando todo repositório do workspace está indexado nesta versão, e então atualiza os índices como
  uma consulta. Senão, ou quando um índice não abre ou não se atualiza, uma linha diz que não as
  avaliou e por quê (`rode meada index`, ou o repositório e o erro), e o código de saída não muda.
  Quando avalia e alguma rota HTTP do workspace foi retirada por estar num arquivo de teste, uma
  linha depois dos repositórios conta essas rotas
  (`rotas retiradas por serem código de teste: 2 (go-test-file: 1, test-file-name: 1)`). Quando
  a decisão de uma pessoa tirou algum vínculo, outra linha, no mesmo lugar, os conta no workspace
  inteiro (`links retirados pela decisão de uma pessoa: 1`);
- `meada export` imprime o índice inteiro em JSON ordenado, bom para `diff` entre duas execuções;
- `meada decide` resolve ligações ambíguas e URLs dinâmicas, veja Decisões, e
  `meada decide --list` mostra o tipo aceito pelo TOML, por exemplo `kind = "ambiguous-link"`;
- `meada mcp` serve as [ferramentas MCP](mcp.md).

O export começa por três campos que dizem de onde vem. `format` nomeia o formato do export (1
hoje): sobe quando quem lê o formato anterior o leria errado (um campo renomeado ou removido,
um significado mudado), nunca por um campo opcional acrescentado, e não é a versão do esquema do
índice. `commit` é o commit para o qual `HEAD` apontava quando o índice foi lido, e `dirty` diz se
o checkout diferia dele (arquivos alterados, removidos ou não rastreados; os ignorados, como
`.meada/`, não contam). Os dois somem juntos fora do git, antes do primeiro commit e quando `HEAD`
ou os arquivos mudam durante a atualização. No modo servidor eles vêm do que `meada index
--workspace` registrou, ou da geração, nunca do `HEAD` atual do espelho, e lá `dirty` é sempre
`false`.

Meada só escreve dentro de `.meada/`, que se ignora no git. Toda consulta primeiro atualiza o
índice com o que mudou nos arquivos, inclusive o que ainda não foi commitado. As mensagens da
linha de comando seguem o `LANG` (português, inglês ou espanhol); as do MCP são sempre em inglês.

### Da carga de trabalho ao código

Com os repositórios da aplicação e do deploy no mesmo workspace, procure a imagem normalizada,
leia quem a constrói e percorra o código que a carga executa, pelas ferramentas MCP:

```text
search(query="ghcr.io/acme/orders", kind="image")
context(symbol="image::ghcr.io/acme/orders")
context(symbol="Deployment.apps/shop/orders")
trace(from="Deployment.apps/shop/orders", direction="down")
trace(from="orders.py::orders", direction="up")
```

Se dois overlays usam a mesma carga e imagem, a exportação mantém uma ligação por raiz.
Nas consultas IaC, acrescente a raiz ao endereço, por exemplo `Pod/common (root overlays/right)`.

Um Compose com `build: ./src` também chega ao código sem publicar uma imagem. `status` pergunta
pelos órfãos de imagens no escopo visível por registro e namespace da imagem (`ghcr.io/acme`); um
construtor sem executor no seu grupo recebe a marca `no runner in the workspace` na consulta. No
console, a visão de contratos mostra imagens e suas origens; a visão de código das cargas de
trabalho mostra os caminhos diretos. Veja os formatos em [Capacidades](capabilities.md).
