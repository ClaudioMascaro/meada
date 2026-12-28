# Revisión de decisiones en el motor

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Visión general

Métodos de `Engine` que leen las elecciones guardadas en `meada.decisions.toml` frente al índice actual, para `meada decide`.

## Interfaz

`saved` y `saved_for_inspection` encuentran la elección guardada de una llamada, también por un identificador antiguo. `review_changes` lista las elecciones que alcanza un cambio. `validate_picks` comprueba elecciones nuevas antes de guardarlas. `relocations`, `move_from` y `move_text` encuentran elecciones cuyo sitio cambió y arman el texto del cambio de handler. `[decision_review.rs:saved_for_inspection]` `[decision_review.rs:review_changes]` `[decision_review.rs:validate_picks]` `[decision_review.rs:relocations]` `[decision_review.rs:move_text]`

`relations` escribe las líneas que `context` muestra para las llamadas y los usos de un símbolo dentro de su repositorio. Los llamadores van del nivel más fuerte al más débil, para que una respuesta cortada conserve los más seguros. `[relations.rs:relations]`

`widened` lee como miembro un nombre que no encontró nada tal como está escrito, para `context`, `trace` y `search`. `[lookup.rs:widened]`

`leads` escribe la línea que cuenta las llamadas que pueden llegar a un símbolo sin estar enlazadas con él, y las lista cuando no tiene llamador enlazado. `[leads.rs:leads]`

`unread` encuentra dónde se llama el nombre de un símbolo en código que ningún grafo guarda. Un archivo que cambió desde la indexación cuenta como no buscado. `[unread.rs:unread]`

`dynamic` dice a quién se entrega una función por su nombre y qué puede ejecutar una llamada de un parámetro o de una clave. `[dynamic.rs:dynamic]`

`through` lista, en quien implementa un método, las llamadas del método implementado. `[implementations.rs:through]`

## Invariantes

`move_text` rechaza el cambio cuando la elección guardada o el candidato cambiaron desde la confirmación. `[decision_review.rs:move_text]`

## Efectos secundarios

Los métodos que comparan con el índice actual lo actualizan antes de leer; `saved` solo lee las elecciones cargadas. `review_changes` lee Git, crea un checkout temporal de la revisión base en `.meada/review-<pid>-<n>` con un índice propio, borrado al terminar, y escribe la respuesta en la salida recibida. `move_text` lee `meada.decisions.toml` y devuelve el texto nuevo, sin escribirlo. `[decision_review.rs:review_changes]` `[../repo.rs:review_checkout]` `[decision_review.rs:move_text]`

## Verificación

Desde la raíz del repositorio, ejecuta `cargo test -p meada --test it -- decide:: decisions::`.
