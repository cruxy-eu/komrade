# Build plan

The plan builds the PR review app in steps.
Each step is one pull request: it compiles, it passes CI, and it leaves `main` working.
A step names what it delivers and which steps it depends on, so steps that do not depend on each other can be built side by side.

The plan starts at the window, over fake data, so the look and the keys can be judged before anything behind them exists.
The plumbing grows next to it, and the two meet in [step 9](#9-the-app-follows-the-stream).

## Order

```mermaid
flowchart LR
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
  S3 --> S10["10 checkouts and<br/>local changes"]
  S9 --> S10
  S10 --> S11["11 local reviews"]
  S10 --> S12["12 pull requests<br/>from GitHub"]
  S12 --> S13["13 read and unread"]
  S12 --> S14["14 content"]
  S11 --> S15["15 since my<br/>last review"]
  S13 --> S15
  S14 --> S15
  S11 --> S16["16 reviews go<br/>to the forge"]
  S14 --> S16
  S16 --> S17["17 threads of<br/>the forge"]
  S6 --> S18["18 sessions feature"]
  S11 --> S19["19 sessions in the app"]
  S18 --> S19
  S18 --> S20["20 fleet in the inbox"]
  S20 --> S21["21 local changes on<br/>other machines"]
  S12 --> S22["22 GitHub by webhooks"]
  S16 --> S23["23 Forgejo"]
```

| After step | komrade can |
|---|---|
| 4 | Show the whole design in a real window, over fake data. The look is judged here. |
| 10 | Show what my sessions have done before any pull request exists, from their checkouts, with no forge at all. |
| 11 | Review that work in full: comments on lines, suggestions, threads and a verdict, all kept locally. |
| 12 | Show my real inbox, live: pull requests from GitHub, stacks and local changes. |
| 15 | Be used every day to read: unread, content, and what is new since my last review. |
| 17 | Review a pull request in full on its forge: verdicts, comments on lines, threads, merging. |
| 19 | Hand a review, local or not, to the session that wrote the code. |
| 23 | Do all of it for a second forge. |

## Steps

### 1. A window with the inbox, over fake data

Delivers:

- `komrade_hq_state`: the inbox as state over pull requests it holds itself, with groups, stacks as trees, unread, `Unread` and `All`, the selection, `J` and `K`, and `/` with words in any order.
- `komrade_hq`: a gpui window in the look of the mockup, with the inbox, the strip of the selected pull request and the hints.
  The theme holds every colour of the mockup as a named token.
- `gpui` and `gpui-component` as pinned dependencies, and the app as a workspace member that CI builds on macOS.

The fake pull requests are the ones of the mockup.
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
- In the state: the files of the selected pull request, `N` and `P`, unified and split, and split when the code is wide enough.
- In the window: the file tree and the code, with line numbers, added and removed lines, and syntax highlighting.

Depends on: 1.

### 4. Panels, focus mode, the overview and ⌘K

Delivers:

- The panels and their keys: `\`, `⌥F`, `I`.
- Focus mode, with `1 of 6 unread` in the strip and the file dropdown.
- The overview as a slide-over, over a fake description, stack and timeline.
- The settings, their screen, and `hq.toml`.
- The command palette: actions on the selected pull request, pull requests and places to go, each with its key.
- Recently opened, and its file.

Every command exists from here on.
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
- `komrade_review`: the vocabulary, the stacks, the checkouts, watching, and the inbox with the reason of every entry, as one [state machine](architecture/crates.md#review-is-a-state-machine).
- Its contracts `PullRequestFeed` and `Checkouts`, with their errors.
- Tests that hand in deliveries and checkouts and compare the inbox: a stack of four, two children on one parent, a fork, a cycle, a pull request that merges, a repository that loses its last checkout.

Marks and content are not in it yet.

Depends on: 2.

### 8. Review on the control plane

Delivers:

- `komrade_review_api`: the inbox as live state, `refresh`, and the tests of their JSON.
- `komrade_review_server`: the task that owns review, and what the control server needs to mount it.
- `komrade_review_client`.
- `komrade_review_memory`: the contracts of review in memory, a forge that delivers the pull requests it is handed and checkouts from a list.
- `komrade-daemon` serves the control plane on its Unix socket and mounts review from the parts it is handed.
- `komrade-dev` builds review over `komrade_review_memory`, with seeded pull requests and checkouts.

`komrade daemon` does not mount review yet: it has nothing real to hand it.

Depends on: 6 and 7.

### 9. The app follows the stream

Delivers:

- `komrade_hq` connects to the daemon's socket, follows the stream of review and hands its messages to the state.
- The state takes the wire types of `komrade_review_api`, and its fake pull requests become values of those types, for `--fixtures` and for tests.
- The [states of the connection](domains/hq.md#connection): live, connecting, no daemon, not served.
- The selection survives a change and a resync.

The app shows what `komrade-dev` serves.

Depends on: 1 and 8.

### 10. Checkouts and local changes

Delivers:

- `komrade-git` gains reading the URL of a clone's remote, its default branch, the merge base, counting commits, and the diff between a commit and the work tree as patches.
- `komrade-daemon` turns its worktrees and sessions into checkouts, at `review.checkout_interval` while someone follows review, and reads the repository of each clone itself.
  The workspace of `komrade-machine`, the overview and the cache of `komrade-github` are not changed.
- The contract `LocalChanges` in `komrade_review`, the summaries of [local changes](domains/pull-requests.md#local-change), and their rows in the inbox, at their place in a stack.
- `komrade_review_git`, filling the contract for the checkouts of its own machine, with `review.local_change_interval`.
- `get-content` for a local change: its commits and its files with their patches, kept by the state of its diff.
- `komrade_review_memory` gains local changes from a list, and content from a table.
- `komrade daemon` mounts review, with no forge: every repository has the status *no forge*, and the inbox holds local changes.
- In the app: the row of a local change, its strip, and its diff in the view of [step 3](#3-the-diff-over-fake-data).

The app shows what each of my sessions has done, uncommitted and unpushed work included, without asking a forge for anything.
The session picker and its sources are not touched.

Depends on: 3 and 9.

### 11. Local reviews

Delivers:

- In `komrade_review`: the [draft](domains/reviewing.md#draft-review), threads with their anchors, suggestions, verdicts, and [local reviews](domains/reviewing.md#local-reviews), with the diff each was made on.
- `komrade_review_diff` [places a thread](domains/reviewing.md#where-a-thread-sits) on a new diff, or finds it outdated.
- The contract `ReviewStore`, and `komrade_review_files`, which keeps the reviews in `reviews/`, with its place in `komrade-dirs`.
- `add-comment`, `reply`, `resolve-thread`, `reopen-thread`, `finish-review` and `review-as-text`, for a local change.
- In the app: `C`, the pending comments, the thread under its line, suggestions, `R` with the three verdicts, outdated threads in the overview, and the verdict on the row.

Everything in this step stays on the machine.
No forge is asked, and a test checks that finishing a local review hands nothing to one.

Depends on: 10.

### 12. Pull requests from GitHub

Delivers:

- `komrade-github` gains asking for the open pull requests of a repository by its name, next to what it has.
- `komrade_review_github`, GitHub as a [forge](domains/pull-requests.md#forges) of review, with its feed: polling, its schedule, `review.poll_interval` and `review.pull_request_limit`.
  It reaches GitHub through `komrade-github` alone.
- `komrade_review_server` is handed the forges of the machine and finds one by the host of a repository.
- `komrade daemon` builds GitHub's adapter and hands it over.
- The status of a repository in the inbox: asking, current, failed and why, no forge.
- A local change gives way to its pull request when a delivery brings one.

The app shows my real inbox.
Nobody asks GitHub while no app is open.

Depends on: 10.

### 13. Read and unread

Delivers:

- The read mark in `komrade_review`, with `mark-read` and `mark-unread`, for pull requests and for local changes.
- The contract `MarkStore`, filled by `komrade_review_files` with `review.toml`, its place in `komrade-dirs`, and `review.keep_marks`.
- In the app: the dots, the count of new commits, `Unread`, and the setting that opening a pull request marks it read.

Depends on: 12.

### 14. Content

Delivers:

- `komrade-github` reads the description, commits, files, checks, threads and timeline of a pull request, and what GitHub allows me on it.
- `komrade_review_github` fills the contract `PullRequestContent`.
- In `komrade_review`: the content of pull requests, kept by head commit next to the content of local changes, and fetching ahead with `review.fetch_ahead`.
- `get-content` for a pull request, with its errors.
- In the app: the real overview, the checks, the files and the diff, the threads of the forge as they stand, and what it says while content is on its way or could not be asked.
- The local reviews of a branch [stay next to its pull request](domains/reviewing.md#when-a-pull-request-is-opened): in the timeline, and their open threads in the diff, marked as local.

Depends on: 11 and 12.

### 15. Since my last review

Delivers:

- The reviewed mark and the viewed mark, with `mark-viewed` and `unmark-viewed`; `finish-review` sets the reviewed mark.
- `komrade_review_diff` works out what is new between two diffs.
- The diff of a pull request at its reviewed commit, through `PullRequestContent`.
- The diff of a local change as I reviewed it, from its local review, and its marks moving to the pull request that is opened for it.
- In the app: `New` and `All`, the yellow edge, `2 of 3 new`, `V`, and `6 of 14 viewed`.

From here the app replaces the pull request page for reading.

Depends on: 11, 13 and 14.

### 16. Reviews of pull requests go to their forge

Delivers:

- The contract `ReviewActions`, filled by `komrade_review_github` through `komrade-github`.
- `finish-review` on a pull request hands its forge the draft as one review, with its comments, its text and its verdict.
  A review that the forge refuses stays a draft.
- The app offers the verdicts that the forge allows me, as the content says.
- `merge`, with the method the repository prefers.
- Review asks the feed for the repository at once after it wrote.

A local review is not touched by this step, and still goes nowhere.
[What the first version can do](open-questions.md#what-the-first-version-can-do) decides whether this step is part of it.

Depends on: 11 and 14.

### 17. Threads of the forge

Delivers:

- `reply`, `resolve-thread` and `reopen-thread` on a thread that the forge holds.
- A suggestion in a review that goes to the forge, in the forge's own form.
- In the app: one way to answer and close a thread, wherever it is kept, and a mark on the ones that are local.

Depends on: 16.

### 18. The sessions feature

Delivers:

- `komrade_sessions`, `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`: the [fleet view](domains/fleet.md#fleet-view) of the daemon's own machine as live state, and the operations the app needs on a session.
- `komrade-daemon` mounts the feature, and fills review's checkouts from the fleet view.

It stands next to today's API and removes nothing.
`komrade-api-spec`, `komrade-api-server`, `komrade-api-client`, the overview, the session picker and the menu bar item are not touched.

Depends on: 6.
It does not wait for steps 9 to 17.

### 19. Sessions in the app

Delivers:

- The session of an entry in the strip, with whether it is alive, from the stream of the sessions feature.
- `T` opens the session of an entry.
- `⇧T` sends my review to its session, a draft or a finished one, of a pull request or of a local change: the app asks review for the text and asks the fleet to send it.
- Starting a session that addresses the comments of a pull request that has none.

Depends on: 11 and 18.
It does not wait for the steps that write to a forge.

### 20. The fleet in the inbox

Delivers:

- The fleet view holds the report of every machine the daemon added, so their worktrees and sessions are checkouts.
- The inbox shows a pull request whose only worktree is on another machine, with the machine next to the session.
- `T` and `⇧T` work for a session on another machine.

Nothing in review changes in this step.

Depends on: 18, and on the fleet's own work: [a machine that reports, and sessions on other machines](architecture/fleet.md#what-is-still-to-build).

### 21. Local changes on other machines

Delivers:

- A machine's report carries the summary of each of its local changes, and a daemon answers a request for the diff of one of its worktrees, both read by `komrade_review_git` on that machine.
- `komrade-daemon` fills `LocalChanges` with an adapter that asks `komrade_review_git` for its own machine and the mesh for the others.
- In the app: a checkout on another machine has its row and its diff, and says so when its machine cannot be reached.

Nothing in `komrade_review`, the API or the app changes in this step.
The local reviews of such a checkout are kept at home, like every other.
Until it lands, a checkout on another machine is listed once its branch has a pull request.

Depends on: 20.

### 22. GitHub by webhooks

Delivers:

- The feed of `komrade_review_github` listens to GitHub instead of asking at an interval.

Nothing outside that crate and `komrade-github` changes.

Depends on: 12, and on [how webhooks reach the daemon](open-questions.md#how-webhooks-reach-the-daemon).

### 23. Forgejo

Delivers:

- `komrade_review_forgejo`: Forgejo as a forge of review, filling the feed, the content and the actions over Forgejo's API.
- `[review.forges.<host>]` in the configuration: the kind of a host, and where its token is.
- `komrade daemon` builds an adapter for each such host.

Nothing in `komrade_review`, the API or the app changes in this step: a repository on that host gets its pull requests, and a review of one goes there.

Depends on: 16.
It can start after 12 with the feed alone, and grow with 14 and 16.

## The epic's work list

| The epic lists | Step |
|---|---|
| `komrade_hq`: a gpui window with the inbox, the strip, the diff and the command palette, over fake data | 1, 3, 4 |
| `komrade_control_api`, `komrade_control_server`, `komrade_control_client` | 6 |
| `komrade_review_api` | 8 |
| `komrade_review` | 7 |
| `komrade_review_feed_poll` | 12, as the feed inside `komrade_review_github` |
| `komrade_review_server` and `komrade_review_client`, and the daemon mounting the review feature | 8, 10 |
| `komrade_hq` sidebar, live | 9, 10, 12 |
| Pull request detail | 14 |
| Diff view | 3, 10, 14, 15 |
| Review actions | 11 locally, 16 on the forge |
| Inline comments | 11 locally, 17 on the forge |
| Sessions | 19 |
| `komrade_review_feed_webhook` | 22, inside `komrade_review_github` |
| `komrade_sessions_api`, `_server`, `_client` | 18, next to today's `komrade-api-*` and not in their place |
| — | 2, the checks. 5, removing the dropped crates. 8, `komrade_review_memory`. 10 and 21, the diff of a checkout without a pull request. 11, local reviews and `komrade_review_files`. 13, read and unread. 20, the fleet. 23, Forgejo. |
