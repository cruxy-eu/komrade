# Coding guidelines

These documents say how komrade's code is written, where the [design](../README.md) leaves a choice.
They hold for the crates written after them.
A crate written before them, a hyphenated one or one that [step A1b](../plan.md#a1b-crate-names) renamed, follows them from the step of the [plan](../plan.md) that rewrites it.

| Document | What it covers |
|---|---|
| [Sans-IO](sans-io.md) | How a core is written as a state machine, what is handed in, what is an output, how the edge around it is written, and what `cargo xtask sans-io` checks. |
| [Errors](errors.md) | Which error types there are, what each holds, and why an error is plain data: the rules of gaslightmq, without `exn`. |
| [Checks](checks.md) | What each check of `cargo xtask` fails on, and when CI runs its macOS job. |

The short rules for naming, tests and layout are in [`AGENTS.md`](../../../AGENTS.md), which links here for the rest.
