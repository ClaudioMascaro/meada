# Pruebas de evaluación de Terraform

[Português](./README.md) · [English](./README.en.md) · [Español](./README.es.md)

## Descripción general

Cuatro módulos hijos de las pruebas unitarias de `iac`: cada uno entrega al evaluador un conjunto
de archivos Terraform u OpenTofu en memoria y comprueba los nombres de recurso que resuelve.

## Interfaz

`oracle.rs` compara los nombres exactos de Meada con respuestas grabadas en
`tests/terraform-oracle`, por caso de módulo y por línea de `recorded.jsonl`. `judge` y `agrees`
deciden cada caso por su marcador.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs) [oracle.rs:judge](./oracle.rs)
[oracle.rs:agrees](./oracle.rs)

`retype.rs` fija cómo el valor de una variable se convierte al tipo declarado, o al que le da un
override, antes de volverse clave o nombre. `answer` arma el recurso lector y `exact_names`
devuelve los nombres exactos, o `unresolved`.
[retype.rs:answer](./retype.rs) [retype.rs:exact_names](./retype.rs)

`shapes.rs` fija que una lista o tupla de objetos, mapas o listas da las mismas claves desde
cualquier fuente de valor.
[shapes.rs:a_declared_list_of_collections_gives_its_keys_from_every_source](./shapes.rs)

`tofu.rs` fija cómo los archivos `.tofu` y `.tofu.json` se combinan con los `.tf`: el nombre es
exacto donde las dos lecturas coinciden y `unresolved` donde difieren.
[tofu.rs:answer](./tofu.rs) [tofu.rs:Row](./tofu.rs)

Los cuatro archivos usan `names`, del módulo de pruebas padre, que evalúa la lista de archivos e
imprime cada nodo.
[iac.rs:names](../../iac.rs)

## Invariantes

El valor esperado de un caso del oráculo viene del archivo `want` del caso o de `recorded.jsonl`,
nunca de Meada. Un marcador desconocido hace fallar la prueba.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:an_unknown_marker_fails](./oracle.rs)

Las pruebas del oráculo cuidan sus propios datos: la lista de casos de módulo no puede estar
vacía, y `recorded.jsonl` debe tener más de 1900 líneas.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs)

En los otros tres archivos el valor esperado es una cadena escrita a mano en una tabla de filas,
y la aserción lleva la etiqueta de la fila. La comparación de formas exige al menos un nombre
exacto, para que dos respuestas sin resolver no pasen como iguales.
[tofu.rs:TERRAFORM](./tofu.rs)
[shapes.rs:a_type_without_a_top_level_set_names_what_an_untyped_variable_names](./shapes.rs)

## Efectos secundarios

`oracle.rs` lee del disco el árbol `tests/terraform-oracle/modules` y el archivo
`tests/terraform-oracle/recorded.jsonl`, a partir de `CARGO_MANIFEST_DIR`. No escribe archivos,
no inicia procesos y no usa la red.
[oracle.rs:module_cases_agree_with_the_terraform_oracle](./oracle.rs)
[oracle.rs:recorded_cases_agree_with_the_tools](./oracle.rs)

`retype.rs`, `shapes.rs` y `tofu.rs` no tocan archivos: la entrada es una lista en memoria.
[iac.rs:files](../../iac.rs)

## Verificación

```sh
bounded cargo test --locked -p meada --lib -- iac::tests::oracle:: iac::tests::retype:: iac::tests::shapes:: iac::tests::tofu::
```
