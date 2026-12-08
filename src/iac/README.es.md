# Infraestructura como código

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Descripción general

Convierte declaraciones de infraestructura en nodos y referencias que pueden consultarse mediante
búsqueda, contexto y rastreo.

## Interfaz

Los lectores evalúan Terraform/OpenTofu, Compose, CloudFormation/SAM, Serverless Framework y
GitHub Actions. La tabla incorporada asocia tipos con contratos. La consulta usa los nombres
evaluados para enlazar aprovisionadores y usos.
[json.rs:read](./json.rs) [compose.rs:evaluate](./compose.rs) [cloudformation.rs:evaluate](./cloudformation.rs) [serverless.rs:evaluate](./serverless.rs) [actions.rs:evaluate](./actions.rs) [types.rs:entry](./types.rs) [provision.rs:links](./provision.rs)

Las proyecciones de Azure y GCP usan los tipos de recurso declarados. Los lectores de cargas y
suscripciones evalúan referencias en la instancia correspondiente. El informe de huérfanos
considera las exportaciones visibles en la consulta.
[azure.rs:azure_projection](./azure.rs) [gcp.rs:gcp_projection](./gcp.rs) [workload.rs:workload](./workload.rs) [subscription.rs:prepare_subscriptions](./subscription.rs) [orphans.rs:Scope](./orphans.rs)

- [Lectura de comandos de GitHub Actions](./actions/README.es.md)
- [Rutas REST de API Gateway](./http/README.es.md)
- [Módulos Terraform mapeados](./mapping/README.es.md)
- [Pruebas de evaluación de Terraform](./tests/README.es.md)
- [Contenedores ECS en Terraform](./workload/README.es.md)

## Invariantes

Un enlazador no asigna nivel a un vínculo entre dos lados (`Link`), y un lado no tiene techo: el nivel de cada lado y de cada vínculo sale de sus marcas, calculado en `meada_core::marks`. Un vínculo de aprovisionamiento (`Provision`) es la excepción: `provision.rs` le da su nivel, el más débil entre la forma del aprovisionador (un patrón, un valor sobrescribible) y el nivel del uso, o, cuando una decisión lo eligió, `decided` en la de una persona y `suggested` en la de un modelo. Un proveedor o un consumidor tiene el nivel de sus marcas; una fila de `provision_uses` (una publicación que alcanza una ruta AMQP) o de `config_uses` (un nombre leído en un archivo de configuración) tiene el nivel que ella misma registra: el de la ruta, o `exact` para un nombre literal e `inferred` para un nombre tomado de la clave. `[../../meada-core/src/marks.rs:level](../../meada-core/src/marks.rs)`

Cada raíz de Terraform se evalúa en su propio contexto. Las funciones puras registradas solo usan
sus argumentos. Los usos derivados de configuración requieren valores completos y sin censura para
identificar el contrato.
[../iac.rs:Eval](../iac.rs) [functions.rs:declare](./functions.rs) [config_uses.rs:read](./config_uses.rs)

Al enlazar un proveedor o un consumidor con su aprovisionador, el cálculo lee su nivel en sus marcas, y un uso
derivado del entorno lleva la marca `workload-env`. En CloudFormation, una función intrínseca más allá de 32 niveles deja esa parte del
nombre desconocida.
[provision.rs:directed_uses](./provision.rs) [../../meada-core/src/marks.rs:level](../../meada-core/src/marks.rs) [cloudformation.rs:INTRINSIC_DEPTH_MAX](./cloudformation.rs)

Una suscripción de nube dice si fue un filtro lo que la dejó en `inferred`. Una suscripción `inferred` sin filtro lo es por un valor sobrescribible.
[subscription.rs:Subscription](./subscription.rs)

## Efectos secundarios

La actualización persiste nodos y referencias en el índice mediante una transacción SQLite. En
Actions elimina primero las filas anteriores del archivo. Los enlaces de aprovisionamiento se
derivan durante la consulta.
[../iac.rs:insert](../iac.rs) [actions.rs:refresh](./actions.rs) [provision.rs:links](./provision.rs)

## Verificación

```sh
bounded cargo test --locked -p meada --lib --test it -- iac:: custom_iac:: provision:: helm_env::
```
