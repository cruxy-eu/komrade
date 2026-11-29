# Coding guidelines

These documents say how komrade's code is written, where the [design](../README.md) leaves a choice.
They hold for the new crates, the ones with underscores in their names.
The crates that exist today were written before them and are not rewritten to fit.

| Document | What it covers |
|---|---|
| [Errors](errors.md) | Which error types there are, what each holds, and how `thiserror` and `exn` work together. |

The short rules for naming, tests and layout are in [`AGENTS.md`](../../../AGENTS.md), which links here for the rest.
The rules a machine can check are in [the crate layout](../architecture/crates.md#checks).
