# Control plane

The control plane is the API between a daemon and the clients of its machine.
It is an HTTP API with a WebSocket for live updates.
The desktop app uses it, and nothing of the app reaches komrade any other way.

It copies the ideas of gaslightmq's control plane: operations as types with narrow errors, and a live stream that sends a snapshot and then states.
It differs in one thing: it is split into shared plumbing and one API per **feature**, because a daemon serves several things that have nothing to do with each other.
[What is left out](#what-is-left-out) lists the rest.

The control plane stays on one machine.
Daemons talk to each other over the [mesh](../domains/fleet.md#mesh), and never through it.

## Features

A feature is a named part that a daemon mounts on its control plane.
It brings its own operations, its own errors and its own live state.

| Feature | Serves | When |
|---|---|---|
| `review` | Pull requests, stacks, local changes, the inbox, marks, content and my reviews. See [review on the control plane](#review-on-the-control-plane). | First. |
| `sessions` | The fleet view: machines, projects, worktrees and sessions. See [sessions, later](#sessions-later). | Later. |

- **The plumbing is shared, and knows no feature.**
  `komrade_control_api`, `komrade_control_server` and `komrade_control_client` carry any feature the same way.
- **A feature is three crates of its own**: its `api` holds its operations and its live state as types, its `server` binds them to its logic, and its `client` is a typed facade.
- **A daemon serves the features it mounts.**
  A request to a feature that is not mounted is answered the same way for every feature: [`501`](#operations-over-http).

## Operations

Every operation is one request, and it gets one answer or one error.
An operation is a type, and it names its feature, its answer and its error:

```rust
pub trait Operation {
    /// The feature that serves it: `review`.
    const FEATURE: &'static str;
    /// What it is called in a request: `mark-read`.
    const NAME: &'static str;
    type Answer;
    type Error;
}
```

The sketch shows the shape of the interface, not its final names.

- **An error holds what can go wrong with its operation, and nothing else.**
  A client decides on each variant: it picks another pull request, or it tells me to sign in to a forge.
  The rest is text.
  Operations that fail in the same ways share an error, and an operation that cannot fail has an error without variants.
- **A failure of the transport is not an error of the operation.**
  A client gets `Result<Result<O::Answer, O::Error>, SendError>`: the outer one says whether the daemon answered at all.
- **One gesture is one operation.**
  Whatever I do with one key is one request, so it applies as a whole or not at all.
  Finishing a review sends the review and sets the reviewed mark, with one operation.
- **An operation names what the client saw.**
  Marking a pull request read names the head commit that was on the screen.
  A push that arrived in between leaves the pull request unread.
- **An answer says the revision it left**, when the operation changed the live state.
  A client that holds that revision or a later one has seen the change.

## Live stream

A feature has one live state, and it sends it to every client that follows.

| Message | Carries |
|---|---|
| **Snapshot** | The whole state, with its revision and the [run](#revisions). It is the first message, and comes once. |
| **Change** | What one thing is now, with the revision that the change left. |
| **Resync** | The whole state again, with its revision and the run. It comes when the client fell behind. |

- **The snapshot comes first.**
  The server starts to follow the feature before it takes the snapshot, so no change falls between the two.
- **A message is a state, not a difference.**
  A change says what a repository's part of the inbox is now.
  A change can repeat what the client holds already, and applying it again changes nothing.
- **The later revision is the newer state.**
  A client drops a change whose revision is not later than the one it holds.
- **A client that falls behind gets a resync.**
  The server keeps a backlog of changes for every client, as large as `control.backlog` says: 256 until someone sets it.
  A client that falls further behind would miss changes, so the server drops its backlog, sends it a `resync` and goes on from there.
  The client replaces the state it held, and keeps what is its own: the selection stays.
- **A message that names another run is another daemon.**
  The daemon started again, and its revisions start again.
  The client drops what it held.
- **A stream does not reconnect.**
  The client opens a new one, and it starts with a snapshot.
- **The stream goes one way.**
  A client sends nothing on it: what it wants, it asks with an operation.

## Revisions

A revision is a number that says which state of a feature someone saw.
A feature has one counter, and every change of its live state takes the next number.

A **run** is one life of a daemon, with a random ID.
A revision means something in the run that gave it, so the snapshot names the run, and a client compares revisions of one run alone.

Nothing expects a revision yet: no operation says "only when the state is still at revision 41".
The operations of review name what they are about, such as a commit, and need no such guard.

## Followers

A follower is a client that has the live stream of a feature open.
The control server counts them, and tells the feature whenever the count changes.

Review uses the count as its signal to work: its [feed](../domains/pull-requests.md#the-feed) polls while there is a follower, and review fetches content ahead only then.
The sessions feature can use it the same way.

- **The server pings every follower, and a follower answers.**
  A ping and its answer are the ping and the pong of the WebSocket.
  The server ends the stream of a client that went silent, and that client no longer counts.
- **A client that stops reading is gone**, because it answers no ping.

## Over the network

`komrade_control_server` serves the control plane, and `komrade_control_client` speaks to it.
Every body and every frame is JSON, and it is the `serde` form of a type of an `api` crate.

The control plane is served on the daemon's Unix socket alone, `daemon.sock` in komrade's runtime directory.
Only the user who owns the daemon can connect to it.
The daemon's TCP listener has no authentication, and review will act on a forge as me, so no feature is mounted there.

| What | Where |
|---|---|
| An operation of a feature | `POST /api/<feature>/operations` |
| The live stream of a feature | `GET /api/<feature>/stream`, which upgrades to a WebSocket |

Today's routes of `komrade-api-server` stay next to them, on both listeners, exactly as they are.
The session picker, the CLI and the menu bar item go on using them.

### Operations over HTTP

A request is one `POST /api/<feature>/operations`.
Its body is one object: the operation by its name, with its keys next to it.

```json
{ "operation": "mark-read", "repository": "github.com/cruxy-eu/komrade", "number": 104, "commit": "9f86d081" }
```

The status of the response says what its body is.

| Status | The body is |
|---|---|
| `200 OK` | The answer of the operation, in the form of its `Answer`. An answer of `()` is `null`. |
| `422 Unprocessable Content` | The error of the operation, in the form of its `Error`. Its `error` key names the variant. |
| `400 Bad Request` | A `RequestError::Unreadable`: the body is too large, or it is no operation that the feature knows the shape of. |
| `501 Not Implemented` | A `RequestError::NotServed`: the daemon does not mount the feature, or the feature does not serve the operation. |

A client knows which operation it sent, so it reads `200` with the type of the answer and `422` with the type of the error.
A `RequestError` is the same for every feature and every operation.
An answer takes as long as its operation: asking for content waits until the content is there.

### The live stream over a WebSocket

A client opens the stream with `GET /api/<feature>/stream`.
Every frame is a text frame, from the server to the client, and holds one message.

```json
{ "message": "snapshot", "run": "9f86d081884c7d65", "revision": 41, "state": { } }
{ "message": "change", "revision": 42, "change": { "change": "repository-changed" } }
{ "message": "resync", "run": "9f86d081884c7d65", "revision": 57, "state": { } }
```

- **The server ends the stream with a close frame.**
  It closes with `1001 Going Away` when the daemon stops, and with `1011 Internal Error` when the feature cannot give a snapshot.
- **A client can end the stream with a close frame.**
  A connection that breaks without one ends the stream the same way.
- **A feature that is not mounted has no stream.**
  The request is answered with `501` and a `RequestError::NotServed`, and no upgrade.

### An older daemon

The app and the daemon are installed together, and one can still be older than the other for a while.

| The client meets | It does |
|---|---|
| `501` for an operation | It says that the daemon does not serve it yet, and goes on. |
| `501` for the stream | It says that the daemon does not serve the feature. |
| A message or a key it does not know | It ignores the key. A message it cannot read ends the stream with an error that says the daemon is newer. |

## Mounting a feature

A feature mounts itself by giving the control server three things:

| The feature gives | The control server does with it |
|---|---|
| A way to carry out one of its operations | It reads the body of a `POST` as the feature's operations, hands it over, and writes the answer or the error. |
| A way to follow its live state: the state now, and every change after it, taken in one step | It sends the snapshot and the changes to each client, keeps the backlogs, and sends a resync when one overflows. |
| A way to hear how many followers it has | It counts the streams and says so. |

The control server never looks into an operation, a state or a change.
What it decides is small and has no IO in it: when a backlog is full, and which revision a client has.

## Review on the control plane

`komrade_review_api` holds what review says over the control plane.

### The operations of review

| Operation | Does | Answer | Error |
|---|---|---|---|
| `refresh` | Asks the feed for one watched repository now, or for all of them. | Nothing. | The repository is not watched. |
| `mark-read` | Sets the [read mark](../domains/reviewing.md#read-mark) of an entry to a commit. | The revision. | The entry is not known. |
| `mark-unread` | Removes the read mark. | The revision. | The entry is not known. |
| `get-content` | Returns the [content](../domains/reviewing.md#content) of an entry as it is now, with [what is new](../domains/reviewing.md#new-since-my-last-review), its threads placed on its diff, and my draft. Fetches it when it is not there: from the forge for a pull request, from the checkout for a local change. | The content, and the head commit or the state it belongs to. | The entry is not known. The forge could not be asked, and why: I am not signed in, it asks to wait, it cannot be reached. The checkout could not be read, and why: its worktree is gone, or it is on a machine that cannot be asked. |
| `mark-viewed`, `unmark-viewed` | Sets or removes the [viewed mark](../domains/reviewing.md#viewed-mark) of a file. | Nothing. | The entry or the file is not known. |
| `add-comment` | Adds a comment to my [draft](../domains/reviewing.md#draft-review): on a line or a range of a file at a commit, with a suggestion when it has one, or on the entry as a whole. | The thread it started. | The entry is not known. The lines are not in the diff at that commit. |
| `reply`, `resolve-thread`, `reopen-thread` | Answers a thread, or closes or opens it. A thread that review keeps is changed at once; one that a forge holds is changed there. | The thread. | The thread is not known. The forge refused, and why. |
| `finish-review` | Finishes my draft with a [verdict](../domains/reviewing.md#reviews) and a text, at a commit or a state, and sets the [reviewed mark](../domains/reviewing.md#reviewed-mark). The review of a pull request goes to its forge. The review of a local change is kept as a [local review](../domains/reviewing.md#local-reviews), and goes nowhere. | The revision. | The entry is not known. The forge refused the review, and why: the draft stays. |
| `review-as-text` | Returns a review, a draft or a finished one, as text for a session: each comment with its file, its lines, the code it is on and its suggestion. | The text. | The entry or the review is not known. |
| `merge` | Merges a pull request on its forge, with the method the repository prefers. | Nothing. | The entry is no pull request. The forge refused, and why. |

Every operation names an entry of the inbox: a pull request by its repository and its number, or a [local change](../domains/pull-requests.md#local-change) by its repository and its branch.
"Not known" means that review holds no such entry: the pull request was merged or closed, its repository is not watched, or the branch has no checkout any more.
No operation cares which of the two it is given, except `merge`.
None names a forge: review finds it from the repository.

An operation arrives with the step of [the plan](../plan.md) that builds what it needs.
The ones about a review work on a local change first, where no forge is involved.

### The live state of review

The live state of review is the [inbox](../domains/pull-requests.md#inbox).

```mermaid
flowchart LR
  S["State"] --> R["Repository<br/>status"]
  R --> T["Stack"]
  T --> E["Entry<br/>pull request or local change<br/>reason · checkouts · unread"]
  E --> E
```

| Change | Says |
|---|---|
| `repository-changed` | What one repository's part of the inbox is now: its status and every stack, whole. |
| `repository-removed` | A repository is no longer watched. |

A change holds the whole part of one repository, because a stack is only right as a whole: a pull request that moves to another parent changes two trees at once.
Content is no part of the live state.
A client asks for it with `get-content`, and asks again when a `repository-changed` says that the entry it has open moved or changed.
For a local change that is a new state of its diff.

## Sessions, later

The desktop app will want more of the fleet than a checkout gives: whether a session is alive, which machine it is on, and a way to open it or send it text.
That is the feature `sessions`, in `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`.

| It serves | As |
|---|---|
| The [fleet view](../domains/fleet.md#fleet-view): machines, projects, worktrees and sessions | Its live state, followed. |
| Opening a session, sending it text, starting one | Operations. |

- **It stands next to today's API, and replaces nothing.**
  `komrade-api-spec`, `komrade-api-server` and `komrade-api-client` stay, with `GET /api/overview`, `POST /api/polling`, `/api/machines` and the rest.
  The session picker, its sources and the menu bar item are not touched.
- **It carries no pull requests.**
  The app gets those from review.
  The overview keeps the pull request of each worktree for the picker, from its own lookup.
- **Nothing of review waits for it.**
  Until it exists, the daemon fills review's checkouts in its own process, from the worktrees and sessions it knows.

Nothing that uses today's API moves onto it: that is [settled](../open-questions.md#by-tom).

## What is left out

gaslightmq's control plane has more than komrade needs now.
These parts are left out, and can come when something asks for them:

| Left out | Why |
|---|---|
| Presence | No client holds anything that must end when it leaves. |
| Where a request comes from, and the journal | komrade keeps no record of who changed what. |
| A change that expects a revision | Review's operations name a commit instead. |
| Undo | Marks are set and removed with operations of their own. |
| Subscriptions on the stream | The live state is small, and every follower gets all of it. |
| Serving a web UI | There is none. |
| A token | The Unix socket lets one user in. |
