# Meada on Meada

How an agent uses the code graph of this repository: which binary and tree the `meada` server
answers about, and how to serve the tree under change so a change is checked against itself.

## The installed server

- `.mcp.json` starts `meada mcp`, the binary on `PATH`. Install it once per machine with
  `cargo install --path . --locked`, and again after a change to a language pack or a contract
  kind: the server runs the installed binary, while the index follows the working tree on every
  query. After a kind change, also delete `.meada/`: a refresh keeps the rows of the language
  groups no file changed in while Meada's version holds.
- The server answers about the first MCP root the client sends (Claude Code sends the session's
  directory first), so a session in a worktree gets its own tree even when the app starts the
  server in the main checkout. A client without roots gets the directory the server started in.
  Subagents share their parent's server and its roots (#192).
- A `const` or `static` is not a symbol: `search` does not find `contract::KINDS` or
  `lang::PACKS`. Grep them, then ask `context` about the functions that read them.
- The index follows the default features (the cloud modules stay behind features) and covers
  each crate's module tree from `src/lib.rs` and `src/main.rs`. For a module `src/lib.rs` declares behind a cargo feature (today `accounts`,
  `audit`, `catalog`, `directory`, `github_app`, `grant`, `oidc`, `postgres`, `proposals`,
  `snapshot`, `ui`, `valkey` and `workspaces`), and for anything under `tests/`, `examples/` or
  `benches/`, go straight to grep: an empty answer there is expected, not a stale index.
- Results under `tests/fixtures/` are test data.
- Read the server's answers as Meada's own levels say: `exact` is certain, `inferred` and `ambiguous` are
  name matches. Calls inside macros (`assert!`, `format!`, `vec!`), behind a feature and under
  `tests/` are in no graph: `context` lists them under `unread code:`, and `trace` does not cross them.

## Serving the tree under change

The installed binary is the last release you installed, not your change. When the change is to
what Meada reads (a pack, a kind, resolution), check its answers with the binary built from the
worktree:

1. Build it in the worktree: `cargo build --locked` (on a machine with little memory, through
   `bounded` when it is on `PATH`, alone). Or take the one CI kept for the pushed head (`diff.yml`
   keeps it 7 days after a green product run), named with the full SHA:
   `gh run download --name meada-debug-<full sha> -D target/debug && chmod +x target/debug/meada`.
2. Register it beside the installed server for this project only:
   `claude mcp add --scope local meada-tree -- "$PWD/target/debug/meada" mcp`, then reconnect
   with `/mcp`. Its tools are `mcp__meada-tree__search`, `context` and `trace`.
3. Ask the same question to `meada` and `meada-tree`: the difference is your change. The CLI
   answers too without a server: `target/debug/meada trace --changes uncommitted` lists what
   the working-tree diff reaches, and `target/debug/meada export` prints the whole graph.
4. Remove it when done: `claude mcp remove --scope local meada-tree`.

## Public repositories

[dogfood.md](dogfood.md) lists the public repositories each pack is measured on, how to clone
them safely and how to index them within the machine's memory.
