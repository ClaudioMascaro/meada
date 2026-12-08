# Decisions

An ambiguous link (several providers serve the route) or a dynamic URL (the call builds its URL
at run time) stays an open item. The MCP `search` tool, with the kind `ambiguous` or
`unresolved`, lists these items with how many candidates each has, not the candidates;
`meada decide --list` lists the items with their candidates. You resolve them in human mode, or
a model does if you ask.

- `meada decide` shows each open item of the repository, with numbered candidates; you pick a
  number, or `s` to skip. At the end it writes the picks to `meada.decisions.toml`, at the
  root. Nothing picked, nothing written.
- `--item <id>` works on that item only (the id `meada decide --list` or the `search` tool
  prints), even one already decided, to redo its decision; `--dry-run` prints the file that
  would be written and writes nothing; `--list` prints the open items plus the stale
  decisions and asks nothing; `--prune` removes the stale decisions (it does not combine with
  the previous three).
- `--decider` swaps the person for a model (see below); `--show-request` (only with
  `--decider`) prints every request that would be sent and sends none; `--min-p <p>` (only with
  `--decider`, from 0 to 1) is the least probability for the model to write a decision.

The `meada decide --list` overview shows the `kind = "..."` that the TOML takes and up to five
candidates. For a dynamic URL, paths with the fewest characters left uncovered by its literal
fragments come first. When the call has no literal fragment, the overview shows only the count.
`meada decide --list --item <id>` prints the full list with the same numbering as the prompt. An
item with no candidates gives the reason, for example a method with no route or a path that needs a
provider's `[serve] prefix`.

The optional `open_items` array in the export holds `call`, `kind`, the full sorted list of
`candidates` to use as `target`, and `limit` when extraction hit a limit.

`meada.decisions.toml` is a file versioned in git, like a lockfile: its diff is what you
review. Each `[[decision]]` holds the call (`call`), the chosen provider (`target`), who decided
(`by`: `human` or the model id) and, for a model, the probability (`p`). Indexing only reads
the file back: the decision adds its mark to the chosen link, and the reason says who decided. When
the code changes and a decision no longer fits (the call is gone, the item is no longer open,
the provider is gone or is no longer a candidate), `meada status` reports it as stale, under
its repository, and `meada decide --prune` removes decisions with `call-gone`, `item-not-open`, `target-gone` or `not-candidate`. The command keeps decisions waiting for a missing peer or with the cause `wrong-kind`,
`unknown-repository` or `no-candidates`. These causes give the kind to use, say that the identity
needs the form `meada status` prints, or say that the item has no targets to choose. `meada status` evaluates the decisions only when
every repository of the workspace is indexed at this version and each one's index opens and
refreshes; otherwise one line in their place says they were not evaluated and why.
The target must be one of the item's candidates, the ones `meada decide` lists, for a dynamic
URL too: a target its repository serves but the call cannot reach (another method, or a path the
known parts of the URL do not fit) is stale, and the item stays open.

In a local checkout, `meada.decisions.toml` may be a symbolic link: indexing, `meada status`,
`meada export`, the MCP server and the modes of `meada decide` that write nothing (`--list`,
`--dry-run`, `--show-request`) read the file through it. The modes that can write (interactive,
`--item`, `--decider` and `--prune`) refuse the link, a dangling one too, before they ask or send
anything, and exit with an error writing nothing, whether or not they had something to write:
Meada writes this file in the repository root only, never at a link's target.

### What each choice is worth

The levels, from firmest to weakest, are `exact`, `declared`, `decided`, `inferred`, `suggested`
and `ambiguous`.

- A person's choice leaves the link at `decided`, or at a firmer level (`exact` or `declared`)
  when what Meada had already read of it supports that. The other candidates of the call leave
  `links` and stay in the export, in `excluded_links`, and `meada status` counts them in a line of
  its own.
- A model's choice leaves the link at `suggested` and takes nothing out: the other candidates stay
  `ambiguous`, and the item stays open for a person. `meada decide` and `open_items` still show it,
  and `meada decide --decider` does not send it again, unless `--item` names it.

A provisioning decision is about `provisions`, not `links`: a person's drops the other names
without recording them, and a model's drops nothing.

### Model decider

`meada decide --decider` is the only path from Meada to a language model, and it runs only when you
ask. Four environment variables configure it (nothing comes from a file):

| Variable | Role | Default |
| --- | --- | --- |
| `MEADA_DECIDER_PROTOCOL` | `decisions` or `chat` | `decisions` |
| `MEADA_DECIDER_URL` | base URL | `https://openrouter.ai` (`decisions`); required with `chat` |
| `MEADA_DECIDER_KEY` | API key, sent only in the `Authorization` header | required with `decisions`; optional with `chat` |
| `MEADA_DECIDER_MODEL` | model | `typesafe/jev-1.14` (`decisions`); required with `chat` |

- **`decisions`** (the default) uses OpenRouter's decisions API, with Jev: a single request
  carries every item, and the response gives the probability of each candidate. The request
  asks for zero data retention (`zdr: true`, `data_collection: deny`); if OpenRouter refuses
  that preference, the request fails and nothing is written.
- **`chat`** talks to any endpoint compatible with OpenAI's chat API
  (`<URL>/chat/completions`), a local model included, for example through Ollama:
  `MEADA_DECIDER_PROTOCOL=chat MEADA_DECIDER_URL=http://localhost:11434/v1
  MEADA_DECIDER_MODEL=<model> meada decide --decider`. One request per item. The probability is
  the one the model reports about itself, not a calibrated measure.

Any gateway that speaks either protocol works: just change the URL. HTTPS anywhere; HTTP only
to `localhost` or a loopback address.

In server mode, decisions are made in a pipeline, not by the server: see [Decide in a pipeline](server.md#decide-in-a-pipeline).

What leaves the machine, per item: the call, the function that contains it (read from disk) and
the list of candidates (repository, method and path), plus the id of the repository that makes
the call. No provider code, no other file. `--show-request` shows all of it first, with the key
replaced by `<hidden>`. Each answer is validated per item; an invalid one, or a request that
failed, is reported without writing that item, and the command exits with an error.

The decider saves each accepted answer before it sends the next request. After an interruption,
rerun the command with the same files to send the items that no saved decision answers.

Fixed constants:

- `--min-p` defaults to 0.5: below it the proposal is printed as a suggestion and not written.
  It changes only through a PR with data.
- At most 50 candidates per item: with more, the item is skipped in decider mode (human mode
  still offers it).
- 120 seconds per request, from connection to last byte, with no retry.
- With the `decisions` protocol, the probabilities of an answer must sum to 1 within a
  tolerance of 0.01.

## Selecting and following an HTTP handler

**Fresh pick.** Run `meada decide --item '<id>'` in the consumer checkout. When two handlers serve the same route, inspect the path and evidence beside each number. Entering `2` saves the second offer in `meada.decisions.toml`. The `target` identifies the repository and contract. The `site` identifies the handler. Both model protocols use the same numbering.

**Move.** When the selected handler has disappeared, `m 2` offers to record the second candidate as the destination for choices of this contract in this consumer. Check the old site, destination and repository before typing `yes`. The `[[move]]` table preserves the author and probability of applicable choices. A conflicting deployment redirect reopens the choice. When distinguishable calls change position, the picker presents the old and new IDs for confirmation together.

**Inspection.** Before committing, run `meada decide --list --changes uncommitted` in the modified checkout. Before pushing, use `meada decide --list --changes BASE..HEAD` with the head checked out and a clean tree. Run `meada decide --list --item '<saved-id>'` in the reported consumer checkout to see the saved decision. Inspection preserves the file. Review compares workspace membership on both sides of the diff. If a manifest identifies a consumer whose decisions file is unreadable, the output names the checkout where inspection is inconclusive.

## Selecting a documented contract

When the available provider is an OpenAPI operation, the picker shows “documented HTTP contract”, its file and operation. Selecting it writes, for example, `document = "example.com/api::openapi.yaml::POST /orders"`. The link terminates at the documented operation. A handler discovered later leaves the choice documentary. If the operation or its association with the call disappears, the item reopens for review. Human picks and both model protocols use the same offers.
