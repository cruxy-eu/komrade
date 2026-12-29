# The crates of Komrades

In `crates/komrade_komrades/`.
See [Komrades](../../domains/komrades.md).
None of them exists yet: they come with [phase E](../../plan.md#phase-e-komrades).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_komrades` | A [Komrade](../../domains/komrades.md) and its triggers as a state machine: mail to its name, a schedule, and filters on events. Given what arrived and the time, whether it wakes, with which brief, and what waits while it works. When its next schedule is due. It declares its store, `KomradeStore`, and states its [events](../events.md). It reads no memory of a Komrade and starts no session. Behind its feature `memory`, that store in memory. | `komrade_kernel` |
| `komrade_komrades_api` | What Komrades say over the control plane: the feature `komrades`, its operations (change the triggers, wake, pause, resume) and what each Komrade of a machine is doing as live state. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_komrades_server` | The one task that owns the Komrades that live on a machine: it keeps the home directory of each, waits for the next schedule, and mounts the feature. This crate does IO. | `komrade_komrades`, `komrade_komrades_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_komrades_client` | A typed facade over `komrade_control_client` for Komrades. This crate does IO. | `komrade_komrades_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_komrades_conformance` | What every store of Komrades does, as one check. This crate is test support. This crate does IO. | `komrade_komrades` |
