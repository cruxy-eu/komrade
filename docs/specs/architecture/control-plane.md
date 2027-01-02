# Control plane

The control plane is the API between a daemon and the clients of its machine.
It is an HTTP API with a WebSocket for live updates.
Its clients are HQ, the picker, the CLI and the menu bar item.
The desktop app uses it, and nothing of the app reaches komrade any other way.

It copies the ideas of gaslightmq's control plane: operations as types with narrow errors, and a live stream that sends a snapshot and then states.
It differs in one thing: it is split into shared plumbing and one API per **feature**, because a daemon serves several things that have nothing to do with each other.
[What is left out](#what-is-left-out) lists the rest.

To clients, the control plane is served on the daemon's Unix socket alone, and never on the TCP listener.
Proposed: daemons speak the same control plane to each other, [over the mesh](#over-the-mesh).

## Features

A feature is a named part that a daemon mounts on its control plane.
It brings its own operations, its own errors and its own live state.

| Feature | Serves | When |
|---|---|---|
| `review` | Changes, stacks, the inbox, marks, content and my reviews. See [review on the control plane](#review-on-the-control-plane). | First. |
| `fleet` | The fleet directory, and the factories and the projects declared in it. See [the features](#the-features). | The projects of one machine are built, in [step A3](../plan.md#a3-the-fleet-of-one), their factories, in [step P2](../plan.md#p2-a-factory-has-projects), and pairing with other machines and the health of the daemon, in [step A6](../plan.md#a6-the-clients). |
| `workspaces` | The tree of every project, and starting, adopting, archiving and removing a workspace. See [workspaces on the control plane](#workspaces-on-the-control-plane). | Built, for a hub that is the machine of its workspaces too. Its sessions come with the rest of [step A5](../plan.md#a5-the-feature-and-the-host). |
| `journal` | What happened on this machine, for me alone. See [the journal](../domains/journal.md). | Its tail and `read` are built, in [step C1](../plan.md#c1-the-first-slice) and [step C3](../plan.md#c3-kept). |
| `questions` | What agents ask me, and my answers. See [questions](../domains/questions.md). | Built. See [the plan](../plan.md#questions). |
| `walkie-talkie` | Mail between sessions, workspaces and me. See [the Walkie Talkie](../domains/walkie-talkie.md). | Built, on one machine. See [what is built](../domains/walkie-talkie.md#what-is-built). |
| `start` | One operation, which [makes a workspace and then starts a session in it](#starting-a-workspace-with-its-session). | Built. |
| `orchestration`, `komrades` | The rest of komrade. See [the features](#the-features). | With the phases of [the plan](../plan.md). |
| `sessions` | The sessions of a machine, the agents in them and their status, and the terminal of each. See [sessions](#sessions). | Built, but for starting an agent in a session that is there. |

- **The plumbing is shared, and knows no feature.**
  `komrade_control_api`, `komrade_control_server` and `komrade_control_client` carry any feature the same way.
- **A feature is three crates of its own**: its `api` holds its operations and its live state as types, its `server` binds them to its logic, and its `client` is a typed facade.
  `start` is one crate alone, because it only [puts two operations together](#starting-a-workspace-with-its-session).
- **A daemon serves the features it mounts.**
  A request to a feature that is not mounted is answered the same way for every feature: [`501`](#operations-over-http).

## Operations

Every operation is one request, and it gets one answer or one error.
An operation is a type, and it names its feature, its answer and its error:

```rust
pub trait Operation {
    /// The feature that serves it: `Review`, whose name is `review`.
    type Feature: Feature;
    /// What it is called in a request: `mark-read`.
    const NAME: &'static str;
    type Answer;
    type Error;
}
```

The sketch shows the shape of the interface, not its final names.

- **An error holds what can go wrong with its operation, and nothing else.**
  A client decides on each variant: it picks another change, or it tells me that a worktree is gone.
  The rest is text.
  Operations that fail in the same ways share an error, and an operation that cannot fail has an error without variants.
- **A failure of the transport is not an error of the operation.**
  A client gets `Result<Result<O::Answer, O::Error>, SendError>`: the outer one says whether the daemon answered at all.
- **One gesture is one operation.**
  Whatever I do with one key is one request, so it applies as a whole or not at all.
  Finishing a review keeps the review and sets the seen mark, with one operation.
- **An operation names what the client saw.**
  Marking a change read names the head commit that was on the screen.
  A commit that arrived in between leaves the change unread.
- **An answer says the revision it left**, when the operation changed the live state.
  A client that holds that revision or a later one has seen the change.
- **An answer says what was there before**, when the operation replaced something I had set.
  That is what [undo](../domains/hq.md#undo-and-redo) puts back, so the app never guesses an inverse.

## Who asks

Every request says who asks: its **actor**.
The actor is me, a [session](../domains/sessions.md#session), a Komrade, or a machine.
A session is named by its ID, and comes with the [address](../domains/workspaces.md#address) it has now, when it is in a workspace.

| Actor | Example | Asks from | Proves it by |
|---|---|---|---|
| Me | `tom` | HQ, the picker, the CLI and the menu bar item, on the Unix socket of my machine. | The owner of the Unix socket: only I can connect to it. |
| A session | `claude@komrade/fix-inbox` | `komrade hook` and every command of the CLI that its agent runs, on the Unix socket of its machine. | The token it was started with, which komrade put in its environment. |
| A free session | `notes` on `laptop` | The same. It has no address, so it has no mail. | The token it was started with. As for every session, that is its ID, signed: it names no address and no machine. |
| A Komrade | `yuri` | Its own session, on the Unix socket of its home machine. | The token of its session, which is the ID of that session, signed. The session is in the home of the Komrade, so its machine knows who that is. |
| A machine | `minipc` | Another daemon, [over the mesh](#over-the-mesh). | The key of its daemon, which the trust list holds. |

- **A feature receives the actor with every operation.**
  The control server checks the proof, and hands the actor to the feature next to the operation.
  The feature's `server` crate passes it to its core as part of the input, and the core decides what that actor may do.
- **A request whose proof does not hold reaches no feature.**
  A token that names no session is refused by the control server, as a key that the trust list does not hold is refused by the mesh.
  On the socket that is a `401` and a `RequestError::NotProven` with a `reason`, for an operation and for every stream, before the upgrade.
  It never counts as me.
  A proof that the server cannot check now is a `503` and a `RequestError::NotChecked`, with a `reason` too: it may hold, so whoever shows it tries again and does not leave it out.
- **The token travels in the header `Authorization`, as `Bearer <token>`.**
  A request with no such header is mine, and one with another kind of proof, or with several, is refused.
  The daemon fills the contract `Proofs`, which says whose a token is, over [the sessions](../domains/sessions.md); a control server without one refuses every token.
- *Built today*: a feature is handed me or a session, free or not, with every operation.
  The Walkie Talkie, the questions, the journal and review decide by it, and so do the sessions for `set-main-session`.
  The sessions and the workspaces say it on with what they did, for [the journal](../domains/journal.md#actor).
  A machine comes with [step F2](../plan.md#f2-the-control-plane-over-the-mesh), and a Komrade with [phase E](../plan.md#phase-e-komrades).
- *Built today*: a request with no token is mine because only I reach the Unix socket.
- **A feature may say that nobody whom an agent runs is me.**
  An agent can leave its token out, and not whose child it is.
  The control server then takes the process at the other end of the socket, and asks `Proofs` whether an agent of a session is that process or one above it: such a request comes from that session.
  When that cannot be found out, the request is refused.
  This holds for the operations of the feature, for its live stream, and for the streams and the bytes of its subjects.
  `ps` says which process is above which, and has ten seconds for that: after them it is not known, as when it fails.
  The [questions](../domains/questions.md) say so, because an agent would otherwise answer itself.
  Review says so too, because an agent would otherwise write [stamps](../domains/reviewing.md#stamps) for another one in my name.
  **It does not see everything**, so an answer without a token is likely to be mine, and is never proven to be:
  - An agent that types through tmux, into a shell of mine or into a session that it makes there.
    The parent of that is the tmux server, and no harm need be meant.
  - A child that outlives its parent, or that launchd, `at` or cron starts.
  - An agent that komrade did not start, or whose session is not kept any more.
  The check is the same for every router, so before the control plane is served [over the mesh](#over-the-mesh), the listener has to say who a request without a proof is: there it is the machine at the other end, and never me.
  The actor then also says [by way of which machine](fleet.md#one-protocol-two-transports) it came.
- **An actor acts as itself.**
  A session sends mail as its own address and reports on its own dispatch.
  It never acts as another address: what it may not do is an error of the operation, in the words of its feature.
- **A machine that passes a request on says who asked it.**
  A hub believes it, because it trusts the machine: the actor stays me or the session, and the machine is what carried it.
- **A stream has an actor too**, proven the same way, and the feature says whether its live state is for them.
  Every feature answers that itself, `may_follow`, and there is no default, so none forgets it; a stream that is not for the actor is refused with a `403` before the upgrade.
  Each kind of subject answers it too, before its name is read: [the messages](../domains/walkie-talkie.md#listening) are for me alone, and the others for everybody.
  The [bytes](#byte-streams) of a subject are not asked about yet: whoever may ask the daemon at all may attach to a terminal.
- **The actor is what the [journal](../domains/journal.md) names** as who did something.
  How a session gets its token, and what it may do with it, is in [agents](agents.md#who-asks).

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
  A client sends nothing on it: what it wants, it asks with an operation, and what it looks at, it says by following [the stream of that subject](#subject-streams).
  Only [the bytes of a subject](#byte-streams) go both ways.

## Subject streams

A feature may serve, next to its one live state, a live state for each **subject** it names.
A subject is one thing of the feature that a client looks at closely: for review, one change.
A subject can also be one way to look at the whole: for review, the inbox as it counts for one head.

| | The live stream of a feature | A subject stream |
|---|---|---|
| Holds | The state everyone needs: the inbox. | The state of one subject: the content of one change. |
| Followed | For as long as the client runs. | For as long as the client looks at that subject. |
| Messages | Snapshot, change, resync. | The same three. |
| Revisions | One counter for the feature. | One counter for each subject. |
| Followers | Counted for the feature. | Counted for each subject. |

- **Following a subject is how a client says that it looks at it.**
  No operation says "I opened this", and none says "I closed it".
  The stream is open while the review screen is, and it ends when the screen closes, when the app quits and when the app crashes.
- **The server tells the feature how many follow each subject**, whenever that count changes.
  A feature does the work of a subject while the count is above zero, and stops it at zero.
- **A subject that the feature does not know ends its stream** with an error that says so, as an operation on it would.
- **A subject stream is the same plumbing**: the same messages, the same backlog for each client, the same pings.
- **One subject never holds up another.**
  A client that falls behind on one subject gets a resync of that subject, and no other stream hears of it.

A feature declares its subjects in its `api` crate, as it declares its operations: a type that names the kind of subject, with what names one subject of it, and the state and the change that its stream carries.

```rust
pub trait Subject {
    /// The feature that serves it.
    type Feature: Feature;
    /// The kind of subject in a path: `change`.
    const KIND: &'static str;
    /// What names one subject of the kind: a repository, a branch and the head that counts.
    type Name;
    type State;
    type Change;
}
```

## Byte streams

Some subjects have no state to send, only bytes: the terminal of a session.
A message that repeats a state can be lost, because a resync makes up for it, and a byte cannot: one that is missing leaves the screen wrong.
So such a subject has another kind of stream, next to the ones above.

| | A subject stream | A byte stream |
|---|---|---|
| Carries | States, from the server to the client. | Bytes, both ways. Next to them, how the client looks at the subject, and why the bytes ended. |
| Followers of one subject | Share its state and its revisions. | Share nothing: each is attached by itself. |
| A client that is slow | Loses its backlog, and gets a resync. | Holds its own attach back, and loses nothing. |
| A client that opens it again | Gets a snapshot. | Gets what a new attach starts with. |

- **A subject with bytes is named as any subject is**: by its kind, and by its name in the query.
- **Each follower has an attach of its own**, with a **view** of its own, such as the size of what it draws on.
  The client says its view first, and nothing is attached before that.
  It has 15 seconds to say it, and the feature has as long to attach: an attach that takes longer has failed.
  It says it again when it changes, and the new view counts from its place among the bytes.
- **No byte is dropped, and flow control takes the place of the backlog.**
  The server asks the attach for more bytes only once the client took the ones before, and reads on from the client only once the attach took what it sent.
- **Neither direction holds the other up.**
  Keys arrive while the output waits, and the output goes on while the attach takes no keys.
- **Opening it again is the resync.**
  Nothing is kept for a client that lost its stream: tmux draws the whole screen for a new attach.
- **The end says why, after the last byte.**
  The feature has a type for the reason, as it has one for the view.
- **The attach lives as long as its stream.**
  The server lets go of it when the client closes the stream, goes away or [goes silent](#followers), when the bytes end and when the daemon stops.
  A client that stops reading for longer than the pings allow has gone silent too: slow is fine, and stopped is not.

A feature declares such a subject in its `api` crate:

```rust
pub trait ByteSubject {
    type Feature: Feature;
    /// The kind of subject in a path: `terminal`.
    const KIND: &'static str;
    type Name;
    /// How one follower looks at it: the size of its pane, and whether the terminal has to fit it.
    type View;
    /// Why there are no more bytes.
    type End;
}
```

## Revisions

A revision is a number that says which state of a feature someone saw.
A feature has one counter, and every change of its live state takes the next number.
Each subject has a counter of its own.

A **run** is one life of a daemon, with a random ID.
A revision means something in the run that gave it, so the snapshot names the run, and a client compares revisions of one run alone.

Nothing expects a revision yet: no operation says "only when the state is still at revision 41".
The operations of review name what they are about, such as a commit, and need no such guard.

## Followers

A follower is a client that has the live stream of a feature open, or the stream of one of its [subjects](#subject-streams).
The control server counts them, for the feature and for each subject, and tells the feature whenever a count changes.
It does not count who follows [the bytes](#byte-streams) of a subject: the feature has an attach for each, and hears when one is let go of.

Review uses the counts as its signal to work.
While the inbox has a follower, with either choice of head or on the live stream of the feature, its [feeds](../domains/changes.md#the-feed) work, and review fetches ahead.
The read state of the inbox is worked out only for a choice of head that someone follows.
When a change gets a follower, review reads the content of that pull request, fetches its head, and tells the feed of its forge that someone has it open.
A local head is fetched from the git directory of my clone on the machine, which its source names.
With no follower at all, nothing is asked and nothing is fetched, unless the daemon [keeps review current](fleet.md#active-and-idle) by itself.
The terminal of a session needs no count: it travels to each follower for as long as the attach of that follower lives.

- **The server pings every follower, and a follower answers.**
  A ping and its answer are the ping and the pong of the WebSocket.
  The server ends the stream of a client that went silent, and that client no longer counts.
- **A client that stops reading is gone**, because it answers no ping.
- **A client that the server holds back is not gone.**
  While an attach does not take what a client sent, the server reads nothing from that client, its answers to pings among it, and does not take it for silent.
  When such a client goes away, the server notices as it next writes to it: at the next bytes, or at the next ping, 15 seconds later at most.
- **A client that reads slowly is not gone.**
  A ping waits behind the bytes that were sent before it, so on [a byte stream](#byte-streams) making room on a full connection counts as an answer.
- **A client can take a silent daemon for gone.**
  A daemon that hangs keeps its socket open, and sends no ping.
  A client that sets a silence limit has its stream end when nothing came for that long, that of a feature as unanswered and that of a subject as unreachable; without one it waits.
  The menu bar item sets two ping intervals, and then shows the daemon as not running until it answers again.
  HQ sets as many for each of its streams, and then opens the stream again.
- **A client takes no message above its limit**, 64 MiB until it sets another one.
  The stream then ends as too large, and not as one of a daemon that is away: opened again, it would bring the same.
  HQ says so, and does not open it again by itself.
  A feature keeps what it sends far below that itself.

## Over the network

`komrade_control_server` serves the control plane, and `komrade_control_client` speaks to it.
Every body and every text frame is JSON, and it is the `serde` form of a type of an `api` crate.
Only [a byte stream](#a-byte-stream-over-a-websocket) has binary frames.

To clients, the control plane is served on the daemon's Unix socket alone, `daemon.sock` in komrade's runtime directory, and never on the TCP listener.
Only the user who owns the daemon can connect to it.
The daemon's TCP listener has no authentication, and review holds my reviews and can merge as me, so no feature is mounted there.
In the target, the TCP listener serves the health of the daemon alone, `GET /api/health`, for whoever watches the daemon from outside.
Another daemon reaches the control plane [over the mesh](#over-the-mesh), which is proposed.

| What | Where |
|---|---|
| An operation of a feature | `POST /api/<feature>/operations` |
| The live stream of a feature | `GET /api/<feature>/stream`, which upgrades to a WebSocket |
| The stream of a subject of a feature | `GET /api/<feature>/subjects/<kind>/stream`, with the name of the subject as the query, which upgrades to a WebSocket |
| The bytes of a subject of a feature | `GET /api/<feature>/subjects/<kind>/bytes`, with the name of the subject as the query, which upgrades to a WebSocket |

The routes of `komrade-api-server` stay next to them, on both listeners, until they [leave](#the-features): the health, and the issues and the workflow of the old factory.
The control server gives the daemon its routes as one router, which the daemon merges into the router of its Unix socket.
Each mounted feature is routed by its name, so its paths win over a path of `komrade-api-server` with a parameter in the same place, such as `/api/issues/{number}`.
A feature that is not mounted is answered with `501` by a route with a parameter, unless such a path of `komrade-api-server` takes the request first.

### Operations over HTTP

A request is one `POST /api/<feature>/operations`.
Its body is one object: the operation by its name, with its keys next to it.

```json
{ "operation": "mark-read", "repository": "github.com/cruxy-eu/komrade", "branch": "feature/review/104-control", "head": "9f86d081…" }
```

The status of the response says what its body is.

| Status | The body is |
|---|---|
| `200 OK` | The answer of the operation, in the form of its `Answer`. An answer of `()` is `null`. |
| `422 Unprocessable Content` | The error of the operation, in the form of its `Error`. Its `error` key names the variant. |
| `400 Bad Request` | A `RequestError::Unreadable`: the body is too large, or it is no operation that the feature knows the shape of. |
| `401 Unauthorized` | A `RequestError::NotProven`: the request came with a [proof](#who-asks) that does not hold. Its `reason` says why, and never repeats the token. |
| `403 Forbidden` | A `RequestError::NotAllowed`: it is known who asks, and the live state of the feature is not for them. Only a stream is answered so: what an actor may not do is an error of the operation. |
| `501 Not Implemented` | A `RequestError::NotServed`: the daemon does not mount the feature, or the feature does not serve the operation. |
| `503 Service Unavailable` | A `RequestError::Unavailable`: the daemon mounts the feature, and the feature is not running, so it cannot answer. The operation may not have been done. Or a `RequestError::NotChecked`: the request came with a [proof](#who-asks), and whether it holds cannot be found out now. Nothing was done. |

A client knows which operation it sent, so it reads `200` with the type of the answer and `422` with the type of the error.
A `RequestError` is the same for every feature and every operation.
An answer takes as long as its operation.

### The live stream over a WebSocket

A client opens the stream with `GET /api/<feature>/stream`.
Every frame is a text frame, from the server to the client, and holds one message.

```json
{ "message": "snapshot", "run": "9f86d081884c7d65", "revision": 41, "state": { } }
{ "message": "change", "revision": 42, "change": { "change": "group-changed" } }
{ "message": "resync", "run": "9f86d081884c7d65", "revision": 57, "state": { } }
```

- **The server ends the stream with a close frame.**
  It closes with `1001 Going Away` when the daemon stops, and with `1011 Internal Error` when the feature cannot give a snapshot or does not run any more.
- **The daemon waits for no operation when it stops**: its connections break as its process ends, and whoever asked asks the next one.
- **`ControlServer`, which serves the control plane alone and which only tests start, waits for five seconds.**
  It answers an operation that only waits, as `wait-for-answer` does, with `503` at once, and any other one after those five seconds.
  The feature says which of its operations only wait.
- **A feature that stopped running leaves no stream open.**
  Its streams end at once, a stream that opens later ends before its snapshot, and its operations are answered with `503`.
  A feature may still carry out the operations that need nothing of what ended, as `fleet` does with pairing and the polling when its directory cannot be read.
  A feature whose task ends without a panic does so in every build.
  One whose task panics does so in a dev build only: a release build has `panic = "abort"`, so a panic ends the whole daemon, and every stream with it.
  A client that tries again waits longer after each try that brought no message.
- **A client can end the stream with a close frame.**
  A connection that breaks without one ends the stream the same way.
- **A feature that is not mounted has no stream.**
  The request is answered with `501` and a `RequestError::NotServed`, and no upgrade.

### A subject stream over a WebSocket

A client opens the stream of one subject with `GET /api/<feature>/subjects/<kind>/stream`, and names the subject in the query.
The name of a subject is a set of keys that each have a text, so it is written as a query is: one `key=value` for each, percent-encoded.

```text
GET /api/review/subjects/change/stream?repository=github.com%2Fcruxy-eu%2Fkomrade&branch=feature%2Freview%2F104-control
```

The frames are the ones of [the live stream of a feature](#the-live-stream-over-a-websocket), with the state and the change of the subject, and they end the same way.

| The request | Is answered with |
|---|---|
| Names a kind of subject that the feature does not serve, or a feature that is not mounted | `501` and a `RequestError::NotServed`, which names the kind in its `subject` key when the feature is mounted. No upgrade. |
| Comes from somebody whom the kind is not for | `403` and a `RequestError::NotAllowed`. No upgrade. |
| Has a query that is no name of the kind | `400` and a `RequestError::Unreadable`. No upgrade. |
| Names a subject that the feature does not know | The upgrade, and then a close frame with the code `4404`, one of the codes that the protocol leaves to an application. No snapshot comes. |

The server counts a follower before it asks the feature for the snapshot of its subject.
A feature therefore hears of one follower of a subject it does not know, and that it is gone again right after.

### A byte stream over a WebSocket

A client opens the bytes of one subject with `GET /api/<feature>/subjects/<kind>/bytes`, and names the subject in the query, as for [its stream](#a-subject-stream-over-a-websocket).

| Frame | From | Holds |
|---|---|---|
| Binary | Either side | The next bytes, 64 KiB at most. Where a frame begins and ends means nothing. |
| Text | The client | Its view. It is the first frame, and comes again whenever the view changes. |
| Text | The server | The end, with its reason. It is the last frame before the close frame. |

```json
{ "message": "view", "view": { "columns": 120, "rows": 40, "sizing": "fits" } }
{ "message": "ended", "end": { "kind": "session-ended" } }
```

What is in `view` and in `end` is a type of the feature.
For a terminal the view is the size of the pane, and whether the session [fits it or gives way](fleet.md#a-terminal-in-hq): see [the terminal of a session](#the-terminal-of-a-session).

- **A request is refused as one for the stream of a subject is**: `501` for a kind that has no bytes, and `400` for a query that is no name.
- **The server closes** with `1000` after an end, `4404` for a subject that the feature does not know, `1002` when it cannot read what the client sent, `1011` when the attach failed, and `1001` when the daemon stops.
- **The client closes the connection, once it read why the stream ended**, so nothing that it still sends breaks the connection before that.
  The attach is gone by then.
  The server waits as long as between two pings, 15 seconds, and a daemon that stops waits one second.
  Then it closes the connection itself.
- **A subject that has no bytes any more when a client attaches** gets the same end, with no bytes before it.

### An older daemon

The app and the daemon are installed together, and one can still be older than the other for a while.

| The client meets | It does |
|---|---|
| `501` for an operation | It says that the daemon does not serve it yet, and goes on. |
| `501` for the stream | It says that the daemon does not serve the feature. |
| `501` for the stream of a subject | It says that the daemon does not serve that kind of subject yet, and shows what the live stream of the feature gives it. |
| A message or a key it does not know | It ignores the key. A message it cannot read ends the stream with an error that says the daemon is of another version. |

A client relies on the daemon to refuse the end of a workspace in which an agent works, and a daemon from before that rule does not refuse: no released one is, because v0.1.0 has no feature `workspaces`, and nothing after it is kept compatible.

## Over the mesh

Proposed, and still [open](../open-questions.md#the-control-plane-over-the-mesh): daemons speak the control plane to each other.
It replaces the rule that the control plane stays on one machine and that daemons talk over the mesh and never through it.

The same operations and the same live streams travel between two daemons, carried by `komrade_control_mesh` over `komrade_mesh`.
`komrade_control_mesh` serves the features of a daemon to the machines of the trust list, and reaches the features of another daemon as a client does.
`komrade_mesh` is the only crate that knows iroh, and `komrade_mesh_protocol` says how a stream is opened and framed on it.

```mermaid
flowchart LR
  HQ["HQ on laptop"] -->|Unix socket| H["laptop: my home"]
  H -->|operations · live streams<br/>over the mesh| G["minipc: hub of gmq"]
  H -->|operations · live streams<br/>over the mesh| K["laptop: hub of komrade"]
  H -->|the terminal of a session<br/>over the mesh| D["devbox: runs gmq/kafka-4-upgrade"]
```

- **A client talks to its home alone.**
  Its home is the daemon of the machine it runs on, and the client reaches it on the Unix socket.
- **A home passes an operation on to the hub of the factory it concerns**, or of the factory whose project it concerns.
  The fleet directory says which machine that is.
  The answer and the error come back unchanged, and the actor stays who asked.
- **A home follows the streams of every hub for its clients.**
  HQ follows its home, and its home follows each hub once, however many clients it has.
- **The terminal of a session comes from the machine that runs it**, which the hub names.
  It is a [byte stream](#byte-streams), so the home opens one for each client, and holds back on one side what the other side does not take.
- **The machine that asks opens the stream**, and the machine that serves never calls back.
- **Messages are the ones of a client**: a snapshot, changes and resyncs, under the run and the revisions of the daemon that serves them, and the frames of a byte stream as they are.
- **A hub that does not answer is shown as it last was, with since when.**
  An operation for it fails as a transport fails, with a `SendError`.
  An operation that may be sent again carries an id of its own, so sending it twice does it once.

What is still to build is in phase F of [the plan](../plan.md).

## Mounting a feature

A feature mounts itself by giving the control server four things, and more for its subjects:

| The feature gives | The control server does with it |
|---|---|
| A way to carry out one of its operations | It reads the body of a `POST` as the feature's operations, hands it over, and writes the answer or the error. |
| Whether an actor may follow its live state | It asks before it opens a stream, and refuses one with a `403`. |
| A way to follow its live state: a publisher, on which it publishes every change under its revision, and the state now with its revision | It follows the publisher before it takes the state, so no change falls between the two, and drops the changes that the state holds already. It sends the snapshot and the changes to each client, keeps the backlogs, and sends a resync when one overflows. |
| A way to hear how many followers it has | It counts the streams and says so. |
| For each kind of subject it serves: whether an actor may follow it, the state of a subject now, one publisher for the kind, on which it publishes every change of a subject under the name of that subject and its next revision, and a way to hear how many follow each subject | The same as for the feature's own state, for each subject by itself: it reads the name from the query, follows the publisher for that one subject, counts its followers, and keeps a backlog for each. A change of a subject that nobody follows goes nowhere. |
| For each kind of subject with [bytes](#byte-streams): a way to attach one follower, with its view, which gives the two halves of an attach: where its bytes come from, and where the bytes and the views of the follower go | It attaches once for each follower, moves the bytes both ways at the pace of whoever takes them, and lets go of both halves when the stream is over. That is how the feature hears that the follower is gone. |

The control server never looks into an operation, a state or a change.
What it decides is small and has no IO in it: when a backlog is full, which revision a client has, and whether a client still answers its pings.

A feature publishes a change after the change is in the state it gives, and in the order of the revisions.
Publishing never waits for a client.

The feature knows the names of its operations.
A request whose `operation` key names none of them is answered with `501`, and one that names one but is not its shape with `400`: a newer client meets an older daemon as one that does not serve the operation yet.

## Review on the control plane

`komrade_review_api` holds what review says over the control plane.

### The operations of review

For looking at changes, in the first milestone:

| Operation | Does | Answer | Error |
|---|---|---|---|
| `refresh` | Asks the forge of one repository, or every forge, now. A followed change has its local head fetched again, and every source of rows [reads its rows again](../domains/changes.md#what-wakes-the-rows). | Nothing. | The repository is not known. |
| `mark-read` | Sets the [read mark](../domains/reviewing.md#read-mark) of a change to a commit: the head I had on the screen. Its `moves` says where a mark that is there may go: only `forward`, which it is when nothing is said, or only `from` the commit that it names. | The read mark that there `was` before, and where it `is` now: the same when it stayed, and `null` when there is none and it moves `from` one. | The change is not known. |
| `mark-unread` | Removes the read mark, or only when it is at the commit that `from` names. | The read mark it removed, or `null`. | The change is not known. |
| `check-pull-requests` | Asks the forges now how the pull request of each of some branches stands, before something is done that only a merge makes safe. | Each branch, with its pull request: `merged`, `open` or `closed` and its number, `none`, `not-answered` and why, or `no-forge`. | One is no name of a branch. |
| `read-item-text` | Asks the forge now for the text of the pull request or the issue that has a number in a repository, for an [agent that starts on it](agents.md#starting-an-agent). Review keeps nothing of it. | The text, empty when there is none. | The repository is on a host without a forge. Nothing that can be read there has the number. The forge is switched off, and is not asked. It gave no answer within five seconds, or another reason why not. |
| `read-file` | Reads one file whole as a `head` that review [has in its clone](../domains/changes.md#the-whole-of-one-file) has it, by its `path` there. | What is there, by its `kind`: `text` with the `text`, `binary` with its `bytes`, `too-large` with its `bytes` and the `most` that is read, `symbolic-link` with its `target`, or `submodule` with its `commit`. | `no-such-file`: that head has no file there. `not-held`: review does not have that head. `not-read`, and why. |
| `mark-seen` | Sets the [seen mark](../domains/reviewing.md#seen-mark) to the head that was on the screen, and the commit it was compared with. | The seen mark it replaced: its `head` and its `base`. | `unknown-change`. `not-held`: review's clone does not have that head, or what it was compared with. `not-read`, and why. |
| `unmark-seen` | Removes the seen mark. | The seen mark it removed. | The change is not known. |
| `mark-viewed`, `unmark-viewed` | Sets or removes the [viewed mark](../domains/reviewing.md#viewed-mark) of a file, by its `path`. Setting it names the `head` that was on the screen, and the `base` it was compared with. | Whether the file was viewed before: `viewed` or `not-viewed`. | `unknown-change`. `no-files`: review does not hold the files of the change now. `another-head` and `another-base`: it was pushed since, or is compared with something else, and what is there `now`. `no-such-file`. |

For reviews, in the second milestone.
`add-comment`, `change-comment`, `delete-comment`, `restore-comment`, `reply`, `resolve-thread`, `reopen-thread`, `take-comments-to-send`, `end-sending`, `finish-review` and `review-as-text` are built, for comments on code, and so are `can-merge` and `merge`:

- **They are mine.** A session is refused, but for `reply` and `resolve-thread`.
  A session can read what I wrote through the live state of the change, as it can read all of review: no command shows that to an agent, and nothing in it is a secret.
- **A stamp of a kind that a client does not know** reads as unknown, and the rest of the change stays.
- **A comment and a thread each have a number of their own** within the change. What changes a comment names the comment, and resolving and opening again name the thread, however many comments it will have.
  `reply` and `resolve-thread` take the number of a `comment` in its place, which is the one that an agent reads.
- **They share one error**, with a word for each case, because most of the cases can come of each of them.
  Beside what the table says: what I wrote could not be read, or could not be kept, and then nothing was done.
- **A thread travels whole**, with the code that it was written on, so that `restore-comment` can hand it back after a restart of komrade.
  Its `of_head` says at which head it was written: `pushed` or `local`.
- **What writes on a comment names what it `saw`**: `change-comment` and `delete-comment` what the comment said, `add-comment`, `restore-comment` and `reopen-thread` what was not sent on the place, which may be nothing.
  When something else is there by now, as when another window wrote on it, nothing changes and the answer says so.
  When the client saw a comment and the place is empty by now, `add-comment` writes a new one.
  A field for my words names the ones that it held when I opened it.
  The same operation again counts once: what says already what it would say is no refusal.

| Operation | Does | Answer | Error |
|---|---|---|---|
| `add-comment` | Adds a comment to my [draft](../domains/reviewing.md#draft-review): on a part of a line, a line or a range of a file at a state, with a suggestion when it has one, or on the change as a whole. The lines can be [any of the file at that head](../domains/reviewing.md#where-a-thread-sits), also when the diff does not have them. It has a [stamp](../domains/reviewing.md#stamps), a text or both, and says whether I spoke the text. On a place that has a comment of mine that was not sent, it [changes that one or takes its place](../domains/reviewing.md#stamps). | The thread, and the comment that was there as it was before. | The change is not known. The lines or the columns are not in the file at that head, or at its base for old lines. Something else is on the place than the client `saw`. It has no stamp, no text and no suggestion, or a stamp and a suggestion. The suggestion has no lines, or is not on whole lines of the file at that head. |
| `change-comment`, `delete-comment` | Changes or deletes a comment of my draft. A comment that is on its way, was sent, or is of a finished review does not change. | The comment as it was before. | The comment is not known, it is on its way or was sent, or its review is finished. It says something else than the client `saw`. |
| `restore-comment` | Puts back a comment that went, as it was: with its number, its thread and its anchor. One of mine on its place that was not sent goes. One that is back already as it was stays, so the same operation counts once. Undo and redo send it. | The thread, and the comment that went. | The change is not known. Its number was never handed out, or is in use. Something else is on its place than the client `saw`. |
| `reply` | Says something [under the comment of a thread](../domains/reviewing.md#threads) that was sent. Mine goes to the agent with the next `take-comments-to-send`, and until then another one takes its place. An agent sends it too, and what it says twice in a row is there once. | The thread, and as it was before. | The thread is not known, was not sent, or has as many replies as one takes. For me: the change is gone, the thread is resolved, or my reply is on its way. For a session: it was sent to somebody else, or the answers on the change have as many characters as they may. |
| `reopen-thread` | [Asks again](../domains/reviewing.md#stamps) for what a resolved thread asked for: with a new thread on the same place, while the old one stays resolved. Asked twice, the same. | The new thread, and the comment that was there as it was before. | The thread is not known, or is not resolved. Its file cannot be read. Something else that was not sent is on its place than the client `saw`. |
| `resolve-thread` | Closes a thread. An agent sends it too, once it [did what a stamp asks](../domains/reviewing.md#what-an-agent-does-with-stamps). | The thread. Asked twice, the same. | The thread is not known. It was not sent. For a session: it was sent to somebody else. One that is on its way was sent, for the session that it goes to. |
| `finish-review` | Finishes my draft, under a `request`, with a [verdict](../domains/reviewing.md#reviews) and a text, on the `head` and the `base` that were on the screen, and sets the seen mark. The review is kept by komrade, and goes nowhere else: what was not sent goes with the next `take-comments-to-send`. | The number of the review, its verdict, its head, when, and whether its diff is kept or was too large for that. The same `request` again is answered with the same review. | The change is not known. It says nothing, and is no approval. Its `request` finished another review. Its diff cannot be read, or it cannot be kept, and then nothing is finished. |
| `review-as-text` | Returns the `review` of that number, or my draft without one, as text for a session: each comment with its file, its lines, the code it is on, its stamp and its suggestion, all as I wrote them, and a finished one with its verdict and its text. It reads, and changes nothing. | The text. | The change or the review is not known, or nothing is in the draft. |
| `take-comments-to-send` | Takes the comments that [were not sent](../domains/reviewing.md#sending-stamps), as many as one message has room for, to send them to an `address`, and puts them on their way. While some are on their way it takes nothing, and answers with those again. Without an `address` it only does that. When the diff is too large to show, each has the code that it was written on. | The request, the text and the address, the number of each comment in it, and how many are `left` for the next one. | The change is not known. Nothing is there to send, or nothing but Keep. The first one alone is too long for a message, its files are not there or one of them cannot be read, or its request was used by the last one that ended, and then nothing was taken. |
| `end-sending` | Says how the sending of a request [ended](../domains/reviewing.md#sending-stamps): `sent`, with the message of the [Walkie Talkie](../domains/walkie-talkie.md), or without one when the mail says that it was sent and is damaged, or `refused`. | The comments, as they stand now. Asked twice, the same. When one client says `refused` and another one `sent`, they were sent, and do not go again. | The change or the request is not known. Another client ended it in another way: it said `sent`, or the comments say something else or are on their way again since. |
| `can-merge` | Asks the forge now [whether the pull request of a change can be merged](../domains/changes.md#merging). It merges nothing. | The `head` and the `base` the forge has, the `method` it offers me, and how it `stands`: `ready`, with its `checks` and its `reviews`, `merged`, or `stopped` and `by` what. | `unknown-change`. `no-pull-request`: it has none that is open. `forge-cannot-merge`, `switched-off`, or `not-answered` and why, which may be that the forge asks to wait and until when. `not-yours`: a session asked. |
| `merge` | [Merges the pull request](../domains/changes.md#merging) of a change on its forge, as it was on the screen: at that `head`, into that `base`, with that `method`, and with its `checks` and its `reviews` as they were. | Nothing. | `unknown-change`. `no-pull-request`: it has none that is open. `another-head` or `another-base`: it was pushed or moved since. `merged-already`, with the head it had then. `stopped`, and `by` what. `other-checks` or `other-reviews`: how they are `now` was not on the screen, and I may ask again having seen it. `on-its-way`: the forge is not done with the one I asked for before. `forge-cannot-merge`, `unknown-method`, `switched-off`, or `not-answered` and why, which may be that the forge asks to wait and until when: nothing was sent. `refused` and why: this one merged nothing. `not-known` and why: it is not known whether it was merged, or it may still be sent. `not-yours`: a session asked. |

Every operation but `refresh`, `check-pull-requests`, `read-item-text` and `read-file` names a change by its repository and its branch.
"Not known" means that review holds no such change: no checkout has its branch, and no forge has an open pull request of it.
None names a forge: review finds it from the repository.
None names a row, a group or an item either: those are words of the inbox, and review has no type for them.
Only `merge`, `can-merge`, `check-pull-requests` and `read-item-text` ask a forge and wait, and no operation of a review reaches one.

`check-pull-requests` names a set of branches, which review need not know, and asks each forge for all of its own, 50 in one question.
An open pull request of a branch comes before any other, whoever opened it, and else the newest one counts.
Each question has five seconds.
One that has no answer by then is an answer for its own branches, and no error: the client says so, and I choose.
What a forge says is kept, so the inbox shows it too.

`add-comment` is refused with `other-head` when its `head` is the other head of the change, which another client looks at, and with `another-head` when the change moved on.
`add-comment` names a stamp as `delete`, `move`, `bad`, `overdone`, `rename`, `test`, `why`, `prove-it` or `keep`.
Review adds the sentence, so a client sends none.
What columns count is in [where a thread sits](../domains/reviewing.md#where-a-thread-sits).

How a client sends what was not sent, and what it does when it does not learn how that ended, is in [sending stamps](../domains/reviewing.md#sending-stamps).

An operation arrives with the step of [the plan](../plan.md) that builds what it needs.

`refresh` answers once review has asked, and not once the forges have answered: what they say comes on the live stream.
A repository is known when review holds a change of it.
The app sends `refresh` when I press its key, and when its window comes to the front: a forge that cannot tell is asked when I look, and never by the clock.

The answer of a mark names no revision.
What a mark changes is the state of subjects, the inbox for each head and the change, and each of those counts its own revisions.
The answer says what was there before, which is what undo needs.

No operation returns the content of a change.
A client follows [the change](#the-live-state-of-a-change), and its content arrives there.

### The live state of review

The live state of review is the [inbox](../domains/changes.md#inbox), with no read state in it: nobody said which head counts.
The app does not follow it.
It follows [the inbox as a subject](#the-live-state-of-the-inbox), which is the same state with how I stand with each row.

```mermaid
flowchart LR
  S["State"] --> O["Source<br/>a name, a title, a kind<br/>its status"]
  S --> G["Group<br/>a name, a title"]
  G --> R["Row<br/>a name, a title, badges<br/>state · new · changed_at"]
  R --> A["Attachment<br/>a session · a worktree<br/>a branch · a pull request"]
  R --> R
```

| Message | Says |
|---|---|
| `sources-changed` | What the sources of the inbox are now, every one with its status. |
| `group-changed` | What one group of the inbox is now: every row, whole. |
| `group-removed` | A group has no row any more. |

A source says its `kind`, `rows` or `forge`.
A client reads one that it does not know as unknown, and takes it for no forge.
A source of rows also says how far it `looked` for them: `not-everywhere` yet, `everywhere`, or `where-it-could` when that is over and one place cannot be read.
A client takes no row for gone while a source of rows did not look everywhere yet for the first time in a run of the daemon.
When it looked where it could, a row that was missing already may be there, and one that goes later is gone.
A search that failed looked where it could, and is tried again.

The inbox is generic: a row has a name, a title, badges, rows under it and whatever is attached to it, and it needs nothing attached.
An attachment says its `kind`, and a client reads one of a kind it does not know as unknown, so a newer daemon can attach more.
An attachment is a thing: a worktree, a session, a branch, a pull request, the place of a branch in its stack.
The pull request that merged the branch is one too, only on a row with no open pull request: `{ "kind": "merged-pull-request", "number": 12, "code": "wd", "checkout": "merged-commit", "details": { "title": "add login", "base": "main", "url": "https://…" } }`.
Its `checkout` is `merged-commit` when the worktree is at exactly the commit that was merged, and `another-commit` otherwise.
It has no `code` when its repository has none, and no `details` until its forge said them.
The pull request that was not merged is the last kind, on a row with a worktree that has neither of those two: `{ "kind": "unmerged-pull-request", "number": 13, "state": "open", "title": "try again", "base": "main", "url": "https://…" }`.
Its `state` is `open` or `draft` for one that does not concern me, and `closed`.
It is there for the session picker, and the app shows nothing of it.
A session says its ID, and its `name`: what its tmux session is called, as tmux and the session picker show it, `gmq/main`.
A daemon that names none sends no `name`, or `null`, and the app shows the ID.
A message holds a whole group, because a stack is only right as a whole: a row that moves under another changes two trees at once.
When the inbox changes, review's server sends one message for its sources when they are not the same, and one for each group that is not the same, by the name of the group, each under the next revision.
Its state holds them all before the first goes out, so a snapshot never shows half of them.
Content is no part of the inbox.
It is the live state of the change that a client has open.

A row has nine fields beside its title, its badges, its attachments and the rows under it, and each is there only when it says something:

| On the row | Holds | There when |
|---|---|---|
| `state` | `read` or `unread`: how I stand with what is behind the row. | The row has something to read, and the stream names a head: on [the inbox as a subject](#the-live-state-of-the-inbox). |
| `new` | How many things are new since I read it. For a change: commits. | The row is unread, and the number is known. |
| `folders` | The folders of its group that it is listed in, the outermost first: `["0.19"]`. | The row is an item, and is in one. |
| `full_title` | What it is called where it stands alone: `platform/0.19/authz`. | Its title does not say it all. |
| `adoption` | `not-adopted`: its worktree is in the directory of a project and is no workspace. | The worktree is [discovered](../domains/workspaces.md#made-by-komrade-or-adopted). One in no project has no such key. Its directory, which `adopt-worktree` takes, is in its `worktree` attachment. |
| `can_join` | The [repositories that can join](#the-live-state-of-workspaces) its workspace now. | The row is a workspace, and there is one. |
| `changed_at` | The moment of the last activity of the row and everything under it. | The row is a row of a group, an item, and something is known of it. From [step 30](../plan.md#what-is-built). |
| `last_verdict` | My last verdict on the change. | I gave one. |
| `answered` | How many threads on the change wait for me. | There is one. |

A folder is no part of the state by itself: a client draws a line for it, once, above the items that are in it.
A client that does not know `folders` lists those items in the group, by their titles.

### The live state of the inbox

The inbox is also a [subject](#subject-streams) of review, of the kind `inbox`, named by the head that counts as unread.
It is how the app follows the inbox: the option "Unread counts" of its [Display options](../domains/hq.md#display-options) is the name of the subject it follows.

```text
GET /api/review/subjects/inbox/stream?unread=pushed
GET /api/review/subjects/inbox/stream?unread=local
```

It is the one place on the wire of the inbox that names a head.
Its state and its messages are the ones of [the live state of review](#the-live-state-of-review), and each row that has something to read says how I stand with it, for that head.

```json
{ "id": "worktree:/work/widgets/one", "title": "one",
  "state": "unread", "new": 2,
  "changed_at": "2026-12-07T09:14:02Z",
  "attachments": [
    { "kind": "worktree", "path": "/work/widgets/one" },
    { "kind": "branch", "repository": "example.com/acme/widgets", "branch": "feature/one", "base": "main" },
    { "kind": "pull-request", "number": 12, "title": "…" }
  ] }
```

The same row when I read it, when it is unread and how much is new is not known, and a row with nothing to read:

```json
{ "id": "worktree:/work/widgets/one", "title": "one", "state": "read", "attachments": [ ] }
{ "id": "worktree:/work/widgets/one", "title": "one", "state": "unread", "attachments": [ ] }
{ "id": "worktree:/work/notes", "title": "notes", "attachments": [ { "kind": "worktree", "path": "/work/notes" } ] }
```

The pull request of a repository that has a [code](../domains/workspaces.md#a-code-for-a-repository) carries it as `code`:

```json
{ "kind": "pull-request", "number": 13, "code": "wd", "title": "…" }
```

A repository without one has no such key, and neither does the pull request on the stream of a change.
A client that does not know the key shows the number alone, as it does with a daemon that does not send it.

- **The read state is directly on the row**, as `state`, beside its `id`, its `title` and its `attachments`.
  No object wraps it, and it is no kind of attachment.
- **A row has one state, and never a pair.**
  It knows nothing of local, pushed or heads: those words are in the query, and inside review, where the state is worked out.
- **`new` is there only when the row is unread and the number is known.**
- **`last_verdict` beside it is [my last verdict](../domains/reviewing.md#reviews) on the change**: `{ "verdict": "approve", "head": "9f86d081…", "at": "…", "since": "commits", "new": 2 }`.
  `since` is `nothing`, or `commits` with how many are `new` for the head that counts, when that is known.
  It is not there on a change that I gave none.
  A verdict, or a word of `since`, that a client does not know reads as no `last_verdict`, and the row stays.
- **`answered` beside it says how many threads on the change [wait for me](../domains/reviewing.md#threads)**: `"answered": 2`.
  It is missing when there is none, and it changes no `state`.
- **A row with nothing to read has no `state` at all**: a worktree with no branch.

Inside review, for the row of a change:

| For the head that the query names | The row says |
|---|---|
| It holds no commit past my read mark. | `"state": "read"` |
| It holds commits past my read mark, and review's clone has them: git counts two. | `"state": "unread", "new": 2` |
| It is another commit than my read mark, and review's clone does not have it yet. | `"state": "unread"` |
| I never read the change: there is no mark to count from. | `"state": "unread"` |
| The branch was pushed again, or rebased: my read mark is no ancestor of the head. | `"state": "unread"`. That it was pushed again is said on [the stream of the change](#the-live-state-of-a-change). |
| The change has only the other head. | The state against that head. |

- **Changing the option is following the other subject.**
  The app lets go of the inbox it follows, and follows the one for the other choice, which starts with a snapshot in which every state is worked out again.
  No operation sets the choice, so an app that crashes leaves nothing behind.
- **Review works only for a choice that someone follows.**
  Each choice counts its own followers and its own revisions, and two windows with two choices each get their own.
- **The feeds work while either is followed.**
- **A follow that names no head counts the pushed one.**
- **Nothing new is in the control plane for it**: it is a subject stream as [step 11](../plan.md#what-is-built) built them.

The window of time of "Changed in" is no part of the name: the back end sends every row with its `changed_at`, and the app leaves out what is older.

### The live state of a change

A change is a [subject](#subject-streams) of review, named by its repository and its branch, and followed with the head that counts, as [the inbox](#the-live-state-of-the-inbox) is.
Its live state is its [content](../domains/reviewing.md#content): its heads, the summary of its pull request, its description, its checks and its timeline from its forge, its commits and its files from git, and what is new since my last look.
A change is known while a checkout has its branch, or a forge has an open pull request of it, and it has a pull request or none.

| Message | Says |
|---|---|
| `pull-request-changed` | What the forge says of the pull request now, as a row of the inbox has it, and how old that is. Or that the change has no pull request. |
| `content-changed` | How the forge's part of the content stands now: the description, the checks and the timeline, which come with it when they are others than the ones that the client holds. Or that they are on their way, or were not read, and why. |
| `files-changed` | The commits and the files of the change at its head, with their patches and how I stand with them: what is new in them, and which I viewed. Or that its commits are on their way, or cannot be fetched, and why. For a local head, also the moment it was fetched. |
| `files-marked` | How I stand now with the files that the last `files-changed` said, by their `head` and their `base`: what is new in them, and which I viewed. And the moment that a local head was fetched. |
| `heads-changed` | What the [heads](../domains/changes.md#heads) of the change are now, the local one and the pushed one, each with its commit and when. Beside them, and not among them, how I stand with the change for the head that the stream was followed with: `state`, and `new` when it is known, as a row of the inbox says them, and that the branch was pushed again when my read mark is no ancestor of that head. Also `last_verdict`, as [a row](#the-live-state-of-the-inbox) says it. From [step 17](../plan.md#what-is-built). |
| `threads-changed` | My threads on the change, with [step 23](../plan.md#23-reviews): where each sits now or that it is outdated, its comments with their stamps, and [how each stands](../domains/reviewing.md#stamps). Also when only a place is another one. Or that they are not read yet, or could not be read. Nothing is said of what is still being kept. |
| `left` | The change is no longer known: no checkout has its branch, and no forge has an open pull request of it any more. |

- **Following a change is what makes review work on it.**
  Review reads the forge's part, fetches the head into [its clone](../domains/changes.md#reviews-own-clone) when it is not there, and tells the feed of its forge that the pull request is open: a forge that has to be asked is asked then.
  A change with [no pull request](../domains/changes.md#a-branch-with-no-pull-request) asks no forge: its local head is fetched from the git directory of my clone on the machine.
- **The stream shows the head it is followed with.**
  `unread=pushed` shows what the forge has, and `unread=local` the commits of my clone, the ones not pushed among them.
  A change that has only the other head shows that one, and a follow that names no head counts the pushed one.
  Two clients that follow one change with one head each are each told the files of their own.
- **The read state is directly on the state of the change**, as `state` and `new`, beside `base`, `heads` and `pull_request`, exactly as [a row of the inbox](#the-live-state-of-the-inbox) says them.
  No object wraps it, and `heads` holds the heads alone: a change may know its heads, and a row may not.
- **The state does not say which head counts.**
  The query says it already, and the client knows what it asked for.
  `mark-read` is sent with the commit of the head that the client followed with, or of the one head there is, so what I read is what the dot of the inbox counted.
- **The snapshot holds what review has**, at once: what was kept from the last time, marked with how old it is.
  The messages after it bring what was read since.
- **When the last follower leaves, that work stops.**
  Review keeps what it read for a bounded number of changes, so the next snapshot is there at once.
- **A patch travels once for each head**: what is new in the files that the client holds, and a mark that I set, come as `files-marked`, which repeats nothing of them but the head and the base.
  So does a refresh that finds the same files: `files-marked` has the new `fetched_at`.
  And so does a [local head that did not wait](../domains/changes.md#reviews-own-clone): its files come without `fetched_at`, and with it once its base was read.

A client names a change as the `branch` attachment of a row names it, with the same two keys, so it follows the change of a row without asking anything first.
Every row that names a branch has a change to follow: a change is known without a row, and a row names a branch that a checkout has or that a pull request comes from.

```text
GET /api/review/subjects/change/stream?repository=github.com%2Fcruxy-eu%2Fkomrade&branch=feature%2Freview%2F104-control&unread=pushed
```

```json
{ "message": "snapshot", "run": "9f86d081884c7d65", "revision": 3, "state": {
    "base": "main",
    "state": "unread", "new": 2,
    "heads": { "local": { "commit": "4be1c07f…", "at": "2026-11-28T08:51:40Z" }, "pushed": { "commit": "9f86d081…", "at": "2026-11-28T09:14:02Z" } },
    "pull_request": { "number": 104, "title": "feat(control): operations, errors and live stream", "draft": false, "head_commit": "9f86d081…" },
    "stack": { "position": 1, "size": 2, "id": null },
    "stack_changes": [{ "branch": "feature/review/104-control", "pull_request": { "number": 104, "title": "feat(control): operations, errors and live stream", "draft": false, "checks": { "passed": 6, "failed": 0, "running": 1 } } }, { "branch": "feature/review/105-client", "pull_request": null }],
    "forge": { "id": "github.com", "title": "GitHub", "kind": "forge", "status": { "status": "current", "at": "2026-11-28T09:14:02Z" } },
    "content": { "state": "reading", "last": null },
    "files": { "state": "fetching", "head": "9f86d081…" },
    "threads": { "state": "loading" } } }
{ "message": "change", "revision": 4, "change": { "change": "files-changed", "state": "ready", "head": "9f86d081…", "base": "4be1c07f…",
    "commits": [{ "id": "9f86d081…", "title": "feat(control): the live stream", "author": "Tom", "authored_at": "2026-11-28T09:10:00Z" }],
    "files": [{ "path": "src/stream.rs", "old_path": null, "status": "modified", "binary": false, "added": 32, "removed": 14, "patch": "diff --git a/src/stream.rs b/src/stream.rs\n…" }],
    "marks": { "since": { "state": "comparing" }, "viewed": [] } } }
{ "message": "change", "revision": 5, "change": { "change": "files-marked", "head": "9f86d081…", "base": "4be1c07f…",
    "since": { "state": "compared", "files": [{ "state": "new", "added": [{ "start": 12, "count": 3 }], "removed": [] }], "left": ["src/old.rs"] }, "viewed": [] } }
{ "message": "change", "revision": 6, "change": { "change": "content-changed", "state": "read", "last": { "is": "another",
    "at": "2026-11-28T09:14:05Z", "head_commit": "9f86d081…", "opened": { "by": "tom", "at": "2026-11-28T08:52:00Z" }, "description": { "text": "It carries …", "shown": "whole" },
    "checks": { "state": "known", "checks": [{ "name": "CI / test", "state": "passed", "url": "https://…" }], "left_out": 0 },
    "timeline": { "entries": [{ "by": "tom", "at": "2026-11-28T09:10:00Z", "what": "commit", "commit": "9f86d081…", "title": { "text": "feat(control): the live stream", "shown": "whole" } }], "left_out": 0 } } } }
{ "message": "change", "revision": 7, "change": { "change": "pull-request-changed", "base": "main", "pull_request": null, "stack": null, "stack_changes": [], "forge": { } } }
{ "message": "change", "revision": 8, "change": { "change": "files-changed", "state": "no-pull-request" } }
{ "message": "change", "revision": 9, "change": { "change": "left" } }
```

- **Each message says one part, whole.**
  `pull-request-changed` holds what the inbox says of the change: its pull request as a row carries it, or `null`, the branch it is compared with, its place in its stack, and the forge of its repository as the source of the inbox it is, with how current it is.
  `stack_changes` is that stack: every change of it that review knows, itself among them, from the trunk up, and empty when it is in none.
  The `checks` of a pull request are `null` there too when its forge did not say them.
  The place counts them, but for a stack that the forge keeps, which can have more.
  The state holds the same keys, and one more for each part that a later step brings.
- **`content` is the forge's part**: how it stands by its `state`, and in `last` what the forge said last, or `null`.

  | `state` | Means |
  |---|---|
  | `no-pull-request` | No forge knows a pull request of the change. |
  | `reading` | It is on its way. |
  | `read` | The forge said it. |
  | `not-read` | The forge did not say it when it was last to be read, and `why`: `{ "why": "no-pull-request" }`, or `{ "why": "not-answered", "error": "unreachable", "reason": "timed out" }` with the error of the forge as the inbox has it. |

  `last` says `at`, when it was read, and `head_commit`, the head that the forge had then: the checks are of that one, and the change may be at another commit.
  `opened` says who opened it, or `null` when that account is gone, and when.
  Its `checks` are `known`, or `not-said`, which is not that there are none.
  `left_out` counts the checks and the entries that the forge did not name or that I may not read, and of the timeline the older ones too.
  An entry of the timeline is a `push`, a `commit`, a `comment`, a `review` or a `merge`, by its `what`, in the order of the forge.
  A client that does not know a `what` shows the others.
- **What the forge said travels once.**
  `content-changed` says the `state`, and a `last` of its own: `{ "is": "nothing" }`, `{ "is": "same", "at": "…" }` when it is what the client holds, or `{ "is": "another", … }` with all of it.
  So a delivery of the forge, a refresh and a forge that does not answer send no text again.
- **A long text is cut, and says so**: each text of the forge is `{ "text": "…", "shown": "whole" }`, or `cut` when it is only its beginning.
  A description has 64 KiB at most and a text of the timeline 16 KiB, so a change stays small enough for one message.
  All of it is on the page of the entry, or on that of the pull request.
- **The numbers next to the checks are those of the checks**: the `checks` of `pull_request` are the forge's own count, as the row has them, with the older runs of a check that ran again, or `null` when the forge did not say them.
  A client that shows the checks one by one counts these.
- **`files-changed` says how the commits and the files stand**, by its `state`.

  | `state` | Means | Carries |
  |---|---|---|
  | `no-pull-request` | Nobody names a head to read: no forge knows a pull request of the change, and no checkout says the commit that it has its branch at. | Nothing. |
  | `no-base` | The change has a local head alone, and no checkout says which branch to compare it with. | The head. |
  | `fetching` | The commits of the head are on their way. | The head. |
  | `ready` | They are there. | The head, the commit it is compared with, each commit, and each file with its path, its old path when it moved, what happened to it, its lines added and removed, and its patch. And how I stand with the files, as `marks`. For a local head also `fetched_at`, when review fetched it from the checkout: a pushed one is as old as what its forge said. |
  | `too-large` | They are there, and the diff has more than 16 MiB, so it is not sent. Everything else of the change is. | The head. |
  | `unavailable` | They are not there. | The head, and why: `unreachable`, `ref-not-found`, `head-not-found`, `not-configured`, `no-merge-base`, `failed`, or `switched-off` when I switched off the forge that has them. |

  The patches of the files, one after the other, are the diff of the change as git writes it.
  Review asks its clones when someone starts to follow the change, when the head that it shows moves while it is followed, when that head is compared with another branch, and when I refresh, since the branch that it is compared with can have moved.
  Such a refresh leaves the files on the screen until the answer is there, and when it fails too.
  Review reads a diff that is `too-large` again when the head moves or is compared with another branch, and not on a refresh.
  While one is on its way, another refresh does not ask again.
- **How I stand with the files is `since` and `viewed`**: what is new [since my last look](../domains/reviewing.md#new-since-my-last-look), and the path of each file that I [viewed](../domains/reviewing.md#viewed-mark) as it is now.

  | `state` of `since` | Means | Carries |
  |---|---|---|
  | `never-seen` | All of it is new: I have not seen the change, so there is no seen mark to take back. | Nothing. |
  | `lost` | All of it is new: I have seen the change, and review's clone lost what I saw. | Nothing. |
  | `comparing` | It is being worked out, and comes with the next `files-marked`. | Nothing. |
  | `compared` | It is known. | `files`, one for each file and in their order: `same`, or `new` with the runs of lines that are new, the added ones by their numbers in the file after the change and the removed ones by those before it. And `left`, the path of each file that left the change. |

  The files never wait for it: they come as `comparing`, and what is new in them follows.
  How each file stands goes by their order, so a `files-marked` for another head or another base than a client holds changes nothing for it.
- **A patch travels once on a stream**: with the snapshot when review holds the files already, and with one `files-changed` otherwise.
  A client that follows the same change again gets it again with its snapshot.
- **After `left` the stream stays open.**
  Nothing comes on it until the change is known again, and then each part comes whole.
  A client that opens the stream of a change that is not known gets no snapshot: the stream [ends and says so](#a-subject-stream-over-a-websocket).
- **A change counts its own revisions**, and goes on counting when it leaves and comes back.
  Its revision moves when its followers are told something, and a snapshot names the revision of what they were last told, so a follower drops from its backlog what its snapshot holds already, and a stream that opens later never takes a change of an earlier one for news.
- **Review hands each forge the pull requests that someone follows**, the whole set each time it changes.
  A change with no pull request is in no set.

The live stream is not the [event bus](events.md).
The stream carries review's state to its clients, and the bus carries what happened between features inside the daemon.

## Workspaces on the control plane

`komrade_workspaces_api` holds what [workspaces](../domains/workspaces.md) say over the control plane.

### The operations of workspaces

| Operation | Does | Error |
|---|---|---|
| `propose-workspace` | Says what a few words would be as a workspace, up to three things, the best first, and changes nothing: `new` with its address, its branch, its repositories and [what it starts from](#the-operations-of-workspaces) in each, `checkout` of a branch that is there, with how it stands in each, `open` for a workspace that is there, and `checked-out-at` for a worktree that nobody adopted. For a number or a link of a pull request or an issue it asks review: `of-item` says what that is and what it would make, one for each repository that has the number, and `refused` one that no workspace starts from. `none-found` says why a number is nothing, as `no-item`, `not-looked-up`, `forge-switched-off` and `no-forge` do, and what follows it takes the number as a name. For words, `of-item` and `refused` also list the open pull requests and issues that have every one of them in their titles, after what the words are as a name. `"ask": "known"` asks no forge and answers from what review knows, and a question without `ask` asks those that are switched on. A forge that is switched off is asked only with `"ask": "once"`, for that question alone. It waits for no other request. | As `start-workspace`, `of-other-project` and `of-no-project` for a link, `no-repository-called` and `no-reference` for a number or a link that names nothing, and `no-branch-name` for a name that git refuses. |
| `list-branches` | The branches of every repository of a project, as last fetched, and the base of a workspace in a folder of it when I name none. | As `start-workspace`. |
| `start-workspace` | Starts a workspace in a project, or in a folder of it, from a prompt, on a branch named after that, on a `new` one that I name, or on an `existing` one as it is. It answers once the worktrees are made, which takes minutes when a repository is cloned first. | What cannot be started, and why. `on-other-hub` names the machine that is the hub of the project, which the daemon does not reach yet. `not-started` left no worktree: what was made is taken back, and the reason names the directory of the workspace when that stays. After `not-finished` the workspace is there and unfinished, and the reason says what is left. |
| `add-repository` | Adds [another repository](../domains/workspaces.md#adding-a-repository) of the project to a workspace: a worktree next to the others, on the branch of the workspace. It answers once that is made, which takes minutes when the repository is cloned first. | `unknown-workspace`, `unreadable`, `on-other-machine`, `has-ended`, and `is-unfinished` while something else is being made there. `unknown-repository` for one that is not the project's, `has-repository`, `is-worktree` when the directory of the workspace is a worktree itself, `checked-out-at` for a branch that another worktree has, and `path-taken` when something is where the worktree goes. After `not-started` the workspace is as it was. After `not-finished` it has the repository without its worktree, and the same operation goes on with it. |
| `adopt-worktree` | Makes a discovered worktree, by its path, a workspace, under the name I set or the proposed one. One that is not known is [looked for](../domains/workspaces.md#how-a-worktree-is-found) first, which takes as long as the search. | What cannot be adopted, and why: a name that is taken, a path that gives no name. `unknown-worktree` when there is none, and `not-read` when a directory there cannot be read. After `sessions-not-kept` the workspace is there, and it was not kept yet that its sessions are part of it. |
| `rename-workspace` | Gives a workspace another `title`, on one line. Its name, its address and its directory stay. | `unknown-workspace`, `unreadable`, `no-title`, `title-too-long` for more than 60 characters, `control-character`, or `not-kept`. |
| `archive-workspace` | Removes the worktrees of a workspace, and keeps its branches and its record. | `consent-needed`, with each worktree that holds work that would be lost, or that holds another git repository, or whose work cannot be read, or that is not found while it is [not certain](../domains/workspaces.md#what-was-cut-off) that it is gone, or that lost its `.git` and holds files, and with each session whose agent works. `found-again`, or `not-ended`. |
| `remove-workspace` | Removes the worktrees and the record. | The same. |
| `forget-workspace` | Drops [a record that cannot be read](../domains/workspaces.md#a-record-that-cannot-be-read), and touches nothing else. | `readable` for one that can be. |
| `remove-worktree` | Removes a [discovered](../domains/workspaces.md#removing-a-worktree) linked worktree, by its path. | `is-clone` for a clone, `is-workspace` for a workspace, `holds-workspace`, `holds-sessions`, or `consent-needed`. |
| `remove-clone` | Removes a whole discovered clone, with every branch in it. It answers with what is `left` when not all of it could be deleted. | The same, and `is-no-clone` for anything else. |
| `clean-build-directories` | Removes the [build directories](../domains/workspaces.md#build-directories) of a worktree that is in the tree, by its path, and answers with how many `bytes` went, and which were `kept` because a repository is in them. | `unknown-worktree`, or `not-cleaned` with why. |
| `place-tab` | Opens a tab of a workspace in a pane, opens one again that was closed, or moves one: `in` a pane, in front of the tab `before` or last, or into a new pane `beside` one or `beside-all`, on the `way` it says. Like the two below, it answers with `run`, `revision` and the [`layout`](#the-live-state-of-the-layouts) as it is then, with the current revision when it changed nothing, and waits for no other request, and `sessions` says which sessions of the workspace the client knows of. | `unknown-workspace`, `not-loaded`, `unavailable`, `unknown-pane`, `session-ended`, `unknown-tab` for a kind that the daemon does not know, `too-many-panes`, `too-many-tabs`, `session-id-too-long`, and `not-read` when what was kept of the layouts cannot be read, also not when it is tried again for this change. |
| `close-tab` | Closes a tab. A session runs on without it. | As `place-tab`. |
| `share-split` | Gives the first side of a split another share of it, in millionths. | As `place-tab`, `unknown-split`, and `bad-share` for nothing or all of it. |

```json
{ "operation": "start-workspace", "project": "platform", "folders": ["0.19"], "prompt": "Fix the inbox", "placement": "anywhere" }
{ "operation": "add-repository", "workspace": "platform/0.19/fix-inbox", "repository": "github.com/acme/widgets" }
{ "operation": "remove-workspace", "workspace": "platform/0.19/fix-inbox", "consent": {
    "lose_work": ["/git/platform/0.19/fix-inbox/gizmos"], "forget": ["/git/platform/0.19/fix-inbox/docs"],
    "end_sessions": ["a1b2c3d4"] } }
{ "error": "consent-needed", "workspace": "platform/0.19/fix-inbox",
  "work": [{ "path": "/git/platform/0.19/fix-inbox/gizmos", "uncommitted": 2, "unpushed": 1, "only_tagged": 0,
             "merged": { "is": "not-answered", "reason": "the forge cannot be reached: no network" } }],
  "nested": [{ "path": "/git/platform/0.19/fix-inbox/gizmos/target/other", "uncommitted": 0, "unpushed": 1, "only_tagged": 0 },
             { "path": "/git/platform/0.19/fix-inbox/gizmos/target/broken", "not_read": "not a git repository" }],
  "worktrees": ["/git/platform/0.19/other-fix"],
  "not_read": [{ "path": "/git/platform/0.19/fix-inbox/web", "reason": "its clone is gone" }],
  "not_found": [{ "path": "/git/platform/0.19/fix-inbox/docs", "reason": "its clone may be in `/git/platform/docs`, which cannot be read" }],
  "working": [{ "id": "a1b2c3d4", "terminal": "platform/0.19/fix-inbox/claude" }],
  "may_work": [{ "id": "e5f6a7b8", "terminal": "platform/0.19/fix-inbox/docs" }],
  "unfinished": "removing" }
```

- **A proposal says which branch is meant, where a clone and its `origin` both have one of that name.**
  `starts_from` of `new` lists the base in each repository that has it, and `stands` of `checkout` the branch in each: `{ "repository": "github.com/acme/platform", "branch": "release/0.19", "standing": { "both": { "ahead": 0, "behind": 3 } } }`.
  `standing` is `not-on-origin` or `on-origin-alone` when one of the two alone has it.
  A repository that is missing in `starts_from` starts from its default branch, or is cloned first.
- **`refused` of a proposal says why what I typed itself comes to nothing**, in the form of the error, when it does not.
  The `proposals` next to it are only like my words, so a client lists them and starts none that I did not choose.
- **An operation on a workspace is answered with it**, as the live state says it, and a removed one as it was last.
  One that ended though a worktree was not found lists where, as `nothing_at`.
  One with files that lost their `.git` lists where they stay, as `files_at`.
  One whose commits are on no remote but [were merged](../domains/workspaces.md#the-life-of-a-workspace) lists each such worktree with its pull request, as `merged`: `[{ "path": "/git/platform/0.19/fix-inbox/gizmos", "pull_request": 12 }]`.
  One whose directory stays, because something else than its worktrees is in it, says which and why, as `left`: `{ "path": "/git/platform/0.19/fix-inbox", "reason": "it holds `notes`" }`.
- **An alias of a project finds it** wherever an operation names a project or a workspace.
- **Archiving and removing give up only what `consent` names**, by the path of each worktree and of each repository in one, and by the ID of each session.
  `lose_work` covers what `work`, `nested`, `worktrees` and `not_read` list, `forget` what `not_found` and `without_git` list, and `end_sessions` what `working` lists; each may be missing, and so may `consent`.
  `nested` lists every other git repository or worktree in the worktrees, ignored or not, with its own work, or with `not_read`, which says why that is not known.
  A folder there that a workspace names and that is no git repository is listed too, with that workspace as `folder_of`: its files go, and what is in them is not known.
  `worktrees` lists every worktree somewhere else that would lose its clone, because that is nested in one of these worktrees or is a submodule's.
  `without_git` lists each worktree that holds files and lost its `.git`, by its path: it is forgotten, and the files stay.
  `only_tagged` counts the commits that only a tag holds, and that a remote may have.
  `merged` says whether the branch of a worktree in `work` was merged at the commit that is checked out: `merged` with its `pull_request`, and then `unpushed` does not count those commits, `not-merged` with the `repository` and the `branch` that were asked about, `not-answered` with the `reason`, or `no-forge`.
  It is missing when none of the worktree's own commits is in the way.
  Naming a worktree does not name what is nested in it, and what changes later in a path that was named is covered.
  Another workspace in a worktree, or among `worktrees`, is `not-ended`, whatever the consent.
- **`working` lists the sessions of the workspace whose agents work**, and `may_work` those that had an agent of which nothing is known now.
  Only those of `working` have to be in `end_sessions`, so `may_work` never comes alone.
  A client that asked me about both puts both in it: then one of `may_work` that turns out to work is no news.
  `komrade stop` puts the session that it runs in there from the start.
  A client that does not know `working` reads `consent-needed` with nothing to agree to, or with the work alone, and its next try is refused again: nothing ends.
- **`remove-worktree` and `remove-clone` take the paths to agree to as `lose_work`**, and answer `consent-needed` in the same form.
  For a clone `worktrees` also lists those that the clone itself has elsewhere.
  Which of the two was asked says whether a whole clone goes, and a client has me type its name first.
- **They take the sessions that may end with it as `end_sessions`**, by their IDs, and each session there has to be named, whatever its agent does.
  `holds-sessions` lists every session there, `[{ "id": "a1b2c3d4", "terminal": "by-hand" }]`, when one of them is not named, and then none ended.
  It comes after `consent-needed`, because the sessions are looked at last.
- **`not-removed` says what happened before it**: `ended` lists the sessions that ended, in the form of `holds-sessions`, and `files` is `maybe-not-all` when some may be gone.
  Each is missing when nothing did.
- **`not-loaded` and `unavailable` may name another project** than the one of the worktree: it may be a workspace of that one.
- **`left` says where the rest of a clone is, and why**: `{ "path": "/git/platform/.main.cloning-x1Yz", "reason": "Permission denied" }`.
- **`consent-needed` says everything at once**, also what was agreed to already, so one more try with its paths and its sessions is enough when nothing changed.
  A list that is empty is missing.
- **`unfinished` of `consent-needed` says that an earlier end is not finished**, `archiving` or `removing`.
  The daemon goes on with it by itself, at the latest at its next start, also when I do not agree now, so a client says that in its question.
  It is missing when there is none.
- **Every worktree is looked at before anything is removed**, and one that is refused keeps the others.
- **No consent stands for another.**
  To lose the work is not to cut off an agent, nor the other way around.
  A worktree to `forget` that is there after all stays: the answer is `consent-needed` when it holds work, or `found-again` when it holds none.
  One in `lose_work` that is not found is not forgotten.
- **An operation goes on when its client stops waiting**, and the live state says what comes of it.
- **`archive-workspace` and `remove-workspace` end every session of the workspace first**, one whose agent works only when `end_sessions` names it.
  After `consent-needed` and `found-again`, as those are answered before anything goes, every session still runs.
  A session that is not part of the workspace, with its directory in the workspace's, is named in `not-ended`, and then no session ended.
  An agent that begins to work after the sessions were read, and that `end_sessions` does not name, is answered with `consent-needed` too, with everything else that I agreed to, and no session ended.
  In both cases the workspace is [as it was before](../domains/workspaces.md#the-life-of-a-workspace).
  When a session does not end, or not within 30 seconds, the answer is `not-ended`, with the reason, every worktree is still there, and the workspace is unfinished.
  The reason says that too: asking again goes on with the end, and so does the next start of the daemon.
  A tmux session that I started there by hand goes on, and the answer does not name it.
- **`archive-workspace` and `remove-workspace` take the `caller` as `end-session` does**, when they are in a tmux session.
  When it is one of the workspace, it ends after the others, and its clients go to the lobby right before that.
  So whoever asks from inside still hears `consent-needed`, and that another session did not end.
  They hear nothing that comes later, because they end with their tmux session: the live state has it, as the `reason` of `unfinished`.
- **`not-ended` lists the `worktrees` that were not removed**, when one of them stayed after the sessions had ended: that one, and those after it, which were not tried.
  It is missing when something else kept the workspace from ending.
- **`komrade workspace rename`, `archive`, `rm` and `forget` call `rename-workspace`, `archive-workspace`, `remove-workspace` and `forget-workspace`**, and `komrade stop` calls `remove-workspace`.
  HQ calls `place-tab`, `close-tab` and `share-split`, and the session picker `remove-worktree`, `remove-clone` and `clean-build-directories`.
- **A daemon whose fleet does not run answers `503`** to each of them: which projects there are is not known.
  It logs why, and serves everything else.

```json
{ "operation": "remove-workspace", "workspace": "platform/0.19/fix-inbox", "caller": {
    "terminal": "platform/0.19/fix-inbox/claude", "lobby": { "command": "komrade session pick", "directory": "/home/me" } } }
```

```json
{ "error": "not-ended", "workspace": "platform/0.19/fix-inbox", "reason": "…", "worktrees": ["/git/platform/0.19/fix-inbox/docs"] }
```

### Starting a workspace with its session

`start-workspace-with-session` makes a workspace and then starts a session in it, so that no client does the two steps itself.
It is the one operation of the feature `start`, which has no live state and which nobody may follow.

| Key | Holds |
|---|---|
| `workspace` | What `start-workspace` takes. |
| `runs` | What the session runs: `shell`, a `command`, or an `agent` with its model and its first message. |

```json
{ "operation": "start-workspace-with-session",
  "workspace": { "project": "kp", "prompt": "Inbox stays empty" },
  "runs": { "kind": "agent", "agent": { "cli": "claude", "message": "github.com/acme/platform#12: Inbox stays empty" } } }
```

- **The answer has both**: the `workspace` and the `session`.
- **`not-made` says why there is no workspace**, or why it is not finished, and no session was started.
  Its `why` is the error of `start-workspace`.
- **`no-directory` has the `workspace`, which stays**: this machine has no directory of it to start a session in.
- **`session-not-started` has the `workspace`, which stays**, and its `why` is the error of the session.
  After `command-not-started`, `command-not-known` and `agent-not-started` the session is there too, and after `not-known` it may be.
- **The first message is what the client sends**, and not the prompt of the workspace: for an issue that is its title alone.
  The daemon keeps the message nowhere.
- **Both steps go on when the client stops waiting.**
- **Nothing is tried again**, also not by the next daemon when this one stops between the two steps.

A workspace without a session is `start-workspace` alone.

### The live state of workspaces

The live state is the tree of every project that the daemon is the hub of.

```json
{ "projects": [
    { "name": "platform", "status": "ready", "workspaces": [],
      "discovered": [{ "path": "/git/platform/gizmos", "kind": "clone", "repository": "github.com/acme/gizmos", "branch": "main", "proposed": "platform/gizmos" }],
      "folders": [{ "name": "0.19", "discovered": [], "folders": [], "workspaces": [
        { "address": "platform/0.19/authz", "title": "Fix authz", "placement": "anywhere", "machine": "laptop", "directory": "/git/platform/0.19/authz",
          "repositories": [{ "repository": "github.com/acme/gizmos", "branches": ["authz"] }],
          "worktrees": [{ "path": "/git/platform/0.19/authz/gizmos", "kind": "linked", "repository": "github.com/acme/gizmos", "branch": "authz" }],
          "unfinished": { "work": "removing", "reason": "…" } }] }] }],
  "search": "again",
  "outside": [{ "path": "/git/cruxy/hq/main", "kind": "clone", "repository": "github.com/cruxy-eu/hq", "branch": "main",
    "configured_project": { "name": "cruxy/hq", "aliases": ["cx/hq"], "directory": "/git/cruxy/hq" } }] }
```

| Message | Says |
|---|---|
| `project-changed` | What one project is now, whole: its status, its workspaces, its discovered worktrees and its folders. |
| `project-removed` | The project is not in the tree any more. |
| `outside-changed` | The worktrees below the directory of no project, every one. |
| `search-changed` | How far the `search` is now, after everything that it found. |

- **`search` is `first` until everything was searched once, and `again` while it is searched because somebody [began to follow](../domains/workspaces.md#how-a-worktree-is-found).**
  It is missing when the tree is what was found last.
- **The `status` of a project is `reading`, `ready` or `unavailable`**, the last with why: what was kept of it could not be read, or its directory cannot be, or is empty and had something.
- **`repositories` is what was kept, and `worktrees` what was found.**
  A worktree that I deleted by hand is not in it.
- **`can_join` lists the repositories of the project that [can join](../domains/workspaces.md#adding-a-repository) the workspace now**: `["github.com/acme/widgets"]`.
  It is missing when there is none, as in a workspace whose directory is a worktree itself, one that is archived, and one that is unfinished.
  Where adding one failed halfway it lists that one alone.
  A client offers what it lists, and works out nothing itself.
- **`archived_at` is on an archived workspace**, which a client leaves out of its list.
- **`unfinished` says what is being done to the worktrees**: `making`, also while a repository joins, `archiving` or `removing`, with a `reason` once a try failed.
- **`unreadable` lists the records that cannot be read**, each with its `address`, its `directory` when that is known, and the `reason`.
  It is missing when there is none.
- **`outside` lists [the worktrees in no project](../domains/workspaces.md#the-worktrees-in-no-project)**, each with its `configured_project`: the entry of `[projects]` it is of, which is no project of the fleet, and is missing when it is in none.
  Both leave with `[projects]`.
- **What a project is, its factory, its aliases and its directory, and the hub of its factory, `fleet` says**, and not this.

### The live state of build directories

`build-directories` is a subject of `workspaces`, named by a project: `GET /api/workspaces/subjects/build-directories/stream?project=platform`.
Without a `project` it is those of the worktrees in no project.
Its state is what the build directories of each worktree take, together and each by itself, as far as it was measured.

```json
{ "worktrees": [{ "path": "/git/platform/0.19/authz/gizmos", "bytes": 7516192768,
    "directories": [{ "path": "target", "bytes": 7516192768 }] }] }
```

| Message | Says |
|---|---|
| `measured` | What those of one worktree take now, by its `path`, in `bytes`, and what each of its `directories` takes, by its path in the worktree. |
| `gone` | Nothing is known of the worktree at `path` any more: it went, or it could not be measured. |

- **They are measured only while somebody follows**, so a client follows while I can see the sizes, and stops after.
- **They are no part of the tree**, because measuring takes long and reads every build directory from the disk.

### The live state of the layouts

`layouts` is a subject of `workspaces`, and there is one for all of them: `GET /api/workspaces/subjects/layouts/stream`.
Its state is [how the tabs of each workspace are laid out](../domains/workspaces.md#its-tabs-and-panes), for those that somebody laid out.

```json
{ "layouts": [{ "workspace": "platform/0.19/authz",
    "root": { "split": { "id": 3, "direction": "across", "share": 500000,
      "first": { "pane": { "id": 1, "tabs": [{ "tab": "session", "id": "a1b2c3d4" }] } },
      "second": { "pane": { "id": 2, "tabs": [{ "tab": "changes" }] } } } },
    "closed": ["e5f6a7b8"] }] }
```

| Message | Says |
|---|---|
| `layout-changed` | The whole `layout` of one workspace, as it is now. |
| `layout-removed` | The `workspace` was removed, and its layout with it. |
| `layouts-read` | What was kept could be read after all: all the `layouts`, in place of what the client had, and `not_read` is gone. |

- **A workspace that is missing has the default one**: one pane, `1`, which names no tab.
- **A `share` is what the `first` side takes, in millionths.**
- **A session that is neither named nor `closed` is shown where the daemon will place it**: the client works that out with the rule in `komrade_workspaces_api`.
- **A client shows no tab for a session that it does not have**, nor for a kind of `tab` that it does not know, and no pane with nothing else.
- **The snapshot comes once what was kept was read, or could not be.**
  `not_read` then says why it could not, next to `layouts`, which is empty: that is not to say that nobody laid out any.
  The next change has it read again, and `layouts-read` comes before what that change did.
- **A daemon that is older serves no such subject.**
  The client then keeps its layouts to itself, for as long as it runs.

### The live state of the files of a worktree

`worktree-files` is a subject of `workspaces`, named by a worktree of the tree: `GET /api/workspaces/subjects/worktree-files/stream?path=/git/platform/main`.
Its state is the files that git tracks there.
A path that is no worktree of the tree is not known, so no client can have another directory read.
One that the tree has a moment after it was asked for is read from then on.

```json
{ "files": "listed", "paths": ["Cargo.toml", "src/lib.rs"], "left_out": 0 }
```

| `files` | Means |
|---|---|
| `reading` | They are being read for the first time. |
| `listed` | These are the `paths` below the worktree, in the order of their bytes, and `left_out` says how many more there are. |
| `unavailable` | They cannot be read, for the `reason` it says. |

| Message | Says |
|---|---|
| `moved` | Which files are `added` and which are `gone` since the last list, and how many are `left_out` now. |
| `stated` | The whole `list`, when it is not told by what came and went. |

- **The index of git says which files there are**, so an ignored file is none.
  *Assumed*: a file that I made is listed once it is added to git, and one that I deleted until git knows.
  One that a sparse checkout leaves off the disk is listed too, because git tracks it.
- **An index that is not there, or that is not whole, is `unavailable`**, and never a list without files.
  git lists what is left of one that was cut off, so the daemon compares its checksum first.
  It is read again when git writes it.
- **The index is watched, and no working tree is.**
  git replaces the index by renaming a new one to it, so what is watched is the directory it is in: for a linked worktree its own one in the git directory of the clone.
  It is read while somebody follows, when it was written and git has settled for half a second, and with each search of the projects.
- **It is one subject for each worktree**, not for each workspace: a worktree in no workspace has files too, and what changes in one repository sends nothing of another.
- **A symbolic link is one file**, and is never followed.
  *Assumed*: a submodule is not listed.
- *Assumed*: **a worktree lists 100,000 files at most, and 8 MiB of paths**.
  The first by path are listed, and the others are counted in `left_out`, as is a file whose path is no UTF-8: it takes none of the others with it.
- **It says nothing of what is in a file.**

## The fleet on the control plane

Every daemon mounts `fleet`.
Next to its [directory](../domains/fleet.md#the-fleet-directory) it serves two things that need no directory: pairing with other machines, and the health of the daemon.
Both are served also when the directory cannot be read.

### The machines of the fleet

The live state of `fleet` says under `mesh` how the machine of the daemon stands on [the mesh](fleet.md#the-mesh-iroh).

```json
{ "state": "joined", "id": "3f…", "machines": [
  { "name": "devbox", "id": "9a…", "outbound": true, "inbound": false }
] }
```

| `state` | Means |
|---|---|
| `joined` | The daemon is on the mesh, with the public key `id`, and knows these `machines`. |
| `local` | It has no `[daemon] relay_url`, so it connects to no machine and none connects to it. |
| `joining` | It is joining, and serves everything else already. |
| `not-joined` | It could not join, for the `reason` it says, and runs without the mesh until it is started again. |

- **Trust goes one way**, as [trust and pairing](fleet.md#trust-and-pairing) says, until [step F1](../plan.md#f1-one-trust-list).
  `outbound` says that this machine added the other one and may reach it, and `inbound` that the other one added this machine and may connect.
- **A paired machine is not in `machines` of the directory.**
  A machine there can be the hub of a factory, and a paired one cannot, until F1 brings the two together.
- **The change is `mesh-changed`**, with the whole `mesh`: the daemon joined, or a machine was paired, also when the other side did it, or removed.
  An edit of `machines.toml` by hand, also one that makes or deletes it, is seen once somebody asks for the machines.
- **A machine that is being added is there from when it is asked**, and is gone again when it does not pair.
  That takes back only what adding it changed: a machine that I removed meanwhile stays removed, one that another attempt added stays, and one that added this machine may still connect.
- **The live state never says whether a machine answers.**
  Nothing asks at an interval, so `list-machines` asks when it is asked.

| Operation | Does | Answers |
|---|---|---|
| `pair-machine` | Hands out a ticket that one other machine can pair with, once. The one before it no longer pairs. | `{ "ticket": "komrade…", "expires_in_secs": 600 }` |
| `add-machine` | Pairs with the machine that handed out the `ticket`, and knows it as `name`. This machine reaches it, and does not let it in. | The machine. |
| `list-machines` | Asks each machine that this one added whether it is there. | The machines, each with its `reach`: `answers`, `silent`, or `not-asked` for one that this machine did not add. |
| `remove-machine` | Forgets the machine called `name`, which may not connect any longer. | The machine as it was. |

| Error | Of | Means |
|---|---|---|
| `off-mesh` | All four | The daemon is not on the mesh. `mesh` says why, as the live state does: `{ "error": "off-mesh", "mesh": { "state": "local" } }`. |
| `relay-silent` | `pair-machine` | The relay does not answer, so no machine would find this one. |
| `not-a-ticket`, `own-ticket` | `add-machine` | The text is no ticket, or this machine handed it out itself. |
| `name-taken` | `add-machine` | Another machine has the `name`. |
| `unreachable` | `add-machine` | The machine did not answer in time. The same ticket can be tried again. |
| `refused` | `add-machine` | The machine refused, for the `reason` it gave. |
| `unreadable` | `list-machines` | `machines.toml` cannot be read, and nobody is let in while that is so. |
| `unknown-machine` | `remove-machine` | No machine has the `name`. |
| `not-kept` | `add-machine`, `remove-machine` | `machines.toml` could not be written, so nothing changed. |

A ticket is a secret: whoever has it can pair.
It is in the answer that hands it out and in the request that uses it, and never in the live state or in a log.

### The health of the daemon

How the daemon is doing is a subject of `fleet`, of the kind `daemon`, named by nothing: `GET /api/fleet/subjects/daemon/stream`.
It is part of `fleet` because the fleet says what each machine last said, and every daemon mounts it.
It is a subject and no part of the directory, so that a daemon whose directory cannot be read still says how it is doing, and whoever follows the directory is not told of each change of it.
A feature of its own would hold two fields.

```json
{ "activity": "active", "github_polling": true }
```

- **`activity` is `active` or `idle`**, as [active and idle](fleet.md#active-and-idle) says.
  A daemon that is not running answers nothing, which is how a client knows.
- **Following it does not count as activity.**
  It keeps no daemon active and starts no polling, however long the stream is open: the menu bar item holds it open all day.
- **Its change is the whole health again**, also when the daemon goes idle by itself.
- **`change-polling` changes one thing of what is polled**, and answers the health after that.
  Its `change` is `start`, `stop`, `enable-github` or `disable-github`: `{ "operation": "change-polling", "change": "stop" }`.
  `start` and `stop` make the daemon [active or idle](fleet.md#active-and-idle), and the other two switch GitHub [on or off](../domains/changes.md#a-forge-that-is-switched-off).
  The daemon [keeps](fleet.md#where-that-is-kept) the change before it answers.

## The features

Every feature of the target, with the group of its crates under `crates/`.
Each has the same parts: a sans-IO core, its `api`, its `server` and its `client`, as [crates](crates.md) says.
`start` is not among them: it [puts operations of two features together](crates.md#principles), and the daemon carries it out itself.

| Feature | Crates | Mounted on | Live state | Subjects | Operations, for example |
|---|---|---|---|---|---|
| `fleet` | `komrade_fleet` | Every daemon | The [fleet directory](../domains/fleet.md#the-fleet-directory), with what each machine last said and since when. Built: this machine, the factories, the projects, and [how this machine stands on the mesh](#the-machines-of-the-fleet). | `daemon`: [how the daemon is doing](#the-health-of-the-daemon). | `declare-factory`, `change-factory`, `remove-factory`, `declare-project`, `change-project`, `remove-project`, `pair-machine`, `add-machine`, `list-machines`, `remove-machine`, `change-polling`. Later `declare-komrade` |
| `workspaces` | `komrade_workspaces` | The hub of a factory, and the machine of a workspace for its directory and its worktrees | The tree of every project: its workspaces, their stacks and their worktrees. | `build-directories`: [what the build directories take](#the-live-state-of-build-directories) in one project. `worktree-files`: [the files](#the-live-state-of-the-files-of-a-worktree) of one worktree. `layouts`: [how the tabs are laid out](#the-live-state-of-the-layouts) in every workspace. | `propose-workspace`, `list-branches`, `start-workspace`, `add-repository`, `adopt-worktree`, `rename-workspace`, `archive-workspace`, `remove-workspace`, `remove-worktree`, `place-tab`, `close-tab`, `share-split` |
| `sessions` | `komrade_sessions` | Every machine, for the sessions it runs. A hub follows it on the machines of its workspaces. | The sessions of the machine: each with its place, its name, whether it is live, its agent and its status. | `terminal`: the terminal of one session, as a [byte stream](#byte-streams): its bytes out, and my keys and the size of my pane in. | `start-session`, `start-session-with-agent`, `report-agent`, `end-session`, `rename-session`, `set-main-session`, `prune-sessions`, `start-terminal`, `start-shell`, `open-terminal`, `read-terminal`. Later `start-agent` |
| `walkie-talkie` | `komrade_walkie_talkie` | The hub of a factory, and the home of a Komrade | My mailbox: what I did not read. It is for me alone, and a session that follows it is refused. | `messages`: where the newest message of [a scope](../domains/walkie-talkie.md#listening) is, for me alone. | `send`, `reply`, `check`, `wait-for-mail`, `messages`, `mark` |
| `questions` | `komrade_questions` | Every machine, for the sessions it runs | [The list](../domains/questions.md): what agents ask me, who stands still in a terminal, how the last questions ended, and whether what is asked and decided now is [kept](../domains/questions.md#what-is-kept). It is for me alone, and a session that follows it is refused. | None. | `ask`, `wait-for-answer`, `took-answer`, `find-question`, `dialog-opened`, `dialog-ended`, `answer`, `read-question`, `read-log`, `delete-question` |
| `orchestration` | `komrade_orchestration` | The hub of a factory | The missions of the factory, and the gates that wait. | `board`: the board of one factory, its tasks in columns. | `start-mission`, `add-task`, `dispatch`, `report-done`, `resolve-gate` |
| `komrades` | `komrade_komrades` | The home of a Komrade | What each Komrade that lives there is doing: asleep, awake and on what, or paused. | None. | `declare`, `change-triggers`, `wake`, `sleep` |
| `journal` | `komrade_journal` | Every daemon | The tail of its journal. It is [for me alone](../domains/journal.md#who-reads-it), and a session that follows it is refused. | None. | `read`, the entries after one of them, for me alone |
| `review` | `komrade_review` | Proposed: the hub of the factory of the change ([open](../open-questions.md#where-reviews-live)) | The [inbox](#the-live-state-of-review), with no read state in it. | `inbox`: [the inbox for one head](#the-live-state-of-the-inbox), with how I stand with each row. `change`: [one change](#the-live-state-of-a-change). | `refresh`, `mark-read`, `mark-seen`, `mark-viewed`, `finish-review`, `can-merge`, `merge` |

- **A daemon mounts a feature in the roles the fleet directory gives its machine.**
  `komrade_daemon` does the mounting, and a daemon with no role for a feature answers it with `501`, as for any feature it does not mount.
- **A feature names no other feature.**
  What one tells another is an [event](events.md), and the host routes it.
  Review's rows come from `workspaces` that way: a row of the inbox is a workspace.
  The sessions under a row come from `sessions` the same way.
- **Today's API leaves.**
  `GET /api/overview`, the polling, the machines, the pairing, the sessions and the stream of events are gone from it: every client goes through the features.
  What is left of `komrade-api-spec` and `komrade-api-server`, the issues of the old factory among it, leaves in [step D6](../plan.md#d6-the-old-factory-leaves).
  `GET /api/health` stays, for [whoever watches the daemon from outside](fleet.md#the-daemon).
- **The names of operations are not final.**
  The documents of each domain hold its operations: [workspaces](../domains/workspaces.md), [sessions](../domains/sessions.md#what-the-feature-serves), [the fleet](../domains/fleet.md), [the Walkie Talkie](../domains/walkie-talkie.md), [orchestration](../domains/orchestration.md), [Komrades](../domains/komrades.md) and [the journal](../domains/journal.md).

### Sessions

Today a daemon mounts a feature `sessions` next to review, in `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`.
It is a feature of the target in its own right, next to `workspaces`: its crates grow into what [sessions](../domains/sessions.md#what-the-feature-serves) describes, and do not leave.

| It serves | As | Built |
|---|---|---|
| The sessions of the machine | Its live state, followed. | Yes. |
| Starting, renaming and ending a session, and forgetting those whose directory is gone | The operations `start-session`, `rename-session`, `end-session` and `prune-sessions`. | Yes. |
| Starting the tmux session of a session again, and showing and reading any tmux session | The operations `start-terminal`, `start-shell`, `open-terminal` and `read-terminal`. | Yes. |
| Starting a session with an agent | The operations `start-session-with-agent` and `take-agent-start`. | Yes. |
| What a hook reports | The operation `report-agent`. | Yes. |
| Starting an agent in a session that is there | An operation. | Not yet. |
| The terminal of one session | The subject `terminal`, a [byte stream](#byte-streams). | Yes: see [the terminal of a session](#the-terminal-of-a-session). |

The live state is the sessions of the machine, sorted by ID, and next to them every tmux session that komrade did not start, by name, but never the lobby:

```json
{
  "sessions": [
    {
      "id": "a1b2c3d4",
      "place": { "kind": "workspace", "workspace": "komrade/fix-inbox" },
      "name": "claude",
      "terminal": "komrade/fix-inbox/claude",
      "state": "live",
      "directory": "/home/me/git/komrade/fix-inbox",
      "branch": "fix/inbox",
      "prompt": "fix the inbox",
      "started_at": "2026-12-23T09:15:00Z"
    }
  ],
  "terminals": [
    {
      "name": "notes",
      "place": { "kind": "free" },
      "directory": "/home/me/notes",
      "attached": true,
      "windows": [{ "index": 0, "name": "vim", "active": true }]
    }
  ]
}
```

A daemon from before this state sends `{}`, which is no list: a client says that the daemon is older, and never that there is no session.

A `place` is a `workspace`, a `home` or `free`.
The `state` is `live`, `down`, `gone` (its directory is gone), `unreachable` (it does not run, and its directory cannot be looked at, so its disk may be missing) or `unknown` (tmux could not be asked).
The `name` of a session with no name of its own is what its tmux session is called.
The `branch` is that of the worktree that was made for the session, and is left out when the session was handed its directory.
The `prompt` is left out when the session was started without one.
The `conversation` is the last one of an agent in the session, also once that exited: its `cli` and the `id` that this gave it.
It is what the agent [goes on with](agents.md#resuming) when `start-terminal` or `open-terminal` starts the terminal of the session again, and it is left out when there is none.
The `agent` says what the agent in the session does: its `cli`, its `status`, and `since` when.
It is left out when that is not known, and in the answer of an operation.
The `role` is `main` on the main session of its workspace, and is left out on every other one.
The `terminals` are the tmux sessions that are no session's: those I started by hand, and the shells that komrade opened in a directory, which say `"started_by": "komrade"`.
A terminal is `attached` when a tmux client shows it, and has `is_shell` when it is the one that opening the shell of its directory shows.

| Change | Says |
|---|---|
| `session-changed` | What one session is now, a new one among them: `session`. |
| `session-removed` | The `id` of a session that is gone from the list. |
| `terminals-changed` | Every one of the `terminals`. |

A change that I made in tmux without the daemon comes five seconds late at most: see [what the feature serves](../domains/sessions.md#what-the-feature-serves).

`start-session` and `rename-session` answer the session as the live state has it, and `end-session` as it was.
`prune-sessions` answers the `sessions` that it forgot, as they were:

| Operation | Takes | Refuses with |
|---|---|---|
| `start-session` | A `directory` that is there, as an absolute path. Its `place`: when it is left out or `free`, whose the directory is, so a session is free only in a directory of no place. Its `name`, `terminal` when it is left out, with a number when that is taken. The `prompt` it is started for, when there is one. The `command` that my shell runs first, as if I typed it, when there is one: one line of 16,000 bytes at most, with no control character. A daemon of before leaves the command out, and starts the shell alone. | `directory-unusable`, `not-started`, `not-known` when tmux did not say in time whether the session started, and `command-not-started`, or `command-not-known` when tmux did not say in time whether the command was typed, both with the `id` of the session, which is there with my shell |
| `start-session-with-agent` | The `directory`, the `place` and the `name` as `start-session` takes them; without a name the session is called after the CLI, `claude`. The `agent` that my shell runs first: its `cli`, and the `model` and the first `message` when there are any. A message has 100,000 bytes at most, and one word that the CLI may take for a command of its own is refused with `not-started`. It answers once the command that becomes the agent took these. It is an operation of its own, and no field of `start-session`: an older daemon refuses it, where it would leave out a field without a word. | As `start-session`, with `agent-not-started` in place of `command-not-started` |
| `take-agent-start` | The `session` that the caller runs in, the `ticket` that the daemon typed there, and the `cli` it is about to become, from `komrade agent --asked`. It answers the `agent` that `start-session-with-agent` was given, once, while that operation runs. With `refused`, which says why it cannot start, it answers none, and `start-session-with-agent` refuses with that. | `nothing-asked` |
| `report-agent` | The `session`, the `cli`, the `run` that says which start of an agent it is, the `process` of the agent, when it happened as `at` and `order`, the `conversation`, what it `wants` to run when it waits for a permission, and the `event`. It answers `"changed"` or `"unchanged"`. | `not-taken` |
| `take-session-token` | The `session`. It answers the `token` with which a request [comes from that session](#who-asks), the same one each time, and its `address`, which a free session has none of. | `unknown-session`. `not-given` when the daemon has no key to sign one with, or cannot read the record of the session. |
| `who-am-i` | Nothing. It answers the actor that the request came from: `{ "actor": "me" }`, or `{ "actor": "session", "id": "a1b2c3d4", "address": "claude@komrade/fix-inbox" }`. | — |
| `rename-session` | The `id` and the new `name`. Its tmux session is renamed with it, also while it runs, and says whose it is from then on: a daemon that is killed before the record has the new name leaves a session that still has its terminal, under the old name. | `unknown-session`, `name-taken`, `not-renamed`, or `not-known` when tmux did not say whether it was renamed: renaming it again is safe |
| `set-main-session` | The `id` of the session that becomes the main one of its workspace. | `not-yours` for a session, `unknown-session`, `in-no-workspace`, `not-saved` |
| `end-session` | The `id`, and the `caller` when they are in a tmux session. The directory stays. | `unknown-session`. Its tmux session ends first, so a daemon that is killed in between leaves a session that is down. `not-ended` when it could not be forgotten: it stays, and can be ended again. `terminal-left` when its tmux session did not end: the session stays, and can be ended again. |
| `prune-sessions` | The `ids` of the sessions that I saw as `gone` in the live state. It forgets those whose directory is gone still, and ends the tmux session of each that still runs. It leaves out the others, and prunes none that became gone since. | `not-pruned`, with the IDs of those that were `pruned` before one could not be forgotten or its tmux session did not end. That one stays |

```json
{ "operation": "start-session", "directory": "/home/me/git/komrade/fix-inbox", "place": { "kind": "workspace", "workspace": "komrade/fix-inbox" }, "name": "claude" }
{ "operation": "start-session-with-agent", "directory": "/home/me/git/komrade/fix-inbox", "agent": { "cli": "claude", "model": "opus", "message": "fix the inbox" } }
```

The `caller` of `end-session` says which tmux session they are in, and how the [lobby](../domains/sessions.md#the-lobby) starts when it does not run.
When that tmux session is the one that ends, its clients go to the lobby first, and otherwise nobody is sent there.
The daemon reads the time that the lobby greets by from its own clock, because the caller is on its machine.

```json
{
  "operation": "end-session",
  "id": "a1b2c3d4",
  "caller": {
    "terminal": "komrade/fix-inbox/claude",
    "lobby": { "command": "komrade session pick", "directory": "/home/me" }
  }
}
```

#### The worktree of a session

Two operations make a worktree for a session and let it go with it: `start-session-in-worktree` and `end-session-with-worktree`.
Both leave with the old factory, in [step D6](../plan.md#d6-the-old-factory-leaves): a worktree is a workspace then, and has the [operations of workspaces](#the-operations-of-workspaces).
They are operations of their own and no field of `start-session` and `end-session`: an older daemon refuses an operation that it does not know, and it leaves out a field without a word.

```json
{ "operation": "start-session-in-worktree", "directory": "/home/me/git/komrade/main", "prompt": "fix the inbox", "branch": "fix/inbox" }
{ "operation": "end-session-with-worktree", "id": "a1b2c3d4" }
{ "operation": "end-session-with-worktree", "id": "a1b2c3d4", "lose": { "uncommitted": 2, "unpushed": 1, "only_tagged": 0, "head": "1a2b3c" } }
```

`start-session-in-worktree` makes the worktree next to the checkout around `directory`, and names the session after it.
Its branch is named after the `prompt` when `branch` is left out.
It refuses as `start-session` does, and with `worktree-not-made`.

`end-session-with-worktree` removes the worktree that was made for the session, and then ends the session.
It takes the `caller` as `end-session` does, and refuses as that does.
Other sessions can be started, opened and ended meanwhile, but no session and no terminal starts in the worktree that goes.
A session that has none, or whose directory is gone, only ends.
Nothing ends when the worktree stays:

| Error | Means |
|---|---|
| `work-would-be-lost` | The worktree at `directory` holds what I did not agree to lose, and `lose` is all of it: the counts of `uncommitted` files, of `unpushed` commits and of those that are `only_tagged`, the commit at `head`, the `nested` repositories with the same counts, each with why it was `not_read`, or with the workspace that it is a `folder_of` when it is no repository, the `worktrees` elsewhere that lose their clone, and why it was `not_read`. |
| `in-workspace` | The worktree is that of a `workspace`, and goes with that alone. |
| `holds-sessions` | Other sessions live in it, by their `terminals`. |
| `worktree-stays` | It cannot be removed, whatever I agree to: `reason` says why. |

To agree, a client sends the operation again with `lose` as it was reported.
The daemon looks again before it removes anything, and refuses when the worktree holds more than that.
`unpushed` does not count the commits of a branch that its forge says [was merged](../domains/workspaces.md#the-life-of-a-workspace) at exactly the commit that is checked out.

`open-terminal` shows a tmux session in my terminal: `of` names that of a session by the ID of the session, any other by its tmux name, or [my shell](../domains/sessions.md#what-the-feature-serves) in a directory by the path of that directory, which is no session.
With a `client`, the tmux client of that name switches to it.
Without one, the client that I used last does, and the command of `[terminal] focus` brings that terminal to the front.
A session whose tmux session is gone is started again in its directory first, and a shell is started when none is there.
In the target, HQ shows a session in a [tab](../domains/hq.md#the-tabs-of-a-workspace) of its own, through the subject `terminal` of `sessions`.

```json
{ "operation": "open-terminal", "of": { "kind": "session", "id": "a1b2c3d4" } }
{ "operation": "open-terminal", "of": { "kind": "terminal", "name": "notes" }, "client": "/dev/ttys004" }
{ "operation": "open-terminal", "of": { "kind": "shell", "directory": "/home/me/git/komrade/main" } }
```

| Answer | Means |
|---|---|
| `"shown"` | The tmux session was there, and the terminal shows it. |
| `"started"` | The tmux session of the session was gone and was started again, or a shell was started, and the terminal shows it. |

| Error | Means |
|---|---|
| `unknown-session` | No session of the daemon's machine has that ID. |
| `unknown-terminal` | tmux has no session of that name. |
| `directory-gone` | The directory of the session is gone, so there is nowhere to start it again. |
| `directory-unreachable` | The directory of the session cannot be looked at, and may be there still. |
| `directory-unusable` | No shell starts there: the directory is no absolute path, or is not there. |
| `not-started` | Its tmux session, or the shell, was not there and could not be started, or tmux could not say what runs. |
| `not-known` | tmux did not say in time whether it started its tmux session, or the shell, so that may run. |
| `started-not-kept` | Its tmux session was started again and runs, but the record of the session could not be kept, and nothing shows it. |
| `not-shown` | The tmux session runs, but the client is not there, or no terminal shows tmux. |

`start-terminal` takes the `id` of a session, starts its tmux session again when that is gone, and shows it to nobody.
It is for a caller in a terminal without tmux, who attaches to it themselves.
It answers the `session`, whose `terminal` says what to attach to, and the `outcome`: `"ran"` or `"started"`.
It refuses with `unknown-session`, `directory-gone`, `directory-unreachable`, `not-started`, `not-known` and `started-not-kept`.

`start-shell` does the same for my shell in a `directory`, and answers what tmux calls it as `terminal`, with the `outcome`.
It refuses with `directory-unusable`, `not-started` and `not-known`.

```json
{ "operation": "start-shell", "directory": "/home/me/git/komrade/main" }
```

`read-terminal` takes the tmux name of a session as `terminal`, whoever started it, and answers what its screen shows now as plain `text`.
It refuses with `unknown-terminal` and `not-read`.

A name that tmux could not have given is refused with a `400` whose `reason` quotes it, before tmux is asked anything.
The name of a tmux session is not empty, and has no control character.
Any that tmux lists is one, `v0.13` and `n:1` among them, and it means the session of exactly that name: never a window, an ID, a client or a pattern.
The name of a tmux client is not empty, and has no `:`, no space and no control character.

Which session works on a row, and what its tmux session is called, the app reads from review: a row has the session [attached](#the-live-state-of-review), `{ "kind": "session", "id": "a1b2c3d4", "name": "widgets/one" }`.

#### The terminal of a session

The terminal of a session is a subject whose stream is [bytes](#a-byte-stream-over-a-websocket): `GET /api/sessions/subjects/terminal/bytes?id=a1b2c3d4`.
The bytes that come out are what a terminal draws, and those that go in are what one sends for my keys.

| | Holds |
|---|---|
| The view | The `columns` and the `rows`, at least one of each, and the `sizing`: `fits`, or `gives-way` to my terminal windows. |
| The end | Its `kind`: `session-ended`, `detached` when the session goes on without this follower, or `not-shown` with a `reason` and how long that `lasts`: `for-now` when it passes by itself, as when tmux does not answer in time, or `for-good` when nobody knows that it does. |

- **A new view tells the terminal what is news.**
  With `fits`, another size takes the size back from the client that I used since, because tmux takes a client that is resized for the one I use.
  The same view said once more does so too.
  So a window that I am not in says `gives-way`.
- **Following starts no terminal.**
  A session whose terminal is down gets the end `session-ended`, and `start-terminal` starts it again.
- **A session that nobody knows** closes the stream with `4404`.

#### Next to the other features

- **It carries no pull requests.**
  The app gets those from review.
- **Today `komrade_daemon` is the inbox's source of rows itself**: it states the workspaces and worktrees of the tree that `workspaces` keeps, with their sessions.
  In the target, the rows come from `workspaces`, and the sessions under them from `sessions`, as events.

## What is left out

gaslightmq's control plane has more than komrade needs now.
These parts are left out, and can come when something asks for them:

| Left out | Why |
|---|---|
| Presence | No client holds anything that must end when it leaves. |
| A change that expects a revision | Review's operations name a commit instead. |
| Undo, in the server | The app keeps its own [undo history](../domains/hq.md#undo-and-redo), in memory, from what the answers say. The control plane has no part in it beyond those answers. |
| Subscriptions on the stream | The live state is small, and every follower gets all of it. |
| Serving a web UI | There is none. |
| A login | The Unix socket lets one user in, and the mesh lets in the machines of the trust list. A session's token says which session asks, and nothing more. |
