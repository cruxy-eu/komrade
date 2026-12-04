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
  `komrade_hq` holds the features of the app side by side, hands what the live streams of the daemon bring to their inputs, and routes their events the same way: see [the app is features and a root](crates.md#the-app-is-features-and-a-root).

The bus of the daemon carries one enum, `FeatureEvent`, with a variant for each feature that holds that feature's events.
Review is the one feature that states events today, so the bus carries review's and no other.
What review shows does not come over the bus: a source of rows and the feed of a forge are [contracts of review](crates.md#the-contracts-of-review), streams that the edge follows.
`komrade-daemon` fills the first with the worktrees and sessions that its overview knows, as its `CheckoutReporter`.
With [the sessions feature](../plan.md#24-the-sessions-feature), the fleet states its own events, and the root's `match` maps them into the inputs of whoever they concern, so no feature names another.

Whatever states something states the whole of it, with its moment.
Whoever takes it holds the newest: the same set twice changes nothing, and an older one that arrives after a newer one is left out.
So a stream or a bus may deliver twice, or late, and nothing is made twice.

## What it replaces

| Before | Now |
|---|---|
| A contract of review, `Checkouts`, that the daemon filled, and then an event of the sessions, `CheckoutsChanged`. | A contract of review, `RowSource`: a stream of rows, the whole set and its moment each time. The daemon fills it, and review knows no session. |
| The app sends two operations to get a review to a session. | It still does, for the key I press. What happens by itself when a review is finished is a route of the root. |
| The event bus of `komrade-daemon` that feeds `GET /api/events`. | It stays as it is, for today's API. The new bus is beside it and does not use it. |

The contracts that ask for something and get an answer stay contracts: the feed, the content, review's clones, the stores.
An event is for what a feature tells without being asked.
