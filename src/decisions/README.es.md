# Continuidad de las elecciones guardadas

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Visión general

Testigos que mantienen una elección guardada unida a la misma llamada cuando el código alrededor cambia, y los proveedores que una llamada puede elegir.

## Interfaz

`Witnesses` lee cada fuente una vez y guarda un resumen ordenado por grupo del índice; `legacy` cuenta como contaban los ordinales antiguos. `eligible` y `associations` dan los proveedores que un consumidor puede elegir y la evidencia de cada uno. `digest` resume campos junto con la longitud de cada uno. `[continuity.rs:Witnesses]` `[continuity.rs:eligible]` `[continuity.rs:associations]` `[continuity.rs:digest]`

## Invariantes

Un proveedor solo es elegible si su contrato admite elegir el sitio. `tracked_caller` compara la fuente rastreada en memoria. `[continuity.rs:eligible]` `[continuity.rs:tracked_caller]`

## Efectos secundarios

Lee archivos del repositorio mediante la caché recibida; no crea checkout ni índice y no escribe nada. `[continuity.rs:tracked_caller]`

## Verificación

Desde la raíz del repositorio, ejecuta `cargo test -p meada --test it -- decisions::`.
