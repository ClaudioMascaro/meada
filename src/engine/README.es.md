# Revisión de decisiones en el motor

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Visión general

Métodos de `Engine` que leen las elecciones guardadas en `meada.decisions.toml` frente al índice actual, para `meada decide`.

## Interfaz

`saved` y `saved_for_inspection` encuentran la elección guardada de una llamada, también por un identificador antiguo. `review_changes` lista las elecciones que alcanza un cambio. `validate_picks` comprueba elecciones nuevas antes de guardarlas. `relocations`, `move_from` y `move_text` encuentran elecciones cuyo sitio cambió y arman el texto del cambio de handler. `[decision_review.rs:saved_for_inspection]` `[decision_review.rs:review_changes]` `[decision_review.rs:validate_picks]` `[decision_review.rs:relocations]` `[decision_review.rs:move_text]`

## Invariantes

`move_text` rechaza el cambio cuando la elección guardada o el candidato cambiaron desde la confirmación. `[decision_review.rs:move_text]`

## Efectos secundarios

Los métodos actualizan el índice antes de leer. `review_changes` lee Git y escribe la respuesta en la salida recibida. `move_text` lee `meada.decisions.toml` y devuelve el texto nuevo, sin escribirlo. `[decision_review.rs:review_changes]` `[decision_review.rs:move_text]`

## Verificación

Desde la raíz del repositorio, ejecuta `cargo test -p meada --test it -- decide:: decisions::`.
