# Motor, CLI e servidor MCP

A CLI e os dois transportes MCP compartilham o motor de consultas. Adaptadores por linguagem e por tipo de contrato alimentam o índice.

## Interface

A exportação opcional de declarações locais preserva o campo do manifesto e separa a declaração da resolução. [`engine.rs:Engine.export_with_package_evidence`](engine.rs)

O motor expõe busca, contexto, rastreamento e exportação. O servidor publica as três consultas por stdio ou HTTP. `[engine.rs:Engine]` `[mcp.rs:serve]` `[mcp.rs:listen]`

## Invariantes

No modo servidor, o motor abre índices existentes para leitura. No modo local, atualiza os pares antes do repositório principal. `[engine.rs:open_manifest]` `[engine.rs:refresh]`

Cada leitor registra as marcas de como leu um provedor ou um consumidor, sempre por um par da lista fechada. O índice guarda as marcas na coluna `marks` de `contracts`, junta as marcas de linhas iguais e escreve o nível de cada lado com nome a partir delas. `[contract.rs:Found]` `[index.rs:side_level]`

Um ligador não atribui nível a um vínculo (`Link`), e um lado não tem teto. Cada vínculo registra a marca da forma pela qual casou e, quando houver, a do alvo, do salto ou da escolha; um vínculo que uma decisão escolheu registra a decisão. O nível vem dessas marcas e dos níveis das duas pontas. Depois de criado, um vínculo só muda por `add`, que só baixa o nível, e por `contest`, que o põe em `ambiguous`. Em builds de depuração, a exportação confere o nível de cada vínculo que não é `ambiguous` com as marcas e as pontas, e pula um vínculo quando dois registros numa ponta têm níveis diferentes, ou quando o local do provedor guarda registros e a regra do tipo dele não alcança nenhum (um padrão de dependência, um matcher de alerta). `[engine.rs:ends]` `[contract.rs:Link]`

## Efeitos colaterais

A indexação grava SQLite. O listener HTTP abre um socket, e o transporte stdio usa os fluxos do processo. `[index.rs:refresh]` `[mcp.rs:listen]` `[mcp.rs:serve]`

No modo local, `meada decide` pode gravar `meada.decisions.toml` após verificar o destino. `[decide.rs:open]` `[decisions.rs:save]`

## Componentes

- [accounts](./accounts/README.md)
- [alert](./alert/README.md)
- [channel](./channel/README.md)
- [config_values](./config_values/README.md)
- [contract](./contract/README.md)
- [decider](./decider/README.md)
- [decisions](./decisions/README.md)
- [directory](./directory/README.md)
- [document](./document/README.md)
- [dotnet](./dotnet/README.md)
- [engine](./engine/README.md)
- [github_app](./github_app/README.md)
- [grant](./grant/README.md)
- [http](./http/README.md)
- [iac](./iac/README.md)
- [image](./image/README.md)
- [index](./index/README.md)
- [jvm](./jvm/README.md)
- [kube](./kube/README.md)
- [lang](./lang/README.md)
- [names](./names/README.md)
- [oidc](./oidc/README.md)
- [package](./package/README.md)
- [resolve](./resolve/README.md)
- [resource](./resource/README.md)
- [snapshot](./snapshot/README.md)
- [trace](./trace/README.md)
- [ui](./ui/README.md)
- [workspaces](./workspaces/README.md)

## Verificação

Na raiz do repositório, execute `cargo test -p meada`.
