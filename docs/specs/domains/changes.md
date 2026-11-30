# Changes, stacks and the inbox

Review knows what my sessions have changed.
It reads that from their checkouts, through git, and adds what a forge knows when a forge can be asked.
It arranges the changes into stacks, and picks what concerns me into the inbox.

This document covers what review knows about many changes at once.
[Reviewing](reviewing.md) covers what it knows about the one I have open.

## Change

A change is the work on one branch of one repository.
Its identity is its [repository](fleet.md#repository) and its branch: `github.com/cruxy-eu/komrade`, `feature/review/104-control`.
Every operation and every message names it that way.

A change is known from two sides, and needs only one of them:

| Side | Says | Comes from | Needs |
|---|---|---|---|
| **Git** | What the branch holds: its commits, its diff, what is unpushed and uncommitted. | A [checkout](#checkout) of the branch, read through git. | Nothing but the machine of the checkout. |
| **Forge** | That a [pull request](#pull-request) exists: its number, its title, its state, its checks, its description. | The [forge](#forges) of the repository. | The forge, and the network to it. |

- **Git is enough.**
  A change with a checkout is listed, shown and reviewed with no forge at all: without a login, without a network and before anything is pushed.
- **A forge only adds.**
  When a forge knows a pull request for the branch, the change gets its number, its title and its checks.
  Nothing that works without the forge stops working when it is there, and nothing breaks when it goes away.
- **A change without a checkout is known from its forge alone.**
  That is a pull request stacked on mine that no worktree of mine has.
- **What a forge said is kept.**
  Review keeps the last answer of every forge in the [workspace](reviewing.md#the-workspace).
  When the forge cannot be asked, the change keeps what was last known, and says how old that is.

### What git knows

Review holds a **state** for every checkout of a change:

| Field | Meaning | Example |
|---|---|---|
| The checkout | The machine and the worktree. | `laptop`, `/Users/tom/git/cruxy/komrade/review-core` |
| `base` | The branch it is compared with. | `main` |
| `head_commit` | The commit the branch is at. | `4be1c07…` |
| `ahead` | How many commits it has that its base has not. | `3` |
| `unpushed` | How many of those are not on the forge. All of them when the branch was never pushed. | `3` |
| `uncommitted` | Whether the work tree holds changes that are in no commit. | `true` |
| `diff` | A hash of its whole diff, which names what it holds right now. | `c51f…` |

- **The base is where the session started.**
  It is the branch the session was started from, when the checkout says so, and the default branch of the clone otherwise.
  When a forge knows a pull request for the branch, its base is the pull request's.
- **The diff is taken from the merge base**, as a forge takes the diff of a pull request.
  It holds what the branch changes, and nothing the base gained in the meantime.
  The base is read as the clone last fetched it, and as the local branch when it was never fetched.
- **Unpushed commits count.**
  Seeing the work before it is pushed is the point.
- **Uncommitted changes count too**, and so do new files that git does not ignore.
  An agent commits late, and what I want to judge is what the session has done up to now.
  The row says that there are uncommitted changes, so I know that it may still move.
- **A branch that is its own base is no change.**
  A `main` worktree is never listed, whatever is uncommitted in it.
- **An empty diff is no change**, until a forge knows a pull request for the branch.
  A diff is empty when the branch has no commit ahead of its base and nothing is uncommitted.
- **A checkout is no change until git has read it.**
  Until then review does not know its base, so it cannot tell a `main` worktree from a branch.
  A pull request of its branch makes it a change at once.
- **A worktree that is gone takes its state along**, and one that git cannot read keeps the state git read last.

Git's side is a contract of review, `LocalChanges`.
Review hands it the checkouts it wants to know about, each with its base, and gets a state for each whenever one changes.
The base it hands over is the pull request's when a forge knows one, and the branch the session was started from otherwise, so git compares a branch with what its pull request merges into.
It asks through the same contract for the diff of one checkout.
Git fills it, on the machine the checkout is on: see [the crate layout](../architecture/crates.md#the-contracts-of-review).
While someone follows review, the states are taken again every `review.local_change_interval`, 10 seconds until someone sets it.

### Pull request

A pull request is what a forge knows about a change.
Review holds a **summary** of every open pull request of a watched repository:

| Field | Meaning | Example |
|---|---|---|
| `number` | Its number on the forge. | `104` |
| `title` | Its title. | `feat(control): operations, errors and live stream` |
| `author` | The login that opened it. | `tomverelst` |
| `draft` | Whether it is a draft. | `false` |
| `head`, `head_commit` | The branch it comes from, and the commit the forge has for it. | `feature/review/104-control`, `9f86d08…` |
| `base` | The branch it merges into. | `main` |
| `from_fork` | Whether its head branch is in another repository. | `false` |
| `checks` | How its checks stand: how many passed, failed and still run. | `8 of 8 passed` |
| `updated_at` | When it last changed on its forge. | `2026-11-28T09:14:02Z` |
| `url` | Its page on its forge. | |

- **A pull request belongs to the change of its head branch.**
  Review joins the two by repository and branch.
  When two open pull requests come from one branch, into two bases, the one with the lowest number is the change's.
- **Review holds open pull requests only.**
  A pull request that is merged or closed leaves with the next delivery of its repository.
  The change stays for as long as a checkout has the branch.
- **The forge's head commit is not the checkout's.**
  The checkout may be ahead of what was pushed.
  The change shows what the checkout holds, and says how far the pull request is behind it.
- **A summary is cheap.**
  One question to the forge brings the summaries of a whole repository.
  The description, the checks one by one and the timeline are [content](reviewing.md#content), asked for one pull request at a time.

### Where a diff comes from

| The change has | Its diff comes from | Without the internet |
|---|---|---|
| A checkout on the machine of the app | Git, in that checkout. | It works. |
| A checkout on another machine of mine | Git on that machine, through its daemon and the mesh. [Later](../plan.md#19-changes-on-other-machines). | It works on the home network. |
| No checkout, and a pull request | Its forge. Review keeps the last diff it got. | The diff that was kept, marked as old. |

A diff is text in the unified format wherever it comes from, and nothing after this table knows which row it was.

## Stack

A change is **stacked on** another one when its base is the branch of that one, in the same repository.
A **stack** is a tree of changes that are stacked on each other.

```mermaid
flowchart BT
  A["104-control<br/>base: main · #104"]
  B["105-review<br/>base: 104-control · #105"] --> A
  C["107-feed<br/>base: 105-review · #107"] --> B
  D["local-diff<br/>base: 105-review · no pull request"] --> B
```

- **A base comes from either side.**
  It is the base of the pull request when a forge knows one, and the base that git's side found otherwise.
  A stack therefore exists before any pull request does, and without a forge.
- **The root of a stack is compared with a branch that is no change.**
  That is the default branch, most of the time.
- **A change has one parent at most**, because it has one base.
- **A pull request from a fork is no parent.**
  Its head branch is in another repository, so no base in this one names it.
  Until [forks](../open-questions.md#pull-requests-from-forks) are decided, it is no change either: review leaves it out, also when it is stacked on mine or its branch has the name of mine.
- **A stack is a tree, not a list.**
  Two changes can be stacked on the same one.
  The children of a change are listed by the number of their pull request, and the ones without a pull request after them, by branch.
- **A cycle is cut.**
  Two changes whose bases name each other would never reach a root.
  The one whose branch sorts first becomes the root.
- **A stack follows what happens.**
  When the change at the root merges, its forge points its children at the branch below, and each child becomes the root of its own stack with the next delivery.

A change has a **position** in its stack: `2/4` is the second of four, counted from the root down, each change before its children.
The strip above the code shows it.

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

Review joins a checkout to a change by `repository` and `branch`, and by nothing else.
`project` and `session` are labels: review keeps them as they come, and hands them out with the change, so the app can say where something is worked on and can open that session.
`machine` and `worktree` name the checkout when review asks git about it.

The checkouts reach review as an [event](../architecture/events.md) of the fleet, `CheckoutsChanged`, which carries the whole set.
The daemon routes it to review, and review never asks the fleet for anything.

- **A session counts as a checkout of its branch**, also while its worktree is gone.
- **A worktree without a branch is no checkout.**
  Neither is a worktree of a clone that has no remote.
- **Two worktrees can have the same branch checked out**, one on the laptop and one on a devbox.
  They are two checkouts of one change, and the change shows the one that is furthest ahead.

## Inbox

The inbox is the changes that concern me.

A change is in the inbox for one of these reasons:

| Reason | The change |
|---|---|
| **Mine** | One of my checkouts has its branch. |
| **Stacked** | It is stacked on a change of mine, at any depth, and no checkout of mine has its branch. A forge told review about it. |
| **Below** | A change of mine is stacked on it, at any depth. It is there so the stack is whole. See [open questions](../open-questions.md#the-changes-below-mine). |

The other changes stacked on a change below mine are not listed: they are someone else's branch of the tree.
Review's [events](../architecture/events.md) `ChangeAppeared`, `ChangeMoved`, `PullRequestChanged` and `ChangeLeft` are about the changes of the inbox, and say nothing of the others.

The inbox lists stacks, not single changes.
Each stack appears as one tree, with every change at its place, and the reason next to it.

```text
cruxy/komrade · 6
  ● #104 feat(control): operations, errors and live stream     ✓  control-api
  ●   └ #105 feat(review): changes, stacks and the feed         ✓  review-core
  ●       ├ #107 feat(review): pull requests from GitHub        ●
          ├ #108 feat(daemon): mount the review feature         ✕  mount-review
  ●       └ ⑂ show the diff of a checkout  ↑3 ✎                    local-diff
    #101 fix(picker): keep the selection when a row disappears  ✓  picker-selection
```

| A row shows | From |
|---|---|
| The number and the title of its pull request, or a branch mark and the prompt of its session | The forge, or else the checkout. |
| Its checks | The forge. Nothing when no forge knows the change. |
| How many commits are unpushed, and a pencil for uncommitted changes | Git. |
| My last verdict, once [reviews](reviewing.md#reviews) exist | komrade. |
| Its session | The checkout. |
| That what the forge said is old | The [status](#watching) of its repository. |

### Groups

The inbox has one group for each repository that has a change in it.
A group is shown under the name of the [project](fleet.md#project) that holds a worktree of the repository on the machine of the app, and under `owner/name` when no project does.
The aliases of that project find the group in a search, as they do in the session picker.

The order of the groups, and the changes I opened last on top, are a matter of [the app](hq.md#the-inbox-list).
Review lists the groups by repository, and the stacks of a group by the number of their root's pull request, with the stacks whose root has none after them, by branch.

### What an entry holds

| Part | Meaning |
|---|---|
| The change | Its repository and its branch. |
| Git's side | The [state](#what-git-knows) of its checkout, when it has one. |
| The forge's side | The [summary](#pull-request) of its pull request, when a forge knows one, and how old it is. |
| The reason | Mine, stacked or below. |
| The checkouts | Every [checkout](#checkout) of its branch. Empty for a change that is stacked or below. |
| Unread | Whether it [moved on since I read it](reviewing.md#read-mark), and how many commits it gained. A change that is below is never unread. |
| The children | The entries that are stacked on it. |

### Watching

Review **watches** a repository when one of my checkouts names it and a [forge](#forges) is set up for its host.
It asks the [feed](#the-feed) of that forge for the pull requests of the watched repositories, and of no other.

Each repository of the inbox has a **status**, which the inbox shows on its group:

| Status | Meaning |
|---|---|
| No forge | No forge is set up for the host of the repository. The group holds what git knows, and that is all there is. |
| Asking | The repository is watched, and no delivery has arrived in this run. The group shows what was kept from the last run. |
| Current | The last delivery arrived. The status names when. |
| Old | The forge cannot be reached, or refuses. The status says why, and since the first failure after the last delivery, and the group keeps what was last known. |

Whatever the status, the group lists every change that git knows, with its diff.
A status is about the forge's side alone.

A repository that loses its last checkout is no longer watched.
Review forgets what its forge said, and the changes that only the forge knew leave the inbox with it.

## Forges

A [forge](fleet.md#forge) is where a repository's pull requests live.
For review a forge is a source and nothing more: it tells what it knows, and review never depends on it.

Review speaks to a forge through two contracts, and knows nothing of what is behind them:

| Contract | Review asks a forge |
|---|---|
| `PullRequestFeed` | For the open pull requests of the repositories it watches there. See [the feed](#the-feed). |
| `PullRequestContent` | For the [content](reviewing.md#content) of one pull request, and its diff when no checkout of mine has it. |

- **One adapter serves one kind of forge**, and fills both contracts for it.
  GitHub has one now, and Forgejo gets one later.
- **Review routes by host.**
  Each repository is asked at the forge its name says, and review itself never knows which kind that is.
- **Review's own words are the same for every forge.**
  A pull request and the state of a check mean the same wherever they come from.
  An adapter translates what its forge says into them.
- **Review writes no review to a forge.**
  What I say about a change is [komrade's own](reviewing.md#reviews), and stays there.
- **Merging is the one thing review asks a forge to do**, and only because the forge is where a pull request merges.
  It is a third contract, `PullRequestMerge`, that an adapter may leave out.
  It comes [late](../plan.md#17-merging-through-a-forge), and nothing else needs it.

| Forge | Reached through | Its feed |
|---|---|---|
| GitHub | The crate `komrade-github`, and nothing else. | Polling first, webhooks later. |
| Forgejo | Its own adapter, over Forgejo's API. Later. | For its adapter to choose. |

## The feed

The feed is how pull requests reach review.
It is a contract of review, `PullRequestFeed`, and each forge's adapter fills it for the repositories of that forge.

- **Review says what to follow.**
  It hands each forge the watched repositories that live there, each time the set changes.
- **Review says when someone looks.**
  A feed works while someone [follows the live stream](../architecture/control-plane.md#followers) of review, and rests while nobody does.
  A feed that comes out of a rest brings every watched repository up to date at once.
- **A delivery is the whole of one repository.**
  It holds the summary of every open pull request of that repository, as its forge has them at that moment.
  Review replaces what it held, joins the summaries to its changes, builds the stacks again and tells its followers what changed.
  It also keeps the delivery in the workspace, so the next run starts from it.
- **A failure names its repository and a reason.**
  Review decides on four of them: I am not signed in to the forge, the repository is not there or not mine to read, the forge asks to wait, or the forge cannot be reached.
  Each one leaves what was known in place, and makes the status of the repository *old*.
- **Review can ask for a repository now.**
  The app does so when I ask for a refresh.
- **How a feed knows is its adapter's own matter.**
  It may ask at an interval, or let the forge tell it what changed.
  Either way it hands over whole repositories, and review cannot tell the two apart.

### GitHub's feed

GitHub's adapter asks for one repository at a time, through `komrade-github`, with the login that crate has.
It polls first.

| Setting | Meaning | Default |
|---|---|---|
| `review.poll_interval` | The time between two questions about the same repository. | 60 seconds |
| `review.pull_request_limit` | The most open pull requests it reads of one repository. | 200 |

A repository that GitHub asks to wait for is asked again when that wait is over.
The feed never asks twice at the same moment, so many repositories are spread over the interval.
[Later](../plan.md#20-github-by-webhooks) it lets GitHub tell it what changed, and asks for a repository once to start.

## Aggregates

An aggregate is a set of things that change together and are kept together, behind one root.
Everything outside names the root by its identifier, and reaches what is inside only through it.

**A store works on an aggregate root, and on nothing else.**
It loads a whole root and saves a whole root.
No store loads or saves an entity or a value inside one.

### Change

| | |
|---|---|
| **Root** | `Change` |
| **Identifier** | `ChangeId`: a `Repository` and a `BranchName`. |
| **Entities** | `Checkout`, identified by its machine and its worktree. |
| **Value objects** | `Repository`, `BranchName`, `CommitId`, `DiffState`, `CheckoutState` (base, head commit, ahead, unpushed, uncommitted, state), `PullRequestSummary` with its `PullRequestNumber` and `Checks`, `Reason`, `Position`. |
| **Store** | None. A change is live state: review builds it from git and from what forges last said, each time it starts. |

Invariants:

- Every checkout of a change names the change's repository and its branch.
- A change has a checkout, a pull request, or both.
  One with neither does not exist.
- The base of a change is another branch than its own.
- The pull request of a change has the change's branch as its head, in the change's repository.
- A change has one parent at most, and no change is its own ancestor.

The stack and the inbox are no aggregates.
They are worked out from the changes of a repository, and nothing keeps or names them.

### Known pull requests

What a forge last said about one repository.

| | |
|---|---|
| **Root** | `KnownPullRequests` |
| **Identifier** | The `Repository`. |
| **Entities** | None. |
| **Value objects** | `PullRequestSummary` for every open pull request, the instant of the delivery, and how the last question ended. |
| **Store** | `ForgeMemory`: load every root, save one root, drop one root. |

Invariants:

- It holds one delivery, whole: a delivery replaces everything it held.
- A pull request number is there once.
- Every summary is of this repository.

### Known content

What a forge last said about one pull request, in full.

| | |
|---|---|
| **Root** | `KnownContent` |
| **Identifier** | The `Repository` and the `PullRequestNumber`. |
| **Entities** | None. |
| **Value objects** | The description, each check, the timeline, the commits, the head commit it was read at, the instant it was read, and the `DiffState` of its diff when no checkout of mine has the branch. |
| **Store** | `ContentMemory`: load one root, save one root, drop one root. |

Invariants:

- It belongs to one head commit: content of a newer head replaces it whole.
- It holds no patch.
  A diff is a [kept diff](reviewing.md#kept-diff), named by its state.

## Decided and open

Decided:

- The inbox comes from my sessions and worktrees first: a checkout is listed with its diff, read through git, with or without a pull request.
- A forge is an optional source: it adds that a pull request exists, with its title, its state, its checks and its content, and review works without it.
- What a forge last said is kept, and shown as old when the forge cannot be asked.
- Review is generic over forges: GitHub now, Forgejo later, and a repository's forge follows from its remote.
- A stack is built from the bases of changes, at any depth, with or without pull requests.
- The inbox lists the changes of my sessions and worktrees and everything stacked on them, as trees, grouped like the session picker.

Open, and written here as its recommendation says:

- [Which repositories review watches.](../open-questions.md#which-repositories-review-watches)
  This document watches the repositories of my checkouts.
- [Whether the changes below mine are listed.](../open-questions.md#the-changes-below-mine)
  This document lists them.

Open:

- [Pull requests from forks.](../open-questions.md#pull-requests-from-forks)
- [How GitHub's webhooks reach a daemon on my machine.](../open-questions.md#how-webhooks-reach-the-daemon)
