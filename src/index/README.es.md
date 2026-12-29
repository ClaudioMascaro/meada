# Caché de valores del índice

Caché de valores que evita repetir el análisis de archivos sin cambios durante la actualización del índice.

## Interfaz

La exportación opcional de declaraciones locales conserva el campo del manifiesto y separa la declaración de la resolución. [`evidence.rs:read`](evidence.rs) El estado `fingerprinted` indica que solo se dispone del hash, como en `Cargo.lock` y `go.sum`. El campo `lockfiles[].direct` asocia versiones directas del registro npm a cada `package.json` compatible. En el checkout local, las versiones de Yarn Berry requieren un descriptor npm explícito del workspace y la verificación del hash del lockfile. Los índices de solo lectura omiten estas versiones. [`evidence.rs:berry_pins`](evidence.rs)

En una copia local, Meada comprueba el hash de `bun.lock` v1 antes de leer versiones de los workspaces con nombre. El nombre y el rango deben coincidir con el manifiesto. Una entrada anidada para el mismo paquete impide la asociación. La exportación predeterminada y el índice almacenado no cambian. [`evidence.rs:checked_bytes`](evidence.rs)

El índice abre su caché bajo demanda, consulta los hechos por ruta y clave, encola hechos nuevos y conserva las entradas necesarias después de la extracción. `[values.rs:beside]` `[values.rs:get]` `[values.rs:put]` `[values.rs:keep]`

`possible_calls` lee las llamadas escritas con el nombre de un símbolo y que no están enlazadas con él. `[leads.rs:possible_calls]`

`unread` lee los lugares que los paquetes de lenguaje vieron y no leyeron, en la columna `skipped` de `files`, y las llamadas de los archivos fuera del grafo. `[unread.rs:unread]`

`received` lee, una vez por destinatario y posición, las funciones que una llamada puede ejecutar. Las tablas `handed` e `invoked` guardan los dos lados, y no los pares. `[dynamic.rs:received]`

`members` dice qué implementa un método y cuántas implementaciones hay en todo el índice. La tabla `implementations` guarda los pares, y no las llamadas. `[implementations.rs:members]`

La exportación lee del índice los módulos de fuera de cada llamada y la línea donde empieza, y `settle` solo los quita de las llamadas que los links mantienen en el repositorio (un destino, candidatos o un import de uno de sus paquetes). `context` y `trace` no los leen. [`external.rs:read`](external.rs) [`external.rs:settle`](external.rs)

## Invariantes

En JS y TS, `meada export --package-evidence` incluye en `package_evidence.imports` cada archivo que importa o carga por nombre literal una dependencia sin indirección del `package.json` indexado más cercano. El campo solo aparece cuando hay resultados. La lista puede incluir tipos y pruebas. No demuestra resolución, ejecución ni ausencia. [`evidence.rs:source_imports`](evidence.rs)

La clave incluye los bytes, la configuración del lenguaje, el pack y el build de Meada. Una caché ausente o ilegible da un fallo de caché y permite volver a analizar el archivo. `[values.rs:key]` `[values.rs:get]`

Una entrada que supera los 8 MiB de JSON descomprimido no se reutiliza. El índice vuelve a analizar el archivo cuando necesita esos valores. `[values.rs:ENTRY_BYTES]` `[values.rs:facts_of]`

## Efectos secundarios

Escribe y depura entradas comprimidas en `values.db`, junto al índice SQLite. Un índice en memoria no crea ese archivo. `[values.rs:FILE]` `[values.rs:beside]` `[values.rs:keep]`

## Verificación

Desde la raíz del repositorio, ejecute `cargo test -p meada --test it freshness::a_refresh_over_the_values_cache`.
