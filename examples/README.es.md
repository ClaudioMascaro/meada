# Ejemplos de mantenimiento

Un ejecutable ayuda a revisar exportaciones.

## Interfaz

`golden_diff` compara exportaciones por sección e identidad. `[golden_diff.rs:diff_docs]`

## Invariantes

La comparación `A...B` requiere que el ancestro común esté disponible en el clon. `[golden_diff.rs:resolve]`

## Efectos secundarios

La comparación lee revisiones de Git. `[golden_diff.rs:git]`

## Verificación

Desde la raíz del repositorio, ejecuta `cargo test --examples`.
