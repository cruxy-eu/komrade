# The crates of orchestration

In `crates/komrade_orchestration/`.
See [orchestration](../../domains/orchestration.md).
They come with [phase D](../../plan.md#phase-d-orchestration), and only `komrade_orchestration` exists yet.

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_orchestration` | Today a mission with its tasks, as an aggregate root: what depends on what, what is ready, who may change it, giving a task up and opening it again, handing one to a worker and stopping that. With [step D1](../../plan.md#d1-the-core), [missions, tasks, dispatches and gates](../../domains/orchestration.md) as a state machine: a task and what it depends on, which tasks are ready, a dispatch as one attempt with its outcome, the count of failed attempts and the breaker, a gate and its resolution, and the board of a factory as a view. It takes as inputs that a session stopped, that a worker reported, and what review decided about a change, and says what that makes of a task. The brief of a worker, as text built from a task. It declares its store, `MissionStore`, and states its [events](../events.md). A task is its own, and may carry the issue of a tracker it is linked to: it declares the contract `Tracker`, which an adapter of a tracker fills. It names no session runtime, no review and no tracker. Behind its feature `memory`, that store in memory. | `komrade_ddd`, `komrade_kernel`, `komrade_text` |
| `komrade_orchestration_api` | What orchestration says over the control plane: the feature `orchestration`, the operations of a coordinator and of a worker, and the board of a factory as a subject. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_orchestration_server` | The one task that owns orchestration in a hub, over the store it is handed. It mounts the feature. This crate does IO. | `komrade_orchestration`, `komrade_orchestration_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_orchestration_client` | A typed facade over `komrade_control_client` for orchestration. This crate does IO. | `komrade_orchestration_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_orchestration_conformance` | What every store of missions does, as one check. This crate is test support. This crate does IO. | `komrade_orchestration` |
| `komrade_orchestration_linear` | Later. Linear as a [tracker](../../domains/orchestration.md#where-a-task-comes-from): it fills the contract `Tracker` of orchestration with the issues that concern a factory, and writes the state of a task back to its issue when asked to. It turns what Linear says into the words of orchestration. This crate does IO. | `komrade_orchestration`, `komrade_kernel` |
| `komrade_orchestration_github` | Later. GitHub Issues as a tracker, the same contract, through `komrade_github`. This crate does IO. | `komrade_orchestration`, `komrade_github`, `komrade_kernel` |
