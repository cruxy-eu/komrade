# Build plan

The plan builds komrade HQ in steps.
Each step is one pull request: it compiles, it passes CI, and it leaves `main` working.
A step names what it delivers and which steps it depends on, so steps that do not depend on each other can be built side by side.

The steps are grouped into milestones.
The first milestone is the one that matters now: to see what my sessions have changed.
Everything about review feedback comes after it, and nothing in the first milestone depends on it.

## Milestones

| Milestone | komrade can | Steps |
|---|---|---|
| **1. What my sessions changed** | List my sessions and worktrees as an inbox, under their projects, each with its pull request and its stack, drafts among them, and the pull requests that concern me and have no worktree here. Ask the forges when I look, and say how old what they said is. Say what I have not read, with what moved last on top. Show what the selected row changes, from git, and its overview. Show what is new since my last look. | 1 to 22, 29 and 30 |
| **2. Reviews** | Take my feedback: comments, suggestions, threads and verdicts, kept durably by komrade. Hand a review to the session that wrote the code. | 23 to 26 |
| **3. The fleet** | Do it for sessions on other machines. | 27 |
| **Later** | Speak to a Forgejo, which tells komrade what changes. | 28 |

Steps 10 to 22 follow [where review gets its data](architecture/sources.md): the inbox is rows that sources state, every source reaches review as a stream, a forge is asked only when someone looks, and nothing runs by the clock.
An agent is followed through its session, and the draft pull request it opens when it starts.

[The page on changes and items](changes-and-items.html) takes review and the inbox apart: review knows [changes](domains/changes.md#change), the inbox maps changes and checkouts to items, a change has a local head and a pushed head, and the list is ordered by what moved last.
Tom approved it on 2026-12-07, with its recommendation for every choice, and [what he settled](open-questions.md#by-tom) holds them.
It revises steps 10, 13 and 17 to 24, and adds steps 29 and 30, which keep the numbers of the other steps as that page and the data-flow page name them.
The page was drawn before the specs were changed, so it still says that none is, and marks as a choice what is decided since.
Open the file in a browser.

Milestone 1 is used every day from step 18.
Every head that was fetched has its diff without the internet from step 14, and what a forge last said is kept from step 16.
Read and unread marks are part of the milestone, because an inbox that cannot say what moved is a list.
The open questions about reviews, and about where the workspace is in a fleet, belong to milestone 2 and later, and hold up nothing before them.

## Order

```mermaid
flowchart LR
  subgraph M1["Milestone 1: what my sessions changed"]
    S1["1 inbox window<br/>fake data"] --> S2["2 checks"]
    S1 --> S3["3 diff<br/>fake data"]
    S3 --> S4["4 panels · focus<br/>overview · ⌘K"]
    S5["5 remove the<br/>dropped crates"]
    S2 --> S6["6 control plane"]
    S2 --> S7["7 review core"]
    S6 --> S8["8 review on the<br/>control plane"]
    S7 --> S8
    S1 --> S9["9 app follows<br/>the stream"]
    S8 --> S9
    S9 --> S10["10 pull requests<br/>from GitHub"]
    S6 --> S11["11 subject streams"]
    S10 --> S12["12 review's clones"]
    S10 --> S13["13 change as<br/>a subject"]
    S11 --> S13
    S12 --> S14["14 files of a change,<br/>from git"]
    S13 --> S14
    S3 --> S15["15 app shows the<br/>change I look at"]
    S14 --> S15
    S10 --> S16["16 workspace · what<br/>the forges last said"]
    S15 --> S29["29 changes<br/>without rows"]
    S16 --> S29
    S29 --> S17["17 read and unread"]
    S17 --> S30["30 the order<br/>of the list"]
    S17 --> S18["18 new since<br/>my last look"]
    S17 --> S19["19 fetching ahead"]
    S18 --> S20["20 undo and redo"]
    S4 --> S21["21 overview of a<br/>pull request"]
    S15 --> S21
    S16 --> S21
    S17 --> S22["22 a branch with<br/>no pull request"]
  end
  subgraph M2["Milestone 2: reviews"]
    S23["23 reviews"]
    S24["24 sessions feature"]
    S25["25 sessions in the app"]
    S26["26 merging through<br/>a forge"]
    S23 --> S25
    S24 --> S25
  end
  subgraph M3["Milestone 3: the fleet"]
    S27["27 fleet in the inbox"]
  end
  S18 --> S23
  S6 --> S24
  S21 --> S26
  S24 --> S27
  S13 --> S28["28 Forgejo"]
  S21 --> S28
```

Steps 1 to 3, 6 to 17, 29 and 30 are built.
Steps 4, 5 and 18 wait for nothing that is not built, so they can be built side by side.
Steps 29, 17 and 30 are built in that order, and they stand in this document where they are built: 29 before 17, and 30 after it.

## Milestone 1: what my sessions changed

### 1. A window with the inbox, over fake data

Delivers:

- `komrade_hq_state`: the inbox as state over changes it holds itself, with groups, stacks as trees, unread, `Unread` and `All`, the selection, `J` and `K`, and `/` with words in any order.
- `komrade_hq`: a gpui window in the look of the mockup, with the inbox, the strip of the selected change and the hints.
  The theme holds every colour of the mockup as a named token.
- `gpui` and `gpui-component` as pinned dependencies, and the app as a workspace member that CI builds on macOS.

The fake changes are the ones of the mockup.
Their types are the state crate's own until [step 9](#9-the-app-follows-the-stream) replaces them with the wire types.
`komrade_hq_state` has since become [a crate for each feature of the app](architecture/crates.md#the-app-is-features-and-a-root): `komrade_hq_inbox`, `komrade_hq_change`, and what they share, `komrade_hq_shell`.

Depends on: nothing.

### 2. The checks

Delivers:

- `xtask`, with the checks [`sans-io`, `dependencies` and `crate-names`](architecture/crates.md#checks), reading the tables of the crate layout.
- `just checks`, and a CI job for each check.

`komrade_hq_state` is the first crate they hold.

Depends on: 1.

### 3. The diff, over fake data

Delivers:

- `komrade_review_diff`: a patch as files, hunks and lines, and a hunk laid out as one column or as two.
- In the state: the files of the selected change, `N` and `P`, unified and split, and split when the code is wide enough.
- In the window: the file tree, with its folders nested and collapsible, and the code, with line numbers, added and removed lines, and syntax highlighting.
- The code of [every file](domains/hq.md#every-file) one after the other, `⌥A`, and the file tree hidden, `⌘1`, both kept in `hq.toml`, smooth over a pull request of 1,000 files and 100,000 lines.
- The code [selected and copied](domains/hq.md#files) with the mouse, `⌘C` and `⌘A`: the code alone, on one side of two columns.

Depends on: 1.

### 4. Panels, focus mode, the overview and ⌘K

Delivers:

- The panels and their keys: `\`, `⌘1`, `I`. `⌘1` is built with step 3, without the dropdown in the strip.
- Focus mode, with `1 of 6 unread` in the strip and the file dropdown.
- The overview as a slide-over, over a fake description, stack and timeline.
- The settings, their screen, and `hq.toml`.
- The command palette: actions on the selected change, changes and places to go, each with its key.
- Recently opened, and its file.

Every command of the first milestone exists from here on.
The ones that need review answer that they are not there yet.

Depends on: 3.

### 5. Remove the dropped crates

One pull request for each crate.

`komrade-console`:

- The crate and its workspace member are gone, with the `dioxus` dependency.
- `komrade-daemon` serves no console: `--console`, the `embed-console` feature, `KOMRADE_ASSETS` and the embedded bundle are gone.
- The `justfile` loses `console`, `console-release`, `serve-console` and the console half of `dev`, `run` and `install`.
- `AGENTS.md` and `README.md` no longer name the console.

The board of issues has no UI after it.
That is accepted: the board belongs to the [agent software factory](README.md#future-the-agent-software-factory), which is out of scope, and its API and its crates stay.

`komrade-tmux-layout`:

- The crate and its workspace member are gone, with the dependency of `komrade` on it.
- `komrade-tmux` loses the two error variants that name layouts.
- The `layout` and `layout_file` keys of `[tmux]` are gone from the configuration, and `examples/layout-*` with them.

How sessions start does not change: nothing reads a layout today.
A configuration file that still has one of the two keys must keep loading.

Depends on: nothing.
Each can land at any moment, and nothing waits for them.

### 6. The control plane

Delivers:

- `komrade_control_api`, `komrade_control_server` and `komrade_control_client`, as the [control plane](architecture/control-plane.md) describes them.
- Tests that fix the JSON of the envelope, of `RequestError` and of every message of a stream.
- A test that runs a server and a client in one process over a Unix socket, with a small feature of its own: an operation with an answer, one with an error, a snapshot, a change, a resync after a full backlog, `501` for a feature that is not mounted, and the count of followers.
- The first group directory, with the check that `crates/*` skips it.

No daemon serves it yet.

Depends on: 2.

### 7. Review as a state machine

Delivers:

- `Repository` in `komrade-kernel`, with its reading from the URL of a remote.
- `komrade_review`: the vocabulary, changes with their two sides, the stacks, the checkouts, watching, and the inbox with the reason of every entry, as one [state machine](architecture/crates.md#review-is-a-state-machine).
- Its contracts `LocalChanges` and `PullRequestFeed`, with their errors, and its events, `ReviewEvent`.
- Tests that hand in checkouts, states and deliveries and compare the inbox: a stack of four with and without pull requests, two children on one parent, a fork, a cycle, a pull request that merges, a forge that stops answering, a repository that loses its last checkout.

Marks and content are not in it yet.

Its contract `LocalChanges`, which read the git state of each worktree, was built for an inbox with a diff for each checkout.
[Step 10](#10-pull-requests-from-github) removes it, and the checkouts with it: a source states rows.

Depends on: 2.

### 8. Review on the control plane

Delivers:

- `komrade_review_api`: the inbox as live state, `refresh`, and the tests of their JSON.
- `komrade_review_server`: the task that owns review, and what the control server needs to mount it.
- `komrade_review_client`.
- `komrade_review_memory`: the contracts of review in memory, with checkouts, states and pull requests from a list.
- `komrade_events`: the contract of an event bus, and the bus in memory.
- `komrade-daemon` serves the control plane on its Unix socket, mounts review from the parts it is handed, and [routes events](architecture/events.md) with one exhaustive `match`.
- `komrade-dev` builds review over `komrade_review_memory`, with seeded changes.

`komrade daemon` does not mount review yet: it has nothing real to hand it.

Depends on: 6 and 7.

### 9. The app follows the stream

Delivers:

- `komrade_hq` connects to the daemon's socket, follows the stream of review and hands its messages to the state.
- The state takes the wire types of `komrade_review_api`, and its fake changes become values of those types, for `--fixtures` and for tests.
- The [states of the connection](domains/hq.md#connection): live, connecting, no daemon, not served.
- The selection survives a change and a resync.

The app shows what `komrade-dev` serves.

Depends on: 1 and 8.

### 10. Pull requests from GitHub

Delivers:

- In `komrade_review`: reading the git state of a worktree [goes](architecture/sources.md#what-goes), and the inbox, its sources and the feed take [their new shape](architecture/sources.md#what-changes).
  The [inbox](domains/changes.md#inbox) is generic: groups of rows, each with a name, a title, badges, rows under it and optional attachments, and a row needs nothing attached.
  A source of rows is a contract, `RowSource`: a stream that states the whole of what it has, with its moment, so the same set twice changes nothing and an older one is left out.
  Where a row names a branch, review attaches the pull request of that branch, and hangs its stack under it.
  As this step built it, a pull request made no row of a group, and a change was known because a row named its branch.
  [Step 29](#29-changes-without-rows) turns that around: a change is known when a checkout has its branch or a forge delivers its pull request, the inbox maps changes and checkouts to items, and a change with no checkout is listed in the group of its repository.
  `PullRequestFeed` loses `follow`, a delivery is every pull request that concerns me on one forge, and a summary names its repository, how it concerns me and where git fetches it.
  The inbox lists its [sources](domains/changes.md#the-sources-of-the-inbox), each with its status.
  Its tests hand in rows and deliveries, and compare the inbox.
- `komrade_review_api`, `komrade_review_server` and `komrade_review_memory` follow that change: the wire has the same generic inbox, and `MemoryRows` states the rows it is told.
- `komrade-daemon` is the source of rows of its machine: its `CheckoutReporter` states the worktrees and sessions that the overview knows, [as the session picker lists them](domains/changes.md#what-the-sessions-state), when the overview says that its data changed: no new scan and no new timer.
  The overview, the workspace of `komrade-machine`, the cache of `komrade-github` and the session picker are read and not changed.
  `komrade-dev` fills the whole inbox from seeded rows, some with nothing attached.
- `komrade-github` gains GitHub's GraphQL API, next to what it has: one query for the open pull requests its login opened and the ones that ask for its review, each whole with how its checks stand, and what an answer says about waiting.
  The step first built this over REST with conditional requests, and [found](architecture/sources.md#what-github-answers) that the lists have no `ETag`.
- `komrade_review_github`, GitHub as a [forge](domains/changes.md#forges) of review, with its [feed](domains/changes.md#githubs-feed): it asks when it starts to work and when review asks it to, and never by the clock.
  Which requests an event leads to, and what an answer changes in the set it holds, are sans-IO code with their tests.
  It reaches GitHub through `komrade-github` alone, and reads at most `review.pull_request_limit` pull requests.
- The step checks what [the design assumes](architecture/sources.md#github-is-asked) of GitHub's answers, and settles how `komrade-github` speaks HTTP: [what GitHub answers](architecture/sources.md#what-github-answers) has both.
- `komrade daemon` builds GitHub's adapter and mounts review, with `[review]` of the global configuration.
- In the app: the real inbox, drawn from groups, rows and attachments alone: under each project its sessions and worktrees, each with its pull request, its number, title, checks and stack, drafts marked, and when each source last said something.
  The app follows the inbox while it has a window on the screen, and sends `refresh` when that window comes to the front.

Nobody asks GitHub while no app is open.
What GitHub last said is in memory until [step 16](#16-the-workspace-and-what-the-forges-last-said) keeps it.

Everything but the app's part is built, ahead of the app.
The app's part comes once [the app follows the stream](#9-the-app-follows-the-stream).

Depends on: 9.

### The review screen, from step 11 on

Steps 11 to 22 build the right side of the window: what the selected row changes.
They were first written for an inbox of pull requests alone.
They are written here for the inbox as it is: rows that sources state, which need nothing attached, and the changes that review knows.

The screen is about a [change](domains/changes.md#change): a repository and a branch, the same on every machine.
Review knows a change while a checkout has its branch, or a forge has an open pull request of it.
A row reaches its change by the branch that is attached to it, as it reaches its pull request and its stack.
There is one screen, and it is about the selected row, so selecting a row opens it.

[The data-flow page](review-data-flow.html) draws how each piece of data reaches that screen: the parts, each moment as a sequence, and the choices behind these steps.
Tom approved it on 2026-12-04, and [what he settled](open-questions.md#by-tom) holds its choices.
Open the file in a browser.

Steps 11 to 16 are built: over a daemon, the selected row shows its real diff when its branch has a pull request, and the inbox opens with what each forge last delivered.
The page was drawn before that, and still marks them as planned.

[The page on changes and items](changes-and-items.html) came after it, and revises it in three places: a change is known without a row, a branch with no pull request can be unread, and the screen shows the head that HQ follows with.
Where the two pages differ, the later one holds.

| The selected row | The screen shows | Its diff is read |
|---|---|---|
| Names no branch: a row with nothing attached, a worktree with no branch, or a worktree of a clone whose remote names no repository. | The row itself: what is attached to it, and that it names no branch, so there is nothing to compare. Nothing is followed, fetched or marked for it. | Nowhere. |
| Names a branch that has a pull request: a worktree of mine, a pull request with no worktree here, or a pull request in the stack under either. | The change: its files, what is new since my last look, and its overview. | With git, in [review's own clone](domains/changes.md#reviews-own-clone): the head that its forge keeps, fetched once, against the merge base with the base of its pull request. From [step 22](#22-a-branch-with-no-pull-request), with "Unread counts" on what is here, the head that my checkout has. |
| Names a branch that has no pull request. | The change, without the part of a forge. Until [step 22](#22-a-branch-with-no-pull-request) it says that no forge knows a pull request of it. From step 22 it shows its files. | From step 22: in review's own clone too, at its local head, which is fetched from the clone on this machine from [step 17](#17-read-and-unread) on, against the base that its checkout states. |

- **An edit that is not committed is in no diff**, in any step.
  Nothing reads a working tree.
- **A worktree on another machine is a row once [the fleet reports it](#27-the-fleet-in-the-inbox).**
  Its change shows its pull request, as any change does.
  A branch there with no pull request has no diff on this machine until the fleet can carry git between machines, which is the fleet's own work.
- **What komrade keeps about my looking is kept under the change**, and never under a row, a worktree or the number of a pull request.
  A mark therefore stays when its worktree goes, when its branch gets a pull request, and when that pull request is merged and another one is opened.
- **Marks are in the [workspace](domains/reviewing.md#the-workspace)** of the daemon the app talks to, `workspace.db`, and the commits they name are in review's clones.

Every piece reaches the app on a stream of the control plane, and none of them has a timer:

| Piece | Arrives | It speaks when |
|---|---|---|
| Which change I look at | By following the stream of that change, a [subject stream](architecture/control-plane.md#subject-streams). No operation says it. | The selection comes to a row that names a branch, and leaves it. |
| What its forge says of its pull request | On the inbox, and on the stream of the change. | Its forge delivered: when the change got its first follower, when the window came to the front, and when I pressed refresh. |
| Its commits and its files | On the stream of the change. | It is followed with a head that review's clone does not have, and a delivery moves that head while it is followed. |
| Whether it is unread | On the inbox, as the `state` of its item, with `new` when the count is known. It is no attachment. | One of its heads moved, a head was fetched, or I set a mark. |
| When it last moved | On the inbox, as the `changed_at` of its item. | A source stated a newer moment, or review said that a head or a pull request moved. |
| What is new since my last look, and which files I viewed | On the stream of the change, with its files. | Its files arrived, or I set a mark. |
| The description, the checks and the timeline of its pull request | On the stream of the change. | It got its first follower, its head moved while it was followed, or I pressed refresh. |

### 11. Subject streams on the control plane

Built, in #113.

Delivers:

- `komrade_control_api`: the `Subject` trait, which ties a subject of a feature to what names it, to its state and to the change that its stream carries.
- `komrade_control_server`: [`GET /api/<feature>/subjects/<kind>/stream`](architecture/control-plane.md#subject-streams), and what a feature gives it to serve a kind of subject.
  Each subject has a publisher, a count of followers and its own revisions, and each of its followers a backlog.
  A subject that the feature does not know ends its stream with an error that says so.
- `komrade_control_client`: following the stream of one subject.
- The tests of [step 6](#6-the-control-plane) for them, with the small feature of those tests: two subjects followed side by side, a resync of one that leaves the other alone, the followers of a subject counted as they come and go, also when a client leaves without a close frame, and a subject that is not known.

No feature serves a subject yet.

Depends on: 6.
It can be built at any moment.

### 12. Review's clones

Built, in #114.
The clones are reached through `GitBackend::open_clone` and `GitClone` of `komrade-git`, over gitoxide.
A fetch gets in to a forge as its `Access` says, by host: as the user, `User`, unless it is set to komrade's own, `Own`.

Delivers:

- `komrade-git` gains making a bare clone, fetching a ref of a remote into it, keeping a commit under a ref, the merge base of two commits, the commits between two commits, and the diff between two commits as patches.
  What it has stays as it is.
- `komrade-dirs` names the directory of [review's clones](domains/changes.md#reviews-own-clone).
- In `komrade_review`: the contract `Clones`, with its errors.
  It fetches a head and its base branch from an address and a ref, and reads the commits and the patches between a base and a head.
  It fails with the cases that review decides on: the address cannot be reached, and the ref is not there.
- `komrade_review_git` fills it: one bare clone for each repository, and each head it fetched kept under a ref of that clone.
  It reads no worktree, and writes into no clone of mine.
- `komrade_review_memory` gains clones in memory, which hold the commits and the patches of a list.
- Tests over repositories in a temporary directory: a head that is fetched once and read again with its remote gone, a head that moves, a head that was pushed again and whose old commits stay readable, and a ref that is not there.

Nothing asks it for a diff yet.

Tom decided that review keeps its own clones: see [what he settled](open-questions.md#by-tom).

Depends on: 10, where a summary says where git finds its pull request.
It can be built next to step 11.

### 13. The change as a subject of review

Built, in #115.

Delivers:

- In `komrade_review`: which changes someone follows, and what one change is now, worked out from what review holds: its branch and its base, its pull request when a forge delivered one, its place in its stack, and how current its forge is.
  As this step built it, a change is known while a row of the inbox names its branch.
  Following another one ends with an error, and a change that no row names any more says that it left.
  From [step 29](#29-changes-without-rows) a change is known while a checkout has its branch or a forge has an open pull request of it, so a pull request with no worktree here can be followed.
- `PullRequestFeed` gains `look_at`.
  Review hands each feed the pull requests of its forge that someone follows, the whole set each time it changes, so a set that arrives twice changes nothing.
- `komrade_review_api`: the change as a [subject](architecture/control-plane.md#the-live-state-of-a-change), named by its repository and its branch, its live state and its messages, and the tests of their JSON.
- `komrade_review_server` serves the stream of each followed change, and `komrade_review_client` follows one.
- `komrade_review_github`: a pull request that joins the set starts a round, unless one runs.
  That is how GitHub is asked when a review screen opens.
  A round still ends with one delivery of the whole set, so the inbox and the followed change move together.
- `komrade_review_memory` and `komrade-dev` follow: a seeded row that names a branch has a change to follow.

A row that names no branch has no change, and nothing to follow.
The stream of a change carries no file yet.

Depends on: 10 and 11.

### 14. The files of a change, from git

Built, in #116.

Delivers:

- In `komrade_review`: when a head is fetched.
  That is when a change is followed whose head its clone does not have, and when a delivery moves that head while it is followed.
- In `komrade_review`: the commits and the files of a change in its live state, with their patches, which `komrade_review_diff` reads.
  The diff is between the head of the pull request and its merge base with the base of the pull request.
  The state also says that the commits are on their way, or that they cannot be fetched, and why.
- `komrade_review_api`: `files-changed`.
  A patch travels once for each head.
- `komrade_review_server` asks the clones on the blocking pool, and never on the task of review.
- `komrade daemon` builds `komrade_review_git` at the directory of `komrade-dirs`, and `komrade-dev` builds the clones in memory, with seeded patches.

A head that was fetched needs no network again.
A change with no pull request says that no forge knows a pull request of it, until [step 22](#22-a-branch-with-no-pull-request).

Depends on: 12 and 13.

### 15. The app shows the change I look at

Built, in #117.

Delivers:

- `komrade_hq_shell` gains what names a change for the features of the app, `ChangeRef`, a repository and a branch, and how the stream of the open change stands, next to the stream of the inbox.
- `komrade_hq_inbox`: the event of the selection says which change the selected row names, when a branch is attached to it.
- `komrade_hq_change`: its `Subject` is nothing, a row that names no branch, or a change.
  The pull request of a change is part of what its stream says, and no part of its name.
  It takes the messages of that stream as the wire types of `komrade_review_api`, and holds what each change holds by its `ChangeRef`.
  Its fixtures become values of those types.
- What the screen says where there are no files to show: the row names no branch, no forge knows a pull request of the change, its commits are on their way, or they cannot be fetched, and why.
- `komrade_hq` follows the stream of the change that the selected row names, and ends it when the selection leaves that row.
  It sends no operation for either.
  A stream that ends by itself is opened again, as the stream of the inbox is.
- Over a daemon: the real diff of the selected row, in the view of [step 3](#3-the-diff-over-fake-data).

Moving through the inbox with `J` and `K` follows one change after the other.
What review fetched and read for a change stays when its stream ends, so going back to it shows it at once.

Depends on: 3, 9 and 14.

### 16. The workspace, and what the forges last said

Built, in #121.

Delivers:

- `komrade_workspace`: [the workspace context](architecture/crates.md#the-workspace-context), which defines the stores of every feature.
- `komrade_workspace_sqlite`: the stores in one SQLite database, `workspace.db`, with its place in `komrade-dirs`.
- In `komrade_review`: the aggregate `KnownPullRequests` and its contract `KnownPullRequestsStore`, which works on whole roots, and the stores that review needs as one trait, `ReviewStores`.
  The last delivery of each forge is kept, and the next run starts from it.
- `komrade_review_memory` gains the stores in memory.
- `komrade daemon` writes the context over SQLite, and `komrade-dev` writes it over memory.
- In the app: nothing new is drawn.
  The inbox opens with the pull requests that each forge last delivered, and with the moment they are as of.

With GitHub down, the inbox is what GitHub last said.
The rows of a source are not kept: a source states them again when it is followed.

What the build settled:

- **A root is kept whole, with how the last question ended.**
  Review says to save the root of a forge each time a delivery or a failure changes it, so a forge that was down when the daemon stopped is old since then in the next run, and not since that run started.
- **Review loads every root once, before it takes anything else**, and a root replaces nothing that its forge said in this run.
- **A root is one row of `workspace.db`**, written as one JSON document that is `komrade_workspace_sqlite`'s own, so a save is one statement.
  A row that this build cannot read is left out and logged: its forge says it again, and that delivery replaces the row.
- **A daemon whose workspace cannot be opened does not start**, and says which file it is.
  One process has the database open at a time.
- **Nothing removes a root yet.**
  `KnownPullRequestsStore` can, and the set of forges of this build is GitHub alone, so no forge leaves it.

Depends on: 10.
It can be built next to steps 11 to 15.

### 29. Changes without rows

Built.

It has the number 29 and stands here, before step 17, because it is built here: the numbers of the other steps stay as [the page on changes and items](changes-and-items.html) names them.

Delivers:

- In `komrade_review`: review holds [changes](domains/changes.md#change), and no rows.
  A change is known while a checkout has its branch, or a forge has an open pull request of it, and review holds one set of them, each with its base, its pull request and its place in its stack.
  It takes what a source states as `Input::BranchesStated`: the source, the moment, and each branch with its base.
  `Inbox`, `Group`, `Row`, `Attachment`, `StatedRow`, `StatedGroup`, `RowsStated`, `RowId`, `GroupId`, `RowSource`, `Output::Publish`, `Review::inbox` and what review held of the stated rows leave it.
- `komrade_review_inbox`, a sans-IO crate that depends on `komrade_review`: [the inbox](domains/changes.md#inbox), which maps changes and checkouts to items.
  It holds what the sources stated, reads the branches out of a stated set for review, hears each `ReviewEvent`, and reads what review knows of the change that the event names through a view of review that only reads.
  It returns what the inbox is now when that changed.
- `ReviewEvent` in [its new meaning](architecture/events.md#the-events-of-review): `ChangeAppeared` and `ChangeLeft` are about a change that is known, and say nothing of a row.
  `ChangeMoved` says which head moved, its commit and when, with the pushed head as the one head there is until [step 17](#17-read-and-unread).
  `PullRequestChanged` says when.
  New: `BaseChanged` and `ForgeStatusChanged`, so that nothing an item shows changes without an event.
- A change with no checkout [gets an item](domains/changes.md#a-change-with-no-checkout): in the group that holds a checkout of its repository, or in a group named after its repository.
  One that is listed in the stack of an item gets none.
- `komrade_review_server`: the one task owns review and the inbox.
  It hands the branches of a stated set to review and then its rows to the inbox, hands each event of review to the inbox, and then on to the daemon.
  It publishes as before.
- `komrade-daemon`: `route` names each new event, and each still ends in an empty arm.
  `CheckoutReporter`, `komrade_review_memory` and `komrade-dev` take `RowSource` from the inbox's crate.
- Tests: the tests of the inbox stay, but for one: a pull request with no checkout now has an item.
  New ones: such a pull request says `ChangeAppeared` and can be followed, and a checkout that goes while its pull request stays says nothing.

The wire does not change, and neither does the app: the inbox is the same generic state, with more items in it.

What the build settled:

- **The inbox kept current is `InboxProjection`**, and what it shows is still `Inbox`.
  It takes what a source stated and each event of review, and is worked out again, whole, once after the outputs of one input: a change can sit on an item, in the stacks of several, or be an item itself.
  It hears an event with one exhaustive `match`, so a new event does not compile until the inbox says whether it shows anything of it.
- **The view of review that only reads is `Changes`**, which `Review::changes` hands out: every known change, what review knows of one, the changes below it and stacked on it, and each forge with how current it is.
- **Review takes the branches of any source.**
  Which sources of rows there are, and what each is called, is the inbox's to know, and review's configuration names the forges alone.
  What names a source, `SourceId`, stays review's.
- **`PullRequestChanged` says no moment for a pull request that went**, and `BaseChanged` says no base for a change that is compared with nothing any more.
- **Every delivery says `ForgeStatusChanged`**, because the moment that the forge is current as of moved, also when no pull request did.
- **A change with no checkout has a row named `change:<repository>:<branch>`**, and the group that the inbox makes for a repository with no checkout is named `repository:<repository>` and called by its owner and its name.
  The rows of its stack are named after it, as the rows of the stack of any item are.
- **A checkout that gets the branch of such a change takes its place in two messages**, one for the group of the checkout and one for the group that goes.
  A follower holds both for the moment between them.
- **The tests of the inbox moved with it**, to `komrade_review_inbox`, and hand review and the inbox what happens as review's server does.
  Review's own tests compare its events and what it knows of each change.

Depends on: 15 and 16.

### 17. Read and unread

Built.

Delivers:

- The [read mark](domains/reviewing.md#read-mark) in `komrade_review`, the aggregate `ChangeMarks`, and its contract `ChangeMarksStore`, which `komrade_workspace_sqlite` and `komrade_review_memory` fill.
- The two [heads](domains/changes.md#heads) of a change.
  A source of checkouts states the head commit of each branch, with the date of that commit and where git finds it: `CheckoutReporter` reads them in the git directory of the clone, when the overview says that its data changed, and reads no working tree.
  `Input::BranchesStated` carries them, a delivery names the pushed head, and `ChangeMoved` is said for either.
- `mark-read` and `mark-unread`.
  Each names its change by its repository and its branch.
  `mark-read` names the head commit that was on the screen, and each answers with the mark it replaced.
  Review says `ChangeRead` and `ChangeMarkedUnread`, and saves `ChangeMarks` in the same step.
- Unread, worked out for each head from the read mark, and kept nowhere.
  `Clones` gains counting the commits between two commits, and fetching a local head from the git directory of my clone, which needs no network.
  Review fetches a head that moved when its change is followed, and says `HeadFetched` when its clone has it, so the count of new commits follows.
- On the inbox: [one read state on each item](architecture/control-plane.md#the-live-state-of-the-inbox), `state`, which is `read` or `unread`, with `new` when the count is known, and no `state` where there is nothing to read.
  It is a field of the item, beside its attachments, and no kind of attachment: an attachment is a thing.
  An item names no head.
- The inbox as a [subject](architecture/control-plane.md#the-live-state-of-the-inbox) of review, named by the head that counts: `unread=pushed` or `unread=local`.
  The read state of every item is worked out against that head, and against the other one where a change has only that.
  The stream of a change is followed with the same choice.
  Its live state names both heads, and says `state` and `new` directly on it, as an item does.
- `review.keep_marks`: the marks of a change go when the change has been gone for that long, counted from `ChangeLeft`.
- In the app: the dots, the count of new commits, `Unread` and `All`, marking a change read when I open it, and "Unread counts" in [Display options](domains/hq.md#display-options), which starts on what is pushed.
  The app follows the inbox for the head of that option, and follows the other one when the option changes.

A change is unread when the head that counts holds commits that its read mark does not, or when it has no read mark.
A branch with no pull request has a local head, so it is unread until I read it, and again with each new commit.
A row that names no branch has no change, and nothing to read.

Until [step 22](#22-a-branch-with-no-pull-request) the files on the screen are the ones of the pushed head, also when the option says what is here.
The mark is set to the head that counts all the same, so reading a change turns its dot off.

It is built in three parts: the read mark in the back end, against the pushed head; then the local heads; then the app.

What the build of the first part settled:

- **The count comes with the fetch.**
  `Output::Fetch` carries the read mark to count from, `count_from`, and the server counts with `Clones::count` once the head is fetched, so `Input::Fetched` brings the count and `HeadFetched` is the event behind `new`.
  When the mark moves while the files of the head are held, review asks for the same head again, only for the count: a held head needs no network.
- **Git counts nothing past a mark that is ahead of the head.**
  `CommitsSince::Counted(0)` when the head is the mark or a commit before it, `NotAnAncestor` when the two went apart.
- **`unread=local` is followed already**, and counts the pushed head until the second part states local heads: a change that has only the other head uses that one.
- **A change is gone once a source of checkouts stated something and does not have it**, and is not known through a forge: the marks note that moment, keep it while the change stays gone, and drop it when it is known again.
- **The inbox is worked out once with no read state**, as review's live state, and once more for each head that someone follows the inbox with.
- **The answer of a mark that names no branch or no commit is `unknown-change`**, as for a change that review does not know.

What the build of the second part, the local heads, settled:

- **A stated row carries the head of its branch**, `StatedRow::head`, which review hears in `StatedBranch::head` and no row shows.
  `CheckoutReporter` reads the branches of each clone once, with gitoxide in its git directory, through `GitBackend::branch_heads` of `komrade-git`, and states the commit and its committer date.
- **`ChangeMoved` for the local head is said when a change that review knew gets another local commit**, also when it had none, and not when its checkout goes.
- **A local head is fetched for its count alone**, while its change is followed, when its commits past the read mark are not counted, and when it is not the pushed head: the files stay the pushed head's until step 22.
  It is fetched with the branch the change is compared with, so a change with no base gets no count.

What the build of the third part, the app, settled:

- **`Unread` is the view the list starts on**, as the mockup shows it, and the numbers on `Unread` and `All` count the items each lists.
  The selected item stays under `Unread` while it is selected, so opening a change, which reads it, does not take it from under me.
- **The chip "Pull requests" left the header**: it is the line "Show" of Display options now, beside "Unread counts", and both are kept in `hq.toml` under `[display]`.
  "Changed in" comes with step 30.
- **Opening a change reads it once**, when its stream says that it is unread, at the head that counts or the one head it has.
  The setting that could say otherwise is not built: opening always reads.
- **An unread row has a dot at its left, a title in the colour of the text, and `N new` at its right** when review counted the commits.
- **A screenshot lists `Unread` or `All` with `--inbox`**, as `--diff` lays out its diff: the keymap has no key for either.

Depends on: 29.

### 30. The order of the list

Built.

It has the number 30 and stands here, after step 17, because it is built here.

Delivers:

- A source of checkouts states [the moments it knows](domains/changes.md#the-last-activity-of-an-item) of each row: when a session of it was started, from the session registry, and when something last happened in a session of it, which `CheckoutReporter` reads from tmux itself.
  The overview and the workspace of `komrade-machine` are not changed.
- In `komrade_review_inbox`: `changed_at` on each item, the newest of the moments that count, of the item and everything under it.
  The commits here, what a forge says of a pull request and what happens in a session count, and later my reviews.
  My reading does not.
- `komrade_review_api`: `changed_at` on a row of a group.
- In the app: the list [ordered by last activity](domains/hq.md#the-inbox-list), the newest first, in a group and between the groups.
  [Display options](domains/hq.md#display-options), opened from the header of the list, with "Changed in", "Unread counts" and "Show", kept in `hq.toml`.
  The last line of the list says how many items the time filter leaves out and how many of them are unread, and Enter on it widens the window one step.
  `/` looks past the time filter.

The back end sends every item with its moment, and knows no window of time: nothing in review runs by the clock.
The app is handed the time with every key and every message, and judges the age then.

What the build settled:

- **A stated row says two moments of its own**: `started_at`, the newest start of a session of it from the registry, and `active_at`, when tmux says something last happened in the tmux session of its worktree (`TmuxSession::of`).
- **The moments of a change are read through `Changes::heads` and its summary**: the date of the commit of its local head, and `updated_at` of its pull request.
  `changed_at` is on an item alone; a row under another has none.
- **The app is handed the time with every input of the inbox** (`InboxState::handle(input, now)`), and judges the age of an item then.
- **The last line is selected as a row is**, under a name of its own, `left-out`, and `Enter` on it, or a click, widens the window: `Enter` runs `OpenSelected`, which does nothing on a row yet.
- **What a search finds outside the window is marked `older`.**
- **The fixtures count the moments of their items back from the moment the window is drawn**, so a screenshot shows the window of time at work.

Depends on: 17.

### 18. New since my last look

Delivers:

- The [seen mark](domains/reviewing.md#seen-mark) and the [viewed mark](domains/reviewing.md#viewed-mark) in `ChangeMarks`, with `mark-seen`, `unmark-seen`, `mark-viewed` and `unmark-viewed`.
  Each answers with what it replaced.
- Their events: `ChangeSeen` and `FileViewed`, and `ChangeMarkedUnseen` and `FileMarkedUnviewed` for taking one back, in the pattern of `ChangeMarkedUnread`.
  Undo sends each of these operations, so each half of a pair has its event.
- The seen mark names commits: the head I looked at, and the commit it was compared with.
  Review's clone keeps every head that a mark names, and `Clones` gains letting go of a head that no mark names and no pull request has.
  No diff is kept for a mark.
- `komrade_review_diff` works out what is new between two diffs, and the hash of the patch of a file that a viewed mark keeps.
- In `komrade_review`: the diff at the seen mark is read in the clone again, and `files-changed` carries the lines of each file that are new, and which files are viewed.
- In the app: a change opens on its first new file, `New` and `All`, the yellow edge, `2 of 3 new`, `R` for "I have seen this", `V`, and `6 of 14 viewed`.

This is the first version that is used every day.
It works without the internet for every head that was fetched: both diffs are read in review's clone.

Depends on: 17.

### 19. Fetching ahead

Delivers:

- The setting `fetch_ahead`, 10 until someone sets it.
  [Where it is set](open-questions.md#where-fetch_ahead-is-set) is open: in `[review]` of the global configuration, or with review's clones.
  This step waits for that answer, and for no other.
- In `komrade_review`: on a delivery, while the inbox is followed, the heads of the unread changes that its clones do not have are fetched, the one that changed last first, as many as the setting says.
  A local head is fetched ahead too.
  It costs no network, so it does not count against the setting.
- Its tests hand in deliveries, statements, marks and followers, and compare what is fetched.

An unread change then opens at once, also without the internet.
Nothing is fetched while nobody follows the inbox.

Tom decided that review fetches ahead: see [what he settled](open-questions.md#by-tom).

Depends on: 17.

### 20. Undo and redo

Delivers:

- [Undo and redo](domains/hq.md#undo-and-redo) in `komrade_hq_shell`: the history in memory, a step as an operation and its inverse, and `⌘Z` and `⇧⌘Z`.
- `komrade_hq` sends the inverse that a step names, one at a time, and takes what the answer says was there before.
- It works for the marks.
  The settings join it with the later of this step and [step 4](#4-panels-focus-mode-the-overview-and-k).

Depends on: 18.

### 21. The overview of a pull request

Delivers:

- `komrade-github` reads the description, the checks one by one and the timeline of one pull request.
- In `komrade_review`: the contract `PullRequestContent`, with its errors, and the forge's part of the [content](domains/reviewing.md#content) in the live state of a change, with how old it is.
  It is read when a change with a pull request gets its first follower, when its head moves while it is followed, and when I refresh while it is followed.
- `komrade_review_github` fills `PullRequestContent`.
- The aggregate `KnownContent` and its contract `KnownContentStore`, filled by `komrade_workspace_sqlite` and `komrade_review_memory`.
  The content of the pull requests I opened last is kept, as many as a setting of `[review]` says.
- In the app: the real overview, with the description, the stack, the checks and the timeline, and what it says while the forge's part is on its way, old or missing.

A change with no pull request has an overview with its stack, and says that no forge knows it.

Milestone 1 is reached for every branch that has a pull request.

Depends on: 4, 15 and 16.

### 22. A branch with no pull request

Tom decided that [a branch with no pull request](domains/changes.md#a-branch-with-no-pull-request) shows its diff: see [what he settled](open-questions.md#by-tom).
It revises "nothing reads the git state of a worktree": review reads the commits of a branch, in the git directory of its clone, and never a working tree.

[Step 17](#17-read-and-unread) took two parts of this step: a source says where git finds the branch of a checkout, and review's clones fetch a local head from there.
It also took one sentence away: such a change is unread like any other, because its source says when its branch moved.
What is left is its diff on the screen.

Delivers:

- In `komrade_review`: the files of a change at its local head, read in review's own clone against the base that its checkout states.
  A checkout that states no base says that there is nothing to compare its branch with.
- The stream of a change shows the head that it is followed with: on what is here, the commits of my clone, the ones not pushed among them, and on what is pushed, what the forge has.
  A change that has only the other head shows that one.
- The local head of a followed change is fetched when it gets its first follower, when a source states another commit for it, and when I refresh while it is followed.
- In the app: the diff of such a row, and the moment it is as of.

This revises "a pull request takes over once there is one": with both heads, the screen shows the one that the option "Unread counts" names, so what I read is what the dot counted.
No working tree is read, nothing is written into a clone of mine, and nothing is read while I do not look.

With it, milestone 1 is reached for the branches that have no pull request, and for a repository that no forge knows.

Depends on: 17.
It can be built at any moment after that, and nothing waits for it.

## Milestone 2: reviews

The steps of milestones 2 and 3, and of what comes later, have new numbers and are otherwise as they were written for an inbox of pull requests.
Step 27 still speaks of the session as a label of a change, which a row of the inbox has today as something attached to it.
It is written again before milestone 2 starts.

### 23. Reviews

Delivers:

- In `komrade_review`: the draft, threads with their anchors, suggestions, verdicts and finished reviews, with the diff each was made on, and the [verdict event](architecture/events.md#verdicts) `ChangeReviewed`, which carries the change, the head, the verdict and the moment.
  A finished review is one fact, so it is one event, and whoever routes it matches on its verdict.
- `komrade_review_diff` [places a thread](domains/reviewing.md#where-a-thread-sits) on a new diff, or finds it outdated.
- The aggregate [`ReviewLog`](domains/reviewing.md#review-log) of a change, and its contract `ReviewStore`, a store of the workspace filled by `komrade_workspace_sqlite`: reviews are kept from the first comment.
- The aggregate [`KeptDiff`](domains/reviewing.md#kept-diff) and its contract `DiffStore`: the diff a review was made on is kept in the workspace, so a review outlives review's clones.
- `add-comment`, `change-comment`, `delete-comment`, `reply`, `resolve-thread`, `reopen-thread`, `finish-review` and `review-as-text`.
- Undo and redo for what I do in a draft.
  Finishing a review is not undone.
- In the app: `C`, the pending comments, the thread under its line, suggestions, `R` with the three verdicts, outdated threads in the overview, and my last verdict on the row.
  The inbox hears `ChangeReviewed` for that, and a review counts as [activity](domains/changes.md#the-last-activity-of-an-item) of its item.

Everything in this step stays in komrade.
No contract of a forge takes a review, so nothing can send one there.

Depends on: 18.

### 24. The sessions feature

Delivers:

- `komrade_sessions`, `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`: the [fleet view](domains/fleet.md#fleet-view) of the daemon's own machine as live state, the operations the app needs on a session, and the fleet's events.
- `komrade-daemon` mounts the feature, and routes its event `SessionsChanged`, which holds every session with the branch it works on and its head: to review as stated branches with their heads, and to the inbox as items.
  It takes the place of `CheckoutReporter`, which goes.
- Review holds no session: a session is something attached to an item of the inbox, as it is today.

It stands next to today's API and removes nothing.
`komrade-api-spec`, `komrade-api-server`, `komrade-api-client`, the overview, the session picker and the menu bar item are not touched.

Built ahead of the rest of this step: `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client` with one operation, `open-session`, which `komrade-daemon` carries out with `komrade-machine` (`MachineSessions`) and mounts with `Control::with_sessions`.
Their live state, the fleet view, holds nothing yet; `komrade_sessions`, the events and the place of `CheckoutReporter` are still to build.

Depends on: 6.
It can be built at any moment after that.

### 25. Sessions in the app

Delivers:

- The session of a change in the strip, with whether it is alive, from the stream of the sessions feature.
- `T` opens the session of a change. Built: `T`, or a click on the session in the strip, asks the daemon to `open-session`, and the strip names the session by its tmux session, which the session attachment of a row carries.
- `⇧T` sends my review to its session, a draft or a finished one: the app asks review for the text and asks the fleet to send it.
- Starting a session that addresses the comments of a change that has none.

Depends on: 23 and 24.

### 26. Merging through a forge

Delivers:

- The contract `PullRequestMerge`, which a forge's adapter may fill, and GitHub's does through `komrade-github`.
- `merge`, with the method the repository prefers, offered when the change has a pull request and its forge can be asked.

It is the one thing review asks a forge to do, and nothing else needs it.

Depends on: 21.

## Milestone 3: the fleet

### 27. The fleet in the inbox

Delivers:

- The fleet view holds the report of every machine the daemon added, so a session on another machine is the label of its change too.
- The inbox shows the machine next to such a session.
- `T` and `⇧T` work for a session on another machine.

Nothing in review changes in this step: a pull request is the same wherever its session runs.

Depends on: 24, and on the fleet's own work: [a machine that reports, and sessions on other machines](architecture/fleet.md#what-is-still-to-build).

## Later

The declared fleet, in which sessions and factories are declared once for all machines and each daemon reconciles its part, comes after these and has no steps yet: see [the sketch](architecture/fleet.md#the-declared-fleet-a-sketch).

### 28. Forgejo

Delivers:

- `komrade_review_forgejo`: Forgejo as a forge of review.
  Its [feed](domains/changes.md#forgejos-feed) is told: it asks once when it starts to work, and applies the webhooks of its forge after that.
  It fills the content over Forgejo's API.
- `komrade-daemon` serves one route for the webhooks of a forge, on a listener of its own that the home network reaches, checks the signature of each delivery, and hands it to the adapter of its forge.
- `[review.forges."<host>"]` in the global `~/.config/komrade/config.toml`: the kind of a host, its token, and the secret of its webhook.
- `komrade daemon` builds an adapter for each such host.

Nothing in `komrade_review`, the API or the app changes in this step.
Its feed can be built at any moment after step 13, and the content it fills needs the contract of step 21.

Depends on: 13 and 21.

A bot that listens to GitHub's webhooks could later replace the feed of `komrade_review_github`, behind the same contract.
It has no step, and nothing is designed for it.

## The epic's work list

| The epic lists | Step |
|---|---|
| `komrade_hq`: a gpui window with the inbox, the strip, the diff and the command palette, over fake data | 1, 3, 4 |
| `komrade_control_api`, `komrade_control_server`, `komrade_control_client` | 6, and subject streams in 11 |
| `komrade_review_api` | 8, and the change as a subject in 13 |
| `komrade_review` | 7, and 10 for what goes |
| `komrade_review_feed_poll` | None: nothing polls. The feed inside `komrade_review_github` asks on events, in 10 and 13. |
| `komrade_review_server` and `komrade_review_client`, and the daemon mounting the review feature | 8, 10 |
| The sidebar, live | 9, 10, a pull request with no worktree in 29, unread in 17, and its order in 30 |
| Pull request detail | 13, 15, 21 |
| Diff view | 3, 14, 15, 18, and 22 for a branch with no pull request |
| Review actions | 23, in komrade and not on a forge. Merging: 26. |
| Inline comments | 23, in komrade |
| Sessions | 25 |
| `komrade_review_feed_webhook` | None for GitHub. Forgejo's feed takes webhooks, in 28. |
| `komrade_sessions_api`, `_server`, `_client` | 24, next to today's `komrade-api-*` and not in their place |
| — | 2, the checks. 5, removing the dropped crates. 8, `komrade_review_memory` and `komrade_events`. 12, review's clones through git. 16, `komrade_workspace` and `komrade_workspace_sqlite`. 29, `komrade_review_inbox`. 17 and 18, marks. 30, the order of the list. 19, fetching ahead. 20, undo and redo. |
