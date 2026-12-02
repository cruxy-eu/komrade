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
| The fleet, later | `SessionsChanged`, with every session and the branch it works on. `SessionStarted`. `SessionEnded`. |
| Review | `ChangeAppeared`. `ChangeMoved`, with its new head commit. `PullRequestChanged`. `ChangeLeft`. Later the [verdicts](#verdicts): `ChangeApproved`, `ChangesRequested`. |

- **A feature's events are a closed set.**
  The sans-IO crate of the feature holds them as one enum: `ReviewEvent` in `komrade_review`, the fleet's in `komrade_sessions`.
- **Events come out of the state machine.**
  `handle` returns them among its outputs, next to what the edge should do.
  A test reads them like any other output.
- **An event carries what makes sense for it.**
  `SessionsChanged` carries every session, because whoever hears it needs them all.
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
  FL["Fleet, later"] -.->|its events| BUS
  RV["Review"] -->|its events| BUS
  ROUTE -.->|SessionsChanged, as an input, later| RV
  ROUTE -.->|ChangeApproved · ChangesRequested, later| FA["The factory of the change, later"]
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

The bus of the daemon carries one enum, `FeatureEvent`, with a variant for each feature that holds that feature's events.
Until the sessions feature exists, `komrade-daemon` owns the sessions' event itself: `SessionsEvent::CheckoutsChanged`, every worktree of its machine that has a branch of a repository checked out, with the sessions in it, and the moment the set is as of.
Its `CheckoutReporter` states it when the daemon starts, and each time the overview says that its data changed: it reads the workspace cache and the session registry, as the overview does, and searches nothing itself.
The root's `match` maps a `SessionCheckout` into review's `Checkout`, so neither feature names the other.
With [the sessions feature](../plan.md#16-the-sessions-feature), the event moves to that feature's crate, and the route stays.

An event that states something states the whole of it, with its moment.
Whoever takes it holds the newest: the same event twice changes nothing, and an older one that arrives after a newer one is left out.
So a bus may deliver twice, or late, and nothing is made twice.

| Event | The root turns it into |
|---|---|
| The fleet's `SessionsChanged`, later | Review's input of the same meaning: which session works on which branch, as labels of its changes. |
| Review's `ChangeMoved` and the others | Nothing yet. They are there for whoever comes: the factory, a notification. |
| Review's `ChangeApproved` and `ChangesRequested`, later | Nothing while no factory owns the change. Otherwise an input of the factory that does: see [verdicts](#verdicts). |

## Verdicts

When I finish a review, review states what I decided as an event about one change.

| Event | Says | Carries |
|---|---|---|
| `ChangeApproved` | I approved a change. | The `ChangeId`, the number of the review, and the state it was made on. |
| `ChangesRequested` | I asked for changes. | The same. |
| `ChangeCommented` | I finished a review that decides nothing. | The same. |

- **A verdict is about a change, and names nothing else.**
  Review knows no factory, no issue, no workflow and no agent, so its events cannot name one.
- **It names the state that was reviewed.**
  Whoever hears it can tell an approval of what is there now from an approval of what an agent has since changed.
- **Review needs nobody to listen.**
  With no factory, the root routes a verdict nowhere, and reviewing works as it does.

[Factories](../domains/factory.md), later, are the listeners these are for.
There can be several, and a change belongs to one of them at most.

- **The declared state says which factory owns a change.**
  A factory declares the sessions it starts, each with its owner, its repository and its branch.
- **The root hands a verdict to the factory that owns its change.**
  A verdict of a change that no factory owns goes nowhere.
  The route is one arm of the root's `match`, and review has no part in choosing.
- **The factory decides.**
  Changes requested sends the work back to the agent: the rework loop.
  Approved on every change of an issue moves the line on.

```mermaid
sequenceDiagram
  participant R as Review
  participant D as Daemon, the root
  participant F as The factory of the change
  participant L as Fleet

  R->>D: ChangesRequested(change, review 3, state)
  Note over D: Which factory owns this change?<br/>The declared state says.
  D->>F: an input of that factory
  Note over F: This change is of issue 42.<br/>Back to the agent.
  F->>L: send the review to the session of the change
  R->>D: ChangeApproved(change, review 4, state)
  D->>F: an input of that factory
  Note over F: Every change of issue 42 is approved.<br/>The line moves on.
```

### Verdicts on another machine

A factory can run on another machine than the one I review on.
The bus does not reach it, and it does not need to.

A verdict is not only an event: it is a finished review, and finished reviews are [kept](../domains/reviewing.md#the-review-store).
What crosses the mesh is that kept fact, and it is handed over until it has arrived.

| Step | Who | Does |
|---|---|---|
| 1 | The daemon I review on | Looks the change up in the [declared state](fleet.md#the-declared-fleet-a-sketch): its session names the factory that owns it, and the factory names its machine. |
| 2 | The daemon I review on | Hands that machine each finished review of that factory's changes, with the review itself. |
| 3 | The machine | Confirms what it has. What is not confirmed is handed over again, also after either side was off. |
| 4 | The machine's own daemon | Puts each one on its bus as the verdict event, and routes it to the factory of the change. |

A factory hears the same event whether I reviewed on its machine or on another.
A verdict that arrives twice names the same review of the same change, so the factory can tell.

This is the one place where something a feature says leaves its machine, and it does so as state, with `komrade-protocol` carrying it.
See [open questions](../open-questions.md#events-across-machines).

## The bus

The bus carries events inside one process.
It is in memory, and that is all it is for now.

- **It is a seam.**
  Features hand events to the edge, the edge hands them to the bus, and only the composition root holds the bus.
  The crate `komrade_events` holds the contract of a bus and the one in memory.
  A bus on Redis or on Kafka can fill the same contract later, and no feature changes.
- **It keeps nothing.**
  An event that nobody took is gone, and a process that starts again starts with no events.
  A subscription that falls further behind than the bus holds misses the oldest events, is told how many, and goes on.
  A feature therefore keeps what it must not lose in its own state, and whoever states a whole set states it once when it starts.
- **It is not the live stream.**
  The [live stream](control-plane.md#live-stream) of a feature carries its state to clients, a snapshot and then changes.
  The bus carries facts between features inside a daemon.
  The control server reads neither events nor the bus.
- **It does not cross machines.**
  Daemons exchange what they know as state: the [declared state](fleet.md#the-declared-fleet-a-sketch) of the fleet with its status, later, and later a [finished review for a factory elsewhere](#verdicts-on-another-machine).
  Whether anything should travel over the mesh as an event is [open](../open-questions.md#events-across-machines), and nothing in the three milestones depends on it.

## What it replaces

| Before | Now |
|---|---|
| A contract of review, `Checkouts`, that the daemon filled. | An event of the sessions, `CheckoutsChanged`, that the root routes into review: the whole set and its moment. |
| The app sends two operations to get a review to a session. | It still does, for the key I press. What happens by itself when a review is finished is a route of the root. |
| The event bus of `komrade-daemon` that feeds `GET /api/events`. | It stays as it is, for today's API. The new bus is beside it and does not use it. |

The contracts that ask for something and get an answer stay contracts: the feed, the content, review's clones, the stores.
An event is for what a feature tells without being asked.
