# Errors

An error says what went wrong, in the words of the code that failed, to a caller that has to decide what to do.
komrade writes its errors as gaslightmq does: plain types, one message each, and no chain of causes.
`thiserror` derives the message of each type.
The `exn` crate is not used: what it carried, a tree of causes, is text in one field.

This document gives the rules, with examples from komrade's own domain.
`cargo xtask` holds the rules that a machine can decide: see [the checks](#the-checks).

## The rules

1. **A value object owns its error.**
2. **A variant is something its caller decides on**, and the rest is text.
3. **A contract holds its errors.**
4. **A crate turns the errors it meets into its own**, with what a library or the system said as text in a field `reason`.
5. **Every field of an error has a name.**
6. **No error type is `#[non_exhaustive]`.**
7. **Nothing names `dyn Error`.**
8. **An error says everything in one message**, and writes no `source()`.
9. **No `From` makes an error from a library's error.**

The sections below take them one by one.

## A value object owns its error

A value object is a type that only holds valid values.
Its constructor checks, and says what is wrong when the check fails.

```rust
pub struct WorkspaceName(String);

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceNameError {
    #[error("a workspace name is not empty")]
    Empty,
    #[error("a workspace name has no `/` or `@`: `{name}`")]
    Reserved { name: String },
    #[error("a workspace name is at most {max} characters: `{name}`")]
    TooLong { name: String, max: usize },
}

impl WorkspaceName {
    pub fn new(name: &str) -> Result<Self, WorkspaceNameError> { … }
}
```

- **The error is named after its type**: `WorkspaceName` has `WorkspaceNameError`, and `FactoryName` has `FactoryNameError`, in the same module.
- **Every way to make the value returns that error**: the constructor, `TryFrom`, `FromStr` and its `serde` form.
- **A variant says what is wrong with the value**, and not where the value came from.
  The path of a value in a file comes from whoever read the file: `factories.gmq.name: a factory name is not empty`.
- **A type made of parts says which part failed, and keeps the error of that part.**
  An address of a session is a session name, a factory name and a workspace name:

  ```rust
  #[derive(Debug, thiserror::Error)]
  pub enum AddressError {
      #[error("the session of `{text}`: {error}")]
      Session { text: String, error: SessionNameError },
      #[error("the workspace of `{text}`: {error}")]
      Workspace { text: String, error: WorkspaceNameError },
  }
  ```

  A whole that checks its members does the same.
- **A type that checks nothing has no error type.**
  Types may share their checks as private helpers.

## A variant is something its caller decides on

What a crate does can fail too: it sends a message, opens a clone or reaches a machine.
The crate has error types of its own for that.

- **A variant is a case for which the caller does something else.**
  It tries again, it tells me that an address is not known, it shows a machine as greyed.
  The rest of what went wrong is text in the message.
- **Operations that fail in different ways have an error each.**
  The Walkie Talkie sends and checks, and fails in other ways at each:

  ```rust
  #[derive(Debug, thiserror::Error)]
  pub enum SendError {
      #[error("no mailbox has the address `{address}`")]
      UnknownAddress { address: Address },
      #[error("`{actor}` cannot send as `{from}`")]
      NotYours { actor: Address, from: Address },
  }

  #[derive(Debug, thiserror::Error)]
  pub enum CheckError {
      #[error("`{actor}` cannot read the mailbox of `{address}`")]
      NotYours { actor: Address, address: Address },
  }
  ```

- **Operations that fail in the same ways share one.**
  No caller writes an arm for a variant that cannot come from what it called.
  An error that asks for such an arm is two errors.
- **A crate that only holds value objects has no error of this kind.**
- **A failure of the transport is not an error of the operation.**
  A client of the [control plane](../architecture/control-plane.md#operations) gets the operation's own error inside, and a `SendError` of the control client outside.

## A contract holds its errors

A crate that holds a contract holds the errors of that contract, one for each thing the caller asks.
Review's `Clones` is the model: a `fetch` fails with a `FetchError`, and a `read` with a `ReadError`.
Review does something else with each one, and never handles two of them in one place.

- **An implementation returns only the errors of its contract.**
  `GitClones` and `MemoryClones` both return a `FetchError`, whatever they read or write to fetch.
- **Those errors hold no error of what an implementation uses.**
  A clone on gitoxide says `Unreachable { reason }`, and no error of gitoxide.
- **A store is a contract too.**
  `KnownPullRequestsStore` fails with a `KnownPullRequestsStoreError`, and the archive on SQLite returns that, with what SQLite said as its reason.

## A crate turns the errors it meets into its own

A crate handles an error where it calls what failed: another crate, a library or the system.
It returns a variant of its own error, in the words of its own subject.

- **No variant, field or type names the tool, the library or the mechanism behind a failure.**
  A machine that does not answer is `MachineNotAnswering`, and the error is no `IrohError` or `IoError`.
  A forge that cannot be asked is `Unreachable`, and not a `GhError`.
- **What a library or the system said is text, in a field named `reason`.**

  ```rust
  #[derive(Debug, thiserror::Error)]
  pub enum PassOnError {
      #[error("`{machine}` does not answer: {reason}")]
      MachineNotAnswering { machine: MachineName, reason: String },
  }
  ```

- **A variant keeps the error of a crate of the workspace, in a field named `error`, in two cases.**
  The error is the error of a part: an `AddressError` keeps the `WorkspaceNameError` of its workspace.
  Or the caller reads it: the CLI's `MailError::Refused { error: SendError }` keeps what the hub answered, and `komrade mail send` reads from it that the address is not known.
  In every other case, what the other crate said is text in a `reason`.
- **No variant copies the variant below it.**
  A crate says what the failure below it means for its own caller, and no more.
  A workspace that cannot be made is `NotMade { reason }`, whichever of the clone, the worktree or the tmux session stood in the way, and what that one said is the reason.
- **No error is made up to fill a field.**
  A reconciler that finds a worktree on another branch has no error of git to show, so it does not build one.

```rust
// Not this:
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("git failed")]
    Git(#[from] gix::remote::fetch::Error),
}

// This:
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("`{url}` cannot be reached: {reason}")]
    Unreachable { url: String, reason: String },
    #[error("`{url}` has no ref `{name}`")]
    RefNotFound { url: String, name: String },
}
```

The first form makes gitoxide's error part of what every caller of the contract sees and matches on.
A change inside gitoxide then changes the contract.
The second form says what the failure means here, and keeps what gitoxide said as text.

## Every field of an error has a name

A variant is `MachineNotAnswering { machine, reason }`, and not `MachineNotAnswering(MachineName, String)`.
A field named `error` holds an error of a crate of the workspace, and nothing else: no error of a library or of the system, and no text.
A field named `reason` holds text.

## No error type is `#[non_exhaustive]`

A new variant is a new decision for every caller.
With the attribute, every `match` outside the crate ends in an arm for whatever comes, and that arm takes the new variant without anyone deciding.
Without it, a new variant breaks every `match` that decides on the error, and someone decides.
The same holds for a variant.

## Nothing names `dyn Error`

No signature, no field, no test and no example in a doc comment names `dyn Error`, `Box<dyn Error>` or `anyhow`.
A doc example returns one error type, by its name.
A binary's `main` returns the error of what it runs, and prints its message.

## An error says everything in one message

A log line, the control plane, the CLI and HQ show one line, and not a chain of causes.

- **A variant that holds another error names its own value first, and then writes that error, once.**
  `` the workspace of `claude@komrade/`: a workspace name is not empty ``.
- **A variant that holds a `reason` writes it the same way, once, at the end.**
  `` `minipc` does not answer: connection timed out ``.
- **A message names the value it is about**, in backticks when it is a name.
- **The variant keeps the other error in its field `error`**, for code that wants to look at it.
- **No error type writes `source()`.**
  A reporter that walks the chain would print the cause twice.
  `thiserror` writes no `source()` when no field is marked `#[source]` and no field is named `source`, and no field is.

## No `From` makes an error from a library's error

A `From` hides the place where a crate meets an error, and that place is where the crate says what the error means.
So an error is made by a `map_err` at the call, in the words of the crate:

```rust
let refs = remote.fetch(&names).map_err(|e| FetchError::Unreachable {
    url: url.to_string(),
    reason: e.to_string(),
})?;
```

- **No `#[from]`, and no `impl From` from an error of a library or of the system.**
- **A `From` between two errors of the workspace is allowed**, where one is the error of a part of the other.
  It is rare, and a `map_err` that names the part is clearer.

## Where an error stops

| The error reaches | What happens |
|---|---|
| A binary's `main`, or a task that logs | Its message is printed or logged, as one line. |
| A state machine, as an input | The edge hands the state machine the error, as a value. `FetchFailed` carries a `FetchError`. |
| The control plane | The feature's `server` crate maps the error to the error of the [operation](../architecture/control-plane.md#operations), which is a type of the `api` crate. |
| Another machine | It travels as the error of the operation, in the form of its `api` type, and nothing else of it. |

A sans-IO crate returns plain `Result`s.
A state machine that is handed a wrong input says so in its outputs.

## What changes from the rules before

komrade wrote its errors with `exn` until these rules, and carried each cause as a frame of a tree.
These rules keep what that gave a reader in one line, and give up the tree: where a cause was raised is no longer kept.

| Before | Now |
|---|---|
| A value object has its own error. | The same. |
| A module has its own errors at its boundary. | The same, as "a crate turns the errors it meets into its own". |
| An error does not wrap another error, and `exn` carries the cause. | What the cause said is text in `reason`, and an error of the workspace is held in `error` when it is a part's or the caller reads it. |
| `or_raise` joins two errors. | A `map_err` at the call makes the crate's own error. |
| A message never writes its cause, because `exn` prints the tree. | A message writes its `reason` or its `error`, once. |

- **The crates that use `exn` today drop it when [the plan](../plan.md) rewrites them.**
  They are a list in `cargo xtask`, and the list only shrinks: a crate leaves it when it is rewritten, and none is added.
  Today they are `komrade`, `komrade-agent`, `komrade-daemon`, `komrade-factory`, `komrade_git`, `komrade_github`, `komrade_machine`, `komrade-net`, `komrade-orchestrator`, `komrade_pty`, `komrade_session`, `komrade_tmux`, `komrade_control_client`, `komrade_control_server`, `komrade_events`, `komrade_hq`, `komrade_review`, `komrade_review_client`, `komrade_review_git`, `komrade_review_github`, `komrade_review_memory`, `komrade_review_server`, `komrade_sessions_client`, `komrade_sessions_server` and `komrade_workspace_sqlite`.
- **A few older crates break the rules without `exn`.**
  They are a second list, which only shrinks too: `komrade-api-client`, `komrade-counter`, `komrade-issue`, `komrade-session-picker` and `komrade-store-sqlite`, which the plan removes, and `komrade-dev` and `komrade-menubar`, which the plan rewrites.
- **New crates follow these rules from the start.**
  A crate that is touched for another reason may be brought along, and then leaves the list.

## The checks

The checks of `cargo xtask` read the names in the code, and not what the code does.
They came with step A1 of [the plan](../plan.md), after gaslightmq's.

| Check | Fails when |
|---|---|
| `wrapped-errors` | An error type holds another error in a field that is not named `error`, its `source()` returns something other than `None`, or it makes another error its source. |
| `dyn-errors` | Code, a test, a benchmark, an example or an example in a doc comment names `dyn Error`. |
| `exhaustive-errors` | An error type, or a variant of one, is `#[non_exhaustive]`. |
| `error-fields` | An error type has a field without a name, or its field `error` holds something else than an error of a crate of the workspace: an error of a library or of the system, or text. |
| `error-messages` | The message that an error type derives leaves out its `error` or its `reason`, or writes it more than once. |
| `error-conversions` | A `From` makes an error type from an error of a library or of the system. |

A crate on either list is let off these checks until it is rewritten.
`wrapped-errors` holds the lists: a crate that depends on `exn` and is not on the first fails, and so does a name on either that is no crate, a crate on the first that no longer builds with `exn`, and a crate on the second that breaks none of the rules.
The rest needs a reviewer: whether a variant is a case its caller decides on, and whether a message speaks the words of its crate.
