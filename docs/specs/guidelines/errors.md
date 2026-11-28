# Errors

An error says what went wrong, in the words of the code that failed, to a caller that has to decide what to do.
komrade writes errors with two crates: `thiserror` for the types, and `exn` for carrying one error over the one that caused it.

This document gives the rules, and then explains how they fit `exn`.

## The rules

1. **A value object has its own error.**
   `BranchName` has `BranchNameError`, and `Repository` has `RepositoryError`.
   The error is named after the type, and holds only what can be wrong with that value.
2. **A module has its own errors at its boundary.**
   What a module offers to others fails with an error that the module defines, in its own words.
3. **An error does not wrap another error.**
   An error type holds no other error as a field.
   What caused it travels next to it, in `exn`.
   This is the rule to prefer, and [one case](#when-an-error-may-hold-another) departs from it.
4. **A caller decides on the error it was given, and on nothing below it.**
   Every case a caller acts on is a variant of the error it gets.
5. **`or_raise` joins two errors, and `#[from]` never does.**

The sections below take them one by one.

## A value object has its own error

A value object is a type that only holds valid values.
Its constructor checks, and says what is wrong when the check fails.

```rust
pub struct BranchName(String);

#[derive(Debug, thiserror::Error)]
pub enum BranchNameError {
    #[error("a branch name is not empty")]
    Empty,
    #[error("a branch name has no space: `{name}`")]
    HasSpace { name: String },
}

impl BranchName {
    pub fn new(name: &str) -> Result<Self, BranchNameError> { … }
}
```

- **The error is named after its type**: `SomeValueObject` has `SomeValueObjectError`, in the same module.
- **Every way to make the value returns that error**: the constructor, `TryFrom`, `FromStr` and its `serde` form.
- **A variant says what is wrong with the value**, and not where the value came from.
- **A type that checks nothing has no error type.**
- **It is a plain `Result`.**
  A constructor returns `Result<Self, SelfError>`, and not an `exn::Result`.
  Nothing caused the failure but the value, so there is nothing to carry, and `TryFrom` and `FromStr` need the plain type.

## A module has its own errors at its boundary

A module is a crate, or a part of one that others call.

- **An operation has its error.**
  It is named after what failed: `StartSessionError`, `FeedError`, `MarkStoreError`.
  This is the naming of `AGENTS.md`: `<Domain>Error`, or `<Action><Domain>Error` for one operation.
- **A variant is a case the caller does something about.**
  It tries again, it asks me to sign in, it shows that a worktree is gone.
  What went wrong beyond that is the cause, and the cause is not a variant.
- **Operations that fail in different ways have an error each.**
  Operations that fail in the same ways share one.
  No caller writes an arm for a variant that cannot come from what it called.
- **A contract holds its errors.**
  A trait that an adapter implements comes with the errors of each thing it is asked, in the crate of the trait.
  An adapter returns those, and none of its own.
- **An error speaks the words of its module.**
  It does not name the tool, the library or the mechanism behind a failure.
  A forge that cannot be asked is `Unreachable`, and not an `IoError` or a `GhError`.
- **No error type is `#[non_exhaustive]`.**
  A new variant is a new decision for every caller, and the compiler should say so.
- **A field has a name.**
  A variant is `NotFound { repository }`, and not `NotFound(Repository)`.

## An error does not wrap another error

An error type holds no field whose type is an error: no `#[from]`, no `#[source]`, and no `source()` of its own.

```rust
// Not this:
#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    #[error("git failed")]
    Git(#[from] GitError),
}

// This:
#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    #[error("the worktree of the checkout is gone")]
    WorktreeGone,
    #[error("the diff of the checkout could not be read")]
    Unreadable,
}
```

The first form makes `GitError` part of what every caller of the module sees and matches on.
A change inside git's crate then changes this module's interface.
The second form says what the failure means here, and leaves the cause to `exn`.

### How `exn` carries the cause

`exn` keeps the cause outside the error types.
An `Exn<E>` is one error of type `E` on top of a tree of frames.
Each frame holds an error, of any type, and the place in the code where it was raised.

```rust
use exn::{Result, ResultExt};

fn diff(&self, checkout: &Checkout) -> Result<Diff, ContentError> {
    let base = self.git.merge_base(&checkout.branch, &checkout.base)
        .or_raise(|| ContentError::Unreadable)?;
    …
}
```

`exn::Result<T, E>` is `Result<T, Exn<E>>`.
`or_raise` takes the error that came back, makes it a child frame, and puts the new error on top.
`ContentError::Unreadable` holds nothing, and the `GitError` is still there, one frame below, with its own cause below it.

So the rule and the tool say the same thing.
`exn`'s own documentation puts it this way: errors "notably don't need to chain source error", because the tree is kept for them.
With `exn`, not wrapping is the ordinary way to write an error, and not an extra discipline.

Printing an `Exn` with `{:?}` prints the tree, one line per frame, with where each was raised:

```text
the diff of the checkout could not be read, at komrade_review_git/src/diff.rs:41:14
|
|-> no merge base between `feature/x` and `main`, at komrade-git/src/gitoxide.rs:212:9
```

### Why `#[from]` and `#[source]` are out

They wrap, and they also work against `exn`.
When an error is raised, `exn` walks the `source()` of that error and turns every source into a frame that holds only its text.
A wrapped source is then in the report twice, once as a field and once as text, and its type is gone where `exn` could have kept it.
An error that holds nothing has no `source()`, and `or_raise` keeps the real cause, with its type and its place.

Take a store that wraps what its database said:

```rust
#[derive(Debug, thiserror::Error)]
pub enum MarkStoreError {
    #[error("the marks could not be loaded: {0}")]
    Unloadable(#[source] DatabaseError),
}

let marks = store.load()                       // Result<_, MarkStoreError>
    .or_raise(|| ReviewError::MarksMissing)?;
```

`or_raise` builds the tree from the `MarkStoreError`, finds its `source()`, and writes it down as text:

```text
review has no marks, at komrade_review_server/src/task.rs:88:10
|
|-> the marks could not be loaded: database is locked, at komrade_review_server/src/task.rs:88:10
    |
    |-> "database is locked", at komrade_review_server/src/task.rs:88:10
```

Three things went wrong.
The cause is there twice, once in the message of its parent and once as a frame.
Its frame is a string: the `DatabaseError` is gone from the tree, so nothing can ask what kind of failure it was.
And every frame names the same line, the one of the `or_raise`, because that is where `exn` first saw any of them: where the database failed is lost.

Write it without the wrapping, and raise where the failure happens:

```rust
#[derive(Debug, thiserror::Error)]
pub enum MarkStoreError {
    #[error("the marks could not be loaded")]
    Unloadable,
}

// in the store
let rows = self.database.query(…)
    .or_raise(|| MarkStoreError::Unloadable)?;   // exn::Result<_, MarkStoreError>

// in its caller
let marks = store.load()
    .or_raise(|| ReviewError::MarksMissing)?;
```

```text
review has no marks, at komrade_review_server/src/task.rs:88:10
|
|-> the marks could not be loaded, at komrade_workspace_sqlite/src/marks.rs:52:14
    |
    |-> database is locked, at komrade_workspace_sqlite/src/marks.rs:52:14
```

Each error is there once, the database's error is a frame with its own type, and each line says where that error was raised.

### When an error may hold another

The rule is a preference, and one case departs from it.

A value object made of parts may say which part failed, and keep the error of that part:

```rust
#[derive(Debug, thiserror::Error)]
pub enum ChangeIdError {
    #[error("the repository of a change: {error}")]
    Repository { error: RepositoryError },
    #[error("the branch of a change: {error}")]
    Branch { error: BranchNameError },
}
```

A value object's constructor returns a plain `Result`, so there is no `Exn` to carry the part's error, and the caller wants to know which part was wrong.
The field is named `error`, it holds an error of this workspace, and the message writes it once.
Nothing else holds an error.

## A caller decides on the error it was given

An `Exn<E>` derefs to its `E`, so a caller matches on the top error:

```rust
match review.content(&change).await {
    Ok(content) => …,
    Err(err) => match &*err {
        ContentError::WorktreeGone => …,
        ContentError::Unreadable => …,
    },
}
```

- **The frames below are for the report**, and for me when I read a log.
  No code looks into a child frame to decide what to do.
- **A cause that a caller must tell apart becomes a variant.**
  If "the worktree is gone" and "git could not read the repository" lead to different actions, they are two variants of the error on top, and whoever raises picks the right one.
- **Text that a person must see is a field.**
  What a forge answered when it refused goes into `Refused { reason }`, because it is shown in the app, where no tree arrives.

## Where an `Exn` stops

An `Exn` travels inside one process, up to whoever reports it.

| The error reaches | What happens |
|---|---|
| A binary's `main`, or a task that logs | The whole tree is printed or logged. |
| A state machine, as an input | The edge logs the tree and hands the state machine the error on top, as a value. `FeedFailed` carries a `FeedError`, and not an `Exn`. |
| The control plane | The feature's `server` crate maps the error on top to the error of the [operation](../architecture/control-plane.md#operations), which is a type of the `api` crate. The tree is logged in the daemon, and does not travel. |

`exn` needs no runtime, no file and no clock, so a sans-IO crate may use it.
Most of a sans-IO crate returns plain `Result`s, because a state machine that is handed a wrong input says so in its outputs, and causes nothing to raise over.

## Messages

- **A message is one line about its own error.**
  It does not say "caused by", and it does not repeat the message of what is below it: the tree shows that.
- **A message names the value it is about**, in backticks when it is a name.
- **A `reason` is written once**, at the end.

## What komrade's code does today

The older crates were written before these rules.
They use `or_raise` in most places, and about twenty of their variants still hold another error with `#[from]` or `#[source]`, most of them a `std::io::Error` or a parse error of `toml`.
Several name the mechanism: `IoError`, `ParseError`.
They are not changed for the sake of this document.
New crates follow it from the start, and a crate that is touched for another reason may be brought along.

## Compared with gaslightmq

gaslightmq has its own rules for errors, which its `xtask` checks.
It does not use `exn`, and that explains where the two differ.

| gaslightmq's check | It says | In komrade |
|---|---|---|
| `error-conversions` | No `From` makes an error from an error of a library or of the system. | The same, and wider: no `#[from]` at all. |
| `dyn-errors` | No code names `dyn Error`. | The same. `exn` holds `dyn Error` inside its frames, and komrade's code names none. |
| `exhaustive-errors` | No error type is `#[non_exhaustive]`. | The same. |
| `error-fields` | Every field of an error has a name, and a field `error` holds an error of the workspace. | The same, for the one case where an error is held. |
| `wrapped-errors` | An error held by another is in a field named `error`, and `source()` returns nothing. | Stricter: an error is not held at all, except by a value object made of parts. `source()` returns nothing here too. |
| `error-messages` | A message writes the error or the reason it holds, once, because nothing prints a chain. | The other way round for causes: a message never writes its cause, because `exn` prints the tree. A `reason` is written once, as there. |

gaslightmq keeps what a library said as text, in a field named `reason`, because it has no tree.
komrade keeps the library's error itself, as a frame, and uses `reason` only for text that a person must see in the app.

## What a check could enforce

No check of `xtask` reads errors today.
These rules can be decided by reading names, and are candidates:

| Check | Fails when |
|---|---|
| `error-conversions` | An error type has `#[from]`, or an `impl From` makes one from another error. |
| `wrapped-errors` | An error type has `#[source]`, a `source()` that returns something, or a field whose type ends in `Error` that is not named `error`. |
| `dyn-errors` | Code names `dyn Error`, `anyhow` or `Box<dyn Error>`. |
| `exhaustive-errors` | An error type is `#[non_exhaustive]`. |
| `error-fields` | A variant of an error type has a field without a name. |
| `error-names` | A type that derives `thiserror::Error` does not end in `Error`. |

The rest needs a reviewer: whether a variant is a case its caller decides on, and whether a message speaks the words of its module.
