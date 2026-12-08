# meada-core · Rust

Tipos e operações sobre manifestos, identidades, permissões e exportações.

## Interface

Valida entradas TOML, calcula diferenças de versões, autoriza mudanças e interpreta exportações do índice. A feature `wasm-bindgen` expõe essas operações ao navegador. `[manifest.rs:validate]` `[workspace.rs:diff]` `[authorize.rs:authorize_entries]` `[export.rs:Export]` `[lib.rs:wasm]`

O manifesto também descreve a base HTTP por variável de ambiente (`[[base_url]]`), o caminho do ambiente de um contêiner nos valores de Helm (`[[helm_env]]`) e o cliente de canal cuja chamada contém o tópico (`[[channel_client]]`). `[manifest.rs:BaseUrl]` `[manifest.rs:HelmEnv]` `[manifest.rs:ChannelClient]`

Uma marca (`Reading`) registra um modo como um provedor ou um consumidor foi lido: a origem, a variante, o detalhe e onde conferir. A lista fechada de pares de origem e variante, com o fato e o nível de cada par, e a função que dá o nível de um item a partir das suas marcas ficam em `marks.rs`. `[export.rs:Reading]` `[marks.rs:Pair]` `[marks.rs:level]` `[marks.rs:link_level]`

## Invariantes

O navegador usa a validação de importação, que aceita outras seções do manifesto ao validar as entradas. O campo `owner` admite até 256 caracteres. O cálculo de permissões recebe o papel, a concessão e as entradas como dados. `[wasm.rs:validate]` `[manifest.rs:validate_import]` `[manifest.rs:OWNER_MAX]` `[authorize.rs:authorize_entries]`

Uma só função dá o nível de um item a partir das suas marcas: a marca mais forte de cada fato, depois a mais fraca entre elas. Num vínculo, a marca de uma decisão salva muda a conta: a de um modelo, sem a de uma pessoa, dá `suggested`; a de uma pessoa dá o mais forte entre `decided` e o que as outras marcas e as pontas dão, ou `decided` quando é a única marca. `[marks.rs:link_level]` Cada par é uma linha de `Pair`, então um par sem linha não compila. Um par que a lista não conhece vale `inferred`, num fato só seu. `[marks.rs:level]` `[marks.rs:Pair]`

## Efeitos colaterais

A inicialização do módulo WASM seleciona o idioma das mensagens. O chamador fornece o texto dos manifestos e das exportações. `[wasm.rs:init]`

## Verificação

Na raiz do repositório, execute `cargo test -p meada-core --features wasm-bindgen`.
