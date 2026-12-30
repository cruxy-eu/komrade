# Sans-IO

What komrade decides lives in code that does no IO.
This document says how such code is written, and how the code around it is.
Which crates are sans-IO is in [the crate layout](../architecture/crates.md#the-groups), and what a machine checks of it is under [the check](#the-check).

## The rules

| Rule | In short |
|---|---|
| [A core is a state machine](#a-core-is-a-state-machine) | `handle(input, now) -> Vec<Output>`, and nothing else moves it. |
| [What a core needs is handed in](#what-a-core-needs-is-handed-in) | The time, an ID, a random number and a configuration are arguments. |
| [What a core wants is an output](#what-a-core-wants-is-an-output) | It returns what should happen, and does none of it. |
| [A timer is an output](#a-timer-is-an-output) | "Wake me then", and the edge comes back with an input. |
| [A contract declares, and runs nothing](#a-contract-declares-and-runs-nothing) | A trait with async methods and no body, with its errors. |
| [The edge is thin](#the-edge-is-thin) | One task owns a core, feeds it, and carries out what it returns. |
| [A test is a plain call](#a-test-is-a-plain-call) | No runtime, no clock, no file. |
| [What does IO sits behind a feature](#what-does-io-sits-behind-a-feature) | A view, and the contracts in memory. |

## What sans-IO means

Sans-IO code has no async code that runs, no socket, no file, no process, no thread, no system clock, no environment and no global randomness.
Given the same inputs in the same order, it returns the same outputs.

It is not code without effects: a core decides every effect.
It only never carries one out.

| Sans-IO | Not sans-IO |
|---|---|
| Deciding that a message is delivered now. | Typing it into a terminal. |
| Working out which worktrees a workspace needs. | Running git. |
| Saying that a forge is to be asked. | Asking it. |
| Holding a value that says a time, such as `sent_at`. | Asking the system what time it is. |
| Declaring `async fn load(&self)` in a trait. | Writing a body for it. |

## A core is a state machine

A feature's logic is one type with one way in.

```rust
impl Workspaces {
    pub fn handle(&mut self, input: Input, now: Instant) -> Vec<Output> { … }
    pub fn view(&self) -> &View { … }
}
```

- **`Input` is a closed enum of everything that can happen to the core.**
  An operation that arrived, an answer of a contract, an event of another feature, a moment that was reached.
- **`Output` is a closed enum of everything the core wants.**
  A call of a contract, a change to publish, an answer to an operation, an event to state.
- **Events are among the outputs.**
  A feature's events are one closed enum of its own, and `handle` returns them like everything else.
  See [events](../architecture/events.md).
- **Nothing else changes the state.**
  No method besides `handle` mutates, so every change has one order, and a test replays it.
- **A core of the daemon has one owner, the `_server` of its feature.**
  No other crate that ships names it.
  The [`core-owner` check](checks.md) holds both, for the domain crates.
- **A value object only holds valid values.**
  A name, an address and an ID are checked where they are made, each with [its own error](errors.md#a-value-object-owns-its-error).

A part that needs no state is a plain function: a parser, a layout, the choice of a machine.
It is sans-IO for the same reasons, and needs no `handle`.

## What a core needs is handed in

A core asks the system for nothing.

| It needs | It gets |
|---|---|
| The time | `now`, an argument of `handle`. |
| An ID | An input that carries one, or a counter in its own state. |
| A random number | A value in the input that needs it. |
| A setting | A configuration, handed in when the core is built. |
| What a file, a forge or tmux says | An input, with what was read. |

So a timeout, an interval and a count are properties of a configuration, with a name and a default, and never a constant in the core.

## What a core wants is an output

A core that needs something done says so, and goes on.

```rust
// The core, on Input::Start { workspace, .. }
vec![Output::Checkout { workspace, repository, branch }]

// Later, the edge comes back with what happened.
Input::CheckedOut { workspace, repository }
Input::CheckoutFailed { workspace, error }
```

- **A core never waits.**
  It returns at once, and holds in its state that something is on its way.
- **Slow work is two inputs apart.**
  A fetch, a clone and a question to a forge take a moment.
  The edge does them elsewhere, and the core hears the result as an input.
- **A failure is an input too**, with the error of the contract, which is [plain data](errors.md).
- **What is published is a state.**
  An output for a live stream says what something is now, so applying it twice changes nothing.
- **An input that arrives twice changes nothing.**
  Whatever states something states the whole of it, with its moment, and the core keeps the newest.

## A timer is an output

A core that wants to act later returns the moment.

```rust
Output::WakeAt(next_schedule)
// and when the moment is reached:
Input::Woke
```

The edge sleeps, and the core does not know how.
A test hands in `Input::Woke` with any `now` it likes, so a schedule of a week is tested in a microsecond.

## A contract declares, and runs nothing

What a core needs from outside is a trait of its own.

```rust
pub trait Checkouts {
    async fn checkout(&self, request: Checkout) -> Result<CheckedOut, CheckoutError>;
}
```

- **The contract belongs to who needs it.**
  The core declares it, an adapter crate fills it, and the core never names the adapter.
- **A declaration is sans-IO.**
  An `async fn` with no body runs nothing, so a trait of a sans-IO crate may have one.
  A body for it is not, and lives in an adapter, or behind a [feature](#what-does-io-sits-behind-a-feature).
- **The core does not call its contract.**
  It returns an output that says what to ask, and the edge calls the contract.
  The trait is there so that the edge and every adapter agree on the words.
- **A contract holds its errors**, one for each thing its caller asks: see [errors](errors.md#a-contract-holds-its-errors).

## The edge is thin

The code that does IO is small, and decides nothing.

```rust
// In the `_server` crate of a feature: the one task that owns the core.
loop {
    let input = next(&mut operations, &mut answers, &mut events, &mut timer).await;
    for output in core.handle(input, clock.now()) {
        carry_out(output).await;
    }
}
```

- **One task owns a core.**
  It feeds the core one input at a time, so nothing locks.
- **The edge tells the time.**
  It is the only code that asks the system for it.
- **Carrying out an output never blocks the task.**
  What takes a moment runs on a task of its own, and its result comes back as an input.
- **An adapter translates, and holds no rule.**
  It turns a contract's request into a call of git, tmux or a forge, and what came back into the contract's words.
  A choice that someone could want to test is in the core.
- **A crate that does IO keeps its decisions in a sans-IO module.**
  Which requests an event leads to, where a clone is, what a hook answers: such code is declared in the crate's manifest as `sans_io_modules`, and is held to the same rule.

## A test is a plain call

```rust
let mut walkie_talkie = WalkieTalkie::new(config);
let outputs = walkie_talkie.handle(Input::Send(message), at("14:02"));
assert_eq!(outputs, vec![Output::Keep(..), Output::Deliver { .. }]);
```

- **No runtime, no temporary directory, no sleep.**
- **Inputs, outputs and errors derive `PartialEq` and `Debug`**, so a test compares them whole.
- **The time is a value of the test.**
- **An adapter is tested apart**, against what it reaches or a stand-in of it, and against the `_conformance` check of its contract.

## What does IO sits behind a feature

A sans-IO crate may hold code that does IO behind a cargo feature that is off by default.

| Feature | Holds | Why it is in the crate |
|---|---|---|
| `ui` | The view of a state, drawn with gpui or ratatui. | A feature of the app owns its view, and the state is tested with no window. |
| `memory` | The contracts of a core in memory. | An async method needs a body, and tests and `komrade-dev` need a store that keeps the contract. |

The crate declares such a feature in its manifest as `io_features`.
Whoever depends on the crate gets it sans-IO, and its tests build with the feature off.

## The check

`cargo xtask sans-io` holds all of this that a machine can read.
`just checks` runs it with the other checks, and CI runs it as a job of its own.

| It fails when sans-IO code | |
|---|---|
| Has an `async fn` with a body, an `async` block or an `.await` | A trait may declare an async method. |
| Names `Future` | Except as the return type of a method of a trait. |
| Names a package that is async or does IO | `tokio`, `axum`, `reqwest`, `gix`, `iroh`, `gpui`, `turso`, `getrandom` and the rest of its list. |
| Names the standard library's sockets, files, clock, process, threads, environment or randomness | `std::fs`, `std::net`, `SystemTime::now`, `std::env` and the like. |
| Depends on a crate that does IO | By its row in [the crate layout](../architecture/crates.md#the-groups). |
| Lets a feature that does IO be on by default | |

A crate is sans-IO unless its row says "This crate does IO".
The check reads every such crate whole, and the `sans_io_modules` of a crate that does IO.
It reads every crate of the workspace: a hyphenated crate, one of those that leave, does IO.

What it cannot see needs a reviewer:

- A method call that does IO, such as `path.exists()` or `instant.elapsed()`.
- A function of a package it does not know.
- Code that a macro writes.
- The order of a `HashMap`, which is random: a core that returns outputs in such an order is not the same twice.

## Where the rules come from

They are the rules of gaslightmq, whose pipeline and broker are state machines of this kind.
Review was komrade's first such core: [review is a state machine](../architecture/crates/review.md#review-is-a-state-machine) shows one whole.
