# Recursos usados pelo código ou declarados na configuração

Contratos de recursos a partir de chamadas aos SDKs da AWS e de localizações declaradas em configuração indexada.

## Interface

A tabela de operações informa o serviço, a chave de nome e a direção. Leitores de boto3 e JS/TS identificam o cliente e os argumentos. O leitor de declarações resolve seletores de configuração em locais do índice. `[aws.rs:OPERATIONS]` `[aws.rs:extract]` `[python.rs:sides]` `[ts.rs:sides]` `[via.rs:read]`

A consulta inversa por local mostra os recursos que o local fornece ou consome, os leitores ou escritores correspondentes e a evidência de cada vínculo. `[via.rs:context]`

## Invariantes

Um ligador não atribui nível, e um lado não tem teto: o nível de cada lado e de cada vínculo vem das suas marcas, calculado em `meada_core::marks`. `[../../meada-core/src/marks.rs:level](../../meada-core/src/marks.rs)`

Em JS/TS, cliente e comando devem vir do mesmo pacote do SDK previsto para a operação. Em Python, a fábrica do cliente deve corresponder ao serviço. `[ts.rs:sides]` `[python.rs:sides]`

Ao ligar um leitor a um escritor, o vínculo fica no nível mais fraco entre a sua marca de forma e os dois lados, cada lado pelas suas marcas. Um nome obtido do ambiente de execução chega ao lado como a marca `workload-env`, e por ela o vínculo fica em `inferred`. `[../resource.rs:link]` `[../contract.rs:environment_link]`

Um lado que um leitor de SDK monta a partir de uma chamada registra `sdk-call`, qualquer que seja o tipo de recurso que a chamada toma. Um recurso declarado no `meada.toml` registra `resource-declaration`. Um lado nomeado pelo ambiente de uma carga recebe `workload-env`/`value`, digam o que disserem os ambientes do chart. `[../resource.rs:declare]` `[../contract/sdk.rs:marked]`

## Efeitos colaterais

A resolução de declarações consulta o SQLite e acrescenta os locais encontrados à exportação em memória. A análise do SDK trabalha com fatos previamente extraídos. `[via.rs:read]` `[aws.rs:extract]`

## Verificação

Na raiz do repositório, execute `cargo test -p meada --test it resources::`.
