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
| **1. What my sessions changed** | List my sessions and checkouts as an inbox, with their stacks. Show what each one changed, from git, and what a forge knows about it. Show the overview. Show what is new since my last look. | 1 to 13 |
| **2. Reviews** | Take my feedback: comments, suggestions, threads and verdicts, kept durably by komrade. Hand a review to the session that wrote the code. | 14 to 17 |
| **3. The fleet** | Take what I declare for the whole fleet: a session on a named machine or anywhere, suspended and resumed, each machine making its part true. Do everything of the first two milestones for sessions on other machines. | 18 to 22 |
| **Later** | Listen to GitHub instead of asking it, and speak to a Forgejo. Factories, which are declared the same way, come with their own design. | 23 and 24 |

Milestone 1 works without a forge after step 11, and without the internet from then on.
Read and unread marks are part of it, because an inbox that cannot say what moved is a list.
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
    S3 --> S10["10 checkouts and<br/>changes from git"]
    S9 --> S10
    S10 --> S11["11 read, unread,<br/>since my last look"]
    S11 --> S12["12 pull requests<br/>from GitHub"]
    S12 --> S13["13 content of a<br/>pull request"]
    S4 --> S13
  end
  subgraph M2["Milestone 2: reviews"]
    S14["14 reviews"]
    S15["15 sessions feature"]
    S16["16 sessions in the app"]
    S17["17 merging through<br/>a forge"]
    S14 --> S16
    S15 --> S16
  end
  subgraph M3["Milestone 3: the fleet"]
    S18["18 declared sessions<br/>on one machine"]
    S19["19 declared state<br/>across the fleet"]
    S20["20 sessions on<br/>other machines"]
    S21["21 fleet in the inbox"]
    S22["22 changes on<br/>other machines"]
    S18 --> S19
    S19 --> S20
    S19 --> S21
    S21 --> S22
  end
  S11 --> S14
  S6 --> S15
  S13 --> S17
  S15 --> S18
  S12 --> S23["23 GitHub by webhooks"]
  S13 --> S24["24 Forgejo"]
```

## Milestone 1: what my sessions changed

### 1. A window with the inbox, over fake data

Delivers:

- `komrade_hq_state`: the inbox as state over changes it holds itself, with groups, stacks as trees, unread, `Unread` and `All`, the selection, `J` and `K`, and `/` with words in any order.
- `komrade_hq`: a gpui window in the look of the mockup, with the inbox, the strip of the selected change and the hints.
  The theme holds every colour of the mockup as a named token.
- `gpui` and `gpui-component` as pinned dependencies, and the app as a workspace member that CI builds on macOS.

The fake changes are the ones of the mockup.
Their types are the state crate's own until [step 9](#9-the-app-follows-the-stream) replaces them with the wire types.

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
- In the window: the file tree and the code, with line numbers, added and removed lines, and syntax highlighting.

Depends on: 1.

### 4. Panels, focus mode, the overview and ⌘K

Delivers:

- The panels and their keys: `\`, `⌥F`, `I`.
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

### 10. Checkouts and changes from git

Delivers:

- `komrade-git` gains reading the URL of a clone's remote, its default branch, the merge base, counting commits, and the diff between a commit and the work tree as patches.
- `komrade-daemon` turns its worktrees and sessions into checkouts, at `review.checkout_interval` while someone follows review, reads the repository of each clone itself, and puts them on the bus as `CheckoutsChanged`.
  The workspace of `komrade-machine`, the overview and the cache of `komrade-github` are not changed.
- `komrade_review_git`, filling `LocalChanges` for the checkouts of its own machine, with `review.local_change_interval`.
- In `komrade_review`: [what git knows](domains/changes.md#what-git-knows) of each change, stacks from the bases git found, and the content of a change from git: its commits and its files with their patches.
- `get-content`.
- `komrade daemon` mounts review, with no forge.
- In the app: the real inbox of my sessions and worktrees, each with its stack, what is unpushed and uncommitted, and its diff in the view of [step 3](#3-the-diff-over-fake-data).

The app shows what each of my sessions has changed, without asking a forge for anything.
The session picker and its sources are not touched.

Depends on: 3 and 9.

### 11. Read, unread and since my last look

Delivers:

- The [read mark](domains/reviewing.md#read-mark), the [seen mark](domains/reviewing.md#seen-mark) and the [viewed mark](domains/reviewing.md#viewed-mark) in `komrade_review`, with `mark-read`, `mark-unread`, `mark-seen`, `mark-viewed` and `unmark-viewed`.
- `komrade_review_diff` works out what is new between two diffs.
- The aggregates `ChangeMarks` and `KeptDiff` in `komrade_review`, their contracts `MarkStore` and `DiffStore`, each working on whole roots, and the stores review needs as one trait.
- Each of these operations answers with what it replaced.
- `komrade_workspace`: [the workspace context](architecture/crates.md#the-workspace-context), which defines the stores of every feature.
- `komrade_workspace_sqlite`: the stores in one SQLite database, `workspace.db`, with its place in `komrade-dirs`, and `review.keep_marks`.
- `komrade daemon` writes the context over SQLite, and `komrade-dev` writes it over memory.
- In the app: the dots, the count of new commits, `Unread`, `R` for "I have seen this", `New` and `All`, the yellow edge, `2 of 3 new`, `V`, and `6 of 14 viewed`.
- [Undo and redo](domains/hq.md#undo-and-redo) in `komrade_hq_state`: the history in memory, `⌘Z` and `⇧⌘Z`, for marks and for settings.

This is the first version that is used every day: it needs git and nothing else.

Depends on: 10.

### 12. Pull requests from GitHub

Delivers:

- `komrade-github` gains asking for the open pull requests of a repository by its name, next to what it has.
- `komrade_review_github`, GitHub as a [forge](domains/changes.md#forges) of review, with its feed: polling, its schedule, `review.poll_interval` and `review.pull_request_limit`.
  It reaches GitHub through `komrade-github` alone.
- `komrade_review_server` is handed the forges of the machine and finds one by the host of a repository.
- `komrade daemon` builds GitHub's adapter and hands it over.
- In `komrade_review`: the pull request of a change, changes that only a forge knows, and the [status](domains/changes.md#watching) of a repository.
- The aggregate `KnownPullRequests` and its contract `ForgeMemory`, a store of the workspace: the last delivery of each repository is kept, and the next run starts from it.
- In the app: numbers, titles, checks, the changes stacked on mine, and what is old when GitHub cannot be asked.

Nobody asks GitHub while no app is open.
With GitHub down, the inbox is the one of step 11 with what GitHub last said.

Depends on: 11.

### 13. The content of a pull request

Delivers:

- `komrade-github` reads the description, the checks and the timeline of a pull request, and its commits and files.
- `komrade_review_github` fills the contract `PullRequestContent`.
- In `komrade_review`: the forge's part of the content, kept as the aggregate `KnownContent` through `ContentMemory`, the diff of a change that no checkout of mine has, and fetching ahead with `review.fetch_ahead`.
- In the app: the real overview, with the description, the stack, the checks and the timeline, and what it says while the forge's part is on its way, old or missing.

Milestone 1 is reached.

Depends on: 4 and 12.

## Milestone 2: reviews

### 14. Reviews

Delivers:

- In `komrade_review`: the draft, threads with their anchors, suggestions, verdicts and finished reviews, with the diff each was made on, and the [verdict events](architecture/events.md#verdicts) `ChangeApproved`, `ChangesRequested` and `ChangeCommented`.
- `komrade_review_diff` [places a thread](domains/reviewing.md#where-a-thread-sits) on a new diff, or finds it outdated.
- The aggregate [`ReviewLog`](domains/reviewing.md#review-log) of a change, and its contract `ReviewStore`, a store of the workspace filled by `komrade_workspace_sqlite`: reviews are kept from the first comment.
- `add-comment`, `change-comment`, `delete-comment`, `reply`, `resolve-thread`, `reopen-thread`, `finish-review` and `review-as-text`.
- Undo and redo for what I do in a draft.
  Finishing a review is not undone.
- In the app: `C`, the pending comments, the thread under its line, suggestions, `R` with the three verdicts, outdated threads in the overview, and my last verdict on the row.

Everything in this step stays in komrade.
No contract of a forge takes a review, so nothing can send one there.

Depends on: 11.

### 15. The sessions feature

Delivers:

- `komrade_sessions`, `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`: the [fleet view](domains/fleet.md#fleet-view) of the daemon's own machine as live state, the operations the app needs on a session, and the fleet's events.
- `komrade-daemon` mounts the feature, and routes its `CheckoutsChanged` to review in place of its own.

It stands next to today's API and removes nothing.
`komrade-api-spec`, `komrade-api-server`, `komrade-api-client`, the overview, the session picker and the menu bar item are not touched.

Depends on: 6.
It can be built at any moment after that.

### 16. Sessions in the app

Delivers:

- The session of a change in the strip, with whether it is alive, from the stream of the sessions feature.
- `T` opens the session of a change.
- `⇧T` sends my review to its session, a draft or a finished one: the app asks review for the text and asks the fleet to send it.
- Starting a session that addresses the comments of a change that has none.

Depends on: 14 and 15.

### 17. Merging through a forge

Delivers:

- The contract `PullRequestMerge`, which a forge's adapter may fill, and GitHub's does through `komrade-github`.
- `merge`, with the method the repository prefers, offered when the change has a pull request and its forge can be asked.

It is the one thing review asks a forge to do, and nothing else needs it.

Depends on: 13.

## Milestone 3: the fleet

These steps build [the declared fleet](architecture/fleet-model.md).
They are the fleet's own work, listed here because the last two bring it into HQ.
A session started by hand, the session picker and the overview work unchanged through all of them.

### 18. Declared sessions on one machine

Delivers:

- In `komrade_sessions`: a session as a resource with a spec and a status, on `kibernetika-apimachinery`, and what a pass decides for one session as a plain function.
- A store of the workspace for the declared state, in `komrade_workspace_sqlite`.
- In `komrade_sessions_server`: the reconcile loop of a daemon, on `kibernetika-controller-runtime`, for the sessions of its own machine: worktree, tmux session, status.
- The daemon adopts the sessions that were started by hand, as declared sessions placed on its machine.
- Suspend and resume: `komrade session suspend` and `resume`, and their operations.

Depends on: 15.

### 19. Declared state across the fleet

Delivers:

- Machines as resources, with their capacity: `komrade machine add` declares one, and `komrade machine set` changes it.
- Two daemons bring each other's declared state up to date over the mesh, as [open questions](open-questions.md#where-the-declared-state-lives) settles it.
  `komrade-protocol` gains what they say for it.
- Each daemon writes the status of what it runs, and every daemon knows the sessions and worktrees of every machine from it.

Depends on: 18, and on the decision about where the declared state lives.

### 20. Sessions on other machines

Delivers:

- Placement: `komrade session start --on <machine>` and `--anywhere`, with the pick written into the session.
- A daemon makes a session that is placed on it: it clones the repository when it has none, makes the worktree and starts the tmux session.
- A machine refuses what is beyond its capacity, in the status.
- `komrade attach` reaches a session on another machine, and such a session is mirrored as a local tmux session.

Depends on: 19.

### 21. The fleet in the inbox

Delivers:

- The fleet view of the sessions feature holds every machine, from the declared state and its status, so their worktrees and sessions are checkouts.
- The inbox shows a change whose only worktree is on another machine, with the machine next to the session.
- `T` and `⇧T` work for a session on another machine.
- Starting, suspending and resuming a session from HQ, on any machine.

Nothing in review changes in this step.

Depends on: 19.

### 22. Changes on other machines

Delivers:

- The status of a session carries what git knows of its change, and a daemon answers a request for the diff of one of its worktrees, both read by `komrade_review_git` on that machine.
- `komrade-daemon` fills `LocalChanges` with an adapter that asks `komrade_review_git` for its own machine and the mesh for the others.
- In the app: a checkout on another machine has its diff, and says so when its machine cannot be reached.

Nothing in `komrade_review`, the API or the app changes in this step.
Until it lands, a change on another machine shows what its forge knows.

Depends on: 21.

## Later

### 23. GitHub by webhooks

Delivers:

- The feed of `komrade_review_github` listens to GitHub instead of asking at an interval.

Nothing outside that crate and `komrade-github` changes.

Depends on: 12, and on [how webhooks reach the daemon](open-questions.md#how-webhooks-reach-the-daemon).

### 24. Forgejo

Delivers:

- `komrade_review_forgejo`: Forgejo as a forge of review, filling the feed and the content over Forgejo's API.
- `[review.forges."<host>"]` in the global `~/.config/komrade/config.toml`: the kind of a host, and its token.
- `komrade daemon` builds an adapter for each such host.

Nothing in `komrade_review`, the API or the app changes in this step.

Depends on: 13.

## The epic's work list

| The epic lists | Step |
|---|---|
| `komrade_hq`: a gpui window with the inbox, the strip, the diff and the command palette, over fake data | 1, 3, 4 |
| `komrade_control_api`, `komrade_control_server`, `komrade_control_client` | 6 |
| `komrade_review_api` | 8 |
| `komrade_review` | 7 |
| `komrade_review_feed_poll` | 12, as the feed inside `komrade_review_github` |
| `komrade_review_server` and `komrade_review_client`, and the daemon mounting the review feature | 8, 10 |
| The sidebar, live | 9, 10, 12 |
| Pull request detail | 13 |
| Diff view | 3, 10, 11 |
| Review actions | 14, in komrade and not on a forge. Merging: 17. |
| Inline comments | 14, in komrade |
| Sessions | 16 |
| `komrade_review_feed_webhook` | 23, inside `komrade_review_github` |
| `komrade_sessions_api`, `_server`, `_client` | 15, next to today's `komrade-api-*` and not in their place |
| — | 2, the checks. 5, removing the dropped crates. 8, `komrade_review_memory` and `komrade_events`. 10 and 22, the diff of a checkout through git. 18 to 20, the declared fleet. 11, marks, `komrade_workspace` and `komrade_workspace_sqlite`. 24, Forgejo. |
