# Ferramentas de manutenção

Verificação local da branch, perfis de implantação, ferramentas usadas pelos testes e a régua, que conta as respostas do Meada contra sistemas em execução.

## Interface

`scripts/check` seleciona verificações pelo escopo da mudança. O oráculo de expressões regulares recebe um vetor JSON e testa cada padrão com o motor de Go. `[check:main]` `[regexp-oracle.go:main]`

`scripts/ruler`, a régua, compara os exports de um binário `meada` com gabaritos gravados de sistemas em execução e imprime um relatório. Ela precisa do PyYAML. Os dados que ela lê e o que cada contagem responde estão em [tests/ruler](../tests/ruler/README.md). `[ruler:main]`

```text
scripts/ruler report --bin <meada> [--out <dir>] [--only p1,p2,p4,calls,answers]   imprime o relatório
scripts/ruler record p1 [<caso>...]                                   roda os casos e grava os gabaritos
scripts/ruler record p2 --system <nome> --capture <dir>               faz o gabarito de um sistema a partir de uma captura
scripts/ruler record calls <sistema> --bin <meada>                     pergunta a um compilador aonde cada chamada chega
scripts/ruler record answers <sistema> --bin <meada>                   fixa consultas e o que uma versão respondeu
scripts/ruler --selftest                                              verifica as regras em entradas pequenas
```

`report` sai com 1 quando recusa um gabarito, quando o Meada tirou, como código de teste, uma rota que um sistema serve, quando um limite das peças `calls` e `answers` não é cumprido e quando um sistema delas não pôde ser buscado. `[ruler:exit_code]` Ele também para, com 1 e uma linha que nomeia o valor, diante da causa de um nome não lido, ou da classificação de um arquivo em `trace --affected`, que a régua não conhece. `[ruler:kind_of]` `[ruler:tiers_of]`

## Invariantes

O oráculo devolve dois resultados por padrão, na ordem de entrada. Uma compilação bem-sucedida produz uma string vazia. `[regexp-oracle.go:main]`

## Efeitos colaterais

O verificador executa processos de build e teste. O oráculo escreve em stdout ou no arquivo passado como segundo argumento. `[check:bounded]` `[regexp-oracle.go:main]`

- `ruler report` busca com git os repositórios públicos fixados e os guarda no cache da prova (`~/.cache/prove-meada`, ou `PROVE_MEADA_CACHE`). Ela roda o binário recebido (`index`, `export`, `status`, `trace --affected`) sobre cópias em um diretório temporário. Nos sistemas públicos, edita um arquivo da cópia, faz a pergunta e desfaz a edição. Ela grava `report.json` e `report.txt` em `--out`, ou em um diretório temporário novo. `[ruler:run_report]` `[ruler:ask]`
- `ruler record p1` executa o código de cada caso, com os comandos do `case.toml`, abre servidores em `127.0.0.1` e grava o `key.json` do caso. `[ruler:record_case]`
- `ruler record p2` lê a captura e o código Java do checkout que ela aponta, não executa nada e grava o `key.json` do sistema. `[ruler:record_p2]`
- `ruler record calls` busca o sistema fixado e grava o `key.json.gz` dele. O do Meada roda `cargo check` em uma cópia. O do SpannerCG e o do Nest instalam o verificador do TypeScript com `npm ci --ignore-scripts` fora do clone e o rodam no Docker, sem rede e com o clone só para leitura. O do Axum instala o `rust-analyzer` em um diretório próprio, baixa os pacotes com `cargo fetch --locked` e o roda no Docker do mesmo jeito, sem executar nada do clone. `[ruler:record_calls]` `[ruler-calls/record.py:typescript]` `[ruler-calls/rust_analyzer.py:facts]` `[ruler-calls/record.py:rustc]`
- `ruler record answers` busca o sistema fixado, roda `index`, `export` e `mcp` do binário recebido sobre a cópia e grava o `answers.json`. `[ruler:record_answers]` `[ruler-calls/answers.py:chosen]`

## Componentes

- [Build do site](./docs/README.md)

## Verificação

Na raiz do repositório, execute `scripts/check --selftest` e `scripts/ruler --selftest`. A segunda não usa `meada`, Go nem Node, nem outra rede além de sockets em `127.0.0.1`. Ela pode iniciar processos filhos em Python e rodar `git` em um diretório temporário, e dois dos seus casos também leem arquivos do repositório. `[ruler:run_selftest]`
