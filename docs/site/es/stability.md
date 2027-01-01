# Estabilidad

Este documento dice sobre qué puedes construir en la serie 1.x y cuándo un cambio en Meada exige una versión mayor. Rige desde la 1.0: la serie 0.x no lleva promesa de estabilidad, y cualquier elemento de aquí puede cambiar entre versiones 0.x.

Meada sigue el [versionado semántico](https://semver.org/lang/es/). En la serie 1.x, un cambio que rompe un elemento congelado solo entra en una versión mayor (2.0). Un cambio aditivo entra en una versión menor (1.x).

Este documento describe el build predeterminado (`cargo install meada`). Los [módulos de nube](cloud.md) solo existen en builds con la feature correspondiente y solo añaden a la superficie; ninguno cambia lo que se lista aquí.

## Qué está congelado

### Herramientas MCP

Estas herramientas, siempre con estos nombres. Ninguna escribe. Una versión menor puede añadir otras, que tampoco escriben.

| Herramienta | Parámetro | Tipo | Predeterminado | Significado |
| --- | --- | --- | --- | --- |
| `search` | `query` | texto, obligatorio | | Nombre que buscar, sin distinguir mayúsculas. |
| `search` | `kind` | texto, opcional | todos | Restringe a un tipo (lista abajo). |
| `search` | `budget` | entero sin signo de 32 bits, opcional | 2.000 | Presupuesto de tokens de la respuesta. |
| `context` | `symbol` | texto, obligatorio | | Nombre del símbolo, `<ruta>::<nombre>` o identidad completa; un recurso (`resource::<tipo>::<id>`), un canal (`channel::<broker>::<nombre>`) o una ruta (`http::GET::/orders`). |
| `context` | `budget` | entero sin signo de 32 bits, opcional | 2.000 | Presupuesto de tokens de la respuesta. |
| `trace` | `from` | texto, opcional | | Inicio: un símbolo, una ruta (`GET /users/{}` o su contrato), un call site o un proceso (`process::<identidad del punto de entrada>`, solo `down`). |
| `trace` | `changes` | texto, opcional | | `uncommitted`: parte de los símbolos que toca el diff del árbol de trabajo. Hoy es el único valor aceptado. |
| `trace` | `direction` | texto, opcional | `down` | `down` (lo que alcanza) o `up` (lo que lo alcanza). |
| `trace` | `budget` | entero sin signo de 32 bits, opcional | 2.000 | Presupuesto de tokens de la respuesta. |

- `trace` pide exactamente uno entre `from` y `changes`.
- El presupuesto predeterminado de 2.000 tokens es parte de la superficie. Un token es una estimación: un token por cuatro bytes de salida en UTF-8.
- Los tipos de `search`: `symbol`, `contract`, `route`, `resource`, `channel`, `document`, `package`, `ci`, `drift`, `community`, `process`, `duplicate`, `ambiguous` y `unresolved`.

### Gramática de la salida

La salida de las herramientas es texto en líneas, y su gramática está especificada en el [documento de referencia de la gramática de salida](https://github.com/ClaudioMascaro/meada/blob/main/docs/reference/output-grammar.md) (en inglés, como la superficie MCP). Están congelados:

- cada tipo de línea de cada herramienta y el significado de cada uno de sus campos;
- la notación de link `→[nivel: motivo]`, con los niveles `exact`, `declared`, `inferred`, `decided` y `ambiguous`;
- los identificadores de contrato, cada uno comenzando por su tipo de contrato: `http::`, `channel::`, `package::`, `resource::`, `ci::`;
- el pie de `trace` (`chain: <nivel más débil> · <n> hops · <n> repos · <n> tokens`);
- la nota que cierra una respuesta cortada por el presupuesto, con la excepción de la 1.8.0 descrita abajo;
- la estimación de tokens.

Quien lee la salida debe saltar los tipos de línea y los campos que no conoce: así una versión menor añade algo sin romper a nadie.

### Línea de comandos

Comandos y flags del build predeterminado:

| Comando | Flags |
| --- | --- |
| `meada index` | `--workspace <manifiesto>` |
| `meada status` | `--workspace <manifiesto>` |
| `meada export` | `--workspace <manifiesto>`, `--repo <identidad>` |
| `meada mcp` | `--listen <dirección>`, `--workspace <manifiesto>` |
| `meada decide` | `--item <id>`, `--dry-run`, `--list`, `--prune`, `--decider`, `--show-request`, `--min-p <p>` |

Rigen también `meada help`, `--help` y `--version` (`-h`, `-V`).

- `--workspace`, `--repo` y `--listen` son del [modo servidor](server.md). En `meada export`, `--workspace` y `--repo` van juntos; en `meada mcp`, `--listen` y `--workspace` van juntos, y `--listen` sirve MCP por HTTP streamable, un endpoint por identidad de repositorio.
- `meada decide`: `--prune` no se combina con `--item`, `--dry-run` ni `--list`; `--show-request` y `--min-p` solo valen con `--decider`; `--min-p` va de 0 a 1 y su valor predeterminado es 0,5.
- Las variables de entorno del decisor: `MEADA_DECIDER_PROTOCOL` (`decisions` o `chat`, predeterminado `decisions`); `MEADA_DECIDER_URL` (predeterminada `https://openrouter.ai` con `decisions`, obligatoria con `chat`); `MEADA_DECIDER_KEY` (obligatoria con `decisions`, opcional con `chat`); `MEADA_DECIDER_MODEL` (predeterminado `typesafe/jev-1.14` con `decisions`, obligatorio con `chat`). Consulta [Decisiones](decisions.md).

### `meada.toml`

Todas las tablas y claves. Una clave desconocida es un error, con el archivo, la línea y la clave.

| Tabla | Clave | Tipo | Nota |
| --- | --- | --- | --- |
| `[[peer]]` | `repo` | texto, obligatorio | Identidad del repositorio par. |
| `[[peer]]` | `path` | texto, opcional | Pista de dónde está el clon, relativa a la raíz. |
| `[[peer]]` | `base_url_env` | lista de textos, opcional | Variables de donde este repositorio lee la URL base del par. |
| `[serve]` | `hosts` | lista de textos, opcional | Hosts en los que responde el repositorio. |
| `[serve]` | `prefix` | texto, opcional | Lo que el gateway añade delante de las rutas. |
| `[serve]` | `strip` | texto, opcional | Lo que el gateway quita del inicio de las rutas. |
| `[serve]` | `documents` | lista de textos, opcional | Documentos OpenAPI o AsyncAPI además de los hallados por nombre, relativos a la raíz. |
| `[[resource]]` | `kind` | texto, obligatorio | Identificador en minúsculas (letras, dígitos y guiones, empezando por letra). |
| `[[resource]]` | `id` | texto, obligatorio | No vacío. |
| `[[resource]]` | `role` | texto, obligatorio | `read`, `write` o `read-write`. |
| `[[resource]]` | `via` | lista de textos, opcional | Símbolos (`<ruta>::<nombre calificado>`), direcciones IaC o `<archivo>#<clave>`, con selectores `[clave=valor]`. |

Consulta la [configuración](configuration.md).

### `meada.decisions.toml`

Una tabla, `[[decision]]`, con estas claves. Una clave desconocida es un error.

| Clave | Tipo | Nota |
| --- | --- | --- |
| `kind` | texto, obligatorio | `ambiguous-link` o `dynamic-url`. |
| `call` | texto, obligatorio | El call site del ítem, como `meada export` lo nombra. |
| `target` | texto, obligatorio | `<identidad del repositorio proveedor>::<identificador del contrato>`. |
| `by` | texto, obligatorio | `human` o el id del modelo. |
| `p` | número, de 0 a 1 | Obligatorio cuando `by` es un modelo; prohibido cuando es `human`. |

Cada `call` aparece en como máximo una decisión; repetirlo es un error.

### `meada.workspace.toml`

El manifiesto de workspace del [modo servidor](server.md), leído por el build predeterminado:

| Tabla | Clave | Tipo | Nota |
| --- | --- | --- | --- |
| (raíz) | `index_dir` | texto, obligatorio | Dónde viven los índices, `<index_dir>/<identidad>/index.db`. |
| `[workspace]` | `source` | texto, opcional | `file` (predeterminado) o `store`; `store` exige un build con la feature `generation-pointer`, y el build predeterminado lo rechaza con un error. |
| `[[repository]]` | `repo` | texto, obligatorio | Identidad del repositorio. |
| `[[repository]]` | `path` | texto, obligatorio | Dónde está el mirror. |
| `[[repository]]` | `owner` | texto, opcional | Grupo (del OIDC o de una cuenta local) responsable; metadato de la entrada. |
| `[[repository]]` | `added_by` | texto, opcional | Login de GitHub que añadió la entrada; metadato. |
| `[[repository]]` | `added_by_time` | texto, opcional | Cuándo la consola escribió el `added_by`, `YYYY-MM-DDTHH:MM:SSZ` (UTC); metadato. |
| `[repository.serve]` | `hosts`, `prefix`, `strip`, `documents` | | Como `[serve]` de `meada.toml`. |
| `[[repository.resource]]` | `kind`, `id`, `role`, `via` | | Como `[[resource]]` de `meada.toml`. |
| `[[repository.peer]]` | `repo`, `base_url_env` | | Como `[[peer]]`, sin `path`. |

Las secciones de los módulos de nube (`[valkey]`, `[snapshot]`, `[oidc]` y las demás) solo existen en builds con la feature correspondiente.

### Formato de `meada export`

El export de un repositorio es JSON con sangría y terminado en un salto de línea, con toda lista ordenada: los mismos archivos dan bytes idénticos. Una lista vacía del nivel superior desaparece del documento, salvo `files`, `symbols`, `calls`, `providers`, `consumers` y `links`, que siempre aparecen; las listas anidadas (`members`, `steps`, `contracts`, `fields`) siempre se escriben. El campo `format` nombra el formato del export (1 hoy). Solo sube con un cambio que quien lee el formato anterior leería mal; un campo opcional añadido no lo sube, así que quien lee el export ignora los campos que no conoce.

| Campo | Contenido |
| --- | --- |
| `format` | El formato del export, hoy 1. |
| `repository` | Identidad del repositorio. |
| `commit` | El commit indexado; desaparece fuera de git, antes del primer commit y cuando no se sabe nada fiable. |
| `dirty` | Si el checkout difería de `commit`; desaparece con él. |
| `files` | `path`, `hash`. |
| `symbols` | `id`, `span` (`path`, `start`, `end`), `hash`. |
| `calls` | `id`, `caller`, `target`, `level`, `candidates`, `span`, `narrowed`, `decorates`, `external` (`module`, `name`), `line`. Las llamadas Python, JavaScript y TypeScript tienen `external` (en las dos últimas, el `name` `default` es el módulo como un todo), con una entrada por cada módulo de fuera del repositorio que la llamada puede querer decir (varias cuando más de un import puede dar el nombre), y una llamada sin él no está demostrada como interna; la entrada no prueba que la llamada salga del repositorio, pues en Python no se busca un módulo del mismo nombre en otra de sus carpetas, ni se descarta el nombre que otro paquete del repositorio no tiene. `line` es la línea donde empieza la llamada en el archivo tal como se indexó, como `span`, y solo viene junto a `external`. |
| `providers` | `contract`, `site`, `gateway`, `shape`, `marks`, `level`, `unread`. |
| `excluded` | Las rutas HTTP retiradas de `providers` por estar en un archivo de prueba: cada entrada trae el proveedor como estaba al salir, más `contradiction` y `pattern`. Ningún paso posterior alcanza la entrada (un documento de API, una forma de gateway, la marca `handler`/`absent`), y un documento que lista la misma ruta aún da un proveedor de ese contrato. |
| `consumers` | `contract`, `site`, `via`, `shape`, `marks`, `level`, `unread`, `test` (`true` en un archivo de prueba, omitido en los demás casos); en el consumidor de un contrato de CI, también `ref`, `with` y `secrets`, cada uno omitido cuando está vacío, y `absent` (`true`, omitido en los demás casos) cuando ningún repositorio del workspace provee el contrato en su commit indexado; en el consumidor en un job de CI, también `permissions`, el bloque declarado que rige el job (el suyo, si no el del pipeline: una palabra o un mapa de niveles), omitido cuando ninguno está declarado o leído. |
| `bindings` | `contract`, `exchange`, `pattern`, `site`. |
| `documents` | `path`, `format` (`openapi` o `asyncapi`), `version`, `contracts`. |
| `publishes` | `exchange`, `key`, `site`. |
| `packages` | `name`, `version`, `repository`, `directory`, `ecosystem`. |
| `dependencies` | `manifest`, `field`, `name`, `alias`, `range`. |
| `imports` | `site`, `specifier`, `name`, `level`, `how`, `target`. |
| `communities` | `name`, `members`. |
| `handed` | `recipient`, `slot`, `function`, `path`, `start`: una función entregada por su nombre a un símbolo. `slot` es la posición del argumento, la clave de un objeto escrito allí (`0.done`) o la clave de una tabla. |
| `invoked` | `recipient`, `slot`, `call`, `path`: una llamada que ejecuta lo que el símbolo recibió. |
| `implementations` | `member`, `implementation`: un método de un trait, de una interfaz o de una clase base, y uno que lo implementa. Un método con cuerpo que tiene otra implementación también es la suya. |
| `links` | `consumer`, `provider`, `contract`, `level`, `reason`, `marks`, `by`, `p`, `drift` (`missing`, `unchecked`). |
| `processes` | `entry_point`, `kind` (`route`, `export`, `channel` o `program`), `label`, `steps`. |
| `open_items` | Ítems abiertos del repositorio: `call`, `kind` (`ambiguous-link` o `dynamic-url`), `candidates` (targets completos, únicos y ordenados), y `limit` cuando está presente. |
| `stale_decisions` | Decisiones que no se aplican: `call`, `target`, `cause` y `expected_kind` para `wrong-kind`. |
| `uses` | `contract`, `site`, `at`, `level` (`exact` o `inferred`). |
| `policy_grants` | `contract`, `site`, `at`. |

Los campos de `shape` (`source`, `fields`, `open`, `scalars`, `declared`, `optional`, `guessed`) y de cada paso de `steps` (`depth`, `repository`, `level`, `via`, `node`, `reason`, `mark`, `candidates`, `contract`) son parte del formato, y también estos valores:

- `level`: `exact`, `declared`, `inferred`, `decided` y `ambiguous`;
- `shape.source`: un objeto con una clave, `document`, `zod`, `literals` o `reads`, cuyo valor es la ruta del archivo;
- `drift.missing`: cada ruta con su nivel; `drift.unchecked`: cada ruta con la ruta abierta que la cubre;
- `imports[].how`: `exports`, `types`, `module`, `main`, `path`, `outDir`, `moduleName`, `topLevel`, `crateName`, `modulePath`, `package` y `namespace`;
- `steps[].via`: `entry`, `call` y `link`;
- `steps[].mark`: `cycle`, `seen`, `ambiguous`, `unresolved`, `no-provider`, `produces`, `consumes` y `depth-limit`;
- `unread.cause`: `returned-value`, `parameter`, `client-base` y `other-part` en una llamada HTTP; `name-not-read` en un canal o recurso; `pattern-not-supported` en una imagen; `composite-action`, `reusable-checkout`, `no-checkout` y `checkout-elsewhere` en un paso de CI; `open-install` en un script que instala un paquete;
- `unread.count`: `no-path-read`, `none`, `one`, `several` y `not-counted`;
- `unread.unmatched`: `no-routes`, `no-method`, `no-path` y `fits-excluded`;
- `excluded[].contradiction`: `go-test-file` (el nombre termina en `_test.go`) y `test-file-name` (los otros siete nombres);
- `excluded[].pattern`: `_test.go`, `.test.`, `.spec.`, `test_*.py`, `*_test.py`, `tests/`, `__tests__/` y `src/test/`; un archivo que coincide con dos nombres toma el primero de este orden;
- Los valores de `stale_decisions[].cause` son `call-gone`, `item-not-open`, `wrong-kind`, `unknown-repository`, `target-gone`, `no-candidates`, `not-candidate`.

Un proveedor o consumidor sin `level` lleva en su lugar `unread`, que dice por qué no se leyó el nombre, y `format` sigue en 1. `unread` tiene `cause`, dónde paró la lectura, y `count`: en una llamada HTTP, cuántos proveedores podrían responder (`no-path-read` cuando no se leyó nada de la ruta); en los demás casos, `not-counted`. `detail` es el nombre que la causa lleva (la función de `returned-value`, el parámetro de `parameter`). Solo una llamada HTTP tiene los otros tres: `path`, lo que se leyó de la ruta, con `{}` por cada parte no leída, omitido solo cuando `whole` es `false` y no se leyó nada (es `/` cuando una ruta entera no tiene nada después de la base); `whole`, `true` cuando solo puede faltar una base delante (cuando es `false`, una parte no leída al principio o al final puede quedar sin su `{}`); y `unmatched`, cuando `count` es `none`, el motivo (`fits-excluded`: la llamada solo coincide con una ruta de `excluded`). Con `test_routes = true`, el repositorio no retira ninguna ruta.

Las nuevas variantes de `meada_core::export::Cause` requieren una versión principal de la crate
pública: llegaron con `meada-core` 2.0.0 (Meada 1.6.0). Los clientes Rust con coincidencias exhaustivas necesitan contemplar las nuevas variantes.
Los lectores JSON que omiten los campos desconocidos aceptan `open_items` en el formato 1. Los
lectores que validan el conjunto de causas anterior necesitan aceptar los valores nuevos.

#### Marcas

Cada proveedor, consumidor y vínculo lleva `marks`, la lista de cómo se leyó, siempre escrita. Una marca tiene cuatro textos:

| Campo | Contenido |
| --- | --- |
| `origin` | La instrucción de la que vino el hecho. |
| `variant` | Cómo salió la lectura. |
| `detail` | Qué exactamente: el framework de una ruta; la función llamada, o la forma de un cliente declarativo (`feign`, `retrofit`, `refit`); una clave de configuración. |
| `at` | Dónde abre una persona para comprobarlo: la llamada que registra una ruta, o la llamada de suscripción de un consumidor de canal, como el export escribe una llamada; si no, el sitio del ítem, `path:line` o `path#key.path`. |

Las marcas de un ítem se ordenan por `origin`, `variant`, `at` y `detail`, y una marca igual se escribe una vez. Un proveedor o consumidor con nombre (su contrato está presente y su tipo no lo tiene por no resuelto) lleva también `level`, el nivel que dan sus marcas; en los demás casos el campo desaparece. `format` sigue en 1.

Cada par de origen y variante habla de un hecho. El nivel de una lista de marcas es la marca más fuerte de cada hecho, y luego la más débil de ellas.

| Hecho | En | Qué dice |
| --- | --- | --- |
| `statement` | Un proveedor, un consumidor | Se leyó la instrucción que hace existir el ítem. |
| `handler` | Un proveedor HTTP | El código que sirve la ruta. |
| `value` | Un proveedor, un consumidor, un vínculo | El valor por el que llegó el nombre o la base. |
| `target` | Un vínculo | Qué proveedor alcanza el consumidor. |
| `form` | Un vínculo | Cómo se encuentran los dos nombres. |
| `hop` | Un vínculo de paquete | El import que alcanza un símbolo del paquete. |
| `choice` | Un vínculo de imagen | Cuál de varios nombres representa el patrón de un builder. |

Pares en un proveedor:

| Origen | Variante | Hecho | Nivel | Qué se leyó |
| --- | --- | --- | --- | --- |
| `route` | `table` | `statement` | `exact` | Un registro de ruta en el código, reconocido por una tabla de nombres; `detail` es el framework. |
| `openapi-operation` | `literal` | `statement` | `exact` | Una operación de un documento OpenAPI. |
| `iac-route` | `literal` | `statement` | `exact` | Una ruta de un archivo de despliegue. |
| `iac-route` | `overridable` | `value` | `inferred` | Su método o su ruta viene de un valor que se puede sobrescribir. |
| `handler` | `absent` | `handler` | `inferred` | El sitio del proveedor no es un handler (solo HTTP). |
| `channel-call` | `table` | `statement` | `exact` | Una llamada de producción o de publicación. |
| `asyncapi-channel` | `literal` | `statement` | `exact` | Un canal de un documento AsyncAPI. |
| `sdk-call` | `table` | `statement` | `exact` | Una llamada de SDK de nube, para un canal o un recurso. |
| `resource-declaration` | `literal` | `statement` | `declared` | Un recurso declarado en `meada.toml`. |
| `app-config` | `literal` | `value` | `exact` | Un nombre leído entero de la configuración de la aplicación, con un valor. |
| `app-config` | `partial` | `value` | `inferred` | La configuración se leyó en parte. |
| `app-config` | `several` | `value` | `inferred` | Leído con varios valores, o como los valores de un registro. |
| `workload-env` | `agreed` | `value` | `declared` | El nombre viene del entorno de una carga, y todo entorno del chart da el mismo literal. |
| `workload-env` | `value` | `value` | `inferred` | El nombre viene del entorno de una carga de cualquier otro modo. |
| `workload-env` | `decided-image` | `value` | `decided` | El valor llega al contenedor por un vínculo de imagen que una decisión guardada eligió. |
| `ci-build` | `literal` | `statement` | `exact` | Un paso de build que nombra su imagen. |
| `ci-build` | `template-pattern` | `statement` | `declared` | Un comodín escrito en el texto literal de una plantilla. |
| `ci-build` | `pattern` | `statement` | `inferred` | Cualquier otro comodín en el nombre de la imagen. |
| `push-command` | `literal` | `statement` | `exact` | Un comando de push de un script. |
| `push-command` | `pattern` | `statement` | `inferred` | El nombre enviado tiene un comodín. |
| `compose-build` | `literal` | `statement` | `exact` | Un servicio de Compose con build e imagen. |
| `compose-build` | `overridable` | `statement` | `inferred` | La imagen tiene un valor por defecto que se puede sobrescribir. |
| `compose-build` | `pattern` | `statement` | `inferred` | La imagen tiene un comodín, de una variable sin valor por defecto. |
| `manifest-package` | `literal` | `statement` | `exact` | Un paquete que un manifiesto declara. |
| `alert-rule` | `literal` | `statement` | `exact` | Una regla de alerta. |
| `ci-callable` | `literal` | `statement` | `exact` | Una action o un workflow reutilizable. |

Pares en un consumidor. `sdk-call`, `resource-declaration`, `asyncapi-channel`, `app-config` y `workload-env` también se escriben en un consumidor, con las filas de arriba:

| Origen | Variante | Hecho | Nivel | Qué se leyó |
| --- | --- | --- | --- | --- |
| `call` | `table` | `statement` | `exact` | Una llamada de cliente, reconocida por una tabla de nombres; `detail` es la función llamada, o la forma de un cliente declarativo. |
| `channel-receive` | `table` | `statement` | `exact` | Una instrucción de consumo o de suscripción. |
| `helm-value` | `declared` | `statement` | `declared` | Un valor de imagen que una entrada `helm_image` nombra. |
| `helm-value` | `undeclared` | `statement` | `inferred` | Un valor de imagen reconocido sin esa entrada. |
| `helm-value` | `pattern` | `statement` | `inferred` | El nombre de imagen del valor tiene un comodín. |
| `workload-image` | `literal` | `statement` | `exact` | La imagen de una carga, escrita como literal. |
| `workload-image` | `through-value` | `statement` | `inferred` | La imagen viene de un valor. |
| `workload-image` | `pattern` | `statement` | `inferred` | El nombre de imagen de la carga tiene un comodín. |
| `manifest-dependency` | `literal` | `statement` | `exact` | Una dependencia que un manifiesto declara. |
| `script-command` | `table` | `statement` | `exact` | Un comando de script que ejecuta el programa de un paquete. |
| `script-install` | `literal` | `statement` | `exact` | Un comando de script que instala un paquete por su nombre. |
| `import-statement` | `literal` | `statement` | `exact` | Un import de un paquete que un manifiesto declara. |
| `alert-route` | `literal` | `statement` | `exact` | Una ruta de una configuración de alertas. |
| `ci-uses` | `literal` | `statement` | `exact` | Un `uses` de un workflow. |

Pares en un vínculo. Un vínculo lleva la marca de la forma por la que coincidieron sus dos nombres y, cuando la hay, la marca de su destino, su salto o su elección. Un vínculo que una decisión guardada eligió para un ítem abierto lleva solo la marca `decision`; un vínculo de imagen cuyo builder eligió una decisión conserva la marca de su forma junto a ella. El `level` de un vínculo es el más débil entre el nivel que dan sus marcas y los niveles de sus dos extremos; un extremo que no es un registro (una publicación, el símbolo que alcanza un salto, un repositorio) no impone límite. Un vínculo queda `ambiguous`, sean cuales sean sus marcas, cuando quedan dos o más candidatos, o cuando el único que queda salió de algo que Meada no pudo resolver: una coordenada Maven o SwiftPM calculada, un import emparejado por el nombre de un símbolo porque no se encontró la entrada de su paquete, un host para el que una segunda regla de Ingress o un segundo Service no resuelve a nada. Una vez leído, el nivel de un vínculo solo cambia hacia abajo.

| Origen | Variante | Hecho | Nivel | Qué se leyó |
| --- | --- | --- | --- | --- |
| `host` | `literal` | `target` | `exact` | El host de la URL de la llamada es uno que un repositorio sirve. |
| `chart-pair` | `table` | `target` | `declared` | Un chart une la variable de base de la llamada al repositorio del proveedor. |
| `base-url` | `literal` | `target` | `declared` | Una entrada `base_url` de `meada.toml` nombra el directorio del proveedor. |
| `peer-env` | `literal` | `target` | `inferred` | El `base_url_env` de un par nombra la variable de la llamada. |
| `match` | `path-only` | `target` | `inferred` | Solo coincidieron el método y la ruta; nada nombra al proveedor. |
| `kube-service` | `literal` | `target` | `inferred` | Alcanzado por un Service de Kubernetes. |
| `compose-service` | `literal` | `target` | `inferred` | Alcanzado por un servicio de Compose. |
| `ingress` | `literal` | `target` | `inferred` | Alcanzado por un Ingress. |
| `decision` | `person` | `target` | `decided` | Una decisión guardada de una persona eligió al proveedor. |
| `decision` | `model` | `target` | `decided` | Una decisión guardada de un modelo eligió al proveedor. |
| `alertmanager-config` | `namespaced` | `target` | `inferred` | Una ruta de `AlertmanagerConfig`, que añade un matcher de namespace. |
| `name` | `equal` | `form` | `exact` | Los dos nombres son iguales. |
| `name` | `wildcard` | `form` | `inferred` | Un nombre de canal con comodín coincidió con el otro. |
| `name` | `pattern` | `form` | `exact` | Un nombre de imagen coincidió con un patrón; la duda queda en el extremo que escribió el comodín. |
| `serve-gateway` | `literal` | `form` | `inferred` | Por un prefijo de gateway que declara `serve` en `meada.toml`. |
| `openapi-server` | `literal` | `form` | `inferred` | Por una ruta base de los `servers` de un documento OpenAPI. |
| `ingress-path` | `literal` | `form` | `inferred` | Por el prefijo de ruta de un Ingress. |
| `amqp-binding` | `equal` | `form` | `exact` | Una clave de binding AMQP igual a la clave de enrutamiento. |
| `amqp-binding` | `pattern` | `form` | `inferred` | Un patrón de binding AMQP coincidió con la clave de enrutamiento. |
| `subscription` | `literal` | `form` | `exact` | Una suscripción al tópico, leída entera. |
| `subscription` | `filtered` | `form` | `inferred` | La suscripción tiene un filtro. |
| `subscription` | `overridable` | `form` | `inferred` | La suscripción llega por un valor que puede sobrescribirse. |
| `alert-matcher` | `equal` | `form` | `exact` | Un matcher de igualdad de una ruta de alerta. |
| `alert-matcher` | `other` | `form` | `inferred` | Cualquier otro matcher: una expresión regular, un prefijo, un sufijo o un fragmento. |
| `dependency` | `pattern` | `form` | `inferred` | El nombre de la dependencia es un patrón. |
| `dependency` | `unsourced` | `form` | `inferred` | La dependencia nombra un paquete de su propio repositorio, sin una fuente que lo diga. |
| `dependency` | `by-name` | `form` | `inferred` | Un script instala el paquete por su nombre. |
| `import` | `resolved` | `hop` | `exact` | El import alcanza un símbolo del paquete. |
| `import` | `uncertain` | `hop` | `inferred` | El import se resolvió por una regla que puede fallar. |
| `console-script` | `by-package` | `hop` | `exact` | Un programa que el propio paquete declara. |
| `console-script` | `installed` | `hop` | `exact` | El único paquete que lo declara y se instaló antes en el job de CI. |
| `console-script` | `not-installed` | `hop` | `inferred` | Un paquete declara el programa, y nada lo instaló. |
| `workload-env` | `completed` | `value` | `inferred` | El entorno de una carga completó el host de la URL. |
| `runner-names` | `several` | `choice` | `inferred` | El patrón de un builder vale por varios nombres literales de ejecutores. |

Todo par de esta lista cuenta como candidato.

Un lector lee `origin` y `variant` como texto, así que un par que no conoce no rompe la lectura. Lee esa marca como `inferred`, le da un hecho propio (uno por cada origen que no conoce) y la cuenta como candidato. Así un lector nunca cuenta menos candidatos que la versión que escribió el export. Puede dar a un ítem un nivel más fuerte que el de esa versión, cuando la fila del par en esa versión es más débil que `inferred`.

## Qué es una ruptura

Después de la 1.0, una ruptura en cualquier elemento congelado exige una versión mayor. Romper es:

- quitar o renombrar un elemento (herramienta, parámetro, comando, flag, tabla, clave, campo del export);
- cambiar el tipo, el valor predeterminado o el significado de un parámetro o de un valor que ya acepta, incluido el presupuesto predeterminado de 2.000 tokens;
- cambiar la gramática o el significado de un tipo de línea, de un campo o de una clave que ya existe;
- volver inválida una configuración que era válida.

### Excepciones

Una ruptura entró en una versión menor, por una decisión registrada aquí.

- **1.8.0, la nota de corte de `trace`.** Desde un símbolo, una ruta, una llamada o `changes: uncommitted`, una respuesta cortada termina con `… cut after 6 lines (budget 2000 tokens); raise budget for more`. Hasta la 1.7.0 era `… cut after 6 of 17313 lines (...)`. Ahora `trace` deja de leer en el primer nivel que no cabe, y por eso no sabe cuántas líneas tiene la cadena entera. Contarlas hacía algunas consultas unos 0,5 s más lentas en un repositorio de 8.000 símbolos. Un programa que busca una respuesta cortada debe buscar `… cut after`, que es el comienzo de las dos formas. `search`, `context` y un `trace` desde un proceso o un nodo de IaC mantienen el total.

## Qué es un cambio menor

Estos cambios entran en una versión menor:

- añadir una herramienta MCP, siempre que la lista de herramientas siga dentro de su presupuesto de 1.000 tokens;
- añadir un parámetro opcional;
- añadir un valor aceptado a un parámetro que ya existe, como un nuevo valor de `changes`;
- añadir un tipo de `search`;
- añadir un tipo de línea a la salida;
- añadir un campo al final de un tipo de línea que ya existe;
- añadir un campo al export;
- añadir una clave de configuración;
- añadir un tipo de contrato;
- añadir un language pack.

El [modo servidor](server.md) es un ejemplo: `--workspace`, `--repo` y `--listen`, el `meada.workspace.toml` y la línea `index behind the mirror: run meada index --workspace` de `context` solo añaden a la superficie, y nada de lo que existía cambia por ellos.

## Qué no está congelado

- La redacción de los mensajes de la línea de comandos, en cualquier idioma.
- El texto de las descripciones de las herramientas MCP, que sigue dentro del presupuesto de 1.000 tokens de la lista de herramientas.
- El archivo de índice y la organización de `.meada/`, reconstruidos cuando cambia el esquema.
- Qué links encuentra Meada para un repositorio. Mejorar la resolución es una corrección, no una ruptura: un link nuevo, un nivel más fuerte o un falso positivo menos pueden llegar en cualquier versión.

## La puerta de revisión

Todo cambio en la superficie congelada aparece como diff en la revisión, por dos mecanismos:

- los **goldens de la superficie**: la lista de herramientas MCP (nombres, esquemas de los parámetros y descripciones, con la verificación del límite de 1.000 tokens) y la ayuda en inglés de cada comando de la CLI;
- la **verificación de gramática**: los goldens de las respuestas renderizadas se comprueban contra la gramática de referencia, de modo que todo tipo de línea que aparece en ellos esté documentado.

Quien abre un PR que altera uno de esos goldens, un esquema de configuración o el formato del export dice en el PR si el cambio es una ruptura o un cambio menor, según las listas de arriba. Una ruptura solo entra en el próximo release mayor.

## Actualizar los lectores de decisiones

Actualice primero los lectores del workspace en las máquinas de desarrollo, agentes, CI y servicios. Compruebe sus versiones antes del primer commit que incluya `site`, `document`, `witness`, `evidence` o `[[move]]`. Un lector anterior puede rechazar la raíz o un par declarado y omitir silenciosamente un consumidor descubierto. Para volver atrás, conserve un lector compatible mientras restaura y revisa una revisión conocida del archivo. Quitar solo el sitio de una elección ambigua puede redirigirla.

El export conserva `open_items[].candidates` y añade `candidate_sites` cuando un destino corresponde a varios handlers. La pipeline controla los parámetros de consulta y la ejecución de pruebas.

El mapa `candidate_documents` identifica por destino los documentos ofrecidos. Un vínculo seleccionado así incluye la identidad de la operación en `document`.
