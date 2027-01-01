# Contratos de pacotes

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Visão geral

Lê manifestos para ligar dependências aos pacotes que outros repositórios do workspace fornecem.

## Interface

O campo `lockfiles[].direct` associa versões diretas do registro npm a cada `package.json` compatível. [`importers.rs:read`](importers.rs)

Em um checkout local, o Meada confere o hash de `bun.lock` v1 antes de ler as versões dos workspaces nomeados. O nome e a faixa precisam coincidir com o manifesto. Entradas aninhadas para o mesmo pacote impedem a associação. A exportação padrão e o índice armazenado permanecem iguais. [`importers.rs:bun`](importers.rs)

A exportação opcional de declarações locais preserva o campo do manifesto e separa a declaração da resolução. [`../package.rs:manifest_ecosystem`](../package.rs)

Os adaptadores de `Ecosystem` cobrem npm, PyPI, Cargo, Go, Maven/Gradle, NuGet e SwiftPM.
`read_manifest` produz o resumo. O leitor de `yarn.lock` Berry compara resoluções e encontra
workspaces afetados.
[../package.rs:Ecosystem](../package.rs) [../package.rs:ECOSYSTEMS](../package.rs) [../package.rs:read_manifest](../package.rs) [lock.rs:diff](./lock.rs) [lock.rs:reached](./lock.rs)

O adaptador Maven atende POM e Gradle com o mesmo ecossistema. Em NuGet, `PackageId`,
`AssemblyName` e o nome do arquivo determinam o identificador nessa ordem. Em Go, a diretiva
`module` identifica o provedor.
[maven.rs:Maven](./maven.rs) [nuget.rs:Nuget](./nuget.rs) [go.rs:Go](./go.rs)

- [Registro de plugins npm no Backstage](./npm/README.md)
- [Pacotes no manifesto SwiftPM](./swiftpm/README.md)

Em Python, `Ecosystem::external` dá os módulos de fora do repositório que uma chamada pode querer dizer, e eles viram linhas `external` do índice, separadas das linhas `import`. A resposta é vazia quando um deles tem um arquivo ou uma pasta do mesmo nome ao lado de quem chama. [../package.rs:Ecosystem](../package.rs) [pypi.rs:Pypi](./pypi.rs)

Em JavaScript e TypeScript, o módulo vem de um `require` ou de um `import`, e `default` é o módulo como um todo. A resposta é vazia quando o nome do módulo não é de pacote (os do Node, com `node:`, contam), é de um pacote que um manifesto do repositório declara ou resolve para um arquivo indexado. [npm.rs:Npm](./npm.rs)

## Invariantes

A identidade combina ecossistema e nome. Uma dependência só pode ligar a um provedor do workspace
no mesmo ecossistema. O adaptador PyPI normaliza nomes segundo PEP 503 e verifica versões com PEP
440.
[../package.rs:consume](../package.rs) [pypi.rs:normalize](./pypi.rs) [pep440.rs:accepts](./pep440.rs)

O leitor de lockfiles do Yarn Berry retorna `TooLarge` quando o arquivo excede 16 MiB. Nesse caso,
a análise de impacto não dispõe das resoluções do lockfile.
[lock.rs:read](./lock.rs) [lock.rs:MAX_LOCK_BYTES](./lock.rs)

## Efeitos colaterais

A declaração e o cruzamento de dependências acrescentam provedores e consumidores à exportação em
memória. A leitura dos manifestos usa os bytes fornecidos.
[../package.rs:declare](../package.rs) [../package.rs:consume](../package.rs) [../package.rs:read_manifest](../package.rs)

## Verificação

```sh
bounded cargo test --locked -p meada --lib --test it -- package:: packages::
```
