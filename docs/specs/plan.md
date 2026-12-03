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
| **1. What my sessions changed** | List the pull requests that concern me as an inbox, with their stacks, drafts among them. Ask the forges when I look, and say how old what they said is. Show what each one changes, from git, and its overview. Show what is new since my last look. | 1 to 14 |
| **2. Reviews** | Take my feedback: comments, suggestions, threads and verdicts, kept durably by komrade. Hand a review to the session that wrote the code. | 15 to 18 |
| **3. The fleet** | Do it for sessions on other machines. | 19 |
| **Later** | Speak to a Forgejo, which tells komrade what changes. | 20 |

Steps 10 to 14 follow [where review gets its data](architecture/sources.md): the inbox is pull requests, every source reaches review as a stream, a forge is asked only when someone looks, and nothing runs by the clock.
An agent is followed through the draft pull request it opens when it starts.

Milestone 1 is used every day from step 13.
From then on, what was fetched and what a forge last said work without the internet.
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
    S10 --> S11["11 review screen<br/>as a stream"]
    S3 --> S12["12 diff from git"]
    S11 --> S12
    S12 --> S13["13 read, unread,<br/>since my last look"]
    S13 --> S14["14 overview of a<br/>pull request"]
    S4 --> S14
  end
  subgraph M2["Milestone 2: reviews"]
    S15["15 reviews"]
    S16["16 sessions feature"]
    S17["17 sessions in the app"]
    S18["18 merging through<br/>a forge"]
    S15 --> S17
    S16 --> S17
  end
  subgraph M3["Milestone 3: the fleet"]
    S19["19 fleet in the inbox"]
  end
  S13 --> S15
  S6 --> S16
  S14 --> S18
  S16 --> S19
  S11 --> S20["20 Forgejo"]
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
  Where a row names a branch, review attaches the pull request of that branch, and hangs its stack under it: a pull request makes no row of a group.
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
What GitHub last said is in memory until [step 13](#13-read-unread-and-since-my-last-look) keeps it.

Everything but the app's part is built, ahead of the app.
The app's part comes once [the app follows the stream](#9-the-app-follows-the-stream).

Depends on: 9.

### 11. The review screen as a stream

Delivers:

- `komrade_control_api`, `komrade_control_server` and `komrade_control_client` gain [subject streams](architecture/control-plane.md#subject-streams): a live stream for each subject of a feature, with its own followers, and the tests of step 6 for them.
- `komrade_review_api`: the change as a subject, and its live state: the summary of its pull request now, and its content as the next steps add it.
- In `komrade_review`: the followers of each change, and `LookAt`, which hands each feed the pull requests that someone has open, through `look_at` of `PullRequestFeed`.
- `komrade_review_server` serves the stream of each followed change.
- `komrade_review_github` asks for a pull request, and for the checks of its head, when someone opens it.
- In the app: opening a change follows its stream, and closing it ends the stream.
  The strip of the open change shows what its forge says as of that moment.

Nothing is asked about a pull request that nobody has open, beyond what the inbox needs.

Depends on: 10.

### 12. The diff from git

Delivers:

- `komrade-git` gains making a bare clone, fetching refs of a remote into it, the merge base, the commits between two commits, and the diff between two commits as patches.
- `komrade-dirs` names the directory of [review's clones](domains/changes.md#reviews-own-clone).
- `komrade_review_git` keeps those clones, and fills the contract `Clones`.
  It reads no worktree, and writes into no clone of mine.
- In `komrade_review`: the contract `Clones`, when a head is fetched, and the commits and the files of a change, with their patches, in its live state.
- In the app: the real diff of the change I have open, in the view of [step 3](#3-the-diff-over-fake-data), and what the screen says while its commits are on their way or cannot be fetched.

A head that was fetched needs no network again.

Depends on: 3 and 11.

### 13. Read, unread and since my last look

Delivers:

- The [read mark](domains/reviewing.md#read-mark), the [seen mark](domains/reviewing.md#seen-mark) and the [viewed mark](domains/reviewing.md#viewed-mark) in `komrade_review`, with `mark-read`, `mark-unread`, `mark-seen`, `mark-viewed` and `unmark-viewed`.
- `komrade_review_diff` works out what is new between two diffs.
- The aggregates `ChangeMarks` and `KeptDiff` in `komrade_review`, their contracts `MarkStore` and `DiffStore`, each working on whole roots, and the stores review needs as one trait.
- The aggregate `KnownPullRequests` and its contract `ForgeMemory`: the last delivery of each forge is kept, and the next run starts from it.
- Each of the mark operations answers with what it replaced.
- `komrade_workspace`: [the workspace context](architecture/crates.md#the-workspace-context), which defines the stores of every feature.
- `komrade_workspace_sqlite`: the stores in one SQLite database, `workspace.db`, with its place in `komrade-dirs`, and `review.keep_marks`.
- `komrade daemon` writes the context over SQLite, and `komrade-dev` writes it over memory.
- Fetching ahead: the heads of the unread changes are fetched before I open them, as many as `review.fetch_ahead` says, while the inbox is followed.
- In the app: the dots, the count of new commits, `Unread`, `R` for "I have seen this", `New` and `All`, the yellow edge, `2 of 3 new`, `V`, `6 of 14 viewed`, and what is old when a forge cannot be asked.
- [Undo and redo](domains/hq.md#undo-and-redo) in `komrade_hq_shell`: the history in memory, `⌘Z` and `⇧⌘Z`, for marks and for settings.

This is the first version that is used every day.
With GitHub down, the inbox is what GitHub last said, and every head that was fetched has its diff.

Depends on: 12.

### 14. The overview of a pull request

Delivers:

- `komrade-github` reads the description, the checks and the timeline of a pull request.
- `komrade_review_github` fills the contract `PullRequestContent`, for a pull request that someone has open.
- In `komrade_review`: the forge's part of the content in the live state of a change, kept as the aggregate `KnownContent` through `ContentMemory`.
- In the app: the real overview, with the description, the stack, the checks and the timeline, and what it says while the forge's part is on its way, old or missing.

Milestone 1 is reached.

Depends on: 4 and 13.

## Milestone 2: reviews

### 15. Reviews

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

Depends on: 13.

### 16. The sessions feature

Delivers:

- `komrade_sessions`, `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`: the [fleet view](domains/fleet.md#fleet-view) of the daemon's own machine as live state, the operations the app needs on a session, and the fleet's events.
- `komrade-daemon` mounts the feature, and routes its event that says which session works on which branch to review.
- In `komrade_review`: the session of a change, as a label that review joins by repository and branch and hands out with the change.

It stands next to today's API and removes nothing.
`komrade-api-spec`, `komrade-api-server`, `komrade-api-client`, the overview, the session picker and the menu bar item are not touched.

Depends on: 6.
It can be built at any moment after that.

### 17. Sessions in the app

Delivers:

- The session of a change in the strip, with whether it is alive, from the stream of the sessions feature.
- `T` opens the session of a change.
- `⇧T` sends my review to its session, a draft or a finished one: the app asks review for the text and asks the fleet to send it.
- Starting a session that addresses the comments of a change that has none.

Depends on: 15 and 16.

### 18. Merging through a forge

Delivers:

- The contract `PullRequestMerge`, which a forge's adapter may fill, and GitHub's does through `komrade-github`.
- `merge`, with the method the repository prefers, offered when the change has a pull request and its forge can be asked.

It is the one thing review asks a forge to do, and nothing else needs it.

Depends on: 14.

## Milestone 3: the fleet

### 19. The fleet in the inbox

Delivers:

- The fleet view holds the report of every machine the daemon added, so a session on another machine is the label of its change too.
- The inbox shows the machine next to such a session.
- `T` and `⇧T` work for a session on another machine.

Nothing in review changes in this step: a pull request is the same wherever its session runs.

Depends on: 16, and on the fleet's own work: [a machine that reports, and sessions on other machines](architecture/fleet.md#what-is-still-to-build).

## Later

The declared fleet, in which sessions and factories are declared once for all machines and each daemon reconciles its part, comes after these and has no steps yet: see [the sketch](architecture/fleet.md#the-declared-fleet-a-sketch).

### 20. Forgejo

Delivers:

- `komrade_review_forgejo`: Forgejo as a forge of review.
  Its [feed](domains/changes.md#forgejos-feed) is told: it asks once when it starts to work, and applies the webhooks of its forge after that.
  It fills the content over Forgejo's API.
- `komrade-daemon` serves one route for the webhooks of a forge, on a listener of its own that the home network reaches, checks the signature of each delivery, and hands it to the adapter of its forge.
- `[review.forges."<host>"]` in the global `~/.config/komrade/config.toml`: the kind of a host, its token, and the secret of its webhook.
- `komrade daemon` builds an adapter for each such host.

Nothing in `komrade_review`, the API or the app changes in this step.
It can be built at any moment after step 11.

Depends on: 11.

A bot that listens to GitHub's webhooks could later replace the feed of `komrade_review_github`, behind the same contract.
It has no step, and nothing is designed for it.

## The epic's work list

| The epic lists | Step |
|---|---|
| `komrade_hq`: a gpui window with the inbox, the strip, the diff and the command palette, over fake data | 1, 3, 4 |
| `komrade_control_api`, `komrade_control_server`, `komrade_control_client` | 6, and subject streams in 11 |
| `komrade_review_api` | 8 |
| `komrade_review` | 7, and 10 for what goes |
| `komrade_review_feed_poll` | None: nothing polls. The feed inside `komrade_review_github` asks on events, in 10 and 11. |
| `komrade_review_server` and `komrade_review_client`, and the daemon mounting the review feature | 8, 10 |
| The sidebar, live | 9, 10 |
| Pull request detail | 11, 14 |
| Diff view | 3, 12, 13 |
| Review actions | 15, in komrade and not on a forge. Merging: 18. |
| Inline comments | 15, in komrade |
| Sessions | 17 |
| `komrade_review_feed_webhook` | None for GitHub. Forgejo's feed takes webhooks, in 20. |
| `komrade_sessions_api`, `_server`, `_client` | 16, next to today's `komrade-api-*` and not in their place |
| — | 2, the checks. 5, removing the dropped crates. 8, `komrade_review_memory` and `komrade_events`. 12, review's clones through git. 13, marks, `komrade_workspace` and `komrade_workspace_sqlite`. |
