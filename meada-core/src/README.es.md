# meada-core · Rust

Tipos y operaciones sobre manifiestos, identidades, permisos y exportaciones.

## Interfaz

El campo `lockfiles[].direct` asocia versiones directas del registro npm a cada `package.json` compatible. [`export.rs:DirectPin`](export.rs)

La exportación opcional de declaraciones locales conserva el campo del manifiesto y separa la declaración de la resolución. [`export.rs:PackageEvidence`](export.rs)

En JS y TS, `meada export --package-evidence` incluye en `package_evidence.imports` cada archivo que importa o carga por nombre literal una dependencia sin indirección del `package.json` indexado más cercano. El campo solo aparece cuando hay resultados. La lista puede incluir tipos y pruebas. No demuestra resolución, ejecución ni ausencia. [`export.rs:PackageImport`](export.rs)

Valida entradas TOML, compara versiones, autoriza cambios e interpreta exportaciones del índice. La feature `wasm-bindgen` expone estas operaciones al navegador. `[manifest.rs:validate]` `[workspace.rs:diff]` `[authorize.rs:authorize_entries]` `[export.rs:Export]` `[lib.rs:wasm]`

El manifiesto también describe la base HTTP por variable de entorno (`[[base_url]]`), la ruta del entorno del contenedor en los valores de Helm (`[[helm_env]]`) y la llamada del cliente de canal que indica el tópico (`[[channel_client]]`). `[manifest.rs:BaseUrl]` `[manifest.rs:HelmEnv]` `[manifest.rs:ChannelClient]`

Una marca (`Reading`) registra un modo en que se leyó un proveedor o un consumidor: el origen, la variante, el detalle y dónde comprobarlo. La lista cerrada de pares de origen y variante, con el hecho y el nivel de cada par, y la función que da el nivel de un elemento a partir de sus marcas están en `marks.rs`. `[export.rs:Reading]` `[marks.rs:Pair]` `[marks.rs:level]` `[marks.rs:link_level]`

## Invariantes

El navegador usa la validación de importación, que admite otras secciones del manifiesto al validar las entradas. El campo `owner` admite hasta 256 caracteres. La autorización recibe el rol, la concesión y las entradas como datos. `[wasm.rs:validate]` `[manifest.rs:validate_import]` `[manifest.rs:OWNER_MAX]` `[authorize.rs:authorize_entries]`

Una sola función da el nivel de un elemento a partir de sus marcas: la marca más fuerte de cada hecho, luego la más débil de esas. Cada par es una fila de `Pair`, así que un par sin fila no compila. Un par que la lista no conoce vale `inferred`, en un hecho propio. `[marks.rs:level]` `[marks.rs:Pair]`

## Efectos secundarios

La inicialización del módulo WASM selecciona el idioma de los mensajes. El llamador proporciona el texto de manifiestos y exportaciones. `[wasm.rs:init]`

## Verificación

Desde la raíz del repositorio, ejecuta `cargo test -p meada-core --features wasm-bindgen`.
