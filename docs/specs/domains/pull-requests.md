# Pull requests, local changes and the inbox

Review knows the open pull requests of the repositories I work in, and the work on my checkouts that has no pull request yet.
It arranges the pull requests into stacks, and picks what concerns me into the inbox.

This document covers what review knows about many of them at once.
[Reviewing](reviewing.md) covers what it knows about the one I have open.

## Pull request

A pull request asks to merge one branch of a repository into another.
Its identity is its [repository](fleet.md#repository) and its number: `github.com/cruxy-eu/komrade#104`.
Every operation and every message names it that way.

Review holds a **summary** of every open pull request of a watched repository.
The summary is what a row of the inbox and the strip above the code need:

| Field | Meaning | Example |
|---|---|---|
| `repository`, `number` | Its identity. | `github.com/cruxy-eu/komrade`, `104` |
| `title` | Its title. | `feat(control): operations, errors and live stream` |
| `author` | The login that opened it. | `tomverelst` |
| `draft` | Whether it is a draft. | `false` |
| `head` | The branch it comes from. | `feature/review/104-control` |
| `head_commit` | The commit at the tip of that branch. | `9f86d08…` |
| `base` | The branch it merges into. | `main` |
| `from_fork` | Whether its head branch is in another repository. | `false` |
| `decision` | What reviewers decided: approved, changes requested, review required, or nothing. | `changes requested` |
| `checks` | How its checks stand: how many passed, failed and still run. | `8 of 8 passed` |
| `updated_at` | When it last changed on GitHub. | `2026-11-28T09:14:02Z` |
| `url` | Its page on GitHub. | |

- **Review holds open pull requests only.**
  A pull request that is merged or closed leaves the state with the next delivery of its repository.
  Its [marks](reviewing.md#marks) stay for a while, so a pull request that is opened again is not unread as a whole.
- **A summary is cheap.**
  One `gh pr list` brings the summaries of a whole repository.
  The description, the files, the diff, the threads and each check are [content](reviewing.md#content), and are asked for one pull request at a time.
- **The head commit says whether a pull request moved.**
  A push and a force-push both change it.
  The [marks](reviewing.md#marks) are kept against it.

## Stack

A pull request is **stacked on** another one when its base is the head branch of that one, in the same repository.
A **stack** is a tree of open pull requests that are stacked on each other.

```mermaid
flowchart BT
  A["#104 control<br/>base: main"]
  B["#105 review<br/>base: 104-control"] --> A
  C["#107 feed<br/>base: 105-review"] --> B
  D["#108 daemon<br/>base: 105-review"] --> B
```

- **The root of a stack merges into a branch that no open pull request comes from.**
  That is the default branch, most of the time.
- **A pull request has one parent at most.**
  It has one base, so it is stacked on one pull request.
  When two open pull requests come from the same branch, the one with the lower number is the parent.
- **A pull request from a fork is no parent.**
  Its head branch is in another repository, so no base in this one names it.
- **A stack is a tree, not a list.**
  Two pull requests can be stacked on the same one, as `#107` and `#108` are.
  The children of a pull request are listed by number.
- **A cycle is cut.**
  Two pull requests whose bases name each other's heads would never reach a root.
  The one with the lowest number becomes the root.
- **A stack follows GitHub.**
  When the pull request at the root merges, GitHub points its children at the branch below, and each child becomes the root of its own stack with the next delivery.

A pull request has a **position** in its stack: `2/4` is the second of four, counted from the root down, each pull request before its children.
The strip above the code shows it.

Review builds the stacks of a repository from its summaries alone, each time a delivery arrives.
It asks GitHub for nothing more, and it keeps nothing between two deliveries but the summaries.

## Checkout

A checkout is a branch of a repository that a worktree somewhere in my fleet has checked out.

| Field | Meaning | Example |
|---|---|---|
| `repository` | The repository of the worktree. | `github.com/cruxy-eu/komrade` |
| `branch` | The branch it has checked out. | `feature/review/104-control` |
| `machine` | The machine the worktree is on. | `laptop` |
| `worktree` | Its path on that machine. | `/Users/tom/git/cruxy/komrade/control-api` |
| `project` | What the worktree is called in its [project](fleet.md#project), when it is in one. | `cruxy/komrade/control-api` |
| `session` | The ID of the session that works in it, when there is one. | `a1b2c3d4` |
| `started_from` | The branch the session was started from, when it is known. | `feature/review/104-control` |

Review selects pull requests by `repository` and `branch`, and by nothing else.
`machine`, `worktree`, `project` and `session` are labels: review keeps them as they come, and hands them out with the entry, so the app can say where something is worked on and can open that session.
`machine` and `worktree` also name the checkout when review asks for its [local change](#local-change).

The checkouts are a [contract](../townplan/README.md#review-is-downstream-of-the-fleet) of review.
Whoever fills it hands over the whole set each time it changes.
The daemon fills it from the worktrees and the sessions it knows: those of its own machine first, and those of the whole [fleet view](fleet.md#fleet-view) later.

- **A session counts as a checkout of its branch**, also while its worktree is gone.
- **A worktree without a branch is no checkout.**
  Neither is a worktree whose repository has no remote on GitHub.
- **Two worktrees can have the same branch checked out**, one on the laptop and one on a devbox.
  They are two checkouts of one pull request, and the inbox shows both.

## Local change

A local change is the work on a checkout's branch that has no pull request yet.
It is read from the checkout, through git, and GitHub plays no part: it is there without a login, without a network and before anything is pushed.

A checkout has a local change when all of this holds:

- no open pull request that review knows has its branch as head;
- its branch is not its own base, so a `main` worktree never has one;
- its change is not empty.

| Field | Meaning | Example |
|---|---|---|
| The checkout | Its identity: the machine and the worktree. | `laptop`, `/Users/tom/git/cruxy/komrade/review-core` |
| `base` | The branch it is compared with. | `main` |
| `head_commit` | The commit the branch is at. | `4be1c07…` |
| `ahead` | How many commits it has that its base has not. | `3` |
| `unpushed` | How many of those are not on the forge. All of them when the branch was never pushed. | `3` |
| `uncommitted` | Whether the work tree holds changes that are in no commit. | `true` |
| `state` | A hash of its whole diff, which names what it holds right now. | `c51f…` |

- **The base is where the session started.**
  It is the branch the session was started from, when the checkout says so, and the default branch of the clone otherwise.
  A branch that was started from another feature branch is then compared with that branch, as its pull request will be.
- **The diff is taken from the merge base**, as GitHub takes the diff of a pull request.
  It holds what the branch changes, and nothing the base gained in the meantime.
  The base is read as the clone last fetched it, and as the local branch when it was never fetched.
- **Unpushed commits count.**
  Seeing the work before it is pushed is the point.
- **Uncommitted changes count too**, and so do new files that git does not ignore.
  An agent commits late, and what I want to judge is what the session has done up to now.
  The diff is what a pull request would hold if everything were committed and pushed this moment.
  The row says that there are uncommitted changes, so I know that it may still move.
- **Review keeps a summary, and asks for the diff when I open it.**
  The summary is the table above, and it is cheap.
  The diff is [content](reviewing.md#content).
- **It gives way to its pull request.**
  When a delivery brings an open pull request for the branch, the local change is gone and the pull request takes its row.
  What I [reviewed](reviewing.md#reviewed-mark) of it carries over.

The local changes are a contract of review, `LocalChanges`.
Review hands it the checkouts it wants to know about, each with the base it was started from, and gets a summary for each whenever one changes.
It asks through the same contract for the diff of one checkout.
Git fills it, on the machine the checkout is on: see [the crate layout](../architecture/crates.md#the-contracts-of-review).
While someone follows review, the summaries are taken again every `review.local_change_interval`, 10 seconds until someone sets it.

A local change of a checkout on another machine is listed once that machine reports it, and its diff is read by the daemon of that machine.
That comes [later](../plan.md#20-local-changes-on-other-machines).

## Inbox

The inbox is what I can review: the open pull requests that concern me, and my local changes.

A local change is always mine.
A pull request is in the inbox for one of these reasons:

| Reason | The pull request |
|---|---|
| **Mine** | Its head is the branch of one of my checkouts, in the same repository. |
| **Stacked** | It is stacked on a pull request of the inbox, at any depth. No checkout of mine has its branch. |
| **Below** | A pull request of the inbox is stacked on it, at any depth. It is there so the stack is whole. See [open questions](../open-questions.md#the-pull-requests-below-mine). |

The inbox lists stacks, not single entries.
Each stack appears as one tree, with every pull request at its place, and the reason next to it.
A local change sits in the tree where its pull request will: under the pull request whose head branch is its base, or at the root.

```text
cruxy/komrade · 7
  ● #104 feat(control): operations, errors and live stream     ✓  control-api
  ●   └ #105 feat(review): pull requests, stacks and the feed   ✓  review-core
  ●       ├ #107 feat(review): poll gh for open pull requests   ●
          ├ #108 feat(daemon): mount the review feature         ✕  mount-review
  ●       └ ⑂ show the diff of a checkout  ↑3 ✎                    local-diff
    #101 fix(picker): keep the selection when a row disappears  ✓  picker-selection
```

A row of a local change has no number.
It shows a branch mark where the number is, the prompt of its session as its title, or the name of its branch when it has no session, how many commits are unpushed, and a pencil when there are uncommitted changes.
It has no checks and no review state, because nothing on GitHub knows it.

### Groups

The inbox has one group for each repository that has an entry in it.
A group is shown under the name of the [project](fleet.md#project) that holds a worktree of the repository on the machine of the app, and under `owner/name` when no project does.
The aliases of that project find the group in a search, as they do in the session picker.

The order of the groups, and the pull requests I opened last on top, are a matter of [the app](desktop.md#the-inbox-list).
Review lists the groups by repository, and the stacks of a group by the number of their root, with the stacks whose root is a local change after them, by branch.

### What an entry holds

| Part | Meaning |
|---|---|
| The summary | The [pull request](#pull-request), or the [local change](#local-change). |
| The reason | Mine, stacked or below. |
| The checkouts | Every [checkout](#checkout) of its head branch. Empty for a pull request that is stacked or below, and exactly one for a local change. |
| Unread | Whether it [moved on since I read it](reviewing.md#read-mark), and how many commits it gained. A pull request that is below is never unread. |
| The children | The entries that are stacked on it. |

### Watching

Review **watches** a repository when one of my checkouts names it.
It asks the [feed](#the-feed) for the pull requests of the watched repositories, and of no other.
A repository that loses its last checkout is no longer watched, and its group leaves the inbox.

Each watched repository has a **status**, which the inbox shows on its group:

| Status | Meaning |
|---|---|
| Asking | The repository is watched, and no delivery has arrived yet. |
| Current | The last delivery arrived. The status names when. |
| Failed | The feed could not get its pull requests. The status says why, and the group keeps what it had. |

A group lists its local changes whatever its status, because they need nothing from GitHub.
Until the first delivery of a repository arrives, a checkout whose pull request review has not learned of shows as a local change.

## The feed

The feed is the one way pull requests reach review.
It is a contract of review, `PullRequestFeed`, and review knows nothing of what is behind it.

- **Review says what to follow.**
  It hands the feed the watched repositories, each time the set changes.
- **Review says when someone looks.**
  The feed works while someone [follows the live stream](../architecture/control-plane.md#followers) of review, and rests while nobody does.
  A feed that comes out of a rest brings every watched repository up to date at once.
- **A delivery is the whole of one repository.**
  It holds the summary of every open pull request of that repository, as GitHub has them at that moment.
  Review replaces what it held, builds the stacks again and tells its followers what changed.
  A delivery that holds what review held already changes nothing.
- **A failure names its repository and a reason.**
  Review decides on four of them: I am not signed in to GitHub, the repository is not there or not mine to read, GitHub asks to wait, or GitHub cannot be reached.
- **Review can ask for a repository now.**
  The app does so when I ask for a refresh, and review does so after it wrote to GitHub.

| Feed | How it knows | When |
|---|---|---|
| Polling | It runs `gh pr list` for one repository after the other, at an interval. | First. |
| Webhooks | GitHub tells it what changed, and it asks for a repository once to start. | [Later](../plan.md#21-webhooks). |

Both hand over whole repositories.
A feed of webhooks keeps the summaries of a repository itself, applies what GitHub tells it, and delivers the result.
Review cannot tell the two apart.

### Polling

The polling feed asks for one repository at a time, with the login of `gh`.

| Setting | Meaning | Default |
|---|---|---|
| `review.poll_interval` | The time between two questions about the same repository. | 60 seconds |
| `review.pull_request_limit` | The most open pull requests it reads of one repository. | 200 |

A repository that GitHub asks to wait for is asked again when that wait is over.
The feed never asks twice at the same moment, so many repositories are spread over the interval.

## Decided and open

Decided:

- All pull requests and stacks come from review, through the feed.
- A checkout without a pull request is listed too, and its diff is read from the checkout through git.
- A stack is built from base and head branches of open pull requests, at any depth.
- The inbox lists the pull requests of my sessions and worktrees and everything stacked on them, as trees, grouped like the session picker.

Open, and written here as its recommendation says:

- [Which repositories review watches.](../open-questions.md#which-repositories-review-watches)
  This document watches the repositories of my checkouts.
- [Whether the pull requests below mine are listed.](../open-questions.md#the-pull-requests-below-mine)
  This document lists them.

Open:

- [Pull requests from forks.](../open-questions.md#pull-requests-from-forks)
- [How webhooks reach a daemon on my machine.](../open-questions.md#how-webhooks-reach-the-daemon)
