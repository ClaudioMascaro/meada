# Los datos de la regla

La regla ([`scripts/ruler`](../../scripts/README.es.md)) compara los exports de un binario `meada` con lo que hicieron sistemas en ejecución. Este directorio guarda lo que compara.

## Qué hay aquí

| Ruta | Qué es |
| --- | --- |
| `p1/<caso>/repos/<nombre>/` | los repositorios de un caso pequeño, tal como Meada los indexa |
| `p1/<caso>/case.toml` | cómo se ejecuta el caso |
| `p1/<caso>/key.json` | la clave de respuestas del caso |
| `p2/<sistema>/key.json` | la clave de un sistema público, con su pin |
| `calls/<sistema>/key.json.gz` | adónde llega cada llamada de un sistema público, según un compilador |
| `answers/<sistema>/answers.json` | consultas fijas de `context` y `trace` y lo que respondió una versión publicada |
| `baseline.json` | cuando existe, el informe con el que se compara cada commit |

El informe tiene cinco piezas: `p1` son los casos, `p2` son los sistemas públicos y `p4` son los repositorios públicos que la prueba ya fija en `corpus.tsv`, más `boutique` de `infra.tsv`. La regla indexa los de `p4` y no los ejecuta, así que no tienen clave ni archivo aquí. La cuarta, `calls`, responde a otra pregunta: ¿el grafo enlaza cada llamada con la declaración correcta? La quinta, `answers`, comprueba lo que ve el agente: el export queda igual cuando la respuesta deja de imprimir una línea.

## Caso, clave y pin

**Un caso** es uno o más repositorios, cada uno un servicio, y el `case.toml` que dice cómo ejecutarlos:

- `run` es el comando de un cliente. Cada nombre de `bases` es una variable de entorno que recibe la dirección de un servidor de la regla, que anota cada llamada.
- `serve` es el comando de un servidor, que recibe su puerto en `PORT`. La regla envía las peticiones de `probe`, y es ruta la que no responde 404 ni 405.

Un caso cuyo manifiesto nombra una dependencia necesita el lockfile al lado, o no se graba.

**Una clave de respuestas** (`key.json`) es lo que hizo el sistema al ejecutarse: las rutas que sirvió y las llamadas que recibió. La de un caso sale de su ejecución. La de un sistema público sale de las trazas de una ejecución y de las listas de rutas que dan sus servicios.

**El pin** de un sistema público son los campos `url` y `commit` de su clave. El campo `recorded` dice en qué commit se grabó la clave.

La regla rechaza una clave que falta, que no es JSON, a la que le falta un campo o que trae otra cosa donde va una lista, la de un caso cuyos archivos en `repos/` cambiaron (el `hash` no coincide) y la de un sistema en el que `commit` y `recorded` difieren. El informe nombra la rechazada, cuenta las demás y termina con 1.

## La clave de `calls`

Esta clave no sale de una ejecución, sino de un compilador que lee el código del sistema en el pin:

| Sistema | Quién juzga | Qué juzga |
| --- | --- | --- |
| `spannercg`, `nest` | el verificador de TypeScript | toda llamada que resuelve |
| `axum` | `rust-analyzer` | toda llamada que resuelve, también dentro de los argumentos de una macro |
| `meada` | `rustc` | las llamadas de 14 métodos con nombres comunes, como `lines` y `count` |

Para Meada, cada uno de los 14 métodos recibe `#[deprecated]` en una copia, y el aviso del compilador señala cada uso, también dentro de los argumentos de una macro.

Una llamada se identifica por su archivo y por el byte donde termina, después del paréntesis que la cierra. Una declaración, por su archivo, por el byte donde empieza el nombre y por el nombre. La clave no guarda texto del código. Una llamada sin declaración en su lista sale del repositorio, así que cualquier enlace suyo es incorrecto. Una que el compilador no resolvió queda fuera y cuenta como `not judged`. En `axum` queda fuera también la que `rust-analyzer` solo sigue hasta el método de un trait externo que el repositorio implementa, como `self.router.clone()` bajo `where Router<S>: Clone`.

`limits` dice lo que la 1.7.0 acertaba y fallaba: ningún enlace correcto puede perderse y ninguno incorrecto puede aparecer. Un límite que no se cumple aparece como `missed` y el informe termina con 1. También falla una clave que falta, y un sistema que no se pudo descargar.

Para grabarla de nuevo, cambie el pin en `scripts/ruler-calls/record.py` y ejecute `scripts/ruler record calls <sistema> --bin <meada>`, con el binario publicado que servirá de referencia. Las de `spannercg`, `nest` y `axum` siguen las excepciones de [dogfood.md](../../docs/agents/dogfood.md). Ningún job la graba.

## Las consultas de `answers`

`meada` y `spannercg` tienen también una lista de consultas, hechas por MCP al checkout en el mismo pin:

| Lista | Qué es | Qué se comprueba |
| --- | --- | --- |
| `cut` | símbolos muy llamados cuya respuesta de `context` se corta | cuántos llamadores `exact` aparecen |
| `trace` | inicios cuya respuesta de `trace` se corta, hacia arriba y hacia abajo | si aparecen todas las líneas directas cuando caben |
| `unresolved` | símbolos sin llamador, con llamadas no resueltas del mismo nombre | si la respuesta lo avisa en una línea `leads:` |
| `names` | nombres de métodos sin su tipo | si `context` encuentra algo |
| `whole` | respuestas que caben enteras | si se perdió alguna línea |

Lo que cada consulta debe mostrar se leyó de la respuesta entera de la 1.7.0. Las líneas de `whole` se guardan solo como resumen SHA-256, porque pueden ser código de terceros. Los fixtures de Meada quedan fuera (`leave_out`). Los límites funcionan como los de `calls`: quien mejora un recuento sube el límite en el mismo pull request. Una línea que una versión posterior solo alargó, con quién recibe una función (`(value) to start`) o con lo que una llamada puede ejecutar (`; candidates: alive`), no cuenta como perdida. Cuando una versión enlaza una llamada con otro símbolo a propósito, las respuestas que cambia se leen de nuevo en esa versión, en el pull request que las cambia, y cada cambio tiene ahí su causa: los miembros de interfaces en TypeScript, que pasaron a ser símbolos en la 1.8.0, cambiaron 58 respuestas y 19 traces.

Para grabarlas de nuevo, ejecute `scripts/ruler record answers <sistema> --bin <meada>`. Tarda unos minutos y usa unos 2 GB de memoria.

## El informe

El job `ruler` del CI se ejecuta en cada commit que cambia el producto. Escribe el texto en el resumen del job y guarda `report.json` en el artefacto `ruler-report`. El job falla cuando se rechaza una clave, cuando M11 es mayor que cero, cuando no se cumple un límite de `calls` o `answers` o cuando falla el propio script. Una pieza cuyos pins no se pudieron descargar aparece como `not run: could not fetch`.

Cada fila es un recuento (`measure`, `piece`, `entry`, `kind`, `language`, `count`) con sus dos números, `n` de `of`. Un recuento sin un total tiene `of` nulo. Los segundos y la memoria van aparte, en `cost`, y son lo que cambia entre dos ejecuciones del mismo commit. Lo que el informe nombra uno por uno está en `listed` y en `identities`.

## Los recuentos y sus preguntas

| Medida | Pregunta | Recuentos | Piezas |
| --- | --- | --- | --- |
| M1 | De las rutas que sirve un sistema, ¿cuántas tiene Meada? De las rutas de Meada, ¿cuántas se sirven? | `routes found in <servicio>`; `providers served in <servicio>`, donde las rutas salen de la lista del servicio o de las peticiones de `probe`; `providers not of the system in <servicio>`; en `p2`, `providers outside every service` y `consumers outside every service`, que cuentan todos los tipos | p1, p2 |
| M2 | De las llamadas que hace un sistema, ¿cuántas encontró Meada y cuántas nombró? | `calls found`, `calls named` | p1 |
| M3 | De los enlaces entre servicios, ¿cuántos tiene Meada, y cuántos de los suyos son verdaderos? | `links found`, `links at the key's service` | p2 |
| M7 | M3 otra vez, separado según qué nombra el destino del enlace | `links with a named target` (se nombra un host o un servicio), `links by path alone` (solo coincidió la ruta), `other links`, cada uno también `at the key's service`. Sin enlace no hay fila | p2 |
| M8 | ¿Qué sigue sin enlazar, y por qué? | `real doubt` (hay más de un candidato, o un elemento abierto), `still not linked` (todo lo demás); cada uno de esos nombres cuenta también en una segunda fila: `<causa> / <recuento> / <unmatched>`, con las partes que tenga, `orphan` (un consumer con nombre y sin enlace) o el tipo del elemento abierto; `not linked, of a test`; `key calls not linked: <causa>` | p1, p2, p4 (las llamadas de la clave solo en p1 y p2) |
| M9 | Tras un cambio en un handler, ¿cuántos de sus llamadores están en el conjunto afectado? | `callers found` y `callers found at <tier>`, `services of the answers that call`, `changes answered everything`, `edit not seen`, `no span to edit`, `no lockfile to edit` | p2 |
| M10 | ¿El conjunto afectado por MCP es igual al de `meada trace --affected`? | `not comparable`: `trace` por MCP no da los tiers | ninguna |
| M11 | ¿Retiró Meada algo que un sistema sirve? La meta es cero | `taken out and served: <contradicción>` | p1, p2 |
| M12 | ¿Con qué frecuencia acierta cada par de origen y variante? | `providers right under <origen>/<variante>`, `consumers right under …` (p1), `links right under …` (p2) | p1, p2 |
| M15 | ¿Cuántas llamadas y rutas gRPC quedan sin leer? | `gRPC calls read` y `gRPC routes read`: Meada no tiene un tipo gRPC, así que hoy no se lee nada de esto | p2 |
| M16 | ¿Cuántas rutas están en un servicio cuyo framework ninguna tabla nombra? | en `p2`, `routes in a service no table reads` y `routes in a service with no file read`; en `p4`, `repositories no table reads` y `repositories with no file read` | p2, p4 |
| M18 | ¿Cuánto cuesta? | `export bytes of <repositorio>`, `index bytes`, `affected tokens of <ruta o lockfile>` (los bytes de la respuesta divididos por cuatro); en `cost`, los segundos y la memoria | p1, p2, p4 |
| M19 | De los enlaces de llamada del grafo, ¿cuántos llegan a la declaración correcta? De las llamadas a un símbolo, ¿cuántas están enlazadas? | `<nivel> right`, `<nivel> unexpected`, `<nivel> not judged`; `<nivel> unexpected, reaches what is no symbol` (el compilador nombra una declaración que el grafo no tiene, como el miembro de una interfaz); `calls to a symbol linked`, `among the candidates` y `missing` | calls |
| M20 | ¿Lo que pregunta el agente muestra lo que debe? | `exact callers shown in cut answers`, `direct rows shown by trace <dirección>`, `trace <dirección> shows every direct row that fits`, `no caller, unresolved calls of the name and no leads line`, `member names that find nothing`, `rows of a whole answer lost`; en `cost`, los segundos medianos por herramienta | answers |

Los recuentos de rutas, llamadas y enlaces de M1, M2, M3, M7 y M12 son de HTTP.

Para M9, la regla inserta una línea de comentario en el handler de cada ruta que la clave muestra llamada, y una línea en un lockfile, y pide el conjunto afectado. Los llamadores de una ruta son los servicios que la llaman, los que llaman alguna ruta de esos, y así sucesivamente. Una ruta sin provider cuenta sin ningún llamador encontrado. El `of` de `edit not seen` y de `no span to edit` cuenta todas las rutas preguntadas, también las que no tienen provider, que no se editan.

## El baseline

`baseline.json` es una copia del `report.json` del artefacto, que una persona descarga y sube al repositorio. **Ningún comando y ningún job escribe el baseline.** Cuando el archivo existe, el informe pone cada recuento junto a su valor allí, cuenta aparte lo nuevo en M8 y M12 y lista en `no longer reported` los nombres de M8 que desaparecieron. Un elemento es el mismo entre commits por el archivo y el inicio de su llamada o su símbolo en el código y, donde no hay un fragmento de código, por su site y su contrato.

## Grabar una clave de nuevo

1. Cambia el caso o el pin. Un archivo cambiado en `repos/` deja vieja la clave del caso. Un cambio solo en `case.toml` no: borra el `key.json` del caso. Para un sistema, cambia `commit` y deja `recorded` como está. En el demo de OpenTelemetry, cambia también `DEMO_VERSION` en `.github/workflows/ruler-record.yml`, que es la etiqueta de git del commit.
2. Pon la label `ruler-record` en el pull request. El workflow `Ruler record` graba solo lo que está viejo, y vuelve a grabar en cada push mientras la label siga puesta.
3. Descarga el artefacto `ruler-keys-<PR>-<SHA>`. Trae cada clave grabada en la ruta que tiene desde la raíz del repositorio. Cópiala, lee el diff y haz el commit: el job no hace push. El artefacto `ruler-captures-<PR>-<SHA>` guarda las capturas de los sistemas.

Hasta ese commit, el informe rechaza la clave vieja y el job `ruler` queda en rojo.
