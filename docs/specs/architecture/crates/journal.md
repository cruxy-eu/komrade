# The crates of the journal

In `crates/komrade_journal/`.
See [the journal](../../domains/journal.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_journal` | The [journal](../../domains/journal.md) as a state machine: what happened, with who did it and to what, the number that each entry gets, the tail, when entries are saved, shown and let go, and what a reader is given of them. In the target also the totals for each kind and hour and the last budget of each forge. It declares its store, `JournalStore`, says which entries [retention](../../domains/journal.md#retention) lets go, and has that store in memory behind its feature `memory`. | `komrade_ddd`, `komrade_kernel` |
| `komrade_journal_api` | What the journal says over the control plane: the feature `journal`, its tail as live state, and the operation that reads the entries after one of them. Whatever a client does not know in an entry reads as `Unknown`. The words of an entry are here as a stated exception to "the app shares types, not logic", because the CLI and HQ must say the same of it: `words` writes who did it and what happened as one line. The list of HQ has shorter words of its own, because who and where are columns there. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel`, `komrade_text` |
| `komrade_journal_server` | The journal of a daemon: whoever hosts it records what happened, one task does what the state machine wants of its store, and the feature is mounted from it. It does not start when what is kept cannot be loaded. This crate does IO. | `komrade_journal`, `komrade_journal_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_journal_client` | Read the tail, follow it, and read the entries after one of them, for HQ and the CLI. Its sans-IO module `following` decides what is printed of a journal that is followed: each entry once and in its order, what has to be read before it, and what is said of entries that are missing or not kept. The CLI goes by it. HQ does not, because it shows the tail itself, and each stream begins with all of it. This crate does IO. | `komrade_journal_api`, `komrade_control_client`, `komrade_control_api`, `komrade_kernel` |
| `komrade_journal_conformance` | What every store of the journal does, as one check. This crate is test support. This crate does IO. | `komrade_journal`, `komrade_kernel` |
