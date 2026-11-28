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
  S10 --> S11["11 real feed"]
  S10 --> S12["12 read and unread"]
  S11 --> S12
  S11 --> S13["13 content"]
  S12 --> S14["14 since my<br/>last review"]
  S13 --> S14
  S14 --> S15["15 review actions"]
  S15 --> S16["16 inline threads"]
  S6 --> S17["17 sessions feature"]
  S16 --> S18["18 sessions in the app"]
  S17 --> S18
  S17 --> S19["19 fleet in the inbox"]
  S19 --> S20["20 local changes on<br/>other machines"]
  S11 --> S21["21 webhooks"]
```

| After step | komrade can |
|---|---|
| 4 | Show the whole design in a real window, over fake data. The look is judged here. |
| 10 | Show what my sessions have done before any pull request exists, from their checkouts, with no GitHub at all. |
| 11 | Show my real inbox, live: pull requests, stacks and local changes. |
| 14 | Be used every day to read: unread, content, and what is new since my last review. |
| 16 | Review in full: verdicts, comments on lines, threads, merging. |
| 18 | Hand a review to the session that wrote the code. |

## Steps

### 1. A window with the inbox, over fake data

Delivers:

- `komrade_desktop_state`: the inbox as state over pull requests it holds itself, with groups, stacks as trees, unread, `Unread` and `All`, the selection, `J` and `K`, and `/` with words in any order.
- `komrade_desktop`: a gpui window in the look of the mockup, with the inbox, the strip of the selected pull request and the hints.
  The theme holds every colour of the mockup as a named token.
- `gpui` and `gpui-component` as pinned dependencies, and the app as a workspace member that CI builds on macOS.

The fake pull requests are the ones of the mockup.
Their types are the state crate's own until [step 9](#9-the-app-follows-the-stream) replaces them with the wire types.

Depends on: nothing.

### 2. The checks

Delivers:

- `xtask`, with the checks [`sans-io`, `dependencies` and `crate-names`](architecture/crates.md#checks), reading the tables of the crate layout.
- `just checks`, and a CI job for each check.

`komrade_desktop_state` is the first crate they hold.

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
- The settings, their screen, and `desktop.toml`.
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
- `komrade_review_memory`: the contracts of review in memory, a feed that delivers what it is handed and checkouts from a list.
- `komrade-daemon` serves the control plane on its Unix socket and mounts review from the parts it is handed.
- `komrade-dev` builds review over `komrade_review_memory`, with seeded pull requests and checkouts.

`komrade daemon` does not mount review yet: it has no feed to hand it.

Depends on: 6 and 7.

### 9. The app follows the stream

Delivers:

- `komrade_desktop` connects to the daemon's socket, follows the stream of review and hands its messages to the state.
- The state takes the wire types of `komrade_review_api`, and its fake pull requests become values of those types, for `--fixtures` and for tests.
- The [states of the connection](domains/desktop.md#connection): live, connecting, no daemon, not served.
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
- `komrade daemon` mounts review, with the feed of `komrade_review_memory`, which rests.
- In the app: the row of a local change, its strip, and its diff in the view of [step 3](#3-the-diff-over-fake-data).

The app shows what each of my sessions has done, uncommitted and unpushed work included, without asking GitHub for anything.
The session picker and its sources are not touched.

Depends on: 3 and 9.

### 11. The real feed

Delivers:

- `komrade-github` gains asking for the open pull requests of a repository by its name, next to what it has.
- `komrade_review_feed_poll`, with its schedule and `review.poll_interval` and `review.pull_request_limit`.
- `komrade daemon` builds the polling feed in place of the one that rests, and no longer depends on `komrade_review_memory`.
- The status of a repository in the inbox: asking, current, failed and why.
- A local change gives way to its pull request when a delivery brings one.

The app shows my real inbox.
Nobody asks GitHub while no app is open.

Depends on: 10.

### 12. Read and unread

Delivers:

- The read mark in `komrade_review`, with `mark-read` and `mark-unread`, for pull requests and for local changes.
- The contract `MarkStore`, `review.toml` and its place in `komrade-dirs`, and `review.keep_marks`.
- In the app: the dots, the count of new commits, `Unread`, and the setting that opening a pull request marks it read.

Depends on: 11.

### 13. Content

Delivers:

- `komrade-github` reads the description, commits, files, checks, threads and timeline of a pull request.
- `komrade_review_github`, filling the contract `PullRequestContent`.
- In `komrade_review`: the content of pull requests, kept by head commit next to the content of local changes, and fetching ahead with `review.fetch_ahead`.
- `get-content` for a pull request, with its errors.
- In the app: the real overview, the checks, the files and the diff, and what it says while content is on its way or could not be asked.

Depends on: 10 and 11.

### 14. Since my last review

Delivers:

- The reviewed mark and the viewed mark, with `finish-review`, `mark-viewed` and `unmark-viewed`.
- `komrade_review_diff` works out what is new between two diffs.
- The diff of a pull request at its reviewed commit, through `PullRequestContent`.
- The diff of a local change as I reviewed it, kept in a file, and its marks moving to the pull request that is opened for it.
- In the app: `New` and `All`, the yellow edge, `2 of 3 new`, `V`, and `6 of 14 viewed`.

From here the app replaces the pull request page for reading.

Depends on: 12 and 13.

### 15. Review actions

Delivers:

- The contract `ReviewActions`, filled by `komrade_review_github`.
- `finish-review` sends a review with a verdict and a text: comment, approve, request changes.
- `merge`, with the method the repository prefers.
- Review asks the feed for the repository at once after it wrote.
- In the app: `R`, `⇧A`, `⇧R`, the actions of the palette, and no verdict on a pull request that my own login opened.

[What the first version can do](open-questions.md#what-the-first-version-can-do) decides whether this step is part of it.

Depends on: 14.

### 16. Inline threads

Delivers:

- Threads in the diff: open, resolved and outdated.
- A comment on a line or a range, a suggestion, a reply, resolving.
- The [draft review](domains/reviewing.md#draft-review), kept where [open questions](open-questions.md#where-a-draft-review-lives) settles.
- In the app: `C`, the pending comments, and the thread under its line.

Depends on: 15.

### 17. The sessions feature

Delivers:

- `komrade_sessions`, `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`: the [fleet view](domains/fleet.md#fleet-view) of the daemon's own machine as live state, and the operations the app needs on a session.
- `komrade-daemon` mounts the feature, and fills review's checkouts from the fleet view.

It stands next to today's API and removes nothing.
`komrade-api-spec`, `komrade-api-server`, `komrade-api-client`, the overview, the session picker and the menu bar item are not touched.

Depends on: 6.
It does not wait for steps 9 to 16.

### 18. Sessions in the app

Delivers:

- The session of a pull request in the strip, with whether it is alive, from the stream of the sessions feature.
- `T` opens the session of a pull request.
- `⇧T` sends the comments of my review to its session: the app asks review for the text and asks the fleet to send it.
- Starting a session that addresses the comments of a pull request that has none.

Depends on: 16 and 17.

### 19. The fleet in the inbox

Delivers:

- The fleet view holds the report of every machine the daemon added, so their worktrees and sessions are checkouts.
- The inbox shows a pull request whose only worktree is on another machine, with the machine next to the session.
- `T` and `⇧T` work for a session on another machine.

Nothing in review changes in this step.

Depends on: 17, and on the fleet's own work: [a machine that reports, and sessions on other machines](architecture/fleet.md#what-is-still-to-build).

### 20. Local changes on other machines

Delivers:

- A machine's report carries the summary of each of its local changes, and a daemon answers a request for the diff of one of its worktrees, both read by `komrade_review_git` on that machine.
- `komrade-daemon` fills `LocalChanges` with an adapter that asks `komrade_review_git` for its own machine and the mesh for the others.
- In the app: a checkout on another machine has its row and its diff, and says so when its machine cannot be reached.

Nothing in `komrade_review`, the API or the app changes in this step.
Until it lands, a checkout on another machine is listed once its branch has a pull request.

Depends on: 19.

### 21. Webhooks

Delivers:

- `komrade_review_feed_webhook`, filling `PullRequestFeed`.
- One line in `komrade daemon` picks it.

Depends on: 11, and on [how webhooks reach the daemon](open-questions.md#how-webhooks-reach-the-daemon).

## The epic's work list

| The epic lists | Step |
|---|---|
| `komrade_desktop`: a gpui window with the inbox, the strip, the diff and the command palette, over fake data | 1, 3, 4 |
| `komrade_control_api`, `komrade_control_server`, `komrade_control_client` | 6 |
| `komrade_review_api` | 8 |
| `komrade_review` | 7 |
| `komrade_review_feed_poll` | 11 |
| `komrade_review_server` and `komrade_review_client`, and the daemon mounting the review feature | 8, 10 |
| — | 8, `komrade_review_memory`: the epic had no crate for the contracts in memory |
| `komrade_desktop` sidebar, live | 9, 10, 11 |
| Pull request detail | 13 |
| Diff view | 3, 10, 13, 14 |
| Review actions | 15 |
| Inline comments | 16 |
| Sessions | 18 |
| `komrade_review_feed_webhook` | 21 |
| `komrade_sessions_api`, `_server`, `_client` | 17, next to today's `komrade-api-*` and not in their place |
| — | 2, the checks. 5, removing the dropped crates. 10 and 20, the diff of a checkout without a pull request. 12, read and unread. 19, the fleet. |
