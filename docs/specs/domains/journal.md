# Journal

The journal is a kept, numbered stream of facts: who did what, when, on which machine.
Every daemon keeps one, for what happened there.
I read it from a number onward and miss nothing, in HQ's journal place and with the CLI.
It is [for me alone](#who-reads-it): no agent and no Komrade reads it.

*Built today*, in [steps C1 and C3](../plan.md#c1-the-first-slice): the daemon records what review, the workspaces, the sessions and the Walkie Talkie of one machine say, [keeps it](#how-an-entry-is-kept), and `komrade journal` prints the last entries or those since one of them, and follows them.
The live state says what is left at each forge.
In HQ the [last entries](#what-is-built-of-it) are a place, with a filter.
A filter of the CLI and of the daemon, the totals and the journal of the fleet are the target, and [the plan](../plan.md) builds them in phase C and later.
The design was first written as [issue #111](https://github.com/cruxy-eu/komrade/issues/111), which asked how many calls komrade makes to GitHub and where to see them.

## Entry

An entry is one fact, in komrade's words.

| Field | Meaning | Example |
|---|---|---|
| Number | Its place in the journal of its machine, given by that journal. One more than the entry before it. | `4813` |
| Machine | The machine whose daemon kept it. With the number, it identifies the entry. | `minipc` |
| When | The moment its daemon heard of it, by the clock of that machine. A merge and what an agent became may be heard of later, so their kinds say when they happened. | `2026-12-11T13:58:02Z` |
| Actor | Who did it. See [actor](#actor). | `claude@komrade/fix-inbox` |
| Class | Whether it is a [fact or traffic](#facts-and-traffic), which its kind says. | `fact` |
| Kind | What happened, from a closed set, with the fields of that kind. See [kinds](#kinds). | `message-sent` |
| Subject | What it happened to, when it has one: a workspace, a session, a change, a task, a machine, a forge. | `komrade/fix-inbox` |
| Conversation | What the entries of one exchange share, when there is one: the safehouse of a message, the dispatch of a worker. | the safehouse `kafka-4` |
| Cause | The entry that led to this one, when it is known, by its journal and its number. | `entry-7f3a9c-4809` |

- **An entry holds identifiers, counts and durations.**
  It never holds a token, the text of a message or the text of a comment.
  Text stays with the feature that owns it, and an entry names it by its identifier.
- **An entry never changes once it is kept.**
  What happened later is another entry, which may name it as its cause.
- **Its fields borrow OpenTelemetry's words** (a time, an actor, a correlation, a cause), so an export to it is later one mapping in one adapter crate.

## Actor

Every entry says who did it.

| Actor | Who | Example |
|---|---|---|
| Me | I did it: from HQ, the picker, the CLI in my own shell. | I gave a verdict. |
| komrade | komrade did it by itself, of no one's asking: a reconcile, a forge asked because someone looks, a mail handed over. | komrade asked `github.com`. |
| A machine | Another daemon asked, by its key on the mesh. | `devbox` reported its status. |
| A session, by its address | The agent in a session did it, with the token it was started with. | `claude@komrade/fix-inbox` sent a message. |
| A Komrade, by its name | A Komrade did it, from its home session. | `yuri` dispatched a worker. |

The actor is what an operation of the [control plane](../architecture/control-plane.md) says of who asks, so every write of a session or a Komrade is in the journal under its own name.
How each proves who it is, is in [who asks](../architecture/agents.md#who-asks).

- **Whoever asks for something is the actor of all that it leads to.**
  The first session of a workspace is started by whoever started the workspace, and the sessions of one that is archived or removed are ended by whoever asked for that.
- **What nobody asked for is done by komrade**: a workspace whose worktrees were not made after all is withdrawn, and what was started in a workspace while it went is ended.
  So is what a daemon finishes after it started again, because who had asked for it is not kept.
- **A free session is no actor yet**: it has no address to be named by, so such an entry has no actor.
- **What a forge or git says of a change has no actor**: a branch moved and a pull request was merged, and neither says to komrade who did that.
- *Built today*: me, komrade and a session.

## Facts and traffic

Every kind is of one of two classes, by which a reader tells them apart.

- **A fact is something someone did**: an operation, a review, a session that started, a message, a pairing.
- **Traffic is komrade's own chatter**: a call to a forge, a delivery of a source, a message handed to another machine.

The daemon sends the class with each entry, so a reader also knows it of a kind that it does not know.
It follows from the kind and is not kept.
Both are kept for as long: see [retention](#retention).

## Kinds

The kinds are a closed set.
Each kind has its own fields, and the feature that states it is the one that did it.

| Kind | Class | Its fields | Stated by |
|---|---|---|---|
| `forge-asked` | traffic | The host, the question (the open pull requests, what was merged, what has a number, titles, the text of a number, or all that a pull request says), why (the feed began to work, somebody looks at a pull request, the feed was told to ask, checkouts have new branches, or somebody waits for the answer), the outcome, how long, and when the forge says so the cost, the budget left, its limit and when it resets | `komrade_review`, from what the feed of each forge says |
| `source-stated` | traffic | The source, how many rows, as of when | `komrade_review` |
| `change-appeared`, `change-moved`, `change-left` | fact | The change, and the commit it moved to | `komrade_review` |
| `pull-request-changed` | fact | The pull request, and what became of it: it came, it went, it was merged, or its checks ended | `komrade_review` |
| `verdict-given` | fact | The change, the number of the review, the verdict | `komrade_review` |
| `operation-received` | fact | The feature, the operation, the outcome, how long | `komrade_control_server` |
| `follower-joined`, `follower-left` | traffic | The feature, or the subject | `komrade_control_server` |
| `workspace-placed` | fact | The workspace, the placement asked, the machine it was bound to | `komrade_workspaces`, at the hub |
| `workspace-adopted`, `workspace-withdrawn`, `workspace-archived`, `workspace-removed` | fact | The workspace, its machine | `komrade_workspaces`, at the hub |
| `session-started`, `session-ended` | fact | The session, its agent CLI and model when it has one | `komrade_session`, on the machine |
| `main-session-named` | fact | The session that I named the main one of its workspace | `komrade_session`, on the machine |
| `session-status-changed` | fact | The session, the status it left, the status it took, what it waits for when it is blocked, and when it became so, as the agent said it | `komrade_session`, on the machine, only for changes that matter: into blocked, waiting, done, failed or none |
| `message-sent` | fact | The message's id, its sender, its recipients, its type, its safehouse, and the message that it replies to, when it replies to one | `komrade_walkie_talkie`, at the sender's side |
| `message-handed-over` | traffic | The message's id, the address it was handed to | `komrade_walkie_talkie` |
| `task-ready` | fact | The task, its mission, its project and its factory | `komrade_orchestration`, at the hub |
| `task-dispatched` | fact | The task, the dispatch, its attempt, the worker's session | `komrade_orchestration`, at the hub |
| `dispatch-ended` | fact | The dispatch, its outcome: completed, failed, or broken after three attempts | `komrade_orchestration`, at the hub |
| `gate-opened`, `gate-resolved` | fact | The gate, its question, the answer when resolved | `komrade_orchestration`, at the hub |
| `komrade-woke` | fact | The Komrade, the trigger that woke it | `komrade_komrades`, at its home |
| `machine-paired`, `machine-refused` | fact | The machine, its key | `komrade_mesh` |
| `machine-asked` | traffic | The machine, the question, the outcome, how long | `komrade_mesh` |
| `machine-stopped-answering`, `machine-answered-again` | fact | The machine, since when | `komrade_fleet` |
| `daemon-started` | fact | When the entry before it was, when there is one and its moment can be read | `komrade_journal`, as the first entry of each run |
| `events-missed` | fact | How many events went by before the host heard them | `komrade_daemon` |

- **The fields of a kind stand next to those that every entry has**, so none has the name of one of them.
- **A kind that a reader does not know reads as unknown.**
  An older HQ shows such an entry by its number, its time, its class, its actor and its subject, and skips its fields.
- **What is left of a budget can go up from one entry to the next.**
  GitHub counts one login in several windows at once, each with its own reset, and an entry says what is left in the one that its question was counted in.
- **Not every status is an entry.**
  A session goes from working to working at every tool call; only a change that someone would look for, such as a session that went blocked or done, is kept.
  So an ordinary turn of an agent is one entry, when it is done, and one more for each time that it waited for me.
  A helper that waits for me makes one of its own, also while the agent itself waits or works, and one that is done makes none.
  What an agent did before the daemon started is no entry, and neither is that I looked at what it finished.
  An agent that exits after it was done or failed stays so until I look, and has no entry for its exit.
- **A permission is an entry once its prompt waits for me**, with the moment at which the agent asked.
  A hook or a rule of mine may grant it at once, and then nobody would look for it.
  Claude Code says that a [prompt waits](../architecture/agents.md#status) after some six seconds, so a permission that I answer within those has no entry either.
  It does not say whose prompt it is, so each that asked for a permission and has no entry yet gets one: when a hook granted one of them, that is one too many.
  A permission that was asked for before the daemon started again, and whose prompt is said to wait after that, is an entry, because I still have to answer it.
  One whose prompt began to wait while no daemon ran has none.
  A question and a login are entries at once.
- **A dialog of an MCP server is an entry only when nothing else hides it.**
  It takes the place of a permission that the agent itself asked for less than some six seconds before, which then has no entry.
  After a permission that waited for longer and that I granted it has none, because nothing says that I granted it before the tool is through, and after one of a helper it has none either.
- **The newest entry of a session is not its status.**
  An agent that is done has its entry also while a helper of it waits for me, and [the card](sessions.md#status) shows the helper.
- **The text of a message is never an entry.**
  `message-sent` says that a message went from whom to whom, of which type, in which safehouse, and which message it replies to.
  What it said is in [the Walkie Talkie](walkie-talkie.md).
- **A message that replies to none says so, and an entry from before entries said it does not.**
  Of such an entry it is not known whether the message is a reply, and a reader says that, and never that it is none.

## How an entry gets there

```mermaid
flowchart LR
  GH["komrade_review_github<br/>what it asked"] --> RV
  RV["komrade_review<br/>ReviewEvent"] --> BUS
  WS["komrade_workspaces<br/>its events"] --> BUS
  SE["komrade_session<br/>its events"] --> BUS
  WT["komrade_walkie_talkie<br/>its events"] --> BUS
  OR["komrade_orchestration<br/>its events"] --> BUS
  BUS(["the bus of the host"]) --> WHICH["which entry, in komrade_daemon<br/>one exhaustive match,<br/>next to the one that routes"]
  WHICH -->|an entry, or none| J["komrade_journal"]
  J --> ST["the journal's live stream"] --> HQ["HQ, the CLI"]
```

- **Whoever does something states it, as an event of its own closed set.**
  No feature names the journal.
- **The host says which entry each event becomes, or that it becomes none.**
  One exhaustive `match` in `komrade_daemon` forces a decision for every event of every feature.
  See [events](../architecture/events.md).
- **What was there before the daemon started is no entry.**
  A daemon that starts finds every branch and every pull request that is there, and none of them happened then.
  Neither did [the merges of before](../architecture/events.md#what-was-there-before-the-start), of which a project that I add may have hundreds.
- **A session that ends without having started is no entry.**
  One whose terminal did not start keeps its record until I remove it, and nothing said that it started.
- **A workspace that was placed and not made after all has two entries**, `workspace-placed` and `workspace-withdrawn`: an entry never changes.
- **No entry holds the title of a pull request.**
  Its number names it.
- **Later: a disk that goes away and comes back** writes that its branches left and appeared, because nothing tells it apart from one that is empty.
- **Later: a session whose terminal did not start and that I open after that** has no entry of its start and none of its end: opening is no event.
- **Later: the end of a session says whether it ever started**, in `SessionEnded` itself.
  Until then the host works it out, from the starts of its run and the records that were there as it began.
- **The journal states one thing about itself: that the daemon started.**
  With the moment of the entry before it, `daemon-started` says from when to when nothing was recorded.
  A daemon that stops has no entry, because one that is killed could not make it.
  Reading the journal, following it and letting old entries go are no entries.
- **The journal records while nobody follows.**
  An entry asks nobody anything, so keeping it costs nothing that waits for a reader.

## How an entry is kept

- **An entry gets its number and its moment as it happens, and is shown once it is kept.**
  So nobody was shown an entry that a daemon which starts again does not have.
- **Many entries go into one commit.**
  One save runs at a time, and takes everything that waits, whole or not at all; what comes meanwhile goes together into the next one.
  Nothing waits for more to come: an entry that comes alone is saved at once.
- **A disk that hangs holds up what the journal shows, and never a daemon that runs.**
  No save is given up for taking long, because it may still go through.
- **When a save fails, entries are shown all the same**, and the live state says that they are not kept, and why.
  The save is tried again after a second, then after twice as long each time, up to a minute, also when nothing happens; what waits goes with it.
  They are said to be kept again once all that was shown is.
  At most 20,000 entries wait: past that the oldest is never kept, and its number is missing.
- **An entry that has no form to keep is left out**, and the log names it, so that it holds up no other.
  What the database refuses is tried again, because nothing tells whether the entry or the database is at fault.
- **A daemon that is told to stop saves what waits**, once, for two seconds at most, and logs how many entries are lost.
- **The numbers go on when the daemon starts again**, after the last one that is kept.
- **A number is given twice only when its first entry was not kept.**
  Whoever was shown entries that were not kept saw numbers that the next run gives to others.
  The live state says with which number this run began, so a reader who followed the run before, and whose last number is that one or a later one, knows it, says so and goes on from there.
  A reader who was away for a whole run may not notice: when that run gave its last number to another entry and kept it, the reader goes on after that number, and misses what was given the numbers up to it.
- **A daemon does not start without its journal.**
  When what is kept cannot be loaded, it says why, and in which file, and changes nothing.
  An archive that is not available is tried again, and one that hangs is waited for, for two seconds at most.
- **A damaged journal keeps the daemon from starting each time, until I repair it.**
  That is one whose ID or whose last number cannot be read, or that has only one of the two.
  With the daemon stopped, as in step 2 of [putting a copy back](reviewing.md#the-version-of-the-archive), emptying the tables `journal_book` and `journal_entries` of `archive.db`, both of them, begins a new journal.
  The entries are gone then, and everything else in the archive stays.
  Where the file itself is damaged, a copy is put back, without what came after it.
- **One entry that cannot be read is left out, and the log names it.**
  So is one with a field that this komrade does not know: without it, it might say something else.

## Reading

- **A reader asks for the entries after one of them.**
  It names that entry with its journal, `entry-7f3a9c-816`, because a number alone may be one of another journal.
  An entry of another journal, and one that is later than the newest, is an error that says which journal this is or which entry is its newest, and never an empty answer.
  It holds the last entry it read, of each machine, and asks for what comes after it.
  A reader that was away, or whose machine was off, gets everything it missed, as far as retention reaches.
- **An answer has 500 entries at most, and says up to which entry it goes.**
  A number up to there that is not in it is that of an entry that is not there: it was never kept, or was let go.
  An entry that is kept and cannot be read is named in it, with why.
- **What is read is what a follower is shown**, also what is not kept, and nothing that is not shown yet.
  A follower that sees a gap in the numbers reads what is between, so it misses nothing that the daemon still has.
- **A hole in the numbers is seen, and not told.**
  The live stream says nothing of it: the number of the next entry does.
- **An entry that was shown while it was not kept is none to go on from**, because its number [may be given again](#how-an-entry-is-kept), and only who followed that run can tell.
  An answer says whether its entries are kept, and `komrade journal` names none of them while they are not.
- **The tail is live state.**
  The journal's live stream sends the last entries, then each new one as it is kept, as every feature of the control plane does.
  With it come the [last budget of each forge](#the-budget-of-a-forge) and until when it refuses, and in the target the totals per kind and hour.
- **A reader filters.**
  By kind, actor, machine, subject, conversation, and words in any order.
  A filter is the reader's own: the journal keeps everything and sends what is asked.

### The budget of a forge

- **The live state says what each forge said last of its budget**: what was left, out of how much, when it is full again, and when it said so.
  The daemon takes it from the `forge-asked` entries as it shows them, and sends it right after the entry.
- **It stays when its entry leaves the tail**, for as long as the daemon runs.
- **An answer that does not say what is left changes nothing in the budget**, and neither does a forge that refuses or cannot be reached.
  What it said before is still the last that is known.
  An answer that is of no use and still says what is left does count, because the question may have cost points.
- **The live state also says until when a forge refuses**, as it said last.
  What was left says nothing of that: `gh` or an agent can use up the same login.
  The refusal stays until the forge answers, or its moment is over, which whoever shows it can tell by a clock.
  A question that got no answer does not end it.
- **A forge that never says it has none.**
- **After a restart it is what the tail says**, the last [`journal.tail`](#retention) entries.
  A forge that said it only before those has none until it is asked again and says so.
  *Assumed*: the daemon does not search the whole archive for it, because a budget that old was full again long ago.
- **It is never counted on.**
  Once the moment at which it is full again is over, it is full, and the daemon sends nothing then: whoever shows it has a clock.
- **Where a forge counts me in several budgets, it is the one of the last question.**
  So what is left can go up, as it can [from one entry to the next](#kinds).

The feature `journal` serves this on the control plane: the operation `read` (the entries after one of them; by a filter in the target) and the live state (`tail`, `totals`, `budgets`, `refusals`).
`komrade journal` prints the tail and follows it, for me and for my scripts.

### Who reads it

The journal is mine alone, all of it.
It names the branches, the sessions and the mail of every project, and no agent needs those of another.

- **No session may follow it**, in a workspace or free, and neither may a Komrade, whose agent is in a session too.
  The daemon refuses such a stream with a `403` before it opens, as it does for [my mailbox](walkie-talkie.md).
- **Nothing offers it to an agent.**
  The help of `komrade journal` says that it is for the user alone, and [no skill](../architecture/agents.md#the-skills) names it.
- **That is a rule, and no wall.**
  An agent that drops its token [counts as me](../architecture/agents.md#who-asks), and may then read it.
  It keeps an agent from reading the journal by the way, and not one that sets out to.

## Retention

| Setting | Default | What it keeps |
|---|---|---|
| `journal.tail` | 2000 | The entries held in memory, for the live stream. One that waits to be kept is not shown yet, and takes no place of these. |
| `journal.keep_days` | 90 | For how many days an entry is kept. |
| `journal.keep_entries` | 100,000 | How many entries are kept, whatever their age. |

- **Entries are kept in [the archive](reviewing.md#the-archive)**, one row for each, with every other thing that a daemon must not lose.
  At some 275 bytes for an entry, 100,000 of them are 27 MB.
- **There is one bound for every entry**, and facts and traffic have none of their own.
  The oldest entries go once they are too old or too many, whichever comes first, a piece of 500 at a time, so that nothing that is kept meanwhile waits for long.
- **An entry goes only when every one before it does**, so a clock that was set back leaves no hole in the middle.
- **A clock that is set months ahead lets go of what is then too old**, and what went does not come back.
- **The newest entry always stays**, because the next number follows from it.
  The number of an entry that was kept is never given again, so one that went leaves a gap that a reader sees as such.
- **The space of what went is used again**, and the file does not shrink.
- **A copy of the archive keeps what it held.**
  The [copies that are made before a step](reviewing.md#the-version-of-the-archive) have the entries of then, and komrade removes none, so an entry can be in one for longer than 90 days.

## The fleet

- **Every daemon keeps the journal of its own machine.**
  An entry is kept where it happened: at the hub for what a factory decided, on the machine for what ran there, at the home of a Komrade for its wakes.
- **A reader asks each daemon for what comes after the number it holds.**
  My daemon follows the journal of every machine of the fleet for its clients, over [the mesh](../architecture/fleet.md#one-protocol-two-transports).
  A machine that was off is read from where it was left when it is back, and nothing is lost.
- **Within a machine the order is the number; across machines it is the time.**
  Two clocks may disagree a little, so two entries of two machines in the same second may be shown in either order.
  A cause always names its entry, so an answer never needs the clock to find its question.
- **No bus runs between machines.**
  The journal read from a number is how one machine learns what happened on another.

## Triggers

*Open*: these triggers were designed before the journal was [for me alone](#who-reads-it).
What of an entry may reach a Komrade is decided with [step E2](../plan.md#e2-triggers).

A [Komrade's trigger](komrades.md) is a filter on the journal.
"A task became ready in `komrade`" is `task-ready` with the project `komrade`; "a pull request opened in `platform`" is `pull-request-changed`, opened, in a repository of the project `platform`.

- **A Komrade's home reads the journals that its triggers need, from the number it holds.**
  A trigger that fired while its home was off is found when the home reads again, so nothing fires twice and nothing is missed.
- **A trigger names the entry that woke the Komrade.**
  The `komrade-woke` entry has it as its cause.

## In HQ

The journal is a place of HQ, with its own feature crate, `komrade_hq_journal`: the tail as the journal's wire types, the filter and the selection.

```text
┌ journal · forge-asked github.com ── 42 calls this hour · 57 points · 4 943 of 5 000 left · resets 14:00 ┐
│ 13:58:02 minipc  claude@komrade/fix-inbox  sent a question to yuri          safehouse kafka-4           │
│ 13:58:02 laptop  komrade   asked github.com   pull requests, page 1   1 point  412 ms                   │
│ 13:57:40 laptop  tom       refresh            review                                                    │
│ 13:41:10 devbox  komrade   asked github.com   refused: wait until 14:00                                 │
└ / filter · J K · ⏎ details ─────────────────────────────────────────────────────────────────────────────┘
```

- **Machines are named here.**
  The journal is one of the places where a machine is the subject, so every entry shows its machine.
- **The palette offers the journal of what is selected**: of this workspace, of this session, of this change, of this task.
- **A conversation is drawn as a thread**, with each entry under its cause.

### What is built of it

- **The place lists the facts of the tail**, by day and the newest on top: when, who, what and where.
  `A` lists the traffic too, and then the facts alone again.
- **I filter in HQ, and the daemon sends what it always does.**
  `/` goes to the words, and an entry has each of them, in any order, in what its line says or in its topic.
  Who, What and Where each drop their choices: who did something in the tail, the topics that it has, and the projects.
  Next to an open entry Where goes when the window is too small for it, but never with a choice in it: it then has a line of its own under the other columns.
  All of it holds together, and `esc` ends it once I am at no entry.
  The filter stays as it is while I am in another place, and is gone with the window.
- **A topic is some kinds that I look for together**: agents, sessions, messages, workspaces, branches, pull requests, reviews and the daemon, and with the traffic also messages that were handed over and calls to forges.
- **An entry of a branch or a pull request has a repository and no project**, because it names no workspace.
  Where has the repositories next to the projects for that.
- **The head has a meter for each forge**: how much is left of its budget, or until when it refuses.
  A refusal comes first, whatever was left before.
  Once the moment is over at which a budget is full again, what was left holds no longer, so the meter says "was full at 14:11" until the forge is asked again.
  A budget that was full again before the forge said so means that the clock of this machine is off, and then no moment is shown at which it is full again.
  An hour after the forge said what was left, the meter then says when that was: "4 944 left at 13:00".
  *Assumed*: a forge that never said what is left and does not refuse has no meter, and next to another meter one leaves out how much there is in all.
- **A press on the meter lists what that forge was asked**: when, what, why, how long it took, what it cost and what was left.
  A line over it says how many calls there were in the last hour, what they cost, and when the budget is full again.
  When the tail does not reach back an hour, the line says since when it counts.
  The same press goes back to the journal, and so does `esc`, once I am at no entry and the filter has ended.
  The palette has it too, as "What a forge was asked", which goes from one forge to the next.
  *Assumed*: the filter is for one of the two lists, and ends when I go to the other.
  The list of a forge has its own columns, and is filtered by words alone.
- **An entry opens next to the list**, with what it holds.
- **An open entry leads to what it is about**, with a button for each way that it has.
  `G` `M` goes to its safehouse, `G` `S` to its session, `G` `C` to its changes, and `G` `W` to its workspace.
  A session that ended has no way to it.
  The session of a message is the one that sent it.
  It is found by its name of then, so another session that took the name opens.
  When the workspace has no such session any more, HQ goes to the workspace, and a toast says that the session is gone.
- **The safehouse of a message has its words**, because the journal has none.
  It opens in the Walkie Talkie, also [one that I have no part in](hq.md#reading-a-safehouse).
- **An open message has its conversation under it**: every message of its safehouse in the tail, and when each was handed over, whether the filter lets them in or not.
  A reply stands under the message that it replies to, and what is under the same one is in the order in which it happened.
  A message that is alone has none, unless its conversation began before.
  An entry that says "handed over" has none once its message left the tail.
- **A click on a line of the conversation opens that entry.**
  *Assumed*: what of the filter keeps it out of the list gives way.
- **A conversation says that it began before**, when the tail does not have the message that opened its safehouse.
  A message from before komrade kept it says that it is not known whether it is a reply, and stands for itself.
- *Assumed*: **a reply stands in by five steps at most**, so that a long exchange keeps room for its words.
- **Nothing moves while I read.**
  While I am at an entry, further down or in a menu, what comes waits, and a button says how many came that the filter lets in, and goes to them.
  A conversation stays as it was when its entry opened, also when the tail lets go of a line of it: that line opens nothing then.
- **The journal is followed only while its place is in front.**
  Once I leave it, HQ lets go of the entries.
- **What is older than the tail is not listed**, and the last line says so.
  With a filter it says that only the last entries are searched, because the filter did not leave those out.
- **With one machine there is no column for machines.**
  It comes with the [journal of the fleet](#the-fleet).

## What it is not

- **It is no telemetry.**
  `tracing` stays for what the code does, in the code's words, and is for debugging.
  The journal holds facts in komrade's words, in a closed set of kinds that HQ draws; a view built on log lines breaks when someone rewords one, and nothing fails to compile.
- **It is no event sourcing.**
  No state is rebuilt from it.
  Every feature keeps its own state in [the archive](reviewing.md#the-archive), and the journal only says what happened.
- **It is no bus.**
  A feature never reads the journal to learn what another did; the routing of the host hands it the event.
  A Komrade's trigger reads it because a Komrade may live on another machine, and waits for its wake anyway.

## Aggregates

An aggregate is a set of things that change together and are kept together, behind one root.

### The journal of a daemon

| | |
|---|---|
| **Root** | `Journal` |
| **Identifier** | Its `JournalId`, which its daemon makes with the first entry. A daemon has one journal. |
| **Entities** | None. |
| **Value objects** | The `JournalId`, which tells the journal from that of another daemon and from one that was begun anew; each `Entry`, with its number, its time, its `Actor`, its `Kind`, its subject, its conversation and its cause; the tail; the totals per kind and hour; the last budget of each forge. |
| **Store** | `JournalStore`: load the ID and the tail, append entries whole or not at all, read a page after a number, cut the oldest. |

The store does not load and save its root whole, and only that of [mail](walkie-talkie.md#aggregates) does the same.
A journal only grows, so the store appends to it and reads ranges of it, and `Journal` holds the tail and the totals in memory.

Invariants:

- Each entry has the number after the one before it; no number is given twice, [but for that of an entry that was not kept](#how-an-entry-is-kept).
- An entry never changes once it is kept.
- An entry holds no token, no text of a message and no text of a comment.
- Retention takes the oldest entries, and never the newest one.

| What is no aggregate | Why |
|---|---|
| The journal of the fleet | It is what a reader merges from the journals of every machine, by time, and nothing keeps it. |
| The tail, the totals, a budget | They are worked out from the entries, and held for the live stream. |
| A filter | It is the reader's own. |
| A trigger | It belongs to its [Komrade](komrades.md#aggregates). |

## Decided and open

Decided:

- The event stream is a kept journal of facts, in sans-IO crates, as issue #111 describes.
- An entry says who did it, and the actor is one of me, komrade, a machine, a session or a Komrade.
- Every daemon keeps its own journal, and a reader asks each for what comes after the number it holds.
- The journal is no event sourcing, and `tracing` stays as it is.
- Entries are kept in the archive, and not in files of one day each.
  One store fewer has its own rights, copies and damage, and a transaction keeps several entries at once or none.
- Entries are kept for 90 days and 100,000 of them at most, both settings, with no difference between facts and traffic.

Open, and written here as [issue #111](https://github.com/cruxy-eu/komrade/issues/111) recommends:

- An entry holds no content: the text of a message stays with the Walkie Talkie.
- OpenTelemetry comes later, if ever, as an export.
