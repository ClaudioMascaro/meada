# Herramientas de mantenimiento

Comprobación local de la rama, validación de perfiles de despliegue, herramientas que usan las pruebas y la regla, que cuenta las respuestas de Meada contra sistemas en ejecución.

## Interfaz

`scripts/check` selecciona las comprobaciones según el alcance del cambio. El oráculo de expresiones regulares recibe un vector JSON y comprueba cada patrón con el motor de Go. `[check:main]` `[regexp-oracle.go:main]`

`scripts/ruler`, la regla, compara los exports de un binario `meada` con claves de respuestas grabadas de sistemas en ejecución e imprime un informe. Necesita PyYAML. Los datos que lee y lo que responde cada recuento están en [tests/ruler](../tests/ruler/README.es.md). `[ruler:main]`

```text
scripts/ruler report --bin <meada> [--out <dir>] [--only p1,p2,p4,calls,answers]   imprime el informe
scripts/ruler record p1 [<caso>...]                                   ejecuta los casos y graba sus claves
scripts/ruler record p2 --system <nombre> --capture <dir>             hace la clave de un sistema a partir de una captura
scripts/ruler record calls <sistema> --bin <meada>                     pregunta a un compilador adónde llega cada llamada
scripts/ruler record answers <sistema> --bin <meada>                   fija consultas y lo que respondió una versión
scripts/ruler --selftest                                              comprueba las reglas con entradas pequeñas
```

`report` termina con 1 cuando rechaza una clave, cuando Meada retiró, como código de prueba, una ruta que un sistema sirve, cuando no se cumple un límite de las piezas `calls` y `answers` y cuando no se pudo descargar uno de sus sistemas. `[ruler:exit_code]` También se detiene, con 1 y una línea que nombra el valor, ante la causa de un nombre no leído, o la clasificación de un archivo en `trace --affected`, que la regla no conoce. `[ruler:kind_of]` `[ruler:tiers_of]`

## Invariantes

El oráculo devuelve dos resultados por patrón en el orden de entrada. Una compilación correcta produce una cadena vacía. `[regexp-oracle.go:main]`

## Efectos secundarios

El verificador ejecuta procesos de compilación y prueba. El oráculo escribe en stdout o en el archivo del segundo argumento. `[check:bounded]` `[regexp-oracle.go:main]`

- `ruler report` descarga con git los repositorios públicos fijados y los guarda en la caché de la prueba (`~/.cache/prove-meada`, o `PROVE_MEADA_CACHE`). Ejecuta el binario que recibe (`index`, `export`, `status`, `trace --affected`) sobre copias en un directorio temporal. En los sistemas públicos, edita un archivo de la copia, hace la pregunta y deshace la edición. Escribe `report.json` y `report.txt` en `--out`, o en un directorio temporal nuevo. `[ruler:run_report]` `[ruler:ask]`
- `ruler record p1` ejecuta el código de cada caso, con los comandos de su `case.toml`, abre servidores en `127.0.0.1` y escribe el `key.json` del caso. `[ruler:record_case]`
- `ruler record p2` lee la captura y el código Java del checkout que esta indica, no ejecuta nada y escribe el `key.json` del sistema. `[ruler:record_p2]`
- `ruler record calls` busca el sistema fijado y graba su `key.json.gz`. El de Meada ejecuta `cargo check` en una copia. Los de SpannerCG y Nest instalan el verificador de TypeScript con `npm ci --ignore-scripts` fuera del clon y lo ejecutan en Docker, sin red y con el clon solo para lectura. El de Axum instala `rust-analyzer` en un directorio propio, descarga los paquetes con `cargo fetch --locked` y lo ejecuta en Docker de la misma forma, sin ejecutar nada del clon. `[ruler:record_calls]` `[ruler-calls/record.py:typescript]` `[ruler-calls/rust_analyzer.py:facts]` `[ruler-calls/record.py:rustc]`
- `ruler record answers` busca el sistema fijado, ejecuta `index`, `export` y `mcp` del binario recibido sobre la copia y graba `answers.json`. `[ruler:record_answers]` `[ruler-calls/answers.py:chosen]`

## Componentes

- [Compilación del sitio](./docs/README.es.md)

## Verificación

Desde la raíz del repositorio, ejecuta `scripts/check --selftest` y `scripts/ruler --selftest`. La segunda no usa `meada`, Go ni Node, ni otra red que sockets en `127.0.0.1`. Puede iniciar procesos hijos de Python y ejecutar `git` en un directorio temporal, y dos de sus casos también leen archivos del repositorio. `[ruler:run_selftest]`
