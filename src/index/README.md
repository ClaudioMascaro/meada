# Cache de valores do índice

Cache de valores que evita repetir a análise de arquivos inalterados durante a atualização do índice.

## Interface

A exportação opcional de declarações locais preserva o campo do manifesto e separa a declaração da resolução. [`evidence.rs:read`](evidence.rs) O estado `fingerprinted` indica que só o hash está disponível, como em `Cargo.lock` e `go.sum`. O campo `lockfiles[].direct` associa versões diretas do registro npm a cada `package.json` compatível. No checkout local, uma versão do Yarn Berry exige um descritor npm explícito do workspace e a conferência do hash do lockfile. Índices abertos apenas para leitura omitem essas versões. [`evidence.rs:berry_pins`](evidence.rs)

Em um checkout local, o Meada confere o hash de `bun.lock` v1 antes de ler as versões dos workspaces nomeados. O nome e a faixa precisam coincidir com o manifesto. Entradas aninhadas para o mesmo pacote impedem a associação. A exportação padrão e o índice armazenado permanecem iguais. [`evidence.rs:checked_bytes`](evidence.rs)

O índice abre o cache sob demanda, consulta os fatos por caminho e chave, enfileira novos fatos e retém as entradas necessárias após a extração. `[values.rs:beside]` `[values.rs:get]` `[values.rs:put]` `[values.rs:keep]`

`possible_calls` lê as chamadas escritas com o nome de um símbolo e que não estão ligadas a ele. `[leads.rs:possible_calls]`

`unread` lê os lugares que os pacotes de linguagem viram e não leram, na coluna `skipped` de `files`, e as chamadas dos arquivos fora do grafo. `[unread.rs:unread]`

`received` lê, uma vez por destinatário e posição, as funções que uma chamada pode executar. As tabelas `handed` e `invoked` guardam os dois lados, e não os pares. `[dynamic.rs:received]`

`members` diz o que um método implementa e quantas implementações existem no índice inteiro. A tabela `implementations` guarda os pares, e não as chamadas. `[implementations.rs:members]`

A exportação lê do índice os módulos de fora de cada chamada e a linha em que ela começa, e `settle` só os tira das chamadas que os links mantêm no repositório (alvo, candidatos ou import de um pacote dele). `context` e `trace` não os leem. [`external.rs:read`](external.rs) [`external.rs:settle`](external.rs)

## Invariantes

Em JS e TS, `meada export --package-evidence` inclui em `package_evidence.imports` cada arquivo que importa ou carrega por nome literal uma dependência sem indireção do `package.json` indexado mais próximo. O campo só aparece quando há resultados. A lista pode incluir tipos e testes. Ela não comprova resolução, execução nem ausência. [`evidence.rs:source_imports`](evidence.rs)

A chave inclui bytes, configuração da linguagem, pack e build do Meada. Um cache ausente ou ilegível equivale a uma consulta sem resultado e permite refazer a análise. `[values.rs:key]` `[values.rs:get]`

Uma entrada que ultrapassa 8 MiB de JSON descompactado não é reutilizada. O índice volta a analisar o arquivo quando precisar desses valores. `[values.rs:ENTRY_BYTES]` `[values.rs:facts_of]`

## Efeitos colaterais

Grava e remove entradas comprimidas em `values.db`, junto ao índice SQLite. Um índice em memória não cria esse arquivo. `[values.rs:FILE]` `[values.rs:beside]` `[values.rs:keep]`

## Verificação

Na raiz do repositório, execute `cargo test -p meada --test it freshness::a_refresh_over_the_values_cache`.
