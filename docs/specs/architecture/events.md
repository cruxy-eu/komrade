# Events

Features are decoupled, and they react to each other.
A feature says what happened as an event, and never says who should care.
The composition root decides that: it wires the event bus.

This document is short on purpose.
The design starts simple, and grows where a use asks for it.

## What an event is

An event is a fact that a feature states: something that happened in it.

| Feature | Events, for example |
|---|---|
| The fleet | `CheckoutsChanged`, with the whole set of checkouts. `SessionStarted`. `SessionEnded`. |
| Review | `ChangeAppeared`. `ChangeMoved`, with its new head commit. `PullRequestChanged`. `ChangeLeft`. Later the [verdicts](#verdicts): `ChangeApproved`, `ChangesRequested`. |

- **A feature's events are a closed set.**
  The sans-IO crate of the feature holds them as one enum: `ReviewEvent` in `komrade_review`, the fleet's in `komrade_sessions`.
- **Events come out of the state machine.**
  `handle` returns them among its outputs, next to what the edge should do.
  A test reads them like any other output.
- **An event carries what makes sense for it.**
  `CheckoutsChanged` carries the checkouts, because whoever hears it needs them all.
  `ChangeMoved` carries the change and its head, and whoever wants more asks.
  No rule says how much: each event is shaped for what it tells.
- **An event names nothing outside its feature.**
  Review's events speak of changes and reviews, and never of a session's window or a machine's tmux.

## Who wires them

```mermaid
flowchart LR
  subgraph root["Composition root: komrade-daemon"]
    BUS(["Event bus"])
    ROUTE["route<br/>an exhaustive match"]
    BUS --> ROUTE
  end
  FL["Fleet"] -->|its events| BUS
  RV["Review"] -->|its events| BUS
  ROUTE -->|CheckoutsChanged, as an input| RV
  ROUTE -.->|ChangeApproved · ChangesRequested, later| FA["The factory, later"]
```

- **Features never name each other.**
  Review does not depend on the fleet's crates, and the fleet does not depend on review's.
- **The composition root routes.**
  `komrade-daemon` holds one function that takes every event and says which input of which feature it becomes.
  It is an exhaustive `match`: a new event does not compile until the root says what happens to it, even when that is nothing.
- **A reaction is an input.**
  What a feature does about another feature's event goes through its own `handle`, like everything else it does.
- **The app has a root too.**
  `komrade_hq` wires what the live streams of the daemon bring to the inputs of `komrade_hq_state`, the same way.

| Event | The root turns it into |
|---|---|
| The fleet's `CheckoutsChanged` | Review's input `CheckoutsChanged`. |
| Review's `ChangeMoved` and the others | Nothing yet. They are there for whoever comes: the factory, a notification. |
| Review's `ChangeApproved` and `ChangesRequested`, later | Nothing while there is no factory. With one, an input of the factory: see [verdicts](#verdicts). |

## Verdicts

When I finish a review, review states what I decided as an event about one change.

| Event | Says | Carries |
|---|---|---|
| `ChangeApproved` | I approved a change. | The `ChangeId`, the number of the review, and the state it was made on. |
| `ChangesRequested` | I asked for changes. | The same. |
| `ChangeCommented` | I finished a review that decides nothing. | The same. |

- **A verdict is about a change, and names nothing else.**
  Review knows no issue, no workflow and no agent, so its events cannot name one.
- **It names the state that was reviewed.**
  Whoever hears it can tell an approval of what is there now from an approval of what an agent has since changed.
- **Review needs nobody to listen.**
  With no factory, the root routes a verdict nowhere, and reviewing works as it does.

The [factory](../domains/factory.md), later, is the listener these are for.
The composition root routes them to it, and the factory finds the issue of the change in the link it keeps:

```mermaid
sequenceDiagram
  participant R as Review
  participant D as Daemon, the root
  participant F as Factory, later
  participant L as Fleet

  R->>D: ChangesRequested(change, review 3, state)
  D->>F: an input of the factory
  Note over F: This change is of issue 42.<br/>Back to the agent.
  F->>L: send the review to the session of the change
  R->>D: ChangeApproved(change, review 4, state)
  D->>F: an input of the factory
  Note over F: Every change of issue 42 is approved.<br/>The line moves on.
```

Changes requested sends the work back to the agent: the rework loop.
Approved on every change of an issue moves the line on.
Both decisions are the factory's, and the route is one arm of the root's `match`.

## The bus

The bus carries events inside one process.
It is in memory, and that is all it is for now.

- **It is a seam.**
  Features hand events to the edge, the edge hands them to the bus, and only the composition root holds the bus.
  The crate `komrade_events` holds the contract of a bus and the one in memory.
  A bus on Redis or on Kafka can fill the same contract later, and no feature changes.
- **It keeps nothing.**
  An event that nobody took is gone, and a process that starts again starts with no events.
  A feature therefore keeps what it must not lose in its own state, and brings itself up to date when it starts: review asks for the checkouts as they are, and does not wait for the next event.
- **It is not the live stream.**
  The [live stream](control-plane.md#live-stream) of a feature carries its state to clients, a snapshot and then changes.
  The bus carries facts between features inside a daemon.
  The control server reads neither events nor the bus.
- **It does not cross machines.**
  Daemons exchange what they know as state: a machine's report, the diff of a worktree.
  Whether events should travel over the mesh too is [open](../open-questions.md#events-across-machines), and nothing depends on it.

## What it replaces

| Before | Now |
|---|---|
| A contract of review, `Checkouts`, that the daemon filled: "the next set of checkouts". | An event of the fleet that the root routes to review. A contract that only waits for the next value was a subscription. |
| The app sends two operations to get a review to a session. | It still does, for the key I press. What happens by itself when a review is finished is a route of the root. |
| The event bus of `komrade-daemon` that feeds `GET /api/events`. | It stays as it is, for today's API. The new bus is beside it and does not use it. |

The contracts that ask for something and get an answer stay contracts: the feed, the content, git's side, the stores.
An event is for what a feature tells without being asked.
