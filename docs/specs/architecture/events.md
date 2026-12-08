# Events

Features are decoupled, and they react to each other.
A feature says what happened as an event, and never says who should care.
The composition root decides that: it wires the event bus.

This document is short on purpose.
The design starts simple, and grows where a use asks for it.
[The page on changes and items](../changes-and-items.html) draws every event of review on one map, and Tom approved it on 2026-12-07.

## What an event is

An event is a fact that a feature states: something that happened in it.

| Feature | Events, for example |
|---|---|
| The fleet, later | `SessionsChanged`, with every session, the branch it works on and its head. `SessionStarted`. `SessionEnded`. |
| Review | `ChangeAppeared`. `ChangeMoved`, with which head moved and its commit. `ChangeRead`. Later `ChangeReviewed`, with its [verdict](#verdicts). [The events of review](#the-events-of-review) lists them all. |

- **A feature's events are a closed set.**
  The sans-IO crate of the feature holds them as one enum: `ReviewEvent` in `komrade_review`, the fleet's in `komrade_sessions`.
- **Events come out of the state machine.**
  `handle` returns them among its outputs, next to what the edge should do.
  A test reads them like any other output.
- **An event carries what makes sense for it.**
  `SessionsChanged` carries every session, because whoever hears it needs them all.
  `ChangeMoved` carries the change and its head, and whoever wants more asks.
  No rule says how much: each event is shaped for what it tells.
- **An event says that, and the listener asks what.**
  Whoever hears an event of review and needs more reads it from review: the pull request of the change, its base, its place in its stack.
- **An event names nothing outside its feature.**
  Review's events speak of changes, heads, marks and reviews.
  They never speak of a session's window or a machine's tmux, and never of a row, a group or an item: those are words of the [inbox](../domains/changes.md#inbox), which review has no type for.
- **"When" is the moment it happened in the world**, and never the moment the feature heard of it.
  The date of a commit, what a forge says of a pull request, the moment I finished a review.
  So a daemon that starts again and hears everything anew states no newer moment.

## Six ways one part tells another

Only two of them are events.

| The way | Between | Carried by | Can one get lost? | For example |
|---|---|---|---|---|
| An event on the bus | Two features. | `FeatureEvent`, on the `Bus` of `komrade_events`. `route` in `komrade-daemon` turns it into an input of another feature. | Yes. The bus in memory drops the oldest for a listener that falls behind. | Every `ReviewEvent`. Nothing listens today. |
| An event inside a feature | Review's changes and the inbox. | Review's server hands each event to the inbox, in order, before it puts it on the bus. It is the same value. | No. It is one task, one event after the other. | How the inbox hears that a change moved. |
| An input | The edge, into a state machine. | `Review::handle(input, now)`. | No. | `Delivered`, `BranchesStated`, `Fetched`, an operation. |
| An output | A state machine, out to the edge. | What `handle` returns. The server carries it out, mostly by calling a contract. | No. | `Fetch`, `AskNow`, `LookAt`, `SaveMarks`, `Emit`. |
| A live stream | The daemon, to HQ. | The [control plane](control-plane.md): a snapshot, then changes under revisions. It carries state, and no event. | It heals: a follower that falls behind gets a resync. | `group-changed`, `files-changed`. |
| An operation | HQ, to the daemon. | `POST /api/review/operations`, with an answer or an error. | It fails where I see it. | `refresh`, `mark-read`. |

What asks and gets an answer stays a contract, and is no event:

| It stays | Because |
|---|---|
| The control server tells review how many follow: `FollowersChanged`, `ChangeFollowersChanged`. | It is a count of connections, and no fact of the domain. It is told already: nothing polls. |
| Review orders a feed: `work`, `rest`, `look_at`, `ask_now`. | They are outputs that the server carries out. `look_at` hands over the whole set, so twice is harmless, and an event that is lost would not be. |
| Review orders its clones: `Fetch`, answered by `Fetched` or `FetchFailed`. | An order and its answer. The fact that follows is an event: `HeadFetched`. |
| Review orders a store: `SaveKnownPullRequests`, `SaveMarks`. | A store does not listen for `ChangeRead`. A mark that was said and not saved would be wrong after a restart, so saving is review's own duty, in the same step. |
| HQ sends `refresh`, and says which change it looks at by following its stream. | An operation for something I did, and a stream. |

## The events of review

All of them are variants of `ReviewEvent`, in `komrade_review`, and review returns each as `Output::Emit`.
"In the same step" is what review does itself with the same input: that is an output, and no listener.

What happened to a change:

| Event | Carries | Says | Review says it when | Who listens |
|---|---|---|---|---|
| `ChangeAppeared` | The change. | The change is known now. | A source states a checkout on its branch, a forge delivers a pull request of it, or the workspace kept one, and review did not know it. | The inbox puts it on the item of its checkout, in the stacks it is part of, or gives it an item of its own. Later a notification: "this asks for your review". |
| `ChangeMoved` | The change, which head, its commit, and when. | One of its [heads](../domains/changes.md#heads) is another commit. | Local: a source states another head commit for its branch. Pushed: a delivery names another head for its pull request. | The inbox writes the read state of its item again, in each inbox that is followed for that head, and when it moved. In the same step review works out unread for that head, and asks its clones for the commit: at once when the change is followed, and ahead from [step 19](../plan.md#19-fetching-ahead). |
| `PullRequestChanged` | The change, the number or none, and when. | What its forge says of its pull request changed: one came, it went, it is another one, or its title, its checks or its base changed. | A delivery. "When" is what the forge says: `updated_at`. | The inbox attaches it again, with its checks. In the same step review tells the followers of the change, and hands the feed the set to look at. |
| `ChangeLeft` | The change. | The change is not known any more: no checkout has its branch, and no forge has an open pull request of it. | A statement or a delivery that no longer holds it. | The inbox takes its item, and takes it out of the stacks. In the same step review tells its followers `left`, and notes the moment: `review.keep_marks` counts from it. |
| `BaseChanged` | The change, and its base. | It is compared with another branch now, so a stack may have moved. | A forge points a pull request at another base, as it does when the one below merges. Or a source states another base. | The inbox hangs the stacks again. |
| `ForgeStatusChanged` | The host, and its status. | How current a forge is changed: it delivered, or it could not be asked, and why. | A delivery, a failure of the feed, or what the workspace kept. | The inbox writes its list of sources again: `GitHub · as of 14:02`. |
| `HeadFetched` | The change, and the head. | Review's clone has this commit now: from its forge, or from my clone on this machine. | Its clones answer a fetch. | The inbox writes `new` on its item. In the same step review counts the new commits, from the read mark. |

What I marked:

| Event | Carries | Says | Review says it when | Who listens |
|---|---|---|---|---|
| `ChangeRead` | The change, and the head. | I read the change, up to this commit. | HQ sends `mark-read`, with the head I had on the screen. | The inbox writes the read state of its item again. In the same step review saves `ChangeMarks`, works out unread for both heads, and answers with the mark it replaced. |
| `ChangeMarkedUnread` | The change. | I took the read mark away. | HQ sends `mark-unread`. | The inbox: every head of it is unread again. |
| `ChangeSeen` | The change, the head, and the commit it was compared with. | I looked through it up to this head. | HQ sends `mark-seen`. Later also when I finish a review. | Nobody outside review yet. In the same step review saves the marks, tells its clones to keep that head, and tells the followers of the change what is new now. |
| `FileViewed` | The change, and the path. | I marked a file as viewed. | HQ sends `mark-viewed`. | Nobody outside review yet. In the same step the followers of the change get `6 of 14 viewed`. |
| `ChangeMarkedUnseen`, `FileMarkedUnviewed` | As the two above. | I took that mark back. | HQ sends `unmark-seen` or `unmark-viewed`. Undo sends them too. | As the two above. |

What I decided:

| Event | Carries | Says | Review says it when | Who listens |
|---|---|---|---|---|
| `ChangeReviewed` | The change, the head, the verdict, and when. | I finished a review of it. | HQ sends `finish-review`. Never for a draft or a single comment. | The inbox shows my last verdict on the item. Over the bus, once they exist: the sessions feature hands the review to the session that wrote the code, and the factory of the change moves work on the [verdict](#verdicts). |

- **A head that moves past my read mark has no event of its own.**
  It is `ChangeMoved`.
  Unread is worked out from the mark and each head, when a head moves, when a head is fetched and when a mark is set, and it is kept nowhere.
- **Every mark has an event for setting it and one for taking it back.**
  Undo sends each of those operations, and an event for one half of a pair would be a trap.
- **`ChangeMoved` names the head as a value**: local or pushed.
  A listener that does not care matches once, and a third kind of head, on another machine, would be a value and no new event.
- **An event arrives with the [step](../plan.md) that builds what it says.**
  `ChangeAppeared`, `ChangeMoved`, `PullRequestChanged` and `ChangeLeft` are built.
  `BaseChanged` and `ForgeStatusChanged` come with step 29, `ChangeRead`, `ChangeMarkedUnread`, `HeadFetched` and the local head of `ChangeMoved` with step 17, the events of the seen mark and the viewed mark with step 18, and `ChangeReviewed` with step 23.

## An event inside a feature

The inbox is a part of review's feature, in a crate of its own, `komrade_review_inbox`.
It hears every event of review, and it does not listen on the bus.

- **Review's server hands each event to the inbox first**, in the order review returned them, and then on to the daemon, which puts it on the bus.
  It is one task, so nothing is dropped and nothing overtakes.
- **The bus could lose one.**
  The bus in memory drops events for a listener that falls behind, and says so with `Missed`.
  A projection that misses one event shows a wrong item until the next one, so the inbox hears review where nothing is dropped.
- **The inbox reads the rest.**
  It is handed a view of review that only reads, and asks it for what the event names: the pull request of a change, its base, its place in its stack, what is unread of each head, how current a forge is.
- **Nothing goes back.**
  Review never hears what the inbox shows, and cannot depend on its crate.

An inbox that is a feature of its own, for the items of more than one domain, would hear review over the bus, and then needs a way to read everything again.
That waits for a second domain with items: an issue, or an agent's message.

## Who wires them

```mermaid
flowchart LR
  subgraph review["Review's server: one task"]
    RV["Review<br/>komrade_review"]
    IN["The inbox<br/>komrade_review_inbox"]
    RV -->|each event, first| IN
  end
  subgraph root["Composition root: komrade-daemon"]
    BUS(["Event bus"])
    ROUTE["route<br/>an exhaustive match"]
    BUS --> ROUTE
  end
  FL["Fleet, later"] -.->|its events| BUS
  RV -->|its events, after the inbox heard them| BUS
  ROUTE -.->|SessionsChanged, as stated branches, later| RV
  ROUTE -.->|SessionsChanged, as items, later| IN
  ROUTE -.->|ChangeReviewed, later| FA["The factory of the change, later"]
```

- **Features never name each other.**
  Review does not depend on the fleet's crates, and the fleet does not depend on review's.
- **The composition root routes.**
  `komrade-daemon` holds one function that takes every event and says which input of which feature it becomes.
  It is an exhaustive `match`: a new event does not compile until the root says what happens to it, even when that is nothing.
  Today every event of review ends in an empty arm: nothing listens until a second feature exists.
- **A reaction is an input.**
  What a feature does about another feature's event goes through its own `handle`, like everything else it does.
- **The app has a root too.**
  `komrade_hq` holds the features of the app side by side, hands what the live streams of the daemon bring to their inputs, and routes their events the same way: see [the app is features and a root](crates.md#the-app-is-features-and-a-root).
  The app listens to no event of the daemon: it follows streams.

What review shows does not come over the bus: a source of rows and the feed of a forge are contracts, streams that the edge follows.
`komrade-daemon` fills the first with the worktrees and sessions that its overview knows, as its `CheckoutReporter`: one statement, which review's server reads twice, as the branches for review and as the rows for the inbox.
With [the sessions feature](../plan.md#24-the-sessions-feature), the fleet states its own events, and the root's `match` maps them into the inputs of whoever they concern, so no feature names another.

Whatever states something states the whole of it, with its moment.
Whoever takes it holds the newest: the same set twice changes nothing, and an older one that arrives after a newer one is left out.
So a stream or a bus may deliver twice, or late, and nothing is made twice.

## The bus

The bus of the daemon carries one enum, `FeatureEvent`, with a variant for each feature that holds that feature's events.
Review is the one feature that states events today, so the bus carries review's and no other.

- **The bus is a seam, in `komrade_events`.**
  `Bus` puts an event on it, and a `Subscription` takes every event that was published after it was made, in order.
  The crate knows no event: the bus carries whatever the composition root makes of them.
- **The bus is in memory for now**, as `MemoryBus`, inside one process.
  A bus on Redis or on Kafka is another implementation of the same contract, in a crate of its own.
  Tom: "Just start simple for now, let the events carry what makes sense."
- **It keeps nothing.**
  An event that no subscription took is gone, and a subscription that falls further behind than its capacity misses the oldest events, and learns so from `Missed`.
- **So the bus is for what may be missed.**
  A notification may be.
  The inbox may not, and hears review [inside its feature](#an-event-inside-a-feature).
  A verdict may not, and is a kept fact that is [handed over](#verdicts-on-another-machine).
- **No feature holds the bus.**
  The binary builds it, the daemon is handed it, puts each feature's events on it and routes what comes off it.
- **The bus is inside one daemon.**
  Nothing of it crosses the mesh.

## Verdicts

A finished review is one fact, and review states it as one event: `ChangeReviewed`, with the change, the head it was made on, the verdict and the moment.

| The verdict | Means | The factory of the change, later |
|---|---|---|
| Comment | I said something, and decided nothing. | — |
| Approve | The change may merge. | Notes it. When every change of the issue is approved, the line moves on. |
| Request changes | It may not, until the author answers. | Sends the work back to the agent, with my review. |

- **It is one event, and not one for each verdict.**
  The root matches on the verdict where it routes, and a listener that wants every finished review matches once.
  This takes the place of `ChangeApproved`, `ChangesRequested` and `ChangeCommented`.
- **Only finishing a review states it.**
  A draft and a single comment say nothing outside review.
- **It names a change, and never an issue or a factory.**
  The declared state of the fleet says which factory owns which change, and the root routes by it.
- **The review is kept before the event goes out.**
  Review saves the review log in the same step, so whoever hears the event can ask for the review itself.
- **Finishing a review is not undone**, because the event tells others.

Nothing listens today, and nothing states it before [step 23](../plan.md#23-reviews).
[Factories](../domains/factory.md#what-a-verdict-does) say what a factory does with it.

## Verdicts on another machine

A factory can run on another machine than the one I review on, and it has to hear the verdicts of its changes.
The bus is inside one daemon, and may lose an event, and a verdict must not be missed: a machine can be off when I finish a review.

- **No bus between machines.**
  A verdict crosses the mesh as a kept fact, and no event does.
- **A verdict is a finished review, and finished reviews are kept.**
  The daemon I review on hands the machine of a factory the finished reviews of that factory's changes, and remembers how far that machine has confirmed.
  It hands them over again until they have arrived.
- **The declared state of the fleet says where.**
  It holds which factory owns a change, and on which machine that factory runs.
- **On the other side it is an event again.**
  The daemon there puts each one on its own bus as `ChangeReviewed`, and its factories never know that it came from elsewhere.
- **The daemon I review on must reach the factory's machine**, so it must have added it.
- **What machines owe each other stays state**: what is declared and its status, a diff, a finished review.
  No other event crosses the mesh until a use asks for it.

This is the recommendation of [events across machines](../open-questions.md#events-across-machines), which is still open, and nothing before the factories depends on it.

## What it replaces

| Before | Now |
|---|---|
| A contract of review, `Checkouts`, that the daemon filled, and then an event of the sessions, `CheckoutsChanged`. | A contract of the inbox, `RowSource`: a stream of rows, the whole set and its moment each time. The daemon fills it, review hears the branches of each set as an input, `BranchesStated`, and knows no session and no row. |
| Review builds the inbox by reading its own maps after every input, and reads the changes back out of the inbox. | The inbox hears `ReviewEvent`, and reads the change that the event names. Review holds the changes, and no row. |
| `ChangeAppeared` and `ChangeLeft` mean that a row names a branch, or that none does any more. | They mean that a change is known, or is not any more: by a checkout or by a pull request. |
| Three verdict events. | One, `ChangeReviewed`, with the verdict in it. |
| The app sends two operations to get a review to a session. | It still does, for the key I press. What happens by itself when a review is finished is a route of the root. |
| The event bus of `komrade-daemon` that feeds `GET /api/events`. | It stays as it is, for today's API. The new bus is beside it and does not use it. |

The contracts that ask for something and get an answer stay contracts: the feed, the content, review's clones, the stores.
An event is for what a feature tells without being asked.
