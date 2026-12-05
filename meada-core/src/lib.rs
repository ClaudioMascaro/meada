//! The deterministic core of Meada: the schema of a workspace manifest's entries and
//! the checks its text decides (`manifest`), the ids with their patterns (`ids`), workspace entry diffs (`workspace`), what a
//! subject may change in them and a team operator's save (`authorize`), the export's
//! types (`export`), the marks of an item and the one function that gives its level (`marks`),
//! shapes and their drift (`shape`, `drift`), and the answers of `search`,
//! `context` and `trace` with the token budget they share (`search`, `context`, `trace`,
//! `render`). The `meada` binary and the console's front end, compiled to WebAssembly, share it.
//! No filesystem, process or network code and no async runtime: it builds for
//! `wasm32-unknown-unknown`.

pub mod authorize;
pub mod context;
pub mod drift;
pub mod effective;
pub mod export;
pub mod http;
pub mod ids;
pub mod manifest;
pub mod marks;
pub mod msg;
pub mod named;
pub mod render;
pub mod search;
pub mod shape;
pub mod trace;
#[cfg(feature = "wasm-bindgen")]
mod wasm;
pub mod workspace;

/// `name` under the dotted `scope`: `outer.inner`, or `name` alone at the top.
pub fn qualify(scope: &str, name: &str) -> String {
    if scope.is_empty() {
        name.to_string()
    } else {
        format!("{scope}.{name}")
    }
}

/// The scope enclosing the dotted `scope`, empty at the top: `outer` for `outer.inner`.
pub fn parent(scope: &str) -> &str {
    let mut parentheses = 0usize;
    for (at, ch) in scope.char_indices().rev() {
        match ch {
            ')' => parentheses += 1,
            '(' => parentheses = parentheses.saturating_sub(1),
            '.' if parentheses == 0 => return &scope[..at],
            _ => {}
        }
    }
    ""
}
