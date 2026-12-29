# The crates of the journal

In `crates/komrade_journal/`.
See [the journal](../../domains/journal.md).
`komrade_journal_files` and `komrade_journal_conformance` come with [step C3](../../plan.md#c3-kept).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_journal` | The [journal](../../domains/journal.md) as a state machine: what happened, with who did it and to what, the number that each entry gets, and the tail. In the target also the totals for each kind and hour, the last budget of each forge, what retention drops, and the store that it declares, `JournalStore`, with that store in memory behind its feature `memory`. | `komrade_kernel` |
| `komrade_journal_api` | What the journal says over the control plane: the feature `journal` and its tail as live state. Whatever a client does not know in an entry reads as `Unknown`. The words of an entry are here as a stated exception to "the app shares types, not logic", because the CLI and HQ must say the same of it: `words` writes who did it and what happened as one line. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_journal_server` | The journal of a daemon: whoever hosts it records what happened, and the feature is mounted from it. This crate does IO. | `komrade_journal`, `komrade_journal_api`, `komrade_control_server`, `komrade_control_api` |
| `komrade_journal_client` | Read the tail and follow it, for HQ and the CLI. This crate does IO. | `komrade_journal_api`, `komrade_control_client` |
| `komrade_journal_files` | `JournalStore` over files: one append-only file of JSON lines for each day and class, in the state directory. This crate does IO. | `komrade_journal` |
| `komrade_journal_conformance` | What every store of the journal does, as one check. This crate is test support. This crate does IO. | `komrade_journal` |
