# Events

Features are decoupled, and they react to each other.
A feature says what happened as an event, and never says who should care.
The host decides that: it routes every event.

This document is short on purpose.
The design starts simple, and grows where a use asks for it.

## What an event is

An event is a fact that a feature states: something that happened in it.

| Feature | Events, for example |
|---|---|
| `fleet` | `MachineJoined`. `MachineStoppedAnswering`, with since when. |
| `workspaces` | `WorkspacePlaced`, with its machine. `SessionStarted`. `SessionEnded`. `SessionStatusChanged`, with the status it left and the one it has, where that matters: its agent stopped, or it waits for me. |
| `walkie-talkie` | `MessageSent`, with its sender, its recipient, its type and its safehouse, and never its text. `MessageArrived`, in a mailbox that this daemon keeps. `MessageDelivered`, to the agent of its recipient. |
| `orchestration` | `TaskReady`. `DispatchEnded`, with its outcome. `GateOpened`. `GateResolved`. |
| `komrades` | `KomradeWoke`, with what woke it. `KomradeSlept`. |
| `review` | `ChangeAppeared`. `ChangeMoved`, with its new head commit. `PullRequestChanged`. `ChangeLeft`. Later the [verdicts](#verdicts): `ChangeApproved`, `ChangesRequested`. |

- **A feature's events are a closed set.**
  The sans-IO crate of the feature holds them as one enum: `ReviewEvent` in `komrade_review`, `WorkspacesEvent` in `komrade_workspaces`.
- **Events come out of the state machine.**
  `handle` returns them among its outputs, next to what the edge should do.
  A test reads them like any other output.
- **An event carries what makes sense for it.**
  `ChangeMoved` carries the change and its head, and whoever wants more asks.
  No rule says how much: each event is shaped for what it tells.
- **An event names nothing outside its feature.**
  Review's events speak of changes and reviews, and never of a session's window or a machine's tmux.
- **An event names its actor** when someone did it: me, a session by its address, a Komrade or a machine, as [the control plane](control-plane.md#who-asks) handed it.

## Who wires them

```mermaid
flowchart LR
  subgraph host["The host: komrade_host"]
    BUS(["Event bus"])
    ROUTE["route<br/>an exhaustive match"]
    BUS --> ROUTE
  end
  WS["workspaces"] -->|its events| BUS
  WT["walkie-talkie"] -->|its events| BUS
  RV["review"] -->|its events| BUS
  OR["orchestration"] -->|its events| BUS
  ROUTE -->|the rows of the inbox| RV
  ROUTE -->|a verdict · a session that stopped| OR
  ROUTE -->|a task that became ready · mail| KO["komrades"]
  ROUTE -->|an entry, or none| JO["journal"]
```

- **Features never name each other.**
  Review does not depend on the crates of `workspaces`, and `orchestration` does not depend on review's.
- **The host routes.**
  `komrade_host` holds one function that takes every event and says which input of which feature it becomes.
  It is an exhaustive `match`: a new event does not compile until the host says what happens to it, even when that is nothing.
- **A reaction is an input.**
  What a feature does about another feature's event goes through its own `handle`, like everything else it does.
- **The app has a root too.**
  `komrade_hq` holds the features of the app side by side, hands what the live streams of the daemon bring to their inputs, and routes their events the same way: see [the app is features and a root](crates.md#the-app-is-features-and-a-root).

## The bus

The bus of a daemon carries one enum, `FeatureEvent`, with a variant for each feature that holds that feature's events.
`komrade_events` is its seam: the `Bus` and `Subscription` contracts, and `MemoryBus`.

Whatever states something states the whole of it, with its moment.
Whoever takes it holds the newest: the same set twice changes nothing, and an older one that arrives after a newer one is left out.
So a stream or a bus may deliver twice, or late, and nothing is made twice.

The contracts that ask for something and get an answer stay contracts: the feed of a forge, review's clones, the stores.
An event is for what a feature tells without being asked.

## The routes

These are the routes that the design depends on.
Every other event goes to the journal, or to nobody.

| Event | Of | Becomes an input of | So that |
|---|---|---|---|
| The tree of a factory changed | `workspaces` | `review` | Review states a row for each workspace, with its sessions and the branches of its stack. This replaces the daemon's own `CheckoutReporter`. |
| `ChangeApproved`, `ChangesRequested` | `review` | `orchestration` | A [verdict](#verdicts) completes the task of the change, or dispatches it again. |
| `SessionStatusChanged`, `SessionEnded` | `workspaces` | `orchestration` | A worker whose turn ended while its dispatch is open is [supervised](../domains/orchestration.md#supervision). |
| `TaskReady` | `orchestration` | `komrades` | The Komrade that works the board of the factory wakes with the task, when it has that trigger. |
| `MessageArrived` | `walkie-talkie` | `komrades` | A Komrade wakes with its mail. |
| Every event | Every feature | `journal` | It becomes one entry, or none. |

### Verdicts

A verdict is an event of review, and review does not know who hears it.
The host routes it to orchestration, which finds the task whose dispatch made the change.
Approved completes the task, and changes requested dispatches it again with my review as its brief.
A verdict on a change that no task made goes nowhere.
See [review closes the loop](../domains/orchestration.md#review-closes-the-loop).

## The journal keeps them

The bus forgets: an event that nobody routes is gone.
The [journal](../domains/journal.md) is where what happened is kept.

- **The host says which entry an event becomes.**
  The same `match` that routes events between features maps each one to an entry of the journal, or to none.
- **A feature never names the journal**, and the journal states nothing about itself.
- **A trigger of a Komrade is a filter on the journal**, such as "a pull request opened in `gmq`".
- **The journal is no event sourcing.**
  No state is rebuilt from it.

## Between machines

Events never cross machines as events.
A bus is inside one daemon, and a route joins two features of one daemon.

| What travels between machines | How |
|---|---|
| State: the tree of a factory, the status of a session, a board | The live streams of the control plane, which is proposed to run [over the mesh](control-plane.md#over-the-mesh). |
| Mail | The [Walkie Talkie](../domains/walkie-talkie.md), which hands a message over until the other side has it. |
| What happened | The journal of each daemon, read from a number. |

The status of a session is stated on the machine that runs it, and reaches the hub of its factory as state.
The hub's `workspaces` then states the event that its `orchestration` hears, on the hub.
A verdict reaches orchestration the same way only when review runs at the hub of the factory of the change, which is proposed: see [where reviews live](../open-questions.md#where-reviews-live).
