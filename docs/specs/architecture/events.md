# Events

Features are decoupled, and they react to each other.
A feature says what happened as an event, and never says who should care.
The host decides that: it routes every event.

This document is short on purpose.
The design starts simple, and grows where a use asks for it.
[The page on changes and items](../changes-and-items.html) draws every event of review on one map, and Tom approved it on 2026-12-07.

## What an event is

An event is a fact that a feature states: something that happened in it.

| Feature | Events, for example |
|---|---|
| `fleet` | `ProjectDeclared`, `ProjectChanged` and `ProjectRemoved`, with the project, and the same three of a factory: `FleetEvent` in `komrade_fleet`. All six are built. `DirectoryStated`: the fleet directory after one of them, whole. `ProjectRemoved` goes to `workspaces`, which forgets the clones that were workspaces of it; when it is lost, they are workspaces again once I declare the project again. Later `MachineJoined`, and `MachineStoppedAnswering`, with since when. |
| `workspaces` | `WorkspacePlaced`, `WorkspaceMade`, `WorkspaceArchived` and `WorkspaceRemoved` say who asked for it. `WorkspacePlaced`, with its machine, and whether it was started or adopted. `WorkspaceWithdrawn`: the worktrees of one that was started were not made after all, so nothing of it is left and its name is free again; it may follow `WorkspacePlaced`, and never one that was adopted. `WorkspaceMade`, on its machine, with its directory and what its first session is started with. `WorkspaceArchived`, `WorkspaceRemoved`. `CheckoutRemoved`: a worktree or a clone that was no workspace is gone, with its path. `TreeStated`: every project with what is in it, [whole](#the-tree-is-stated-whole). |
| `sessions` | `SessionStarted` and `SessionEnded`, with who asked for it, and with its place and its address then, when it is in a workspace: whoever hears of an end cannot work that out, because the record is gone. A session in a worktree that was made for it says so too: it has no address, and gets one when that worktree is adopted. `ConversationKept`, when another conversation of its agent is kept with it. `MainSessionNamed`, with its address: I named it the main session of its workspace. `RecordsReadable`, when the records of others cannot be read than at the reading before. `SessionsPlaced`, when some came into another place, and so have another address. `SessionStatusChanged`, with its address then, the status it left, the one it has and since when, where that matters: its agent is done, failed or gone, or it waits for me. It is built, and goes to the journal and to `walkie-talkie`. `SessionsStated`: the sessions of this machine, whole, each with its place and its status. |
| `walkie-talkie` | `MessageSent`, with its sender, its recipient, its type and its safehouse, and never its text. `MessageArrived`, in a mailbox that this daemon keeps. `MessageHandedOver`, once its recipient read it. `AgentWentOn`, with its session: an agent that could not be woken is in a turn. |
| `questions` | `QuestionAsked`, `QuestionAnswered`, when I answered it from here, and `QuestionOver`. Each has the ID of the question and its session, and never what was asked or answered. |
| `orchestration` | `TaskReady`. `DispatchEnded`, with its outcome. `GateOpened`. `GateResolved`. |
| `komrades` | `KomradeWoke`, with what woke it. `KomradeSlept`. |
| `review` | `ChangeAppeared`. `ChangeMoved`, with which head moved and its commit. `PullRequestChanged`. `ChangeLeft`. `ChangeRead`. Later `ChangeReviewed`, with its [verdict](#verdicts). [The events of review](#the-events-of-review) lists them all. |

- **A feature's events are a closed set.**
  The sans-IO crate of the feature holds them as one enum: `ReviewEvent` in `komrade_review`, `WorkspacesEvent` in `komrade_workspaces`, `SessionsEvent` in `komrade_session`.
- **Events come out of the state machine.**
  `handle` returns them among its outputs, next to what the edge should do.
  A test reads them like any other output.
- **An event carries what makes sense for it.**
  `ChangeMoved` carries the change and its head, and whoever wants more asks.
  No rule says how much: each event is shaped for what it tells.
- **An event says that, and the listener asks what.**
  Whoever hears an event of review and needs more reads it from review: the pull request of the change, its base, its place in its stack.
- **An event names nothing outside its feature.**
  Review's events speak of changes, heads, marks and reviews.
  They never speak of a session's window or a machine's tmux, and never of a row, a group or an item: those are words of the [inbox](../domains/changes.md#inbox), which review has no type for.
- **An event names its actor** when someone did it: me, a session by its address, a Komrade or a machine, as [the control plane](control-plane.md#who-asks) handed it.
- **"When" is the moment it happened in the world**, and never the moment the feature heard of it.
  The date of a commit, what a forge says of a pull request, the moment I finished a review.
  So a daemon that starts again and hears everything anew states no newer moment.

## Six ways one part tells another

Only two of them are events.

| The way | Between | Carried by | Can one get lost? | For example |
|---|---|---|---|---|
| An event on the bus | Two features. | `FeatureEvent`, on the `Bus` of `komrade_events`. `route` in the host turns it into an input of another feature: `komrade_daemon`. | Yes. The bus in memory drops the oldest for a listener that falls behind. | `DirectoryStated`, which review, the workspaces and the mail take. Every `ReviewEvent`, which the journal alone hears today. |
| An event inside a feature | Review's changes and the inbox. | Review's server hands each event to the inbox, in order, before it puts it on the bus. It is the same value. | No. It is one task, one event after the other. | How the inbox hears that a change moved. |
| An input | The edge, into a state machine. | `Review::handle(input, now)`. | No. | `Delivered`, `BranchesStated`, `Fetched`, an operation. |
| An output | A state machine, out to the edge. | What `handle` returns. The server carries it out, mostly by calling a contract. | No. | `Fetch`, `AskNow`, `LookAt`, `SaveChangeMarks`, `Emit`. |
| A live stream | A daemon, to HQ. | The [control plane](control-plane.md): a snapshot, then changes under revisions. It carries state, and no event. | It heals: a follower that falls behind gets a resync. | `group-changed`, `files-changed`. |
| An operation | HQ, to a daemon. | `POST /api/review/operations`, with an answer or an error. | It fails where I see it. | `refresh`, `mark-read`. |

What asks and gets an answer stays a contract, and is no event:

| It stays | Because |
|---|---|
| The workspaces ask for the sessions of a worktree to become part of the workspace that it is adopted as, and for the sessions of a workspace to end before its worktrees go: `Occupants`, which the host fills with the sessions. | The adoption is answered once the sessions kept it, or with why they did not. The worktrees wait for the answer, and stay when a session does not end. An event may be lost, and nobody answers one. |
| The workspaces ask which sessions are part of a workspace and whether an agent in them works, before it ends: `Occupants` too. They hand over the sessions that I agreed to end, and the sessions look again right before the first one ends: their refusal names the sessions whose agents work, and says that nothing ended. | The end waits for the answer, and is refused when an agent works that I did not agree to cut off, or when that is not known. |
| The workspaces ask which sessions are in a directory, before they remove a worktree or a clone that is no workspace: `Occupants` too. It has those end that the request names. | The removal waits for the answer, and is refused when there is a session that was not named, when one does not end, or when that is not known. |
| The workspaces ask whether a branch was merged at the commit that is checked out: `Merges`, which the host fills with review. | The end of a workspace waits for the answer, for five seconds at most. |
| The questions ask whether whoever asked still waits for me, and who stands still in a terminal: `Askers`, which the host fills with the sessions, and with the mail for the agents that could not be woken. | A question ends only when that is known, so it waits for the answer and stays when there is none. An event that is lost would leave one on the list, or close one. The mail has two seconds of the five that a look has, and what it does not say in time hides its own rows alone. |
| The questions hand over my answer as a letter: `Couriers`, which the host fills with the mail. | The question ends once the letter went out, so it waits for what came of it, and the answer stays when it did not. |
| The daemon tells the questions that somebody began to wait for me, or waits no more, which it hears from the sessions, and by `AgentWentOn` from the mail: `agents_changed`. | It says only that it is worth another look, and what is so the questions ask. One that is lost costs time, until they look by themselves. |
| The fleet asks which workspaces are left in a project: `ProjectWorkspaces`, which the host fills with the workspaces. | A project is removed only when none is, and not when that is not known. |
| The control server tells review how many follow: `FollowersChanged`, `ChangeFollowersChanged`. | It is a count of connections, and no fact of the domain. It is told already: nothing polls. |
| Review orders a feed: `work`, `rest`, `look_at`, `look_for_merges`, `ask_now`. | They are outputs that the server carries out. `look_at` and `look_for_merges` hand over the whole set, so twice is harmless, and an event that is lost would not be. |
| Review orders its clones: `Fetch`, answered by `Fetched` or `FetchFailed`. | An order and its answer. The fact that follows is an event: `HeadFetched`. |
| Review asks a feed after some branches: `AskMergedFrom`, answered by `MergedFromAnswered`. | Someone waits for the answer. The fact that follows is an event: `PullRequestMerged`. |
| Review orders a store: `SaveKnownPullRequests`, `SaveChangeMarks`. | A store does not listen for `ChangeRead`. A mark that was said and not saved would be wrong after a restart, so saving is review's own duty, in the same step. |
| HQ sends `refresh`, and says which change it looks at by following its stream. | An operation for something I did, and a stream. |

## The events of review

All of them are variants of `ReviewEvent`, in `komrade_review`, and review returns each as `Output::Emit`.
"In the same step" is what review does itself with the same input: that is an output, and no listener.

What happened to a change:

| Event | Carries | Says | Review says it when | Who listens |
|---|---|---|---|---|
| `ChangeAppeared` | The change, and [since when it is known](#what-was-there-before-the-start). | The change is known now. | A source states a checkout on its branch, a forge delivers a pull request of it, or the archive kept one, and review did not know it. | The inbox puts it on the item of its workspace, in the stacks it is part of, or gives it an item of its own. Later a notification: "this asks for your review". |
| `ChangeMoved` | The change, which head, the commit it was at, its commit, and when. It was at none when the change had no such head until now: a local head is not kept, so each start says so once of every checkout of a change that was kept. | One of its [heads](../domains/changes.md#heads) is another commit. | Local: a source states another head commit for its branch. Pushed: a delivery names another head for its pull request. | The inbox writes the read state of its item again, in each inbox that is followed for that head, and when it moved. In the same step review works out unread for that head, and asks its clones for the commit: at once when the change is followed, and [ahead](../domains/reviewing.md#content) while it is unread. |
| `PullRequestChanged` | The change, the news with the number, and when. | What its forge says of a pull request from its branch changed, each with an event of its own when there are several, into other bases. The news is the first of these that is so: it came; it went; its [checks ended](#when-checks-ended); or it was edited, which is anything else. | A delivery. One that comes with a change that nobody knew is said after its `ChangeAppeared`, but not of what was there before the start. "When" is what the forge says: `updated_at`. | The inbox attaches it again, with its checks. In the same step review tells the followers of the change, and hands the feed the set to look at. |
| `PullRequestMerged` | The change, the number, the commit its head was at, when, and [since when it is known](#what-was-there-before-the-start). | A pull request of it was merged. | The feed says what was merged from the branches that checkouts have, or from the one that someone asked about, and review did not know of this one. Once for each, for as long as review [keeps it](../domains/changes.md#known-pull-requests): a branch that is checked out again more than 30 days after its last checkout went says its merges again, each with the moment it had, as known before the start. "When" is the moment of the merge. | Nobody yet. Later the workspaces, over the bus: a branch that was merged at the commit it is at is [safe to archive](../domains/workspaces.md#the-life-of-a-workspace). Whoever starts, or lost an event, reads every known merge from review. |
| `MergeDescribed` | The change and the number. | The title, the base and the address of a merged pull request are known now. | The feed says them of a merge that was kept without them. | The inbox. |
| `UnmergedChanged` | The change. | The pull request of its branch that was not merged is another one, or was closed or opened again. | The feed says it of a branch that a checkout has. | The inbox: the row of the branch names that one, or the merged one. |
| `ChangeLeft` | The change. | The change is not known any more: no checkout has its branch, and no forge has an open pull request of it. | A statement or a delivery that no longer holds it, once every source that stated its checkouts looked everywhere: before that a checkout may be there that was not found yet. A pull request that it had went first, with its number. | The inbox takes its item, and takes it out of the stacks. Review does not wait for the event with the rest: once no source and no forge has the change, it tells its followers `left`. The moment from which `review.keep_marks` counts is noted when review [can tell](../domains/reviewing.md#where-marks-are-kept) that the change is gone. |
| `BaseChanged` | The change, and its base. | It is compared with another branch now, so a stack may have moved. | A forge points a pull request at another base, as it does when the one below merges. Or a source states another base. | The inbox hangs the stacks again. |
| `ForgeStatusChanged` | The host, and its status. | How current a forge is changed: it delivered, or it could not be asked, and why. | A delivery, a failure of the feed, or what the archive kept. | The inbox writes its list of sources again: `GitHub · as of 14:02`. |
| `ForgeAsked` | The host, what the question was about, why it was asked, how long it took, how it ended, and what it cost and what is left when the forge says so, also of an answer that is of no use. | A forge was asked something. A question that never left this machine is not said, as when nobody is signed in or there is no connection. It names no change, and holds no title, no word that I search with and nothing of what the forge said when it refused. | The feed says it of each question that it asked, also while it rests, and before what the answer brings. What somebody waits for is answered to them next to it. | The [journal](../domains/journal.md). |
| `HeadFetched` | The change, and the head. | Review's clone has this commit now: from its forge, or from my clone on this machine. | Its clones answer a fetch. | The inbox writes `new` on its item. In the same step review counts the new commits, from the read mark. |
| `HeadCounted` | The change, and the head. | The commits of the head past the read mark are counted now, and nothing was fetched for that. | A clone answers what it was asked when I read the change, as for a head with no base. | The inbox writes `new` on its item, or that it is read. |

What I marked:

| Event | Carries | Says | Review says it when | Who listens |
|---|---|---|---|---|
| `ChangeRead` | The change, and the head. | I read the change, up to this commit. | HQ sends `mark-read`, with the head I had on the screen. | The inbox writes the read state of its item again. In the same step review saves `ChangeMarks`, works out unread for both heads, and answers with the mark it replaced and the one that is there now. |
| `ChangeMarkedUnread` | The change. | I took the read mark away. | HQ sends `mark-unread`. | The inbox: every head of it is unread again. |
| `ChangeSeen` | The change, the head, and the commit it was compared with. | I looked through it up to this head. | HQ sends `mark-seen`. Also when I finish a review. | Nobody outside review yet. In the same step review saves the marks, tells its clones to keep that head, and tells the followers of the change what is new now. |
| `FileViewed` | The change, and the path. | I marked a file as viewed. | HQ sends `mark-viewed`. | Nobody outside review yet. In the same step the followers of the change get `6 of 14 viewed`. |
| `ChangeMarkedUnseen`, `FileMarkedUnviewed` | As the two above. | I took that mark back. | HQ sends `unmark-seen` or `unmark-viewed`. Undo sends them too. | As the two above. |
| `ThreadsAnswered` | The change, and how many of its threads wait for me. | A session had the last word in so many threads that are not resolved: another number than was said before. | A review log is saved, or the store lists its logs at the start. | The inbox writes the number on the rows of the change. The journal takes nothing of it. |
| `LastVerdictChanged` | The change. | Another verdict of mine on it is the last one now, or none. | A review log is saved, the store lists its logs at the start, or the log went with its change. | The inbox writes my last verdict on the rows of the change. Nobody else: a listener that wants what I decide hears `ChangeReviewed`, which no start repeats. |

What I decided:

| Event | Carries | Says | Review says it when | Who listens |
|---|---|---|---|---|
| `ChangeReviewed` | The change, the number of the review, the head, the verdict, and when. | I finished a review of it. | HQ sends `finish-review`. Never for a draft or a single comment. | The [journal](../domains/journal.md#kinds), as `verdict-given`. Later `orchestration` completes the task of the change, or dispatches it again with my review as its brief, on the [verdict](#verdicts). |

- **A head that moves past my read mark has no event of its own.**
  It is `ChangeMoved`.
  Unread is worked out from the mark and each head, when a head moves, when a head is fetched and when a mark is set, and it is kept nowhere.
- **Every mark has an event for setting it and one for taking it back.**
  Undo sends each of those operations, and an event for one half of a pair would be a trap.
- **`ChangeMoved` names the head as a value**: local or pushed.
  A listener that does not care matches once, and a third kind of head, on another machine, would be a value and no new event.
- **An event arrives with the [step](../plan.md) that builds what it says.**
  All of them are built.

### What was there before the start

As a daemon starts it hears of every change anew, and none of that is news.
So `ChangeAppeared`, a pull request that came, and `PullRequestMerged` say since when it is known: `BeforeTheStart` or `ThisRun`.

| Said by | Is from before the start | Is of this run |
|---|---|---|
| The archive | Everything. | |
| A forge | Its first delivery, when nothing that it delivered was kept. | Every other one. What came while no daemon ran is news. |
| A source of checkouts | Everything that it states while it did not look everywhere, and in the first statement for which it did. | What it states after that. |

Of a merge it is told by the pull request and by the moment, because a forge names the last merges of every branch that is checked out, however old they are:
- It is of this run when it was merged after the daemon started, whenever its branch became known.
  While nobody looks, the daemon watches no branches, so a pull request that an agent opened and merged at night is first heard of in the morning, and is news then.
- It is of this run when its forge named the pull request as open, in this run or in what the archive kept: so a merge while no daemon ran is news, and so is one that is from before the start by a clock that is ahead of the forge's.
- Every other one is from before the start: a project that I declare now brings only the merges since the daemon started, and none of the hundreds of before.
- One that this run said already, of a branch that is checked out again after its merges were let go, counts as known before the start too, so it is news once.

A source of checkouts states what it has so far, and the first rows of a daemon come before any project was searched.
So a statement says whether its source looked everywhere, `Looked`, which the daemon takes from the [search of the tree](control-plane.md).
A project that I declare while the daemon runs is a new place to look in, so what is found in it was there before too.
When its search is over before the rows were read, the daemon states the rows twice, first as not looked everywhere.
A worktree that I make by hand meanwhile counts as one that was there.

A disk that is not mounted is not told apart: the search ends without it, and its source says that it looked everywhere.
So when it was away as the daemon started, its branches are of this run once it is back, and a change that was kept and has nothing else has left until then.
When it goes away while the daemon runs, a workspace on it keeps the branch of its record.
A worktree on it that is no workspace has no row from the next time that everything is read, while its source still says that it looked everywhere.
So a branch of one that has nothing else, no pull request and no other checkout, has left, and appears as of this run once the disk is back.

A change that is not known any more, while a source did not look everywhere yet, is held until it did:
- When the directory of the fleet cannot be read, no project is ever searched, so `ChangeLeft` is never said in that run, and no mark and no review log goes.
- What is held is not kept: when the daemon stops before every source looked everywhere, nobody says that the change left.

### When checks ended

The checks of a head ended when one of them failed, or when every one is done and none failed.
- It is said at the first failure, while others may run: the event says how many are `running`.
  When those are done, the news is only that the pull request was edited, so whoever waits for all of them reads that count, and reads review again.
- It is said again of the same head when a check runs again and ends, and of each new head.
  So whatever it starts has to expect it more than once.
- It is not said again when the forge did not say the checks for a while and then says them as they were.

## An event inside a feature

The inbox is a part of review's feature, in a crate of its own, `komrade_review_inbox`.
It hears every event of review, and it does not listen on the bus.

- **Review's server hands each event to the inbox first**, in the order review returned them, and then on to the host, which puts it on the bus.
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
  subgraph host["The host: komrade_daemon"]
    BUS(["Event bus"])
    ROUTE["route<br/>an exhaustive match"]
    BUS --> ROUTE
  end
  WS["workspaces"] -->|its events| BUS
  SE["sessions"] -->|its events| BUS
  WT["walkie-talkie"] -->|its events| BUS
  RV -->|its events, after the inbox heard them| BUS
  OR["orchestration"] -->|its events| BUS
  ROUTE -->|the tree of a project, as stated branches| RV
  ROUTE -->|the tree of a project, as items| IN
  ROUTE -->|the sessions of a machine, as rows under their workspace| IN
  ROUTE -->|a workspace that wants a first session · one that goes| SE
  ROUTE -->|ChangeReviewed · a session that stopped| OR
  ROUTE -->|a task that became ready · mail| KO["komrades"]
  BUS -->|an entry, or none, by a match of its own| JO["journal"]
```

- **Features never name each other.**
  Review does not depend on the crates of `workspaces` or of `sessions`, `sessions` does not depend on those of `workspaces`, and `orchestration` does not depend on review's.
- **The host routes.**
  `komrade_daemon` holds one function that takes every event and says which input of which feature it becomes.
  It is an exhaustive `match`: a new event does not compile until the host says what happens to it, even when that is nothing.
  Today every event of review ends in an empty arm of it: the journal alone hears them, in [a match of its own](../domains/journal.md#how-an-entry-gets-there).
- **A reaction is an input.**
  What a feature does about another feature's event goes through its own `handle`, like everything else it does.
- **The app has a root too.**
  `komrade_hq` holds the features of the app side by side, hands what the live streams of the daemon bring to their inputs, and routes their events the same way: see [the app is features and a root](crates/hq.md#the-app-is-features-and-a-root).
  The app listens to no event of the daemon: it follows streams.

Today what review shows does not come over the bus: a source of rows and the feed of a forge are contracts, streams that the edge follows.
`komrade_daemon` fills the first as its `CheckoutReporter`, with the workspaces and worktrees of the tree it is told and the sessions: one statement, which review's server reads twice, as the branches for review and as the rows for the inbox.
In the target, `workspaces` states the tree of each project as its events, and `sessions` the sessions of each machine, and the host's `match` maps them into the inputs of review and of the inbox, so no feature names another: see [the routes](#the-routes).

Whatever states something states the whole of it, with its moment.
Whoever takes it holds the newest: the same set twice changes nothing, and an older one that arrives after a newer one is left out.
So a stream or a bus may deliver twice, or late, and nothing is made twice.

### The tree is stated whole

`TreeStated` holds every project, its folders, its workspaces and its discovered worktrees, the worktrees outside every project, and the clones of each project whose directory was searched, each time any of it is another one.

- **A later statement makes up for one that was missed.**
  It says everything that the one before it said, and what is gone is not in it.
  A listener therefore acts on what the tree is, and never on how it differs from the last one it heard.
- **Each has a later moment than the one before**, also when the clock of the machine was set back, so a listener may leave out what is not later than what it has.
- **Each project says whether it is known**: it is still being read, it is there, or it cannot be read.
  A workspace that is missing from a project that is not known is not gone.
- **It is stated when the daemon starts, with every project in it**, also when there is none.
- **The last statement is never the one that is missed**: the bus drops the oldest for a listener that falls behind.

## The bus

The bus of a daemon carries one enum, `FeatureEvent`, with a variant for each feature that holds that feature's events.
`komrade_events` is its seam: the `Bus` and `Subscription` contracts, and `MemoryBus`.
Review, the fleet, the workspaces, the sessions, the Walkie Talkie and the questions state events today.

- **The bus is a seam.**
  `Bus` puts an event on it, and a `Subscription` takes every event that was published after it was made, in order.
  The crate knows no event: the bus carries whatever the host makes of them.
- **The bus is in memory for now**, as `MemoryBus`, inside one process.
  A bus on Redis or on Kafka is another implementation of the same contract, in a crate of its own.
  Tom: "Just start simple for now, let the events carry what makes sense."
- **It keeps nothing.**
  An event that no subscription took is gone, and a subscription that falls further behind than its capacity misses the oldest events, and learns so from `Missed`.
- **So the bus is for what may be missed.**
  A notification may be.
  The inbox may not, and hears review [inside its feature](#an-event-inside-a-feature).
  What happened is kept by [the journal](#the-journal-keeps-them), and a finished review is kept by review before its [verdict](#verdicts) goes out.
- **No feature holds the bus.**
  The binary builds it, and the host is handed it, puts each feature's events on it and routes what comes off it.
- **The bus is inside one daemon.**
  Nothing of it crosses the mesh: see [between machines](#between-machines).

The contracts that ask for something and get an answer stay contracts: the feed of a forge, the content, review's clones, the stores.
An event is for what a feature tells without being asked.

## The routes

These are the routes that the design depends on.
Every other event goes to the journal, or to nobody.

| Event | Of | Becomes an input of | So that |
|---|---|---|---|
| `DirectoryStated`: the fleet directory changed | `fleet` | `workspaces` | The workspaces know every project of the factories that this machine is the hub of, with its directory. It is whole, so a later one makes up for one that was missed. As the daemon starts, the host reads the directory from the fleet, and hands it over before anything is served. Built. |
| `DirectoryStated`: the fleet directory changed | `fleet` | `review` | The inbox knows the [code](../domains/workspaces.md#a-code-for-a-repository) of each repository that has one, and shows its pull requests with it. As the daemon starts, the host hands over the codes of the directory that was kept. Built. |
| `DirectoryStated`, `TreeStated` | `fleet`, `workspaces` | `walkie-talkie` | There may be other addresses, so who reads whose mail is looked up again. Built. |
| `ProjectRemoved` | `fleet` | `workspaces` | The workspaces forget the clones that were workspaces of it. When it is lost, they are workspaces again once the project is declared again. Built. |
| `TreeStated`: the tree of the projects changed | `workspaces` | `sessions` | The sessions know which directory is which workspace, and keep the place of a session whose worktree was adopted. Built. |
| `TreeStated`: the tree of the projects changed | `workspaces` | `review` | Review hears the branches of each workspace and their heads, as `BranchesStated`, and its inbox states a row for each workspace. Built through the daemon's own `CheckoutReporter`, which is told the tree, reads the heads, and states the rows and the branches in one statement. |
| `TreeStated`: the tree of the projects changed | `workspaces` | `fleet` | The clones in the directory of a project give it their repositories, and one that is gone takes its own away. It says nothing of a project whose directory was not searched yet or cannot be, which keeps those that it had. It is whole, so a later one makes up for one that was missed. Built. |
| `SessionsStated`: the sessions of this machine changed | `sessions` | `review` | Its inbox lists each session under the row of its workspace, with its agent and its status, and works out the [roll-up](../domains/sessions.md#status) of the workspace. A free session is listed apart. Review hears nothing of it: a session names no branch. |
| `WorkspaceMade`, with a first session | `workspaces` | `sessions` | The machine of the workspace starts my shell in its directory. When the event is lost the workspace has no session, and opening it starts one. An agent never starts this way: [the daemon makes the workspace and starts the agent itself](control-plane.md#starting-a-workspace-with-its-session), and whoever asked hears how it went. |
| `WorkspaceArchived`, `WorkspaceRemoved` | `workspaces` | `sessions` | The sessions that were started in it meanwhile end. The others ended before its worktrees went, through [a contract](#six-ways-one-part-tells-another). Built. |
| `CheckoutRemoved` | `workspaces` | `sessions` | The shells that komrade started in it end, and those that I started there by hand go on. When it is lost, such a shell runs on in a directory that is gone. Built. |
| `SessionEnded` | `sessions` | `workspaces` | The tab of the session leaves [the layout](../domains/workspaces.md#its-tabs-and-panes) of its workspace. When it is lost, the layout names a session that is not there, which no client shows, until the daemon starts again and tells the workspaces which sessions have a record. Built. |
| `SessionEnded` | `sessions` | `walkie-talkie` | The mail forgets what it remembers of the session, and looks up again who reads whose mail. When it is lost, my mailbox says that the session waits for my answer until it is worked out again. Built. |
| `ConversationKept` | `sessions` | `walkie-talkie` | The session may be the main one of its workspace now, so who reads the mail of the workspace is looked up again. When it is lost, that happens as soon as the host [learns that it missed events](#after-missed-events). Built. |
| `MainSessionNamed`, `RecordsReadable` | `sessions` | `walkie-talkie` | The same: another session may be the main one now, or can be again. Nothing looks at the records for the second, so it is told with the next reading of them, which every list of the sessions is. Built. |
| `SessionsPlaced` | `sessions` | `walkie-talkie` | The same, for sessions that came into another workspace, or into their first one. The tree of the workspaces is stated before the sessions are in it, so that alone is too early. Built. |
| `ChangeReviewed` | `review` | `orchestration` | A [verdict](#verdicts) completes the task of the change, or dispatches it again. |
| `SessionStatusChanged` | `sessions` | `walkie-talkie` | An agent whose turn ended may be [woken for its mail](../domains/walkie-talkie.md#who-is-woken). When it is lost, whoever waits to wake it looks again as soon as the host [learns that it missed events](#after-missed-events). Built. |
| `SessionStatusChanged`, `SessionEnded` | `sessions` | `orchestration` | A worker whose turn ended while its dispatch is open is [supervised](../domains/orchestration.md#supervision). |
| `AgentWentOn` | `walkie-talkie` | `questions` | The list of who waits for me is looked at again, and the agent leaves it. The mail says it because it hears a prompt first. When it is lost, the agent stays on the list for up to 30 seconds. Built. |
| `TaskReady` | `orchestration` | `komrades` | The Komrade that works the board of the factory wakes with the task, when it has that trigger. |
| `MessageArrived` | `walkie-talkie` | `komrades` | A Komrade wakes with its mail. |
| Every event | Every feature | `journal` | It becomes one entry, or none. |

### After missed events

The host does not know which events the bus dropped for it.
So it tells the mail that the addresses changed: the mail forgets for whom nothing is unread, and everybody who waits looks again.

### Verdicts

A finished review is one fact, and review states it as one event: `ChangeReviewed`, with the change, the number of the review in its log, the head it was made on, the verdict and the moment.
Review does not know who hears it.
The host routes it to orchestration, which finds the task whose dispatch made the change.

| The verdict | Means | Orchestration |
|---|---|---|
| Comment | I said something, and decided nothing. | Leaves the task in review. |
| Approve | The change may merge. | Notes it. When every change of the task is approved, the task is done. |
| Request changes | It may not, until the author answers. | Dispatches the task again, with my review as its brief. |

- **It is one event, and not one for each verdict.**
  The host matches on the verdict where it routes, and a listener that wants every finished review matches once.
  This takes the place of `ChangeApproved`, `ChangesRequested` and `ChangeCommented`.
- **Only finishing a review states it.**
  A draft and a single comment say nothing outside review.
- **It names a change, and never a task or a factory.**
  The change leads to its task through its workspace, and a verdict on a change that no task made goes nowhere.
- **The review is kept before the event goes out.**
  Review says it once it is known that the review log is kept, so whoever hears the event can ask for the review itself.
- **Orchestration does not hang on the event alone.**
  It is said once, and a daemon that ends right after the review was kept never says it, and the bus can drop it.
  So orchestration reads the last review of each change that it waits for as it starts and [after missed events](#after-missed-events), and knows by the number which one it acted on.
- *Assumed*: **the journal can miss a verdict** in the same way, and reads nothing back.
  It says what went on, and the review log has every review.
- **Finishing a review is not undone**, because the event tells others.

Only the journal listens today.
See [review closes the loop](../domains/orchestration.md#review-closes-the-loop).

## The journal keeps them

The bus forgets: an event that nobody routes is gone.
The [journal](../domains/journal.md) is where what happened is kept.

- **The host says which entry an event becomes.**
  A second `match`, next to the one that routes events between features and as exhaustive, maps each one to an entry of the journal, or to none.
- **A feature never names the journal**, and the journal states one thing about itself: that the daemon started.
- **A trigger of a Komrade is a filter on the journal**, such as "a pull request opened in `platform`".
- **The journal is no event sourcing.**
  No state is rebuilt from it.

## Between machines

Events never cross machines as events.
A bus is inside one daemon, and a route joins two features of one daemon.

| What travels between machines | How |
|---|---|
| State: the tree of a project, the status of a session, a board | The live streams of the control plane, which is proposed to run [over the mesh](control-plane.md#over-the-mesh). |
| Mail | The [Walkie Talkie](../domains/walkie-talkie.md), which hands a message over until the other side has it. |
| What happened | The journal of each daemon, read from a number. |

The status of a session is stated on the machine that runs it, and reaches the hub of the factory of its workspace as state: the hub follows the live state of `sessions` on each machine that runs one of its workspaces.
On the hub, `sessions` then states the event that its `orchestration` hears.
A workspace is made at its hub and on its machine: the machine side of `workspaces` states `WorkspaceMade`, and the host of that machine hands it to its own `sessions`.

### Verdicts on another machine

A factory can run on another machine than the one I review on, and its orchestration has to hear the verdicts of its changes.
A verdict reaches orchestration as an event only when review runs at the hub of the factory of the change, which is proposed: see [where reviews live](../open-questions.md#where-reviews-live).
Then HQ reaches review on that hub over the mesh, and the verdict is stated where orchestration hears it.

## What it replaces

| Before | Now |
|---|---|
| A contract of review, `Checkouts`, that the daemon filled, and then an event of the sessions, `CheckoutsChanged`. | A contract of the inbox, `RowSource`: a stream of rows, the whole set and its moment each time. Today `komrade_daemon` fills it, and in the target the events of `workspaces` and `sessions` do. Review hears the branches of each set as an input, `BranchesStated`, and knows no session and no row. |
| Review builds the inbox by reading its own maps after every input, and reads the changes back out of the inbox. | The inbox hears `ReviewEvent`, and reads the change that the event names. Review holds the changes, and no row. |
| `ChangeAppeared` and `ChangeLeft` mean that a row names a branch, or that none does any more. | They mean that a change is known, or is not any more: by a checkout or by a pull request. |
| Three verdict events. | One, `ChangeReviewed`, with the verdict in it. |
| The app sends two operations to get a review to a session. | For the key I press it sends three: it takes the comments from review, sends them as mail, and tells review how that ended. What happens by itself when a review is finished is a route of the host. |
| An event bus of `komrade_daemon` that fed `GET /api/events` of the old API. | Gone, with that route. |
